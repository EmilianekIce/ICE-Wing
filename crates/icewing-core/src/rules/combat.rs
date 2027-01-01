//! Przebieg ataku krok po kroku, liczba kości w chwili rzutu i porównanie (krok 12b.2;
//! PLAN.md "Etap 12b", R2, R4, R5, R11 i decyzja użytkownika 12b-1).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Combat\Combat.cs` (115-245 start
//! ataku, 296-311 obrona, 313-342 porównanie, 441-454 koniec ataku),
//! `Combat\DiceModifications\DiceModificationsManager.cs:20-28` (kolejność okien modyfikacji),
//! `Board\Dice\DiceRoll.cs:379-420` (anulowanie: najpierw trafienia), `Tokens\
//! GenericReinforceToken.cs:18-58` i `Editions\SecondEdition.cs:230-248` (TOK-1),
//! `Rules\RulesList\StrainRule.cs:24-53` (STN-2), `Rules\RulesList\DepleteRule.cs:22-36`
//! (DEP-2), `Content\Core\Ship\GenericShipCombat.cs:436-474` (liczba kości). Gałęzie i testy:
//! docs/flycasual-port.md, sekcje 6.1 i 16.
//!
//! Przebieg (`GameState::attack`, [`AttackStep`]): `Engage` statku z kartą otwiera atak w kroku
//! `RollAttack`; ujawnienie rzutu `RollSpec::Attack` -> okno obrońcy (kości ataku) -> okno
//! atakującego -> `RollDefense`; ujawnienie `RollSpec::Defense` -> okno atakującego (kości
//! obrony) -> okno obrońcy -> karty przed neutralizacją -> neutralizacja -> karty po niej
//! (w obu parach najpierw atakujący, potem obrońca) -> "Apply damage" (`RollCommit` z `RollSpec::Damage` na
//! obrońcę, liczby równe [`outcome`]; wynik zamrożony, krok `Damage`); ujawnienie rzutu obrażeń
//! stosuje je i zamyka atak.
//!
//! Odstępstwa i decyzje:
//! - USER 12b-1 (2026-12-02, wygrywa z R6 planu): okna modyfikacji wg RR ATTACK 2b/3b
//!   (kości ataku: obrońca, potem atakujący; kości obrony: atakujący, potem obrońca), bez
//!   okna "po rzucie" FlyCasual (`AfterRolled`, docs/rules-notes.md p. 9) i **bez
//!   automatycznego pomijania**: każde okno kończy jego gracz (`EndDiceStep`), także bez
//!   możliwości zmiany (pominięcie zdradzałoby, że gracz nic nie ma). Krok rzutu przy 0 kości
//!   pomija silnik (rzut zerem kości nie jest wyborem).
//! - XWA (docs/rules-notes.md p. 10): strain i deplete schodzą "po zastosowaniu efektu", czyli
//!   przy ujawnieniu rzutu obrony (strain obrońcy) i ataku (deplete atakującego), także przy
//!   rzucie pominiętym (0 kości), w tym samym wpisie cofania co rzut (FlyCasual: na końcu
//!   ataku; skutek ten sam).
//! - TOK-1 (RR REINFORCE): każdy żeton wzmocnienia obrońcy, którego połowa obejmuje
//!   atakującego (pełny łuk przedni i nie tylny dla przodu, odwrotnie dla tyłu), anuluje jeden
//!   wynik (najpierw trafienie), o ile zostaje więcej niż jeden.
//!
//! Modyfikacje kości z żetonów i Mocy (krok 12b.3; PLAN.md 12b R3, decyzja użytkownika 12b-2;
//! FlyCasual MOD-1..MOD-5: `Actions\ActionsList\FocusAction.cs:20-29`, `EvadeAction.cs:15-40`,
//! `CalculateAction.cs:17-23, 63-66`, `TargetLockAction.cs:40-81`, `ForceAction.cs:14-20,
//! 70-74`, `Combat\DiceModifications\DiceRerollManager.cs:16-60`, `Board\Dice\DiceRoll.cs:
//! 541-545` (każda kość przerzucana raz), `Rules\RulesList\DiceModificationRule.cs:8-24`
//! (DMR-1)): klik w żeton (`ModifyDice`) albo przerzut z namierzenia (`RollSpec::ModReroll`)
//! w oknie gracza; silnik sam zmienia kości, a gdy się nie da, odrzuca z powodem
//! ([`ModDenied`]). Żetony zmieniają tylko własne kości strony okna (atakujący: kości ataku
//! w swoim oknie; obrońca: kości obrony w swoim).
//! - XWA (docs/rules-notes.md p. 9, wygrywa z FlyCasual): unik zmienia pustą albo skupienie
//!   (wybór gracza: `dice`); namierzenie
//!   przerzuca dowolne kości ataku, także puste; kalkulacja bez skupienia nie jest wydawana;
//!   DMR-1: przy ataku bronią główną z zasięgu 0 atakujący nie modyfikuje kości ataku.
//! - Przerzut ([`reroll_dice`]) obejmuje wyłącznie zaznaczone kości.
//! - Zjonizowanie i zagłuszenie nie blokują modyfikacji (to nie są akcje).
//! - Przerzut w toku (commit bez ujawnienia) wstrzymuje okno: `EndDiceStep`, `ModifyDice`
//!   i "Apply damage" czekają na ujawnienie (`ActionError::RollPending`), bo cel przerzutu
//!   liczy się z bieżącego okna. Rzut kości ataku / obrony w toku tak samo wstrzymuje
//!   `EndDiceStep` (krok rzutu przy liczbie kości spadłej do 0).
//! - Poprawka po recenzji 12b.1-12b.3: commit rzutu kości ataku / obrony zapisuje rzut w ataku
//!   (`UndoOp::Attack` we wpisie commitu, [`committed`]), a ujawnienie przesuwa atak tylko dla
//!   tego rzutu. Po wkładzie przeciwnika ani rzucający, ani przeciwnik nie cofnie `Engage` ani
//!   kroku ataku pod rzutem (R11: wpisy nieaktualne). Ręczne `SetDieFace` i przerzut z tacy
//!   na kościach ataku podbijają `mods` jak modyfikacja z żetonu (maski `rerolled` nie
//!   zmieniają: ręczna zmiana jest jawna w dzienniku).
//!
//! Broń specjalna (krok 12b.4; PLAN.md 12b R9): `Engage` zdejmuje koszt broni w ładunkach
//! karty w tym samym wpisie co otwarcie ataku ([`open`]; RR ATTACK 1 Declare Target), więc
//! ładunki wracają tylko z cofnięciem `Engage`, czyli przed rzutem kości ataku z wkładem
//! przeciwnika. Skutek trafienia (`OnHit`, RR ION/TRACTOR/JAM, tekst kart "inflict ... tokens
//! instead of damage") liczy [`outcome`] po anulowaniu i wzmocnieniu: jon = 1 zwykłe obrażenie
//! i reszta wyników jako żetony jonu, wiązka i zagłuszenie = wszystkie wyniki jako żetony; żetony
//! nakłada ujawnienie rzutu obrażeń przez `tokens::gained` (jonizacja, zagłuszenie z 12a).

use serde::{Deserialize, Serialize};

use crate::ability::{ArcSel, AttackFlag};
use crate::action::{Action, ActionError, Event, MAX_DICE};
use crate::geometry::ObjectId;
use crate::reducer::set_counter;
use crate::squad::OnHit;
use crate::state::{
    Attack, AttackResult, AttackStep, Counter, DamageKind, DieColor, DieFace, GameState, ModSource,
    PlayerId, RollId, RollOutcome, RollSpec, Ship, Token, UndoOp,
};

use super::damage::crit_active;
use super::targeting::{
    ArcKind, AttackDice, Sector, Weapon, WeaponStats, dice_counts, measure_unit, weapon,
};
use super::tokens::{gain, gained, lose};
use super::{Effects, RuleError};

/// Liczba kości ataku i obrony bieżącego ataku.
fn counts(state: &GameState) -> Option<super::targeting::Counts> {
    let a = state.attack.as_ref()?;
    let me = state.ship(a.attacker);
    let stats = if let Some(ship) = me {
        weapon(ship, a.weapon).unwrap_or(WeaponStats::primary(ArcKind::Front, 0))
    } else if state
        .devices
        .remote(a.attacker)
        .is_some_and(|d| d.kind.is_team())
    {
        WeaponStats::commando()
    } else {
        return None;
    };
    Some(dice_counts(state, a, &stats, me, state.ship(a.defender)))
}

/// Atak bronią główną z zasięgu 0 (DMR-1, RR ATTACK).
fn primary_range_zero(a: &Attack) -> bool {
    matches!(a.weapon, Weapon::Primary { .. }) && a.range == 0
}

/// Liczba kości ataku bieżącego ataku w tej chwili (R4): wartość broni, +1 zasięg 1 (bez
/// ordnance), -1 deplete, -1 odkryta Weapons Failure (12b.5); 0..=6. Bez ataku 0.
/// W kroku dorzutu tylko liczba nowych kości.
pub fn attack_dice(state: &GameState) -> u8 {
    match state.attack.as_ref().map(|a| a.step) {
        Some(AttackStep::ExtraAttack(n)) => n,
        _ => counts(state).map_or(0, |c| c.attack),
    }
}

/// Liczba kości obrony bieżącego ataku w tej chwili (R4): zwrotność, +1 zasięg 3 (bez
/// ordnance), +1 przesłonięcie, +2 peleryna, -1 strain, -1 "tractored", -1 odkryta
/// Structural Damage (12b.5); 0..=6. Bez ataku 0. Podczas dorzutu tylko nowe kości.
pub fn defense_dice(state: &GameState) -> u8 {
    match state.attack.as_ref().map(|a| a.step) {
        Some(AttackStep::ExtraDefense(n)) => n,
        _ => counts(state).map_or(0, |c| c.defense),
    }
}

/// Zapas obliczamy od liczby naprawdę rzuconych kości. Po pierwszym rzucie
/// mogły już zniknąć strain albo deplete. Nadal obowiązują limity broni i kart.
pub(super) fn extra_room(st: &GameState, side: usize) -> u8 {
    let Some(a) = &st.attack else { return 0 };
    if side == 0 && primary_range_zero(a) {
        return 0;
    }
    let roll = [a.attack_roll, a.defense_roll][side];
    // Przy zerowej zwrotności silnik pomija rzut. Pierwszy dorzut
    // utworzy pulę. Pula po wydaniu wszystkich wyników też może być pusta.
    let len = faces(st, roll).len();
    let cap = counts(st).map_or(0, |c| c.cap[side]);
    cap.saturating_sub(a.rolled_dice[side])
        .min(MAX_DICE.saturating_sub(len as u8))
}

/// Gracz, którego jest bieżący krok ataku (właściciel atakującego albo obrońcy).
pub fn step_player(state: &GameState) -> Option<PlayerId> {
    let a = state.attack.as_ref()?;
    let ship = if a.step.defender_acts() {
        a.defender
    } else {
        a.attacker
    };
    state.unit_owner(ship)
}

/// Ścianki ujawnionego rzutu kośćmi (pusto: brak rzutu albo wynik nie jest kośćmi).
fn faces(state: &GameState, roll: Option<RollId>) -> &[DieFace] {
    match roll.and_then(|r| state.roll_results.get(&r)) {
        Some(r) => match &r.outcome {
            RollOutcome::Dice { faces, .. } => faces,
            _ => &[],
        },
        None => &[],
    }
}

/// Tylko obecność wyniku. Sprawdzanie blokad modyfikacji w warunku karty
/// odpytywałoby ponownie reguły bierne, które same mogą używać tego warunku.
pub(super) fn has_die(state: &GameState, face: DieFace) -> bool {
    current_faces(state).contains(&face)
}

pub(super) fn current_faces(state: &GameState) -> &[DieFace] {
    faces(state, dice_target(state).map(|(roll, _)| roll))
}

pub(super) fn attack_results(state: &GameState, attack: &Attack, face: DieFace) -> u8 {
    count(faces(state, attack.attack_roll), face)
}

fn count(faces: &[DieFace], face: DieFace) -> u8 {
    u8::try_from(faces.iter().filter(|f| **f == face).count()).unwrap_or(u8::MAX)
}

/// Żetony wzmocnienia obrońcy `t`, które działają na atak statku `me` (TOK-1).
fn reinforcing(state: &GameState, attacker: ObjectId, t: &Ship) -> u16 {
    let (fore, aft) = (
        t.token_count(Token::ReinforceFore),
        t.token_count(Token::ReinforceAft),
    );
    if fore == 0 && aft == 0 {
        return 0;
    }
    let inside = |s: Sector| {
        measure_unit(state, t, attacker, &[s], &[], false).is_some_and(|shot| shot.in_arc)
    };
    match (inside(Sector::FullFront), inside(Sector::FullRear)) {
        (true, false) => fore,
        (false, true) => aft,
        _ => 0,
    }
}

/// Po modyfikacjach obrony oddzielamy wyniki od rzutów. Anulowanie przez karty
/// nie jest modyfikacją kości i nie zmienia ich historii ani masek przerzutów.
pub(crate) fn rolled_results(state: &GameState, a: &Attack) -> AttackResult {
    let atk = faces(state, a.attack_roll);
    let def = faces(state, a.defense_roll);
    AttackResult {
        hits: count(atk, DieFace::Hit),
        crits: count(atk, DieFace::Crit),
        evades: count(def, DieFace::Evade),
        ..Default::default()
    }
}

/// RR ATTACK 4. Domyślnie uniki anulują najpierw trafienia (FlyCasual
/// `DiceRoll.cs:404-420`), potem krytyki. Flaga karty odwraca tę kolejność,
/// także dla dodatkowego uniku ze wzmocnienia (TOK-1).
pub(crate) fn neutralize(state: &GameState, a: &Attack) -> AttackResult {
    let mut r = a.result.unwrap_or_else(|| rolled_results(state, a));
    // Ochrona dotyczy tylko anulowania przez uniki, również te ze wzmocnienia.
    // Takie krytyki nadal liczą się do progu dwóch wyników.
    let protected = if a.flags.contains(&AttackFlag::CritsProtected) {
        std::mem::take(&mut r.crits)
    } else {
        0
    };
    let (first, second) = if a.flags.contains(&AttackFlag::CritsFirst) {
        (&mut r.crits, &mut r.hits)
    } else {
        (&mut r.hits, &mut r.crits)
    };
    let used = r.evades.min(*first);
    *first -= used;
    *second = second.saturating_sub(r.evades - used);
    if let Some(t) = state.ship(a.defender) {
        // FlyCasual: SecondEdition.cs:243-248 (`Successes <= 1` -> bez skutku),
        // GenericReinforceToken.cs:41-58 (najpierw zwykłe trafienie).
        for _ in 0..reinforcing(state, a.attacker, t) {
            let cancellable = u16::from(*first) + u16::from(*second);
            if cancellable == 0 || cancellable + u16::from(protected) <= 1 {
                break;
            }
            if *first > 0 {
                *first -= 1;
            } else {
                *second -= 1;
            }
            r.reinforced += 1;
        }
    }
    // RR ATTACK 4: trafienie, gdy po zneutralizowaniu został wynik trafienia albo krytyka
    // (krok P.13.3: przed skutkiem broni, więc `OnHit::NoDamage` nie gubi trafienia).
    r.crits += protected;
    r.hit = r.hits != 0 || r.crits != 0;
    r
}

/// Obrażenia z wyników po neutralizacji i efektach kart. Modyfikacje pozostałych
/// wyników nie ponawiają anulowania przez uniki ani wzmocnienie.
pub fn outcome(state: &GameState) -> Option<AttackResult> {
    let a = state.attack.as_ref()?;
    if a.step == AttackStep::Damage {
        return a.result;
    }
    let AttackResult {
        mut hits,
        mut crits,
        evades,
        reinforced,
        hit,
        ..
    } = if a.step.after_neutralize() {
        a.result?
    } else {
        neutralize(state, a)
    };
    let kind = state
        .ship(a.attacker)
        .and_then(|me| weapon(me, a.weapon))
        .map_or(OnHit::Damage, |w| w.on_hit);
    let mut tokens = on_hit(kind, &mut hits, &mut crits);
    if crits > 0 && a.flags.contains(&AttackFlag::IonizeCriticalHits) {
        tokens = Some((Token::Ion, crits));
        crits = 0;
    }
    // Krok P.13.3: "cancel all [Hit]/[Critical Hit] results" z karty (`AttackFlag`).
    if a.flags.contains(&AttackFlag::CancelAllResults) {
        (hits, crits, tokens) = (0, 0, None);
    }
    Some(AttackResult {
        hits,
        crits,
        evades,
        reinforced,
        tokens,
        hit,
    })
}

/// Skutek trafienia broni `kind` na nieanulowanych wynikach (R9; RR ION, TRACTOR, JAM; teksty
/// kart `ioncannon`, `tractorbeam`, `jammingbeam`): atak bez trafień nic nie nakłada; jon -
/// jeden wynik zamienia się na 1 zwykłe obrażenie, pozostałe na żetony jonu; wiązka
/// i zagłuszenie - wszystkie wyniki na żetony, bez obrażeń. Zwraca żetony do nałożenia.
/// `NoDamage` (decyzja kierownika w 12b.5; `magpulsewarheads`, `xx23sthreadtracers`: "Then
/// cancel all ... results"): wynik 0/0 bez żetonów, skutek karty gracz robi sam (klasa (c)).
fn on_hit(kind: OnHit, hits: &mut u8, crits: &mut u8) -> Option<(Token, u8)> {
    if kind == OnHit::NoDamage {
        (*hits, *crits) = (0, 0);
        return None;
    }
    let token = kind.token()?;
    let total = hits.saturating_add(*crits);
    if total == 0 {
        return None;
    }
    let damage = u8::from(kind == OnHit::Ion);
    (*hits, *crits) = (damage, 0);
    let n = total - damage;
    (n > 0).then_some((token, n))
}

/// Blokady przebiegu ataku (klasa (b)); wołane z [`super::validate`] przed innymi.
pub(super) fn validate(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<(), RuleError> {
    let attack = state.attack.as_ref();
    // Po zatwierdzeniu kości zmieniają się pozostałe wyniki, nie oryginalny rzut.
    if let Some(a) = attack.filter(|a| a.result.is_some())
        && let Action::SetDieFace { roll, .. }
        | Action::RollCommit {
            spec: RollSpec::Reroll { of: roll, .. },
            ..
        } = action
        && [a.attack_roll, a.defense_roll].contains(&Some(*roll))
    {
        return Err(RuleError::WrongAttackStep);
    }
    let owner = |ship: ObjectId| state.unit_owner(ship);
    // Krok P.13.3: przebieg zdolności czekający na gracza (np. `ChooseBy` obrońcy w oknie
    // atakującego) wstrzymuje kroki ataku; czekanie na atak dodatkowy nie wstrzymuje.
    if let (Some(a), Some(ship)) = (attack, super::ability::blocks_attack(state)) {
        let step = match action {
            Action::EndDiceStep | Action::ModifyDice { .. } => true,
            Action::RollCommit { spec, .. } => match spec {
                RollSpec::Attack { .. } | RollSpec::Defense { .. } => true,
                RollSpec::ModReroll { source, .. } => !matches!(source, ModSource::Card { .. }),
                RollSpec::Damage { ship: s, .. } => *s == a.defender,
                _ => false,
            },
            _ => false,
        };
        if step {
            return Err(RuleError::Pending { ship });
        }
    }
    match action {
        // R2: jeden atak naraz; reszta zostaje wolna (karty łamią kolejność).
        Action::Engage { .. }
        | Action::EngageObstructed { .. }
        | Action::Pass { .. }
        | Action::NextPhase
            if attack.is_some() =>
        {
            Err(RuleError::AttackInProgress)
        }
        Action::EndDiceStep => {
            let a = attack.ok_or(RuleError::NoAttack)?;
            if step_player(state) != Some(actor) {
                return Err(RuleError::NotYourDiceStep);
            }
            match a.step {
                AttackStep::DefenderModifiesAttack
                | AttackStep::AttackerModifiesAttack
                | AttackStep::AttackerModifiesDefense
                | AttackStep::DefenderModifiesDefense
                | AttackStep::AttackerBeforeNeutralize
                | AttackStep::DefenderBeforeNeutralize
                | AttackStep::DefenderNeutralizing
                | AttackStep::AttackerAfterNeutralize => Ok(()),
                // Liczba kości spadła do 0 po deklaracji: "rzut" zerem kości.
                AttackStep::RollAttack if attack_dice(state) == 0 => Ok(()),
                AttackStep::RollDefense if defense_dice(state) == 0 => Ok(()),
                // Ostatnie okno obrońcy kończy "Apply damage".
                _ => Err(RuleError::WrongAttackStep),
            }
        }
        Action::RollCommit {
            spec: RollSpec::Attack { count },
            ..
        } => {
            let a = attack.ok_or(RuleError::NoAttack)?;
            roll_check(a.step, AttackStep::RollAttack, owner(a.attacker), actor)?;
            dice_check(*count, attack_dice(state))
        }
        Action::RollCommit {
            spec: RollSpec::Defense { count },
            ..
        } => {
            let a = attack.ok_or(RuleError::NoAttack)?;
            roll_check(a.step, AttackStep::RollDefense, owner(a.defender), actor)?;
            dice_check(*count, defense_dice(state))
        }
        // Krok 12b.3: klik w żeton albo Moc w oknie gracza; przerzut z namierzenia rzutem.
        Action::ModifyDice { source, dice } => {
            attack.ok_or(RuleError::NoAttack)?;
            if step_player(state) != Some(actor) {
                return Err(RuleError::NotYourDiceStep);
            }
            plan_change(state, actor, *source, dice)
                .map(|_| ())
                .map_err(|reason| RuleError::CannotModify { reason })
        }
        // Krok P.13.3: przerzut z karty dla przebiegu, który na niego czeka (`Wait::Reroll`).
        Action::RollCommit {
            spec:
                RollSpec::ModReroll {
                    source: ModSource::Card { card, ability },
                    dice,
                },
            ..
        } => {
            attack.ok_or(RuleError::NoAttack)?;
            card_reroll_check(state, actor, *card, *ability, dice)
                .map_err(|reason| RuleError::CannotModify { reason })
        }
        Action::RollCommit {
            spec: RollSpec::ModReroll { source, dice },
            ..
        } => {
            attack.ok_or(RuleError::NoAttack)?;
            if step_player(state) != Some(actor) {
                return Err(RuleError::NotYourDiceStep);
            }
            plan_reroll(state, actor, *source, dice)
                .map_err(|reason| RuleError::CannotModify { reason })
        }
        // "Apply damage" na obrońcę w czasie ataku = obrażenia ataku (R5). Cudzy statek: błąd
        // formalny (`NotOwner`) zgłasza reducer.
        Action::RollCommit {
            spec: RollSpec::Damage { ship, hits, crits },
            ..
        } => match attack {
            Some(a) if a.defender == *ship && owner(*ship) == Some(actor) => {
                if a.step != AttackStep::DefenderAfterNeutralize {
                    return Err(RuleError::WrongAttackStep);
                }
                let r = outcome(state).unwrap_or_default();
                if (r.hits, r.crits) != (*hits, *crits) {
                    return Err(RuleError::DamageMismatch {
                        hits: r.hits,
                        crits: r.crits,
                    });
                }
                Ok(())
            }
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Rzut kośćmi ataku albo obrony: gracz strony rzutu, właściwy krok.
fn roll_check(
    step: AttackStep,
    want: AttackStep,
    side: Option<PlayerId>,
    actor: PlayerId,
) -> Result<(), RuleError> {
    if side != Some(actor) {
        Err(RuleError::NotYourDiceStep)
    } else if step != want
        && !matches!(
            (step, want),
            (AttackStep::ExtraAttack(_), AttackStep::RollAttack)
                | (AttackStep::ExtraDefense(_), AttackStep::RollDefense)
        )
    {
        Err(RuleError::WrongAttackStep)
    } else {
        Ok(())
    }
}

fn dice_check(count: u8, expected: u8) -> Result<(), RuleError> {
    if count == expected {
        Ok(())
    } else {
        Err(RuleError::WrongDiceCount { expected })
    }
}

/// Zapis zmiany ataku: najpierw `UndoOp::Attack` (przed, po), potem skutki z `tmp`.
fn record(state: &GameState, before: Option<Attack>, tmp: Effects, fx: &mut Effects) {
    fx.ops.push(UndoOp::Attack {
        before: before.map(Box::new),
        after: state.attack.clone().map(Box::new),
    });
    fx.ops.extend(tmp.ops);
    fx.events.extend(tmp.events);
}

fn effects() -> Effects {
    Effects {
        events: Vec::new(),
        ops: Vec::new(),
    }
}

/// -1 żeton `token` statku `ship` (jeśli ma).
fn spend(state: &mut GameState, ship: ObjectId, token: Token, fx: &mut Effects) {
    if let Some(s) = state.ships.get_mut(&ship)
        && s.token_count(token) > 0
    {
        lose(s, ship, token, fx);
    }
}

/// Po rzucie kośćmi ataku (także pominiętym): DEP-2, potem okno obrońcy.
fn after_attack_roll(state: &mut GameState, roll: Option<RollId>, fx: &mut Effects) {
    let Some(attacker) = state.attack.as_ref().map(|a| a.attacker) else {
        return;
    };
    // FlyCasual: DepleteRule.cs:22-36 (u nas przy rzucie, XWA "po zastosowaniu efektu").
    if super::targeting::token_penalty(state, attacker, Token::Deplete) {
        spend(state, attacker, Token::Deplete, fx);
    }
    if roll.is_some()
        && state
            .attack
            .as_ref()
            .is_some_and(|a| a.flags.contains(&AttackFlag::DepleteAfterRoll))
        && let Some(s) = state.ships.get_mut(&attacker)
    {
        gain(s, attacker, Token::Deplete, fx);
    }
    if let Some(a) = state.attack.as_mut() {
        a.attack_roll = roll;
        a.step = AttackStep::DefenderModifiesAttack;
    }
}

/// Po rzucie kośćmi obrony (także pominiętym): STN-2, potem okno atakującego.
fn after_defense_roll(state: &mut GameState, roll: Option<RollId>, fx: &mut Effects) {
    let Some(defender) = state.attack.as_ref().map(|a| a.defender) else {
        return;
    };
    // FlyCasual: StrainRule.cs:24-53 (u nas przy rzucie, XWA "po zastosowaniu efektu").
    if super::targeting::token_penalty(state, defender, Token::Strain) {
        spend(state, defender, Token::Strain, fx);
    }
    if let Some(a) = state.attack.as_mut() {
        a.defense_roll = roll;
        a.step = AttackStep::AttackerModifiesDefense;
    }
}

/// Krok rzutu przy 0 kości silnik pomija (R2): rzut zerem kości nie jest wyborem gracza.
fn skip_empty_roll(state: &mut GameState, fx: &mut Effects) {
    match state.attack.as_ref().map(|a| a.step) {
        Some(AttackStep::RollAttack) if attack_dice(state) == 0 => {
            after_attack_roll(state, None, fx);
        }
        Some(AttackStep::RollDefense) if defense_dice(state) == 0 => {
            after_defense_roll(state, None, fx);
        }
        _ => {}
    }
}

/// Wspólny kontekst dla weryfikacji deklaracji i faktycznego ataku.
pub(crate) fn declared_attack(
    state: &GameState,
    attacker: ObjectId,
    defender: ObjectId,
    dice: &AttackDice,
    bonus: bool,
) -> Attack {
    let arc = arc_sel(dice.arc);
    Attack {
        seq: state.seq,
        attacker,
        defender,
        weapon: dice.weapon,
        range: dice.range,
        bullseye: dice.bullseye,
        obstructed: !dice.obstructed_by.is_empty(),
        step: AttackStep::RollAttack,
        attack_roll: None,
        defense_roll: None,
        rerolled: [0; 2],
        attacker_rerolls: 0,
        spent_focus_results: 0,
        mods: 0,
        result: None,
        flags: if super::targeting::ignores_obstruction(state, attacker, defender, dice) {
            vec![AttackFlag::IgnoreObstruction]
        } else {
            Vec::new()
        },
        dice_mod: [0; 2],
        bonus,
        arc,
        spent: Vec::new(),
        modified: [0; 2],
        rolled_dice: [0; 2],
        commando_focus: false,
        damage_cards_dealt: 0,
        modified_focus: [false; 2],
        suffered: 0,
    }
}

/// `Engage` statku z kartą (deklaracja sprawdzona przez `declare`): otwiera atak w kroku
/// `RollAttack` z zasięgiem, bullseye i przesłonięciem z deklaracji; przy 0 kości ataku od razu
/// okno obrońcy. Wpis cofania zaczyna `UndoOp::Attack`.
pub(crate) fn open(
    state: &mut GameState,
    attacker: ObjectId,
    defender: ObjectId,
    dice: &AttackDice,
    bonus: bool,
    fx: &mut Effects,
) {
    let before = state.attack.take();
    state.attack = Some(declared_attack(state, attacker, defender, dice, bonus));
    let mut tmp = effects();
    pay_weapon(state, attacker, dice.weapon, &mut tmp);
    skip_empty_roll(state, &mut tmp);
    record(state, before, tmp, fx);
}

/// Koszt broni specjalnej w ładunkach karty (R9; dostępność sprawdził `declare`): w wpisie
/// `Engage`, więc wraca z jego cofnięciem.
fn pay_weapon(state: &mut GameState, ship: ObjectId, w: Weapon, fx: &mut Effects) {
    let Weapon::Card { card } = w else {
        return;
    };
    if super::ability::steps_dice::prepaid(state, ship, w, None) {
        return;
    }
    let Some(cost) = state
        .ship(ship)
        .and_then(|s| weapon(s, w))
        .map(|s| s.charge_cost)
        .filter(|c| *c > 0)
    else {
        return;
    };
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    let counter = Counter::UpgradeCharges(card);
    let from = s.counter(counter);
    let to = from.saturating_sub(u16::from(cost));
    set_counter(s, counter, to);
    fx.ops.push(UndoOp::Counter {
        ship,
        counter,
        from,
        to,
    });
    fx.events.push(Event::CounterChanged {
        ship,
        counter,
        from,
        to,
    });
}

/// `EndDiceStep` (warunki sprawdził [`validate`]): następny krok ataku; rzut zerem kości
/// pomijany.
pub(crate) fn end_dice_step(state: &mut GameState) -> Result<Effects, ActionError> {
    let before = state.attack.clone();
    let a = before.as_ref().ok_or(RuleError::NoAttack)?;
    let (from, ship) = (
        a.step,
        if a.step.defender_acts() {
            a.defender
        } else {
            a.attacker
        },
    );
    let mut tmp = effects();
    match from {
        AttackStep::RollAttack => after_attack_roll(state, None, &mut tmp),
        AttackStep::RollDefense => after_defense_roll(state, None, &mut tmp),
        AttackStep::DefenderModifiesAttack => set_step(state, AttackStep::AttackerModifiesAttack),
        AttackStep::AttackerModifiesAttack => {
            set_step(state, AttackStep::RollDefense);
            skip_empty_roll(state, &mut tmp);
        }
        AttackStep::AttackerModifiesDefense => {
            set_step(state, AttackStep::DefenderModifiesDefense);
        }
        AttackStep::DefenderModifiesDefense => {
            let result = rolled_results(state, a);
            if let Some(a) = state.attack.as_mut() {
                a.result = Some(result);
                a.step = AttackStep::AttackerBeforeNeutralize;
            }
        }
        AttackStep::AttackerBeforeNeutralize => {
            set_step(state, AttackStep::DefenderBeforeNeutralize)
        }
        AttackStep::DefenderBeforeNeutralize | AttackStep::DefenderNeutralizing => {
            let result = neutralize(state, a);
            if let Some(a) = state.attack.as_mut() {
                a.result = Some(result);
                a.step = AttackStep::AttackerAfterNeutralize;
            }
        }
        AttackStep::AttackerAfterNeutralize => {
            if let Some(a) = state.attack.as_mut() {
                a.step = AttackStep::DefenderAfterNeutralize;
                a.spent_focus_results = 0;
            }
        }
        AttackStep::ExtraAttack(_)
        | AttackStep::ExtraDefense(_)
        | AttackStep::DefenderAfterNeutralize
        | AttackStep::Damage => {
            return Err(RuleError::WrongAttackStep.into());
        }
    }
    let to = state.attack.as_ref().map_or(from, |a| a.step);
    let mut fx = Effects {
        events: vec![Event::DiceStepEnded { ship, from, to }],
        ops: Vec::new(),
    };
    record(state, before, tmp, &mut fx);
    Ok(fx)
}

fn set_step(state: &mut GameState, step: AttackStep) {
    if let Some(a) = state.attack.as_mut() {
        a.step = step;
    }
}

/// Skutki `RollCommit` rzutu `roll` o opisie `spec` dla ataku (sprawdzonego przez [`validate`]),
/// w tym samym wpisie cofania co commit (`UndoOp::Attack`), więc wpisy sprzed commitu, które
/// zmieniły atak, są od tej chwili nieaktualne (R11; poprawka po recenzji 12b.1-12b.3):
/// - kości ataku / obrony: atak zapamiętuje rzut w toku (`attack_roll` / `defense_roll`);
///   ujawnienie przesuwa atak tylko dla tego rzutu ([`revealed`]). Po wkładzie przeciwnika
///   rzucający zna wynik, a jego wpis rzutu jest nieaktualny (`reducer::revert`), więc nie da
///   się cofnąć ani `Engage`, ani kroku ataku pod rzutem i rzucić od nowa; to samo dotyczy
///   przeciwnika, który jako sekwencer widzi ujawnienie wcześniej;
/// - "Apply damage" obrońcy: krok `Damage` z zamrożonym wynikiem ([`commit_damage`]);
/// - przerzut w ataku: maska, licznik i koszt ([`reroll_committed`]);
/// - ręczny przerzut z tacy (`RollSpec::Reroll`) kości bieżącego ataku: +1 do `mods`.
pub(crate) fn committed(state: &mut GameState, spec: &RollSpec, roll: RollId, fx: &mut Effects) {
    let Some(a) = state.attack.as_ref() else {
        return;
    };
    let before = Some(a.clone());
    match (spec, a.step) {
        (RollSpec::Attack { count }, AttackStep::RollAttack) => {
            if let Some(a) = state.attack.as_mut() {
                a.attack_roll = Some(roll);
                a.rolled_dice[0] = *count;
            }
        }
        (RollSpec::Defense { count }, AttackStep::RollDefense) => {
            if let Some(a) = state.attack.as_mut() {
                a.defense_roll = Some(roll);
                a.rolled_dice[1] = *count;
            }
        }
        (RollSpec::Attack { .. }, AttackStep::ExtraAttack(_))
        | (RollSpec::Defense { .. }, AttackStep::ExtraDefense(_)) => {
            // Tak samo jak przy przerzucie, karta nie może być cofnięta pod commitem.
            if let Some(a) = state.attack.as_mut() {
                a.mods = a.mods.wrapping_add(1);
            }
        }
        (RollSpec::Reroll { of, .. }, _) => {
            if !dice_touched(state, *of) {
                return;
            }
        }
        (RollSpec::Damage { .. }, _) => return commit_damage(state, spec, fx),
        (RollSpec::ModReroll { .. }, _) => return reroll_committed(state, spec, fx),
        _ => return,
    }
    record(state, before, effects(), fx);
}

/// Ręczna zmiana kości rzutu `roll` (`SetDieFace`, przerzut z tacy): gdy to kości bieżącego
/// ataku, +1 do `mods` (zwraca `true`; wołający zapisuje `UndoOp::Attack`), żeby wpisy
/// cofania sprzed tej zmiany były nieaktualne jak po modyfikacji z żetonu. Maski `rerolled`
/// nie zmienia (ręczna zmiana jest jawna w dzienniku, klasa (c)).
fn dice_touched(state: &mut GameState, roll: RollId) -> bool {
    match state.attack.as_mut() {
        Some(a) if a.attack_roll == Some(roll) || a.defense_roll == Some(roll) => {
            a.mods = a.mods.wrapping_add(1);
            true
        }
        _ => false,
    }
}

/// `SetDieFace` na rzucie `roll`: dla kości bieżącego ataku `UndoOp::Attack` z `mods` + 1
/// (patrz [`dice_touched`]); inne rzuty: nic.
pub(crate) fn die_face_set(state: &mut GameState, roll: RollId, fx: &mut Effects) {
    let before = state.attack.clone();
    if dice_touched(state, roll) {
        record(state, before, effects(), fx);
    }
}

/// `RollCommit(Damage)` obrońcy w jego oknie ("Apply damage", sprawdzone przez [`validate`]):
/// krok `Damage` z zamrożonym wynikiem porównania. Inne rzuty obrażeń: nic.
fn commit_damage(state: &mut GameState, spec: &RollSpec, fx: &mut Effects) {
    let RollSpec::Damage { ship, .. } = spec else {
        return;
    };
    let result = outcome(state);
    let before = state.attack.clone();
    match state.attack.as_mut() {
        Some(a) if a.defender == *ship && a.step == AttackStep::DefenderAfterNeutralize => {
            a.step = AttackStep::Damage;
            a.result = Some(result.unwrap_or_default());
        }
        _ => return,
    }
    record(state, before, effects(), fx);
}

/// Skutki ujawnienia rzutu `roll` o opisie `spec` dla ataku (R2): kości ataku -> okno obrońcy,
/// kości obrony -> okno atakującego, obrażenia obrońcy w kroku `Damage` -> koniec ataku
/// (`Event::AttackFinished`). Rzut, który nie pasuje do kroku albo nie jest rzutem zapamiętanym
/// przy commicie ([`committed`]: inny atak, rzut sprzed cofnięcia), nic nie zmienia.
pub(crate) fn revealed(state: &mut GameState, roll: RollId, spec: &RollSpec, fx: &mut Effects) {
    let Some(a) = state.attack.as_ref() else {
        return;
    };
    let before = Some(a.clone());
    let mut tmp = effects();
    match (spec, a.step) {
        (RollSpec::Attack { .. }, AttackStep::RollAttack) if a.attack_roll == Some(roll) => {
            after_attack_roll(state, Some(roll), &mut tmp);
        }
        (RollSpec::Defense { .. }, AttackStep::RollDefense) if a.defense_roll == Some(roll) => {
            after_defense_roll(state, Some(roll), &mut tmp);
        }
        (RollSpec::Attack { .. }, AttackStep::ExtraAttack(n)) => {
            let a = state.attack.as_mut().unwrap();
            a.attack_roll.get_or_insert(roll);
            a.rolled_dice[0] += n;
            a.step = AttackStep::DefenderModifiesAttack;
            if a.flags.contains(&AttackFlag::DepleteAfterRoll)
                && let Some(s) = state.ships.get_mut(&a.attacker)
            {
                gain(s, a.attacker, Token::Deplete, &mut tmp);
            }
        }
        (RollSpec::Defense { .. }, AttackStep::ExtraDefense(n)) => {
            let a = state.attack.as_mut().unwrap();
            a.defense_roll.get_or_insert(roll);
            a.rolled_dice[1] += n;
            a.step = AttackStep::AttackerModifiesDefense;
        }
        (RollSpec::Damage { ship, .. }, AttackStep::Damage) if *ship == a.defender => {
            let (attacker, defender) = (a.attacker, a.defender);
            let result = a.result.unwrap_or_default();
            let strain = a.flags.contains(&AttackFlag::StrainAfterDefense);
            // R9: żetony zamiast obrażeń (po obrażeniach z tego samego rzutu), z automatami
            // 12a; zagłuszenie wybiera gracz atakującego (JAM-2).
            if let (Some((token, n)), Some(by)) =
                (result.tokens, state.ship(attacker).map(|s| s.owner))
            {
                for _ in 0..n {
                    let Some(ship) = state.ships.get_mut(&defender) else {
                        break;
                    };
                    if gain(ship, defender, token, &mut tmp) {
                        gained(state, by, defender, token, &mut tmp);
                    }
                }
            }
            state.attack = None;
            tmp.events.push(Event::AttackFinished {
                attacker,
                defender,
                result,
            });
            if strain && let Some(s) = state.ships.get_mut(&defender) {
                gain(s, defender, Token::Strain, &mut tmp);
            }
        }
        _ => return,
    }
    record(state, before, tmp, fx);
    if matches!(spec, RollSpec::Defense { .. })
        && let Some(a) = state.attack.as_ref()
        && a.defense_roll == Some(roll)
    {
        let evades = faces(state, Some(roll))
            .iter()
            .filter(|f| **f == DieFace::Evade)
            .count();
        let guess = state.abilities.timed.iter().find(|t| {
            t.ship == a.defender
                && t.hook == crate::ability::Hook::EvadeGuess
                && t.value > 0
                && usize::try_from(t.value).ok() == Some(evades)
        });
        if let Some(t) = guess {
            let source = ModSource::Card {
                card: t.src.card,
                ability: t.src.ability,
            };
            card_dice(state, t.ship, source, DiceOp::Add(DieFace::Evade), None, fx);
        }
    }
}

/// Atak, którego atakujący albo obrońca zniknął ze stołu (np. cofnięte wystawienie eskadry):
/// czyszczony po akcji, w jej wpisie cofania (inaczej gra stałaby na zawsze).
pub(crate) fn drop_orphan(state: &mut GameState, fx: &mut Effects) {
    let orphan = state.attack.as_ref().is_some_and(|a| {
        state.unit_owner(a.attacker).is_none() || state.unit_owner(a.defender).is_none()
    });
    if orphan {
        let before = state.attack.take();
        record(state, before, effects(), fx);
    }
}

/// Powód odrzucenia modyfikacji kości (`RuleError::CannotModify`, krok 12b.3; krótki tekst w
/// interfejsie jako toast). Nowe warianty tylko na końcu (idzie w ramce `Reject`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModDenied {
    /// Nie ten krok ataku: nie ma okna modyfikacji gracza albo żeton nie działa na kości tego
    /// okna (unik przy kościach ataku, żeton przy kościach przeciwnika).
    WrongStep,
    /// Statek nie ma tego żetonu (namierzenie: na obrońcę).
    NoToken,
    /// Statek nie ma Mocy.
    NoForce,
    /// Brak kości, którą to źródło zmienia (skupienia; przy uniku pustej albo skupienia), także
    /// wśród zaznaczonych.
    NoMatchingDie,
    /// Kość była już przerzucana w tym ataku (każda raz).
    AlreadyRerolled,
    /// Atak bronią główną z zasięgu 0: atakujący nie modyfikuje kości ataku (DMR-1, XWA).
    RangeZero,
    /// Przerzut bez kości do przerzucenia (pusta lista, brak kości w rzucie).
    NoDice,
    /// Ten żeton nie zmienia kości tą drogą (stres, jon ...; namierzenie tylko przerzutem
    /// `RollSpec::ModReroll`, pozostałe źródła tylko `ModifyDice`).
    NotAModifier,
    /// Zaznaczenie kości (`ModifyDice::dice`, zaznaczenie do przerzutu) z indeksem spoza rzutu
    /// albo z powtórzonym indeksem (poprawka po recenzji 12b.3: wcześniej pomijane po cichu).
    BadDice,
    /// Atakujący z odkrytą kartą Blinded Pilot modyfikuje kości ataku tylko Mocą (krok 12b.5).
    BlindedPilot,
    /// Kości tej strony nie wolno modyfikować w tym ataku (flaga z karty, np. Moff Gideon:
    /// `NoDefenseMods`; krok P.13.3).
    Locked,
    /// Statek nie ma warunku Ancient Knowledge.
    NoKnowledge,
    /// Modyfikacja wymaga wskazania jednej kości przez gracza.
    SelectOneDie,
    /// Efekt karty uniemożliwia wydanie tego żetonu na modyfikację.
    CannotSpend,
}

impl core::fmt::Display for ModDenied {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            ModDenied::WrongStep => "nie w tym kroku ataku",
            ModDenied::NoToken => "brak żetonu",
            ModDenied::NoForce => "brak Mocy",
            ModDenied::NoMatchingDie => "brak kości do zmiany",
            ModDenied::AlreadyRerolled => "kość była już przerzucana",
            ModDenied::RangeZero => "zasięg 0: atakujący nie modyfikuje kości",
            ModDenied::NoDice => "brak kości do przerzucenia",
            ModDenied::NotAModifier => "ten żeton nie zmienia kości",
            ModDenied::BadDice => "zaznaczona kość spoza rzutu albo powtórzona",
            ModDenied::BlindedPilot => "Blinded Pilot: kości ataku tylko Mocą",
            ModDenied::Locked => "tych kości nie wolno modyfikować w tym ataku",
            ModDenied::NoKnowledge => "statek nie ma warunku Ancient Knowledge",
            ModDenied::SelectOneDie => "zaznacz dokładnie jedną kość",
            ModDenied::CannotSpend => "efekt karty zabrania wydania tego żetonu",
        })
    }
}

/// Strona kości, które modyfikuje okno: 0 = kości ataku, 1 = kości obrony (indeks maski
/// `Attack::rerolled`).
fn dice_side(step: AttackStep) -> usize {
    usize::from(!matches!(
        step,
        AttackStep::DefenderModifiesAttack | AttackStep::AttackerModifiesAttack
    ))
}

/// Okno modyfikacji gracza: jego statek, rzut, który okno modyfikuje, strona kości i czy to
/// kości jego statku.
struct Window<'a> {
    attack: &'a Attack,
    ship: &'a Ship,
    ship_id: ObjectId,
    roll: Option<RollId>,
    side: usize,
    own: bool,
}

/// Bieżące okno modyfikacji, jeśli jest gracza `actor` (inaczej `WrongStep`).
fn window(state: &GameState, actor: PlayerId) -> Result<Window<'_>, ModDenied> {
    let a = state.attack.as_ref().ok_or(ModDenied::WrongStep)?;
    if !a.step.is_modify() {
        return Err(ModDenied::WrongStep);
    }
    let attacker = !a.step.defender_acts();
    let ship_id = if attacker { a.attacker } else { a.defender };
    let ship = state
        .ship(ship_id)
        .filter(|s| s.owner == actor)
        .ok_or(ModDenied::WrongStep)?;
    let side = dice_side(a.step);
    Ok(Window {
        attack: a,
        ship,
        ship_id,
        roll: mod_reroll_target(state),
        side,
        own: (side == 0) == attacker,
    })
}

/// DMR-1 (XWA, docs/rules-notes.md p. 8 i 9): atak bronią główną z zasięgu 0 - atakujący nie
/// modyfikuje kości ataku. FlyCasual: `DiceModificationRule.cs:8-24`.
fn range_zero(w: &Window) -> Result<(), ModDenied> {
    let primary = matches!(w.attack.weapon, Weapon::Primary { .. });
    if primary && w.attack.range == 0 && w.side == 0 && w.own {
        Err(ModDenied::RangeZero)
    } else {
        Ok(())
    }
}

/// Blinded Pilot (krok 12b.5; FlyCasual `BlindedPilot.cs:31-34`, XWA "While you perform an
/// attack, you can modify your dice only by spending [Force] for their default effect"):
/// atakujący z odkrytą kartą zmienia własne kości ataku tylko Mocą; żetony i przerzut
/// z namierzenia odrzucone. Kości obrony i obrońcy karta nie dotyczy.
fn blinded(w: &Window, source: ModSource) -> Result<(), ModDenied> {
    let attacker_dice = w.own && w.side == 0;
    if attacker_dice
        && !matches!(source, ModSource::Force)
        && crit_active(w.ship, DamageKind::BlindedPilot)
    {
        Err(ModDenied::BlindedPilot)
    } else {
        Ok(())
    }
}

/// Rzut kośćmi, który modyfikuje bieżące okno ataku (kości ataku w oknach kości ataku, kości
/// obrony w oknach obrony); cel przerzutu `RollSpec::ModReroll`. Poza oknem `None`.
pub fn mod_reroll_target(state: &GameState) -> Option<RollId> {
    let a = state.attack.as_ref()?;
    if !a.step.is_modify() {
        return None;
    }
    if dice_side(a.step) == 0 {
        a.attack_roll
    } else {
        a.defense_roll
    }
}

/// Rzut kośćmi ataku w toku (commit bez ujawnienia): przerzut `RollSpec::ModReroll` albo rzut
/// kości ataku / obrony. Do ujawnienia okno nie może się skończyć ani zmienić kości (cel
/// przerzutu liczy się z bieżącego okna), a krok rzutu nie może się skończyć "rzutem zerem
/// kości" (`EndDiceStep` przy liczbie kości spadłej do 0 po commicie unieważniałby rzut).
pub(crate) fn dice_roll_pending(state: &GameState) -> Option<RollId> {
    state
        .rolls
        .iter()
        .find(|(_, p)| match p.spec {
            RollSpec::ModReroll { .. } | RollSpec::Attack { .. } | RollSpec::Defense { .. } => true,
            RollSpec::Reroll { of, .. } => state
                .attack
                .as_ref()
                .is_some_and(|a| [a.attack_roll, a.defense_roll].contains(&Some(of))),
            _ => false,
        })
        .map(|(id, _)| *id)
}

/// Zmiana kości z `ModifyDice`: statek, rzut, ścianki przed i po.
struct Change {
    ship: ObjectId,
    roll: RollId,
    before: Vec<DieFace>,
    after: Vec<DieFace>,
}

/// Pojedynczy wynik wskazuje gracz, również gdy pasuje kilka takich samych ścianek.
fn pick(
    faces: &[DieFace],
    dice: &[u8],
    pred: impl Fn(DieFace) -> bool,
) -> Result<usize, ModDenied> {
    let &[d] = dice else {
        return Err(ModDenied::SelectOneDie);
    };
    let i = usize::from(d);
    if !pred(faces[i]) {
        return Err(ModDenied::NoMatchingDie);
    }
    Ok(i)
}

/// Zaznaczenie kości: każdy indeks w rzucie `0..n`, bez powtórzeń (inaczej `BadDice`).
fn check_selection(dice: &[u8], n: usize) -> Result<(), ModDenied> {
    let mut seen = 0u64;
    for &d in dice {
        if usize::from(d) >= n || d >= 64 || seen & (1 << d) != 0 {
            return Err(ModDenied::BadDice);
        }
        seen |= 1 << d;
    }
    Ok(())
}

/// Skutek `ModifyDice` (tabela R3) albo powód odrzucenia; nic nie zmienia.
fn plan_change(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> Result<Change, ModDenied> {
    plan_change_from(state, actor, source, dice, None)
}

fn plan_change_from(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
    holder: Option<ObjectId>,
) -> Result<Change, ModDenied> {
    match source {
        ModSource::Commando => {
            let a = state.attack.as_ref().ok_or(ModDenied::WrongStep)?;
            if a.step != AttackStep::AttackerModifiesAttack
                || a.commando_focus
                || !state
                    .devices
                    .remote(a.attacker)
                    .is_some_and(|d| d.kind.is_team() && d.owner == actor)
            {
                return Err(ModDenied::WrongStep);
            }
            locked(state, a, 0, a.attacker)?;
            let roll = a.attack_roll.ok_or(ModDenied::NoDice)?;
            let before = faces(state, Some(roll)).to_vec();
            check_selection(dice, before.len())?;
            let i = pick(&before, dice, |f| f == DieFace::Focus)?;
            let mut after = before.clone();
            after[i] = DieFace::Hit;
            return Ok(Change {
                ship: a.attacker,
                roll,
                before,
                after,
            });
        }
        ModSource::Token(Token::Focus | Token::Calculate | Token::Evade)
        | ModSource::Force
        | ModSource::AncientKnowledge => {}
        ModSource::Token(_) | ModSource::Card { .. } => return Err(ModDenied::NotAModifier),
    }
    let w = window(state, actor)?;
    // Tylko własne kości strony okna. Żeton uniku tylko przy obronie (MOD-2).
    if !w.own || (source == ModSource::Token(Token::Evade) && w.side == 0) {
        return Err(ModDenied::WrongStep);
    }
    locked(state, w.attack, w.side, w.ship_id)?;
    if source != ModSource::Token(Token::Focus)
        || !has_hook(state, w.ship_id, crate::ability::Hook::FocusAtZero)
    {
        range_zero(&w)?;
    }
    blinded(&w, source)?;
    if w.side == 0
        && (has_hook(state, w.ship_id, crate::ability::Hook::LockOnlyAttackMods)
            || has_hook(state, w.ship_id, crate::ability::Hook::WeaponOnlyAttackMods))
    {
        return Err(ModDenied::Locked);
    }
    match source {
        ModSource::Token(t) if holder.is_some() => {
            if !holder.is_some_and(|id| {
                super::ability::shared_tokens(state, w.ship_id).contains(&(id, t))
            }) {
                return Err(ModDenied::NoToken);
            }
        }
        ModSource::Token(t) if w.ship.token_count(t) == 0 => return Err(ModDenied::NoToken),
        ModSource::Token(t) if !super::ability::hooks::can_spend(state, w.ship_id, t) => {
            return Err(ModDenied::CannotSpend);
        }
        ModSource::Force
            if super::ability::hooks::spendable_force(state, w.ship_id, w.ship) == 0 =>
        {
            return Err(ModDenied::NoForce);
        }
        ModSource::AncientKnowledge if !state.mission.knows(w.ship_id) => {
            return Err(ModDenied::NoKnowledge);
        }
        _ => {}
    }
    let roll = w.roll.ok_or(ModDenied::NoMatchingDie)?;
    let before = faces(state, Some(roll)).to_vec();
    check_selection(dice, before.len())?;
    let to = if w.side == 0 {
        DieFace::Hit
    } else {
        DieFace::Evade
    };
    let mut after = before.clone();
    let is_focus = |f: DieFace| f == DieFace::Focus;
    match source {
        // XWA Scenarios, s. 7. Gracz wskazuje dowolny własny wynik.
        ModSource::AncientKnowledge => {
            let [die] = dice else {
                return Err(ModDenied::SelectOneDie);
            };
            after[usize::from(*die)] = to;
        }
        // MOD-1: wszystkie skupienia (zaznaczenie bez znaczenia).
        ModSource::Token(Token::Focus) => {
            if !before.iter().any(|f| is_focus(*f)) {
                return Err(ModDenied::NoMatchingDie);
            }
            match focus_limit(state, w.side) {
                0 => return Err(ModDenied::Locked),
                // Padmé: gracz wybiera, który z kilku wyników wolno mu zmienić.
                1 if count(&before, DieFace::Focus) > 1 => {
                    after[pick(&before, dice, is_focus)?] = to;
                }
                _ => {
                    for f in after.iter_mut().filter(|f| is_focus(**f)) {
                        *f = to;
                    }
                }
            }
        }
        // MOD-2 (XWA): pusta albo skupienie.
        ModSource::Token(Token::Evade) => {
            let i = pick(&before, dice, |f| f == DieFace::Blank || is_focus(f))?;
            after[i] = DieFace::Evade;
        }
        // MOD-3, MOD-5: jedno skupienie.
        _ => {
            let i = pick(&before, dice, is_focus)?;
            after[i] = to;
        }
    }
    if before
        .iter()
        .zip(&after)
        .filter(|(a, b)| **a == DieFace::Focus && a != b)
        .count()
        > usize::from(focus_limit(state, w.side))
        || (source == ModSource::Token(Token::Focus) && before == after)
    {
        return Err(ModDenied::Locked);
    }
    Ok(Change {
        ship: w.ship_id,
        roll,
        before,
        after,
    })
}

/// Okno przerzutu z namierzenia (MOD-4, XWA): atakujący w swoim oknie kości ataku, namierzenie
/// na obrońcę, rzut z kośćmi. Zwraca okno i liczbę kości; listę kości sprawdza wołający.
fn reroll_window(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
) -> Result<(Window<'_>, usize), ModDenied> {
    let ModSource::Token(lock @ Token::Lock { target }) = source else {
        return Err(ModDenied::NotAModifier);
    };
    let w = window(state, actor)?;
    if !w.own || w.side != 0 {
        return Err(ModDenied::WrongStep);
    }
    locked(state, w.attack, w.side, w.ship_id)?;
    range_zero(&w)?;
    blinded(&w, source)?;
    if target != w.attack.defender || w.ship.token_count(lock) == 0 {
        return Err(ModDenied::NoToken);
    }
    if !super::ability::hooks::can_spend(state, w.ship_id, lock)
        || super::ability::hooks::last(state, w.ship_id, w.ship, |h| {
            (*h == crate::ability::Hook::NoLockReroll).then_some(())
        })
        .is_some()
    {
        return Err(ModDenied::CannotSpend);
    }
    let n = faces(state, w.roll).len();
    if n == 0 {
        return Err(ModDenied::NoDice);
    }
    Ok((w, n))
}

/// Kość `die` strony okna była już przerzucana w tym ataku.
fn rerolled(w: &Window, die: u8) -> bool {
    die < 16 && w.attack.rerolled[w.side] & (1 << die) != 0
}

/// Przerzut `RollSpec::ModReroll` (MOD-4): legalność albo powód odrzucenia. Indeksy spoza rzutu
/// i nierosnące odrzuca reducer jako błąd formalny (`InvalidRollSpec`).
fn plan_reroll(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> Result<(), ModDenied> {
    let (w, _) = reroll_window(state, actor, source)?;
    if dice.is_empty() {
        return Err(ModDenied::NoDice);
    }
    if selected_focus(faces(state, w.roll), dice) > focus_limit(state, 0) {
        return Err(ModDenied::Locked);
    }
    if dice.len() > usize::from(reroll_limit(state, 0, 0)) {
        return Err(ModDenied::Locked);
    }
    if dice.iter().any(|d| rerolled(&w, *d)) {
        return Err(ModDenied::AlreadyRerolled);
    }
    Ok(())
}

/// Czy `ModifyDice { source, dice }` (dla namierzenia: przerzut `RollSpec::ModReroll` z tymi
/// kośćmi) gracza `actor` przejdzie teraz; inaczej powód (krok 12b.3, wspólne dla `validate`
/// i interfejsu). Brak ataku i cudze okno dają tu `WrongStep` (w `validate`:
/// `RuleError::NoAttack`/`NotYourDiceStep`); przerzutu w toku nie sprawdza.
pub fn can_modify(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> Result<(), ModDenied> {
    match source {
        ModSource::Token(Token::Lock { .. }) => {
            plan_reroll(state, actor, source, dice)?;
            check_selection(dice, current_faces(state).len())
        }
        ModSource::Card { card, ability } => card_reroll_check(state, actor, card, ability, dice),
        _ => plan_change(state, actor, source, dice).map(|_| ()),
    }
}

/// Kości do przerzutu z namierzenia albo karty. Wyłącznie wskazane przez gracza, bez
/// automatycznego doboru. Do `RollSpec::ModReroll::dice` trafiają w kolejności indeksów.
pub fn reroll_dice(
    state: &GameState,
    actor: PlayerId,
    source: ModSource,
    selected: &[u8],
) -> Result<Vec<u8>, ModDenied> {
    let mut dice = selected.to_vec();
    dice.sort_unstable();
    if !matches!(
        source,
        ModSource::Card { .. } | ModSource::Token(Token::Lock { .. })
    ) {
        return Err(ModDenied::NotAModifier);
    }
    can_modify(state, actor, source, &dice)?;
    Ok(dice)
}

/// Koszt modyfikacji, w tym odrzucenie warunku z misji. Dostępność sprawdzona wcześniej.
fn pay(state: &mut GameState, ship: ObjectId, source: ModSource, fx: &mut Effects) {
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    match source {
        ModSource::Token(t) => {
            // Krok P.13.1: wydanie żetonu (moment `TokenSpent` zdolności kart).
            fx.events.push(Event::TokenSpent { ship, token: t });
            lose(s, ship, t, fx);
        }
        // Krok P.13.3: koszt zdolności karty pobiera jej przebieg.
        ModSource::Card { .. } | ModSource::Commando => {}
        ModSource::AncientKnowledge => {
            fx.ops.push(super::mission::spend_knowledge(state, ship));
            fx.events.push(Event::KnowledgeDiscarded { ship });
        }
        ModSource::Force => {
            fx.spend_force(s, ship, 1);
        }
    }
}

/// `ModifyDice` (warunki sprawdził [`validate`]): zmiana ścianek, koszt, licznik modyfikacji
/// ataku. Wpis cofania: `UndoOp::Dice` (skutek główny), `UndoOp::Attack`, koszt.
pub(crate) fn modify(
    state: &mut GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> Result<Effects, ActionError> {
    modify_from(state, actor, source, dice, None)
}

fn shared_die(state: &GameState, from: DieFace) -> Result<u8, ModDenied> {
    current_faces(state)
        .iter()
        .position(|f| *f == from)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or(ModDenied::NoMatchingDie)
}

pub(crate) fn check_shared(
    state: &GameState,
    actor: PlayerId,
    holder: ObjectId,
    token: Token,
    from: DieFace,
) -> Result<(), ModDenied> {
    plan_change_from(
        state,
        actor,
        ModSource::Token(token),
        &[shared_die(state, from)?],
        Some(holder),
    )
    .map(|_| ())
}

pub(crate) fn modify_shared(
    state: &mut GameState,
    actor: PlayerId,
    holder: ObjectId,
    token: Token,
    die: u8,
) -> Result<Effects, ActionError> {
    modify_from(state, actor, ModSource::Token(token), &[die], Some(holder))
}

fn modify_from(
    state: &mut GameState,
    actor: PlayerId,
    source: ModSource,
    dice: &[u8],
    holder: Option<ObjectId>,
) -> Result<Effects, ActionError> {
    let ch = plan_change_from(state, actor, source, dice, holder)
        .map_err(|reason| RuleError::CannotModify { reason })?;
    let before = state.attack.clone();
    if let Some(r) = state.roll_results.get_mut(&ch.roll)
        && let RollOutcome::Dice { faces, .. } = &mut r.outcome
    {
        faces.clone_from(&ch.after);
    }
    if let Some(a) = state.attack.as_mut() {
        a.mods = a.mods.wrapping_add(1);
        // Krok P.13.3: kto modyfikował i co wydał (`Cond::Attack`, `Cond::SpentInAttack`).
        a.commando_focus |= source == ModSource::Commando;
        let by = usize::from(ch.ship != a.attacker);
        a.modified_focus[by] |= ch
            .before
            .iter()
            .zip(&ch.after)
            .any(|(x, y)| *x == DieFace::Focus && x != y);
        a.modified[by] = a.modified[by].saturating_add(1);
        if let ModSource::Token(t) = source
            && a.spent.len() < crate::state::MAX_ATTACK_LIST
        {
            a.spent.push((ch.ship, t));
        }
    }
    let mut fx = Effects {
        events: vec![Event::DiceModified {
            ship: ch.ship,
            source,
            roll: ch.roll,
            before: ch.before.clone(),
            after: ch.after.clone(),
        }],
        ops: vec![
            UndoOp::Dice {
                roll: ch.roll,
                before: ch.before,
                after: ch.after,
            },
            UndoOp::Attack {
                before: before.map(Box::new),
                after: state.attack.clone().map(Box::new),
            },
        ],
    };
    if let (Some(holder), ModSource::Token(t)) = (holder, source) {
        super::ability::steps_basic::pay_shared(state, &mut fx, ch.ship, holder, t);
    } else {
        pay(state, ch.ship, source, &mut fx);
    }
    Ok(fx)
}

/// Ponowny rzut wszystkich kości Hana nie wyczerpuje prawa do przerzutu.
fn fresh_roll(state: &GameState) -> bool {
    state.abilities.runs.last().is_some_and(|f| {
        usize::from(f.pc)
            .checked_sub(f.cost.len())
            .and_then(|i| f.steps.get(i))
            == Some(&crate::ability::Step::RollAgain)
    })
}

/// `RollCommit` przerzutu `RollSpec::ModReroll` (sprawdzony przez [`validate`]): maska
/// przerzuconych kości, licznik modyfikacji i koszt (namierzenie) w tym samym wpisie co commit,
/// więc cofnięcie rzutu je przywraca. Inne rzuty: nic. Przerzut z karty (krok P.13.3) liczy
/// się stronie statku karty, a jego koszt pobrał przebieg zdolności.
fn reroll_committed(state: &mut GameState, spec: &RollSpec, fx: &mut Effects) {
    let RollSpec::ModReroll { source, dice } = spec else {
        return;
    };
    let Some(a) = state.attack.as_ref() else {
        return;
    };
    let before = Some(a.clone());
    let ship = if a.step.defender_acts() {
        a.defender
    } else {
        a.attacker
    };
    let by_ship = match source {
        ModSource::Card { .. } => super::ability::reroll_source(state).unwrap_or(ship),
        _ => ship,
    };
    let by = side_of(state, by_ship);
    let fresh = matches!(source, ModSource::Card { .. }) && fresh_roll(state);
    let changed_focus = selected_focus(current_faces(state), dice) != 0;
    let Some(a) = state.attack.as_mut() else {
        return;
    };
    let side = target_side(a.step);
    if !fresh {
        a.modified_focus[by] |= changed_focus;
        if by == 0 && side == 0 {
            a.attacker_rerolls = a.attacker_rerolls.saturating_add(dice.len() as u8);
        }
        for d in dice.iter().filter(|d| **d < 16) {
            a.rerolled[side] |= 1 << d;
        }
    }
    a.mods = a.mods.wrapping_add(1);
    a.modified[by] = a.modified[by].saturating_add(1);
    if let ModSource::Token(t) = source
        && a.spent.len() < crate::state::MAX_ATTACK_LIST
    {
        a.spent.push((ship, *t));
    }
    let mut tmp = effects();
    pay(state, ship, *source, &mut tmp);
    record(state, before, tmp, fx);
}

// --- Krok P.13.3: zdolności kart na kościach i w ataku ---------------------------------------
//
// Pochodzenie: odpowiednik `Combat\DiceModifications\*`, `Board\Dice\DiceRoll.cs`
// (`ChangeDice`, `AddDice`, `RemoveDice`, `CancelHits`) i `GenericAbility.AddDiceModification`
// FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem;
// `NOTICE`); kodu C# nie kopiujemy. Zasady: docs/rules-notes.md p. 8-9 (RR DICE MODIFICATION):
// modyfikacja = dodanie, zmiana, przerzut, wydanie wyniku (usunięcie kości); anulowanie nie jest
// modyfikacją; każda kość przerzucana raz; zasięg 0 (DMR-1 i ochrona obrońcy).

/// Łuk z karty jako wybór łuku programu karty (`Attack::arc`).
pub(crate) fn arc_sel(k: ArcKind) -> Option<ArcSel> {
    Some(match k {
        ArcKind::Front => ArcSel::Front,
        ArcKind::Rear => ArcSel::Rear,
        ArcKind::Left => ArcSel::Left,
        ArcKind::Right => ArcSel::Right,
        ArcKind::FullFront => ArcSel::FullFront,
        ArcKind::FullRear => ArcSel::FullRear,
        ArcKind::Bullseye => ArcSel::Bullseye,
        ArcKind::SingleTurret => ArcSel::Turret,
        ArcKind::DoubleTurret => ArcSel::DoubleTurret,
        ArcKind::Full => return None,
    })
}

/// Strona statku `ship` w bieżącym ataku: 0 = atakujący i statki jego gracza, 1 = obrońca
/// i statki jego gracza. Bez ataku 0.
pub(crate) fn side_of(state: &GameState, ship: ObjectId) -> usize {
    let Some(a) = state.attack.as_ref() else {
        return 0;
    };
    if ship == a.attacker {
        return 0;
    }
    if ship == a.defender {
        return 1;
    }
    let owner = |id: ObjectId| state.unit_owner(id);
    usize::from(owner(ship) != owner(a.attacker))
}

/// Strona kości, na których działają karty w kroku `step`: 0 = kości ataku (okna kości ataku i
/// krok rzutu obrony, czyli "po kroku modyfikacji kości ataku"), 1 = kości obrony.
fn target_side(step: AttackStep) -> usize {
    usize::from(!matches!(
        step,
        AttackStep::DefenderModifiesAttack
            | AttackStep::AttackerModifiesAttack
            | AttackStep::RollAttack
            | AttackStep::ExtraAttack(_)
            | AttackStep::RollDefense
    ))
}

/// Kości, na których działają zdolności kart w bieżącym kroku ataku: (rzut, strona). Kości
/// ataku w oknach kości ataku i w kroku rzutu obrony, kości obrony w oknach kości obrony; w
/// kroku rzutu ataku i obrażeń brak.
pub fn dice_target(state: &GameState) -> Option<(RollId, usize)> {
    let a = state.attack.as_ref()?;
    match a.step {
        AttackStep::DefenderModifiesAttack
        | AttackStep::AttackerModifiesAttack
        | AttackStep::RollDefense => a.attack_roll.map(|r| (r, 0)),
        AttackStep::AttackerModifiesDefense | AttackStep::DefenderModifiesDefense => {
            a.defense_roll.map(|r| (r, 1))
        }
        AttackStep::RollAttack
        | AttackStep::ExtraAttack(_)
        | AttackStep::ExtraDefense(_)
        | AttackStep::Damage
        | AttackStep::AttackerBeforeNeutralize
        | AttackStep::DefenderBeforeNeutralize
        | AttackStep::DefenderNeutralizing
        | AttackStep::AttackerAfterNeutralize
        | AttackStep::DefenderAfterNeutralize => None,
    }
}

pub(crate) fn weapon_allows(
    state: &GameState,
    side: usize,
    ship: ObjectId,
    source: ModSource,
) -> bool {
    let Some(a) = state.attack.as_ref() else {
        return true;
    };
    if side != 0
        || !has_hook(
            state,
            a.attacker,
            crate::ability::Hook::WeaponOnlyAttackMods,
        )
    {
        return true;
    }
    matches!((source, a.weapon),
        (ModSource::Card { card: crate::signal::CardSlot::Upgrade(i), .. }, super::Weapon::Card { card })
        if ship == a.attacker && i == card)
}

pub(crate) fn focus_limit(state: &GameState, by: usize) -> u8 {
    let Some(a) = state.attack.as_ref() else {
        return u8::MAX;
    };
    let ship = if by == 0 { a.attacker } else { a.defender };
    if has_hook(state, ship, crate::ability::Hook::OneFocusResult) {
        u8::from(!a.modified_focus[by])
    } else {
        u8::MAX
    }
}

fn selected_focus(faces: &[DieFace], dice: &[u8]) -> u8 {
    dice.iter()
        .filter(|&&d| faces.get(usize::from(d)) == Some(&DieFace::Focus))
        .count() as u8
}

fn has_hook(state: &GameState, id: ObjectId, hook: crate::ability::Hook) -> bool {
    state.ship(id).is_some_and(|ship| {
        super::ability::hooks::last(state, id, ship, |h| (*h == hook).then_some(())).is_some()
    })
}

/// Obejmuje zarówno przerzut z namierzenia, jak i z karty. Nie ogranicza
/// przerzutów obrony ani cudzych modyfikacji przy limicie atakującego.
fn reroll_limit(state: &GameState, side: usize, by: usize) -> u8 {
    use crate::ability::Hook;
    let Some(a) = state.attack.as_ref().filter(|_| side == 0) else {
        return u8::MAX;
    };
    if has_hook(state, a.defender, Hook::NoAttackRerolls)
        || has_hook(state, a.attacker, Hook::WeaponOnlyAttackMods)
    {
        return 0;
    }
    let mut limit = u8::MAX;
    if by == 0
        && let Some(s) = state.ship(a.attacker)
    {
        super::ability::hooks::visit(
            state,
            a.attacker,
            s,
            None,
            |h| (*h == Hook::AttackRerollLimit).then_some(()),
            |_, value| limit = limit.min(value.clamp(0, 255) as u8),
        );
        limit = limit.saturating_sub(a.attacker_rerolls);
    }
    limit
}

/// Flagi ataku blokujące modyfikację kości strony `side` (`NoAttackMods`, `NoDefenseMods`).
fn locked(state: &GameState, a: &Attack, side: usize, by: ObjectId) -> Result<(), ModDenied> {
    use crate::ability::Hook;
    let (flag, holder) = if side == 0 {
        (AttackFlag::NoAttackMods, a.attacker)
    } else {
        (AttackFlag::NoDefenseMods, a.defender)
    };
    // „Cannot modify dice” dotyczy wykonawcy. „Dice cannot be modified”
    // dotyczy właściciela kości. Stres lub namierzenie mogą zniknąć w trakcie ataku.
    let blocked = |id, hook| has_hook(state, id, hook);
    if a.flags.contains(&flag)
        || blocked(by, Hook::NoDiceMods)
        || blocked(holder, Hook::UnmodifiableDice)
        || (holder == by && blocked(by, Hook::NoOwnDiceMods))
    {
        Err(ModDenied::Locked)
    } else {
        Ok(())
    }
}

/// Czy strona `by` (0 atakujący, 1 obrońca) może modyfikować kości strony `side` bieżącego
/// ataku zdolnością karty: flagi ataku, zasięg 0 (atak bronią główną: atakujący nie modyfikuje
/// kości ataku; obrońca w zasięgu 0: wrogie efekty nie modyfikują jego wyników), Blinded Pilot
/// (atakujący zmienia kości ataku tylko Mocą).
pub fn may_modify(state: &GameState, side: usize, by: usize) -> Result<(), ModDenied> {
    may_modify_card(state, side, by, None)
}

// Only the printed ability gets the range exception. Conditions (arc,
// weapon, distance) remain in the card program checked by use_card.
fn close_attack_ability(state: &GameState, src: super::ability::AbilityRef) -> bool {
    use crate::signal::CardSlot;
    let Some(card) = state.ship(src.ship).and_then(|s| s.card.as_ref()) else {
        return false;
    };
    match (src.card, src.ability) {
        (CardSlot::Pilot, 0) => card.pilot.xws == "griffhalloran-specialoperatives",
        (CardSlot::Upgrade(i), 0) => card
            .upgrades
            .get(usize::from(i))
            .is_some_and(|u| u.card.xws == "bokatankryze" && u.slot.eq_ignore_ascii_case("crew")),
        _ => false,
    }
}

pub(crate) fn may_modify_card(
    state: &GameState,
    side: usize,
    by: usize,
    src: Option<super::ability::AbilityRef>,
) -> Result<(), ModDenied> {
    let a = state.attack.as_ref().ok_or(ModDenied::WrongStep)?;
    locked(
        state,
        a,
        side,
        if by == 0 { a.attacker } else { a.defender },
    )?;
    if side == 0
        && ((by == 0 && has_hook(state, a.attacker, crate::ability::Hook::LockOnlyAttackMods))
            || (by != 0 && has_hook(state, a.attacker, crate::ability::Hook::NoEnemyAttackMods)))
    {
        return Err(ModDenied::Locked);
    }
    if a.range == 0
        && by == 0
        && (side == 1
            || (primary_range_zero(a)
                && !src.is_some_and(|r| r.ship == a.attacker && close_attack_ability(state, r))))
    {
        return Err(ModDenied::RangeZero);
    }
    if side == 0
        && by == 0
        && state
            .ship(a.attacker)
            .is_some_and(|s| crit_active(s, DamageKind::BlindedPilot))
    {
        return Err(ModDenied::BlindedPilot);
    }
    Ok(())
}

/// Zmiana kości przez zdolność karty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiceOp {
    /// Najwyżej `count` wyników `from` na `to`.
    Change {
        from: DieFace,
        to: DieFace,
        count: u8,
    },
    /// Dodanie kości z wynikiem.
    Add(DieFace),
    /// Anulowanie najwyżej `count` wyników (usunięcie kości; nie jest modyfikacją).
    Cancel { face: DieFace, count: u8 },
    /// Wydanie `count` wyników (koszt `DieResult`; usunięcie kości, jest modyfikacją).
    Spend { face: DieFace, count: u8 },
}

/// Maska przerzuconych kości po usunięciu kości `i` (wyższe indeksy przesuwają się o 1).
pub(crate) fn drop_bit(mask: u16, i: usize) -> u16 {
    if i >= 16 {
        return mask;
    }
    let low = mask & ((1u16 << i) - 1);
    let high = if i == 15 { 0 } else { (mask >> (i + 1)) << i };
    low | high
}

/// Kości bieżącego okna i ich kolor.
fn target_faces(state: &GameState) -> Option<(RollId, usize, DieColor, Vec<DieFace>)> {
    let (roll, side) = dice_target(state)?;
    match &state.roll_results.get(&roll)?.outcome {
        RollOutcome::Dice { color, faces } => Some((roll, side, *color, faces.clone())),
        _ => None,
    }
}

pub(crate) fn modification_side(state: &GameState) -> Option<usize> {
    let step = state.attack.as_ref()?.step;
    if step.after_neutralize() || step.unpaired() {
        Some(0)
    } else {
        dice_target(state).map(|(_, side)| side)
    }
}

fn remaining(r: &AttackResult, face: DieFace) -> u8 {
    match face {
        DieFace::Hit => r.hits,
        DieFace::Crit => r.crits,
        _ => 0,
    }
}

/// Oddzielne wyniki, bez przepisywania ścianek oryginalnego rzutu.
fn change_results(state: &mut GameState, by_ship: ObjectId, op: DiceOp, fx: &mut Effects) -> bool {
    let Some(a) = state.attack.as_ref() else {
        return false;
    };
    let Some(mut r) = a.result else {
        return false;
    };
    let by = side_of(state, by_ship);
    if a.step.before_neutralize() {
        let DiceOp::Cancel { face, count } = op else {
            return false;
        };
        let available = match face {
            DieFace::Hit => &mut r.hits,
            DieFace::Crit => &mut r.crits,
            // RR ATTACK: ochrona wyników obrońcy w zasięgu 0 obejmuje też anulowanie.
            DieFace::Evade if a.range != 0 || by != 0 => &mut r.evades,
            _ => return false,
        };
        if *available == 0 || count == 0 {
            return false;
        }
        *available = available.saturating_sub(count);
        card_attack(state, fx, |a| {
            a.result = Some(r);
            a.mods = a.mods.wrapping_add(1);
        });
        return true;
    }
    if let DiceOp::Spend {
        face: DieFace::Focus,
        count,
    } = op
    {
        if spendable(state, by_ship, DieFace::Focus) < count {
            return false;
        }
        card_attack(state, fx, |a| {
            a.spent_focus_results += count;
            a.modified_focus[by] |= count > 0;
            a.mods = a.mods.wrapping_add(1);
            a.modified[by] = a.modified[by].saturating_add(1);
        });
        return true;
    }
    let modifies = !matches!(op, DiceOp::Cancel { .. });
    if modifies && may_modify(state, 0, by).is_err() {
        return false;
    }
    let (from, to, n) = match op {
        DiceOp::Change { from, to, count } => (Some(from), Some(to), count),
        DiceOp::Cancel { face, count } | DiceOp::Spend { face, count } => (Some(face), None, count),
        DiceOp::Add(face) if !primary_range_zero(a) => (None, Some(face), 1),
        _ => return false,
    };
    let n = from.map_or(n, |f| n.min(remaining(&r, f)));
    if n == 0 || from == to {
        return false;
    }
    if let Some(f) = from {
        match f {
            DieFace::Hit => r.hits -= n,
            DieFace::Crit => r.crits -= n,
            _ => return false,
        }
    }
    if let Some(f) = to {
        if u16::from(r.hits) + u16::from(r.crits) + u16::from(n) > u16::from(MAX_DICE) {
            return false;
        }
        match f {
            DieFace::Hit => r.hits += n,
            DieFace::Crit => r.crits += n,
            _ => return false,
        }
    }
    card_attack(state, fx, |a| {
        a.result = Some(r);
        a.mods = a.mods.wrapping_add(1);
        if modifies {
            a.modified[by] = a.modified[by].saturating_add(1);
        }
    });
    true
}

/// Liczba wyników `face` w kościach bieżącego okna, które strona statku `by_ship` może wydać
/// (koszt `DieResult`); 0, gdy modyfikacja zablokowana.
pub(crate) fn spendable(state: &GameState, by_ship: ObjectId, face: DieFace) -> u8 {
    if let Some(a) = state.attack.as_ref().filter(|a| a.step.after_neutralize()) {
        let by = side_of(state, by_ship);
        // Targeting Matrix i Chaff Particles korzystają z własnego rzutu.
        // Trafienia i krytyki nadal należą do wspólnej puli wyników ataku.
        if face == DieFace::Focus {
            if by != usize::from(a.step.defender_acts()) || may_modify(state, by, by).is_err() {
                return 0;
            }
            let roll = if by == 0 {
                a.attack_roll
            } else {
                a.defense_roll
            };
            return count(faces(state, roll), face)
                .saturating_sub(a.spent_focus_results)
                .min(focus_limit(state, by));
        }
        return a
            .result
            .filter(|_| may_modify(state, 0, by).is_ok())
            .map_or(0, |r| remaining(&r, face));
    }
    let Some((_, side, _, faces)) = target_faces(state) else {
        return 0;
    };
    if may_modify(state, side, side_of(state, by_ship)).is_err() {
        return 0;
    }
    count(&faces, face).min(if face == DieFace::Focus {
        focus_limit(state, side_of(state, by_ship))
    } else {
        u8::MAX
    })
}

pub(crate) enum CardDice {
    Skipped,
    Choose { face: DieFace, count: u8 },
    Applied,
}

/// Zmiana kości bieżącego okna zdolnością karty statku `by_ship` (krok P.13.3): ścianki, maska
/// przerzutów (usunięte kości), licznik modyfikacji i strona, która modyfikowała. Wpis cofania:
/// `UndoOp::Dice` i `UndoOp::Attack`; zdarzenie `DiceModified` ze źródłem karty. Zablokowana
/// albo pusta zmiana nic nie robi. Przy kilku możliwych zestawach kości czekamy na wybór
/// gracza. Nawet kości z tą samą ścianką mogą różnić się prawem do przerzutu.
pub(crate) fn card_dice(
    state: &mut GameState,
    by_ship: ObjectId,
    source: ModSource,
    op: DiceOp,
    selected: Option<&[u8]>,
    fx: &mut Effects,
) -> CardDice {
    if state
        .attack
        .as_ref()
        .is_some_and(|a| a.step.unpaired() || a.step.after_neutralize())
    {
        return if selected.is_none() && change_results(state, by_ship, op, fx) {
            CardDice::Applied
        } else {
            CardDice::Skipped
        };
    }
    let Some((roll, side, color, before)) = target_faces(state) else {
        return CardDice::Skipped;
    };
    let by = side_of(state, by_ship);
    let Some(a) = state.attack.as_ref() else {
        return CardDice::Skipped;
    };
    let modifies = !matches!(op, DiceOp::Cancel { .. });
    let griff = match (source, op) {
        (
            ModSource::Card {
                card: crate::signal::CardSlot::Pilot,
                ability: 0,
            },
            DiceOp::Add(DieFace::Hit),
        ) if by_ship == a.attacker => Some(super::ability::AbilityRef {
            ship: by_ship,
            card: crate::signal::CardSlot::Pilot,
            ability: 0,
        }),
        _ => None,
    };
    if modifies
        && (may_modify_card(state, side, by, griff).is_err()
            || !weapon_allows(state, side, by_ship, source))
    {
        return CardDice::Skipped;
    }
    // Obrońca w zasięgu 0: wrogie efekty nie anulują jego wyników (rules-notes p. 8).
    if !modifies && a.range == 0 && side == 1 && by == 0 {
        return CardDice::Skipped;
    }
    // The attacker was checked above, including the pilot exception.
    if matches!(op, DiceOp::Add(_)) && side == 0 && primary_range_zero(a) && by != 0 {
        return CardDice::Skipped;
    }
    let mut faces = before.clone();
    let mut mask = a.rerolled[side];
    let choice = match op {
        DiceOp::Change { from, to, count } => {
            if !color.has_face(to) || from == to {
                return CardDice::Skipped;
            }
            let count = if from == DieFace::Focus {
                count.min(focus_limit(state, by))
            } else {
                count
            };
            Some((from, count, Some(to)))
        }
        DiceOp::Add(face) => {
            if selected.is_some()
                || !color.has_face(face)
                || faces.len() >= usize::from(MAX_DICE.min(16))
            {
                return CardDice::Skipped;
            }
            faces.push(face);
            None
        }
        DiceOp::Cancel { face, count } | DiceOp::Spend { face, count } => {
            if modifies && face == DieFace::Focus && count > focus_limit(state, by) {
                return CardDice::Skipped;
            }
            Some((face, count, None))
        }
    };
    if let Some((face, n, to)) = choice {
        let available = count(&before, face);
        if n == 0 || available == 0 {
            return CardDice::Skipped;
        }
        if let Some(indices) = selected {
            if indices.len() != usize::from(n)
                || check_selection(indices, faces.len()).is_err()
                || indices.iter().any(|d| before[usize::from(*d)] != face)
            {
                return CardDice::Skipped;
            }
        } else if available > n {
            return CardDice::Choose { face, count: n };
        }
        // Usuwamy od końca, by indeksy i maska przerzutów odpowiadały pierwotnemu rzutowi.
        for i in (0..before.len()).rev() {
            if before[i] != face || selected.is_some_and(|indices| !indices.contains(&(i as u8))) {
                continue;
            }
            if let Some(to) = to {
                faces[i] = to;
            } else {
                faces.remove(i);
                mask = drop_bit(mask, i);
            }
        }
    }
    let attack_before = state.attack.clone();
    if let Some(r) = state.roll_results.get_mut(&roll)
        && let RollOutcome::Dice { faces: f, .. } = &mut r.outcome
    {
        f.clone_from(&faces);
    }
    if let Some(a) = state.attack.as_mut() {
        a.rerolled[side] = mask;
        a.mods = a.mods.wrapping_add(1);
        if modifies {
            a.modified_focus[by] |= count(&before, DieFace::Focus) > count(&faces, DieFace::Focus);
            a.modified[by] = a.modified[by].saturating_add(1);
        }
    }
    fx.events.push(Event::DiceModified {
        ship: by_ship,
        source,
        roll,
        before: before.clone(),
        after: faces.clone(),
    });
    fx.ops.push(UndoOp::Dice {
        roll,
        before,
        after: faces,
    });
    record(state, attack_before, effects(), fx);
    CardDice::Applied
}

/// Zmiana bieżącego ataku przez zdolność karty (flaga, liczba kości): `f` na ataku, wpis
/// `UndoOp::Attack`, gdy coś się zmieniło.
pub(crate) fn card_attack(state: &mut GameState, fx: &mut Effects, f: impl FnOnce(&mut Attack)) {
    let before = state.attack.clone();
    if let Some(a) = state.attack.as_mut() {
        f(a);
    }
    if state.attack != before {
        record(state, before, effects(), fx);
    }
}

/// Flaga ataku z karty; `CancelAllResults` po zamrożeniu wyniku zeruje też wynik (obrażenia
/// rzutu obrażeń ataku liczy się z `Attack::result`).
pub(crate) fn add_flag(state: &mut GameState, flag: AttackFlag, fx: &mut Effects) {
    card_attack(state, fx, |a| {
        if !a.flags.contains(&flag) && a.flags.len() < crate::state::MAX_ATTACK_LIST {
            a.flags.push(flag);
        }
        if flag == AttackFlag::CancelAllResults
            && let Some(r) = a.result.as_mut()
        {
            (r.hits, r.crits, r.tokens) = (0, 0, None);
        }
    });
}

/// Zmiana liczby kości z karty statku `by_ship` (`side` 0 = atak, 1 = obrona). Obrońca w
/// zasięgu 0: wrogie efekty nie zmniejszają jego kości obrony (rules-notes p. 8).
pub(crate) fn add_dice(
    state: &mut GameState,
    by_ship: ObjectId,
    side: usize,
    n: i32,
    fx: &mut Effects,
) {
    let by = side_of(state, by_ship);
    let protect = state
        .attack
        .as_ref()
        .is_some_and(|a| a.range == 0 && side == 1 && by == 0 && n < 0);
    if protect || (side == 0 && n > 0 && state.attack.as_ref().is_some_and(primary_range_zero)) {
        return;
    }
    let extra = state.attack.as_ref().is_some_and(|a| {
        matches!(
            (side, a.step),
            (
                0,
                AttackStep::DefenderModifiesAttack | AttackStep::AttackerModifiesAttack
            ) | (
                1,
                AttackStep::AttackerModifiesDefense | AttackStep::DefenderModifiesDefense
            )
        )
    });
    let count = if extra && n > 0 {
        n.min(i32::from(extra_room(state, side))) as u8
    } else {
        0
    };
    card_attack(state, fx, |a| {
        if count > 0 {
            a.step = if side == 0 {
                // Już rozliczony deplete nie wraca. Killer ustawia flagę
                // po dodaniu kości, więc przy spóźnieniu zadziała po dorzucie.
                a.flags.retain(|f| *f != AttackFlag::DepleteAfterRoll);
                AttackStep::ExtraAttack(count)
            } else {
                AttackStep::ExtraDefense(count)
            };
        }
        let v = (i32::from(a.dice_mod[side]) + n).clamp(-6, 6);
        a.dice_mod[side] = i8::try_from(v).unwrap_or(0);
    });
}

/// Żeton wydany w trakcie ataku (koszt zdolności karty): zapis w `Attack::spent`.
pub(crate) fn note_spent(state: &mut GameState, ship: ObjectId, token: Token, fx: &mut Effects) {
    if state.attack.is_none() {
        return;
    }
    card_attack(state, fx, |a| {
        if a.spent.len() < crate::state::MAX_ATTACK_LIST {
            a.spent.push((ship, token));
        }
    });
}

/// Przerzut z karty (`RollSpec::ModReroll` ze źródłem `ModSource::Card`): przebieg gracza
/// `actor` czeka na przerzut tej zdolności (`Wait::Reroll`), kości z bieżącego okna, najwyżej
/// `max`, o wynikach z listy karty, jeszcze nieprzerzucane, modyfikacja dozwolona.
fn card_reroll_check(
    state: &GameState,
    actor: PlayerId,
    card: crate::signal::CardSlot,
    ability: u8,
    dice: &[u8],
) -> Result<(), ModDenied> {
    let (src, min, max, filter) =
        super::ability::reroll_wait(state, actor).ok_or(ModDenied::WrongStep)?;
    if src.card != card || src.ability != ability {
        return Err(ModDenied::WrongStep);
    }
    let (_, side, _, faces) = target_faces(state).ok_or(ModDenied::NoDice)?;
    may_modify_card(state, side, side_of(state, src.ship), Some(src))?;
    if dice.is_empty() {
        return Err(ModDenied::NoDice);
    }
    check_selection(dice, faces.len())?;
    if !fresh_roll(state)
        && selected_focus(&faces, dice) > focus_limit(state, side_of(state, src.ship))
    {
        return Err(ModDenied::Locked);
    }
    if !fresh_roll(state)
        && dice.len() > usize::from(reroll_limit(state, side, side_of(state, src.ship)))
    {
        return Err(ModDenied::Locked);
    }
    if dice.len() < usize::from(min) || dice.len() > usize::from(max) {
        return Err(ModDenied::BadDice);
    }
    let mask = state.attack.as_ref().map_or(0, |a| a.rerolled[side]);
    for &d in dice {
        if !fresh_roll(state) && d < 16 && mask & (1 << d) != 0 {
            return Err(ModDenied::AlreadyRerolled);
        }
        if !filter.is_empty() && !filter.contains(&faces[usize::from(d)]) {
            return Err(ModDenied::NoMatchingDie);
        }
    }
    Ok(())
}

/// Kości, które przerzut z karty może objąć teraz (do decyzji, czy krok `DiceReroll` czeka).
pub(crate) fn rerollable(state: &GameState, by_ship: ObjectId, filter: &[DieFace]) -> u8 {
    check_rerollable(state, by_ship, filter, None).unwrap_or_default()
}

/// Jak `rerollable`, ale z powodem odmowy przy próbie użycia karty.
pub(crate) fn check_rerollable(
    state: &GameState,
    by_ship: ObjectId,
    filter: &[DieFace],
    src: Option<super::ability::AbilityRef>,
) -> Result<u8, ModDenied> {
    let (_, side, _, faces) = target_faces(state).ok_or(ModDenied::NoDice)?;
    let by = side_of(state, by_ship);
    may_modify_card(state, side, by, src)?;
    if faces.is_empty() {
        return Err(ModDenied::NoDice);
    }
    let mask = state.attack.as_ref().map_or(0, |a| a.rerolled[side]);
    let mut budget = focus_limit(state, by);
    let limit = reroll_limit(state, side, by);
    let mut reason = ModDenied::NoMatchingDie;
    let mut n = 0u8;
    for (i, face) in faces.iter().enumerate() {
        if !filter.is_empty() && !filter.contains(face) {
            continue;
        }
        if i < 16 && mask & (1 << i) != 0 {
            if reason == ModDenied::NoMatchingDie {
                reason = ModDenied::AlreadyRerolled;
            }
            continue;
        }
        if limit == 0 || (*face == DieFace::Focus && budget == 0) {
            reason = ModDenied::Locked;
            continue;
        }
        if *face == DieFace::Focus {
            budget -= 1;
        }
        n += 1;
        if n == limit {
            break;
        }
    }
    (n > 0).then_some(n).ok_or(reason)
}

/// Atak zadeklarowany przez statek `ship` (krok P.13.3): zapis w `Ship::attacks_round` (cel,
/// broń, łuk, atak dodatkowy) w wpisie `Engage`.
pub(crate) fn record_attack(
    state: &mut GameState,
    ship: ObjectId,
    target: ObjectId,
    dice: &AttackDice,
    bonus: bool,
    fx: &mut Effects,
) {
    let arc = state.attack.as_ref().and_then(|a| a.arc.clone());
    let exhausted_turret = match super::ability::attack_grant(state, ship) {
        Some((
            _,
            super::ability::Wait::Attack {
                fresh: crate::ability::Fresh::ConsumeTurretArc,
                ..
            },
        )) => state
            .ship(ship)
            .and_then(|s| super::targeting::turret_sector(state, s, target, dice.arc)),
        _ => None,
    };
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    if s.attacks_round.len() >= crate::state::MAX_ATTACKS_ROUND {
        return;
    }
    let before = s.attacks_round.clone();
    s.attacks_round.push(crate::state::AttackRecord {
        target,
        weapon: dice.weapon,
        arc,
        bonus,
        exhausted_turret,
    });
    fx.ops.push(UndoOp::AttackHistory {
        ship,
        before,
        after: s.attacks_round.clone(),
    });
}

/// Koniec rundy (krok P.13.3): historia ataków statków zerowana (wpis `AttackHistory`).
pub(crate) fn clear_attack_history(state: &mut GameState, fx: &mut Effects) {
    for (&ship, s) in &mut state.ships {
        if s.attacks_round.is_empty() {
            continue;
        }
        let before = core::mem::take(&mut s.attacks_round);
        fx.ops.push(UndoOp::AttackHistory {
            ship,
            before,
            after: Vec::new(),
        });
    }
}
