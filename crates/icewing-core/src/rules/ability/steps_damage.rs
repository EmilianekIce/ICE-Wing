//! Obrażenia, naprawa, odkrycie i rzuty z kart (krok P.13.2, P-D14 pkt 3-4, DMG).
//!
//! Pochodzenie: odpowiednik `GenericAbility.DealDamageToShip`, `PerformDiceCheck` i części
//! `DamageAbilityPart`, `RepairAbilityPart` FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`); kodu C# nie kopiujemy.
//!
//! Uczciwość (decyzje P.13.2): `Damage` nie zadaje obrażeń sam, tylko czeka na rzut
//! `RollSpec::Damage` właściciela poszkodowanego statku z wymaganymi liczbami (tożsamości kart
//! losuje jego rzut, jak w 12b.1); w trakcie ataku rzut nie jest przyjmowany do przebiegu, więc
//! obrażenia z kart idą po ataku. `Roll` czeka na `RollSpec::Ability` właściciela karty;
//! przebieg wznawia ujawnienie rzutu (`run::roll_revealed`), a cofnięcia rzutu po wkładzie
//! przeciwnika nie ma (jak każdego rzutu). `Expose` = rzuty `RollSpec::ExposeDamage`.
//! Przy kilku zakrytych kartach `Repair` losuje przez `RollSpec::Index` (RR Damage Cards).

use crate::ability::{Num, Opt, RepairSel, Step};
use crate::action::MAX_DICE;
use crate::geometry::ObjectId;
use crate::state::{DamageKind, DieColor, DieFace, GameState};

use super::super::{Effects, repair_damage};
use super::eval::Env;
use super::steps_basic::Flow;
use super::{Frame, Wait};

fn dice(v: i32) -> u8 {
    u8::try_from(v.clamp(0, i32::from(MAX_DICE))).unwrap_or(0)
}

/// RR Damage Cards. Każda odkryta karta jest odrębnym wyborem.
/// Zakryte występują w interfejsie jako jedna grupa bez nazw.
#[derive(Default)]
pub struct RepairChoices {
    pub faceup: Vec<u8>,
    pub facedown: Vec<u8>,
}

impl RepairChoices {
    pub fn is_empty(&self) -> bool {
        self.faceup.is_empty() && self.facedown.is_empty()
    }

    pub(super) fn selectable(&self, card: u8) -> bool {
        self.faceup.contains(&card) || self.facedown == [card]
    }
}

pub fn repair_choices(state: &GameState, id: ObjectId, what: RepairSel) -> RepairChoices {
    let mut choices = RepairChoices::default();
    let Some(ship) = state.ship(id).filter(|s| !super::super::destroyed(s)) else {
        return choices;
    };
    for (i, card) in ship.damage.iter().enumerate() {
        let Ok(i) = u8::try_from(i) else { continue };
        if state.abilities.damage_pending(id, i) {
            continue;
        }
        if !card.faceup {
            if matches!(what, RepairSel::Any | RepairSel::Facedown) {
                choices.facedown.push(i);
            }
        } else if matches!(
            what,
            RepairSel::Any | RepairSel::Faceup | RepairSel::FaceupTwiceShip
        ) || (what == RepairSel::FaceupShip
            && !matches!(
                card.kind,
                None | Some(
                    DamageKind::PanickedPilot
                        | DamageKind::BlindedPilot
                        | DamageKind::WoundedPilot
                        | DamageKind::StunnedPilot
                )
            ))
        {
            choices.faceup.push(i);
        }
    }
    choices
}

pub(super) fn repair_choice(
    state: &mut GameState,
    fx: &mut Effects,
    id: ObjectId,
    card: u8,
    what: RepairSel,
) {
    let twice = what == RepairSel::FaceupTwiceShip
        && state
            .ship(id)
            .and_then(|s| s.damage.get(usize::from(card)))
            .is_some_and(|c| c.faceup && c.kind.is_some_and(|k| !k.is_pilot()));
    repair(state, fx, id, card);
    if twice {
        repair(state, fx, id, card);
    }
}

pub(super) fn ship_damage_options(state: &GameState, owner: crate::PlayerId) -> Vec<DamageKind> {
    let pool = crate::rules::damage_pool(state, owner);
    DamageKind::ALL
        .into_iter()
        .filter(|k| !k.is_pilot() && pool[k.index()] > 0)
        .collect()
}

pub(super) fn repair(state: &mut GameState, fx: &mut Effects, id: ObjectId, card: u8) {
    if let Ok((events, ops)) = repair_damage(state, id, card) {
        fx.events.extend(events);
        fx.ops.extend(ops);
    }
}

pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, f: &Frame, s: &Step) -> Flow {
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let owner = |id| state.ship(id).map(|s| s.owner);
    match s {
        // Biggs, Xizor i Phasma. Przy obu wynikach rodzaj obrażeń wybiera gracz.
        // Standardowe kroki obsługują anulowanie i rzut po zakończeniu ataku.
        Step::SufferToCancel(who) => {
            let Some(player) = env.ship(*who).and_then(owner) else {
                return Flow::Next;
            };
            let Some(r) = state.attack.as_ref().and_then(|a| a.result) else {
                return Flow::Next;
            };
            let option = |face, label: &str| Opt {
                label: label.to_owned(),
                cost: Vec::new(),
                steps: vec![
                    Step::Damage {
                        who: *who,
                        hits: Num::N(i8::from(face == DieFace::Hit)),
                        crits: Num::N(i8::from(face == DieFace::Crit)),
                    },
                    Step::DiceCancel {
                        face,
                        count: Num::N(1),
                    },
                ],
            };
            let mut options = Vec::new();
            if r.hits > 0 {
                options.push(option(DieFace::Hit, "Hit"));
            }
            if r.crits > 0 {
                options.push(option(DieFace::Crit, "Critical hit"));
            }
            match options.len() {
                0 => Flow::Next,
                1 => Flow::Push(Box::new(super::run::child(
                    f,
                    Vec::new(),
                    options.remove(0).steps,
                ))),
                _ => Flow::Wait(player, Wait::Option(options)),
            }
        }
        Step::RepairOwnDamage => {
            let crate::signal::CardSlot::Damage(card) = f.src.card else {
                return Flow::Abort;
            };
            repair(state, fx, f.src.ship, card);
            Flow::Next
        }
        Step::RepairAgain => {
            if !env.cond(&crate::ability::Cond::CanRepairAgain) {
                return Flow::Abort;
            }
            let Ok(card) = u8::try_from(f.ctx.event_count) else {
                return Flow::Abort;
            };
            repair(state, fx, f.src.ship, card);
            Flow::Next
        }
        Step::SelectStartingDamage => {
            let opts = ship_damage_options(state, f.owner)
                .into_iter()
                .map(|k| Opt {
                    label: k.title().into(),
                    cost: vec![],
                    steps: vec![],
                })
                .collect::<Vec<_>>();
            if opts.is_empty() {
                return Flow::Finish;
            }
            Flow::Wait(f.owner, Wait::Option(opts))
        }
        Step::DealFacedown(who) => {
            if let Some(id) = env.ship(*who)
                && f.src.card == crate::signal::CardSlot::ShipAbility
                && super::spec(state, f.src).is_some_and(|a| a.when == crate::ability::When::Setup)
                && let Some(s) = state.ship(id)
                && super::hooks::last(state, id, s, |h| {
                    (*h == crate::ability::Hook::SelectStartingDamage).then_some(())
                })
                .is_some()
                && !ship_damage_options(state, s.owner).is_empty()
            {
                return Flow::Wait(s.owner, Wait::StartingDamage { ship: id });
            }
            if let Some(id) = env.ship(*who) {
                if let Some(review) = super::super::review::Review::facedown(state, id) {
                    state.abilities.damage_review = Some(review);
                } else {
                    super::super::damage::deal_facedown(state, id, fx);
                }
            }
            Flow::Next
        }
        Step::UnshieldedHits(who, n) => {
            let Some(ship) = env.ship(*who) else {
                return Flow::Next;
            };
            let hits = dice(env.num(n));
            match owner(ship) {
                Some(o) if hits > 0 => Flow::Wait(
                    o,
                    Wait::Damage {
                        ship,
                        hits,
                        crits: 0,
                        roll: None,
                    },
                ),
                _ => Flow::Next,
            }
        }
        Step::Damage { who, hits, crits } => {
            let Some(id) = env.ship(*who) else {
                return Flow::Next;
            };
            let (h, c) = (dice(env.num(hits)), dice(env.num(crits)));
            let c = c.min(MAX_DICE - h);
            // Krok P.13.3: w trakcie ataku obrażenia idą po ataku (decyzja P.13.2) jako skutek
            // odroczony, więc przebieg nie wstrzymuje okien ataku ani innych kart.
            if state.attack.is_some() && h + c > 0 {
                defer_damage(state, fx, f, id, h, c);
                return Flow::Next;
            }
            match owner(id) {
                Some(o) if h + c > 0 => Flow::Wait(
                    o,
                    Wait::Damage {
                        ship: id,
                        hits: h,
                        crits: c,
                        roll: None,
                    },
                ),
                _ => Flow::Next,
            }
        }
        Step::RepairMany { who, what, n } => {
            let count = usize::from(dice(env.num(n))).min(crate::ability::MAX_LIST);
            if count == 0 {
                return Flow::Next;
            }
            let step = Step::Repair {
                who: *who,
                what: *what,
            };
            Flow::Push(Box::new(super::run::child(
                f,
                Vec::new(),
                vec![step; count],
            )))
        }
        Step::Repair { who, what } => {
            let Some(id) = env.ship(*who) else {
                return Flow::Next;
            };
            let Some(ship) = state.ship(id) else {
                return Flow::Next;
            };
            let choices = repair_choices(state, id, *what);
            match (&choices.faceup[..], &choices.facedown[..]) {
                ([], []) => {}
                ([card], []) | ([], [card]) => repair_choice(state, fx, id, *card, *what),
                _ => {
                    return Flow::Wait(
                        ship.owner,
                        Wait::Repair {
                            ship: id,
                            what: *what,
                            roll: None,
                        },
                    );
                }
            }
            Flow::Next
        }
        Step::Expose { who, n } => {
            let Some(id) = env.ship(*who) else {
                return Flow::Next;
            };
            let left = dice(env.num(n));
            let facedown = state
                .ship(id)
                .is_some_and(|s| s.damage.iter().any(|c| !c.faceup));
            match owner(id) {
                Some(o) if left > 0 && facedown => Flow::Wait(
                    o,
                    Wait::Expose {
                        ship: id,
                        left,
                        roll: None,
                    },
                ),
                _ => Flow::Next,
            }
        }
        Step::Roll { color, count } | Step::RollBy { color, count, .. } => {
            let roller = if let Step::RollBy { who, .. } = s {
                let Some(player) = env.ship(*who).and_then(owner) else {
                    return Flow::Next;
                };
                player
            } else {
                f.owner
            };
            let n = dice(env.num(count));
            if n == 0 {
                return Flow::Next;
            }
            let color: DieColor = *color;
            Flow::Wait(
                roller,
                Wait::Roll {
                    color,
                    count: n,
                    roll: None,
                },
            )
        }
        _ => Flow::Next,
    }
}

/// Obrażenia z karty w trakcie ataku: skutek odroczony do końca ataku (`Delayed` z chwilą
/// `moments::after_attack`), statek wskazany jako `Each` kontekstu.
fn defer_damage(state: &mut GameState, fx: &mut Effects, f: &Frame, ship: ObjectId, h: u8, c: u8) {
    use crate::ability::ShipRef;
    let rt = &mut state.abilities;
    if rt.delayed.len() >= super::MAX_TIMED {
        return;
    }
    let mut ctx = f.ctx.clone();
    ctx.each = Some(ship);
    let n = |v: u8| Num::N(i8::try_from(v).unwrap_or(i8::MAX));
    rt.delayed.push(super::Delayed {
        src: f.src,
        owner: f.owner,
        ctx,
        at: super::moments::after_attack(),
        steps: vec![Step::Damage {
            who: ShipRef::Each,
            hits: n(h),
            crits: n(c),
        }],
    });
    // Obrażenie przydzielono w ataku. Sam rzut odbędzie się w kolejce
    // przed obowiązkami po obronie, które już teraz potrzebują tej informacji.
    super::super::combat::card_attack(state, fx, |attack| {
        if attack.defender == ship {
            attack.suffered = attack.suffered.saturating_add(u16::from(h) + u16::from(c));
        }
    });
}
