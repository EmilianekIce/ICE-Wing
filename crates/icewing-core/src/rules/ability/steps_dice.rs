//! Kości i atak w zdolnościach kart (krok P.13.3, dawne 12b.9; PLAN.md P-D14 pkt 3, 13):
//! zmiana, dodanie, przerzut, anulowanie i wydanie wyników kości bieżącego okna ataku, liczba
//! kości, flagi ataku, atak dodatkowy.
//!
//! Pochodzenie: odpowiednik `GenericAbility.AddDiceModification`, `DiceModification*` i
//! `Combat.StartSelectAttackTarget` (ataki dodatkowe) FlyCasual (github.com/Sandrem/FlyCasual,
//! commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`); kodu C# nie kopiujemy.
//!
//! Uczciwość: zmiany kości liczy silnik (bez losowania); przerzut z karty to wyłącznie rzut
//! `RollSpec::ModReroll` ze źródłem `ModSource::Card`, na który czeka przebieg (`Wait::Reroll`;
//! po ujawnieniu wpis rzutu jest zamknięty dla `Undo`, `UndoOp::Sealed`), każda kość raz (maska
//! `Attack::rerolled`). Kości bieżącego okna wskazuje `combat::dice_target` (kości ataku w
//! oknach kości ataku i przed rzutem obrony, kości obrony w oknach kości obrony). Krok, który
//! nie może nic zrobić (brak okna, blokada `NoAttackMods`/`NoDefenseMods`, zasięg 0), jest
//! pomijany; klik zdolności z takim krokiem odrzuca wcześniej `use_card`.

use crate::ability::{Fresh, Step, WeaponSel};
use crate::geometry::ObjectId;
use crate::state::{DieFace, GameState, ModSource};

use super::super::Effects;
use super::super::combat::{self, CardDice, DiceOp};
use super::eval::Env;
use super::steps_basic::Flow;
use super::{Frame, Wait};

/// Liczba z programu jako licznik kości (0..=127; "any number" = 127).
fn n(v: i32) -> u8 {
    u8::try_from(v.clamp(0, 127)).unwrap_or(0)
}

/// Czy jedynym skutkiem wybranej gałęzi jest zablokowana zmiana skupienia?
/// HasDie sprawdza samo występowanie ścianki i musi nadal widzieć wynik
/// po wykorzystaniu limitu Padmé. Nie odrzucamy osobnych skutków karty.
pub(super) fn focus_change_blocked(env: &Env, by: ObjectId, steps: &[Step]) -> bool {
    fn requires_focus(env: &Env, steps: &[Step]) -> bool {
        match steps {
            [
                Step::DiceChange {
                    from: DieFace::Focus,
                    ..
                }
                | Step::DiceChangeFirst {
                    from: DieFace::Focus,
                    ..
                },
            ] => true,
            [Step::DiceChangeAny(to)] => {
                let faces = combat::current_faces(env.st);
                *to != DieFace::Focus
                    && faces.contains(&DieFace::Focus)
                    && faces
                        .iter()
                        .all(|face| *face == DieFace::Focus || face == to)
            }
            [Step::If(test, yes, no)] => requires_focus(env, if env.cond(test) { yes } else { no }),
            [Step::Choose(options)] => {
                !options.is_empty() && options.iter().all(|o| requires_focus(env, &o.steps))
            }
            _ => false,
        }
    }

    combat::dice_target(env.st).is_some()
        && combat::focus_limit(env.st, combat::side_of(env.st, by)) == 0
        && requires_focus(env, steps)
}

fn modifier(state: &GameState, f: &Frame) -> ObjectId {
    if super::spec(state, f.src).is_some_and(|a| {
        matches!(
            a.when,
            crate::ability::When::Window(crate::ability::Window::AttackerChoice)
        )
    }) {
        state.attack.as_ref().map_or(f.src.ship, |a| a.attacker)
    } else if super::spec(state, f.src).is_some_and(|a| a.steps.contains(&Step::ResolveNamedResult))
    {
        f.ctx.ev.unwrap_or(f.src.ship)
    } else {
        f.src.ship
    }
}

fn source(f: &Frame) -> ModSource {
    ModSource::Card {
        card: f.src.card,
        ability: f.src.ability,
    }
}

fn apply(state: &mut GameState, fx: &mut Effects, f: &Frame, by: ObjectId, op: DiceOp) -> Flow {
    match combat::card_dice(state, by, source(f), op, None, fx) {
        CardDice::Choose { face, count } => Flow::Wait(
            state.unit_owner(by).unwrap_or(f.owner),
            Wait::Dice { face, count },
        ),
        CardDice::Skipped if matches!(op, DiceOp::Spend { .. }) => Flow::Abort,
        _ => Flow::Next,
    }
}

/// Pożyczony żeton zachowuje reguły zwykłego żetonu. Rodzaj ścianki wybiera
/// program karty, gracz rozróżnia kości o tej samej ściance.
pub(crate) fn shared(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    kind: crate::ability::TokenType,
    face: DieFace,
    selected: Option<u8>,
) -> Flow {
    let Some(token) = super::eval::token_of(kind) else {
        return Flow::Abort;
    };
    let faces = combat::current_faces(state);
    let mut matching = faces
        .iter()
        .zip(0u8..)
        .filter_map(|(v, d)| (*v == face).then_some(d));
    let Some(first) = matching.next() else {
        return Flow::Abort;
    };
    let Some((_, side)) = combat::dice_target(state) else {
        return Flow::Abort;
    };
    let all = token == crate::state::Token::Focus && combat::focus_limit(state, side) > 1;
    if !all && selected.is_none() && matching.next().is_some() {
        return Flow::Wait(f.owner, Wait::Dice { face, count: 1 });
    }
    let die = selected.unwrap_or(first);
    if faces.get(usize::from(die)) != Some(&face) {
        return Flow::Abort;
    }
    let Ok(delta) = combat::modify_shared(state, f.owner, f.src.ship, token, die) else {
        return Flow::Abort;
    };
    fx.ops.extend(delta.ops);
    fx.events.extend(delta.events);
    Flow::Next
}

/// Gracz podaje jedynie indeksy. Rodzaj efektu i wynik docelowy pochodzą z karty.
pub(crate) fn choose_dice(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    face: DieFace,
    count: u8,
    dice: &[u8],
) -> bool {
    let pc = usize::from(f.pc);
    let (by, op) = if let Some(cost) = f.cost.get(pc) {
        if *cost != crate::ability::Cost::DieResult(face, count) {
            return false;
        }
        (f.src.ship, DiceOp::Spend { face, count })
    } else {
        let op = match f.steps.get(pc - f.cost.len()) {
            Some(Step::SharedToken(kind, from)) if *from == face && count == 1 => {
                let [die] = dice else { return false };
                return matches!(shared(state, fx, f, *kind, face, Some(*die)), Flow::Next);
            }
            Some(Step::DiceChange { from, to, .. }) if *from == face => DiceOp::Change {
                from: face,
                to: *to,
                count,
            },
            Some(Step::DiceCancel { face: from, .. }) if *from == face => {
                DiceOp::Cancel { face, count }
            }
            _ => return false,
        };
        (modifier(state, f), op)
    };
    matches!(
        combat::card_dice(state, by, source(f), op, Some(dice), fx),
        CardDice::Applied
    )
}

pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, f: &Frame, s: &Step) -> Flow {
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let by = modifier(state, f);
    match s {
        Step::DiceChangeFirst { from, to } => {
            if let Some(index) = combat::current_faces(state).iter().position(|v| v == from) {
                let op = DiceOp::Change {
                    from: *from,
                    to: *to,
                    count: 1,
                };
                combat::card_dice(state, by, source(f), op, Some(&[index as u8]), fx);
            }
            Flow::Next
        }
        Step::DiceChange { from, to, count } => {
            let count = n(env.num(count));
            apply(
                state,
                fx,
                f,
                by,
                DiceOp::Change {
                    from: *from,
                    to: *to,
                    count,
                },
            )
        }
        Step::DiceAdd(face) => apply(state, fx, f, by, DiceOp::Add(*face)),
        Step::DiceCancel { face, count } => {
            let count = n(env.num(count));
            apply(state, fx, f, by, DiceOp::Cancel { face: *face, count })
        }
        Step::AcceptHit(face) => {
            use crate::state::{AttackResult, AttackStep, DieFace};
            combat::card_attack(state, fx, |attack| {
                if attack.step == AttackStep::RollAttack && attack.attack_roll.is_none() {
                    attack.result = Some(AttackResult {
                        hits: u8::from(*face == DieFace::Hit),
                        crits: u8::from(*face == DieFace::Crit),
                        hit: true,
                        ..AttackResult::default()
                    });
                    // Brak modyfikacji i wyników do neutralizacji. Nadal pozostają
                    // skutki po trafieniu i zwykłe rozliczenie obrażeń przez obrońcę.
                    attack.step = AttackStep::AttackerAfterNeutralize;
                }
            });
            Flow::Next
        }
        Step::AddAttackDieUpTo(limit) => {
            let rolled = state.attack.as_ref().map_or(0, |a| a.rolled_dice[0]);
            let count = if rolled == 0 {
                combat::attack_dice(state)
            } else {
                rolled
            };
            if count < *limit {
                combat::add_dice(state, by, 0, 1, fx);
            }
            Flow::Next
        }
        Step::RerollMatching(..) | Step::RollAgain => {
            let (n, faces) = if let Step::RerollMatching(face, cap) = s {
                (
                    combat::rerollable(state, by, &[*face]).min(*cap),
                    vec![*face],
                )
            } else {
                (combat::current_faces(state).len() as u8, Vec::new())
            };
            if n == 0 {
                return Flow::Next;
            }
            Flow::Wait(
                f.owner,
                Wait::Reroll {
                    min: n,
                    max: n,
                    faces,
                    roll: None,
                },
            )
        }
        Step::RerollRequired { .. } | Step::RerollChosen => {
            let available = combat::rerollable(state, by, &[]);
            let (min, max) = if let Step::RerollRequired { min, max } = s {
                (if *min == 127 { available } else { *min }, *max)
            } else {
                let count = f.ctx.chosen.unwrap_or(0);
                (count, count)
            };
            if min == 0 || available < min {
                return Flow::Next;
            }
            Flow::Wait(
                f.owner,
                Wait::Reroll {
                    min,
                    max: available.min(max),
                    faces: Vec::new(),
                    roll: None,
                },
            )
        }
        Step::DiceReroll { max, faces } => {
            let max = n(env.num(max));
            if max == 0 || combat::check_rerollable(state, by, faces, Some(f.src)).is_err() {
                return Flow::Next;
            }
            Flow::Wait(
                f.owner,
                Wait::Reroll {
                    min: 0,
                    max,
                    faces: faces.clone(),
                    roll: None,
                },
            )
        }
        Step::AttackDiceMod(v) | Step::DefenseDiceMod(v) => {
            let side = usize::from(matches!(s, Step::DefenseDiceMod(_)));
            let v = env.num(v);
            combat::add_dice(state, by, side, v, fx);
            Flow::Next
        }
        Step::AttackFlag(flag) => {
            combat::add_flag(state, *flag, fx);
            Flow::Next
        }
        Step::BonusAttack {
            who,
            weapon,
            target,
            arc,
            fresh,
        } => {
            let Some(ship) = env.ship(*who) else {
                return Flow::Finish;
            };
            // Cel wskazany przez kartę, którego już nie ma: atak przepada.
            let target = match target {
                Some(t) => match env.ship(*t) {
                    Some(id) => Some(id),
                    None => return Flow::Finish,
                },
                None => None,
            };
            let Some(s) = state.ship(ship) else {
                return Flow::Finish;
            };
            // RR ATTACK (rules-notes p. 8): najwyżej jeden atak dodatkowy na statek w rundzie.
            if s.attacks_round.iter().any(|r| r.bonus) {
                return Flow::Finish;
            }
            let owner = s.owner;
            Flow::Wait(
                owner,
                Wait::Attack {
                    ship,
                    weapon: weapon.clone(),
                    target,
                    arc: arc.clone(),
                    fresh: *fresh,
                    started: None,
                },
            )
        }
        _ => Flow::Next,
    }
}

/// Koszt `DieResult` (wydanie wyników kości bieżącego okna; dostępność sprawdziła `can_pay`).
pub(crate) fn pay_die(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    face: crate::state::DieFace,
    count: u8,
) -> Flow {
    if combat::spendable(state, f.src.ship, face) < count {
        return Flow::Abort;
    }
    apply(state, fx, f, f.src.ship, DiceOp::Spend { face, count })
}

/// Jedyna broń wskazana przez rozpatrywaną zdolność. Nie sprawdza celu,
/// zasięgu ani kosztu. Gdy karta pozostawia wybór, decyduje gracz.
pub fn only_bonus_weapon(state: &GameState, ship: ObjectId) -> Option<crate::rules::Weapon> {
    let grant = super::run::attack_grant(state, ship)?;
    let s = state.ship(ship)?;
    let mut weapons = crate::rules::weapons(s)
        .into_iter()
        .filter(|(weapon, stats)| check_bonus(grant, s, *weapon, stats.arc, None).is_none());
    let (weapon, _) = weapons.next()?;
    weapons.next().is_none().then_some(weapon)
}

/// Tylko własny dodatkowy strzał tej samej karty może zastąpić koszt broni.
/// Podczas deklaracji nie ma jeszcze numeru ataku. Przy modyfikacjach trzeba
/// rozpoznać ten sam atak także pod ramką innego programu, np. Munitions Failsafe.
pub(crate) fn prepaid(
    state: &GameState,
    ship: ObjectId,
    weapon: crate::rules::Weapon,
    seq: Option<u64>,
) -> bool {
    let crate::rules::Weapon::Card { card } = weapon else {
        return false;
    };
    state.abilities.runs.iter().any(|f| {
        f.src.ship == ship
            && f.src.card == crate::signal::CardSlot::Upgrade(card)
            && matches!(&f.wait, Some((_, Wait::Attack {
                ship: id, weapon: WeaponSel::ThisCard, fresh: Fresh::Prepaid, started, ..
            })) if *id == ship && *started == seq)
    })
}

/// `Engage` z uprawnienia przebiegu (`Wait::Attack`): broń, cel, łuk i `fresh` zgodne z kartą
/// (krok P.13.3). `None` = zgodne; inaczej powód odmowy.
pub(crate) fn bonus_mismatch(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    weapon_choice: crate::rules::Weapon,
) -> Option<crate::action::AbilityDeny> {
    let grant = super::run::attack_grant(state, ship)?;
    let s = state.ship(ship)?;
    let stats = crate::rules::weapon(s, weapon_choice)?;
    check_bonus(grant, s, weapon_choice, stats.arc, Some(target))
}

fn check_bonus(
    (src, w): (super::AbilityRef, &Wait),
    s: &crate::state::Ship,
    weapon_choice: crate::rules::Weapon,
    weapon_arc: crate::rules::ArcKind,
    target: Option<ObjectId>,
) -> Option<crate::action::AbilityDeny> {
    use crate::action::AbilityDeny;
    let Wait::Attack {
        weapon: wsel,
        target: want,
        arc,
        fresh,
        ..
    } = w
    else {
        return None;
    };
    let used = combat::arc_sel(weapon_arc);
    let weapon_ok = match (wsel, weapon_choice) {
        (WeaponSel::Any, _) => true,
        (WeaponSel::Primary, crate::rules::Weapon::Primary { .. }) => true,
        (WeaponSel::Special, crate::rules::Weapon::Card { .. }) => true,
        (WeaponSel::Slot(slot), crate::rules::Weapon::Card { card }) => s
            .card
            .as_ref()
            .and_then(|c| c.upgrades.get(usize::from(card)))
            .is_some_and(|u| u.slot == *slot),
        (WeaponSel::ThisCard, crate::rules::Weapon::Card { card }) => {
            src.card == crate::signal::CardSlot::Upgrade(card)
        }
        _ => false,
    };
    let arc_ok = arc
        .as_ref()
        .is_none_or(|sel| used.as_ref().is_some_and(|u| super::eval::arc_is(sel, u)));
    if !weapon_ok || !arc_ok {
        return Some(AbilityDeny::BadInput);
    }
    if let (Some(wanted), Some(actual)) = (*want, target)
        && wanted != actual
    {
        return Some(AbilityDeny::BadTarget);
    }
    match fresh {
        Fresh::No | Fresh::ConsumeTurretArc | Fresh::Prepaid => None,
        Fresh::RepeatWeapon => s
            .attacks_round
            .last()
            .is_none_or(|r| r.weapon != weapon_choice || target.is_some_and(|t| r.target != t))
            .then_some(AbilityDeny::BadInput),
        Fresh::Target => s
            .attacks_round
            .iter()
            .any(|r| Some(r.target) == target)
            .then_some(AbilityDeny::BadTarget),
        Fresh::Arc => s
            .attacks_round
            .iter()
            .any(|r| r.arc == used)
            .then_some(AbilityDeny::BadInput),
        Fresh::Weapon => s
            .attacks_round
            .iter()
            .any(|r| r.weapon == weapon_choice)
            .then_some(AbilityDeny::BadInput),
    }
}
