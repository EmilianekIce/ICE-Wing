//! Momenty i chwile zdolności (krok P.13.1, P-D14 pkt 5-6): zapis momentów ze zdarzeń akcji,
//! zamykanie momentów następnym krokiem przebiegu gry, otwarte okna i fazy, limity użyć,
//! obowiązki `Must` w stałej kolejności.
//!
//! Pochodzenie: odpowiednik wyzwalaczy FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Abilities\TemplateAbilities\
//! Triggers\*.cs` (`AfterYouSpendToken`, `AfterManeuver`, `AfterYouPerformAction`,
//! `OnPhaseStart`...), `Tools\Triggers.cs` (kolejność obowiązków). Różnica: FlyCasual pyta
//! gracza od razu ("AskToUseAbility"); u nas zdarzenie zostaje momentem, który gracz może
//! wykorzystać kliknięciem karty, dopóki następny krok gry go nie zamknie (P-D14 pkt 5).
//!
//! Momenty zapisuje się ze zdarzeń akcji (`Event`), więc każde miejsce rdzenia, które daje
//! zdarzenie, daje też moment: odsłonięcie tarczy, manewr (`Moved` z manewrem; zablokowany nie
//! daje momentu), akcja, żeton zdobyty/wydany/zdjęty (wydanie = `Event::TokenSpent`, a jego
//! `TokenRemoved` nie jest osobnym momentem), koniec ataku i obrony, obrażenia.

use crate::ability::{AbilitySpec, Ev, Limit, Mode, PhaseAt, Step, Subject, Until, When, Window};
use crate::action::{AbilityDeny, Action, ActionError, Event, ShipAction};
use crate::geometry::{MoveKind, ObjectId};
use crate::squad::Difficulty;
use crate::state::{ActionKind, Counter, DamageKind, GameState, Phase, PlayerId, Token, UndoOp};

use super::super::damage::crit_active;
use super::super::tokens::{gain, gained, ionized};
use super::super::{
    Effects, RuleError, initiative::current_for_window, maneuver::printed_difficulty,
};
use super::eval::Env;
use super::{
    AbilityRef, MAX_MOMENTS, MAX_QUEUE, MAX_USED, Moment, MomentManeuver, RunCtx, Used, program,
    run, slots, spec, supported,
};

/// Akcja zamyka otwarte momenty (P-D14 pkt 5): następny krok przebiegu gry. Kroki wewnątrz
/// ataku ich nie zamykają.
pub fn closes_moments(state: &GameState, action: &Action) -> bool {
    super::super::activation::linked_action(state, action).is_none()
        && closes_with_rules(state, action, false)
}

pub(crate) fn closes_with_rules(state: &GameState, action: &Action, legacy: bool) -> bool {
    // Akcja odbiorcy jest częścią koordynacji. Jej zakończenie pozostawia
    // moment nadawcy dla efektów „after you coordinate”, np. Thrawna.
    // Dopiero kolejny krok gry zamyka oba okna jak przy GrantAction.
    if !legacy
        && let Action::PerformAction { ship, .. } | Action::UseCardAbility { ship, .. } = action
        && super::super::live::coordinated(state, *ship)
    {
        return false;
    }
    match action {
        Action::ResolveDevice { .. } => state.devices.between_devices(),
        // Akcja z uprawnienia przebiegu (`GrantAction`) momentów nie zamyka (P-D14 pkt 5).
        Action::PerformAction { ship, action, .. } => {
            super::grant_for(state, *ship, Some(action.kind().into())).is_none()
        }
        Action::ExecuteActionMove { ship, action_move } => {
            super::grant_for(state, *ship, crate::squad::BarKind::from_move(*action_move)).is_none()
        }
        // Krok P.13.3: atak dodatkowy z uprawnienia przebiegu momentów nie zamyka.
        Action::Engage { ship, .. } | Action::EngageObstructed { ship, .. } => {
            super::run::attack_grant(state, *ship).is_none()
        }
        Action::Dock { .. }
        | Action::Deploy { .. }
        | Action::Abandon { .. }
        | Action::RelocateProbe { .. }
        | Action::DialReveal { .. }
        | Action::ExecuteManeuver { .. }
        | Action::ExecuteTallon { .. }
        | Action::ExecuteManeuverAs { .. }
        | Action::Scramble { .. }
        | Action::Transmit { .. }
        | Action::Tow { .. }
        | Action::Jettison { .. }
        | Action::SkipAction { .. }
        | Action::Pass { .. }
        | Action::RollCommit {
            spec:
                crate::state::RollSpec::ProtonShot { .. } | crate::state::RollSpec::MissionStrike { .. },
            ..
        }
        | Action::NextPhase
        | Action::SetPhase { .. } => true,
        // Zdolność "Action:" to akcja statku.
        Action::UseCardAbility {
            ship,
            card,
            ability,
        } => {
            spec(
                state,
                AbilityRef {
                    ship: *ship,
                    card: *card,
                    ability: *ability,
                },
            )
            .is_some_and(|a| matches!(a.when, When::Action(_)))
                && !run::granted_card_action(state, action)
        }
        _ => false,
    }
}

/// Zamknięcie momentów (i "początku fazy").
pub(crate) fn close(state: &mut GameState) {
    state.abilities.moments.clear();
    state.abilities.phase_start = false;
}

/// Moment z jednego zdarzenia.
fn moment_of(state: &GameState, ev: &Event) -> Vec<(Ev, ObjectId, Option<ObjectId>, Extra)> {
    let mut out = Vec::new();
    match ev {
        Event::DiceRolled { roll, .. } | Event::DiceRerolled { of: roll, .. } => {
            if let Some(a) = state.attack.as_ref() {
                let roller = if a.attack_roll == Some(*roll) {
                    Some((a.attacker, a.defender))
                } else if a.defense_roll == Some(*roll) {
                    Some((a.defender, a.attacker))
                } else {
                    None
                };
                if let Some((id, other)) = roller {
                    let kind = if let Event::DiceRerolled { owner, .. } = ev {
                        if Some(*owner) != state.unit_owner(id) {
                            return out;
                        }
                        Ev::CombatReroll
                    } else {
                        Ev::CombatRoll
                    };
                    out.push((kind, id, Some(other), Extra::None));
                }
            }
        }
        Event::DeployedFrom {
            ship,
            carrier,
            success: true,
            ..
        } if state.ship(*ship).is_some() => {
            out.push((Ev::Deployed, *ship, Some(*carrier), Extra::None));
        }
        Event::DevicePlaced {
            ship,
            device,
            launch,
        } if device.kind.is_device() && !device.kind.is_buoy() => {
            out.push((Ev::DeviceDropped, *ship, None, Extra::Device(device.id)));
            if !launch {
                out.push((Ev::DeviceDroppedOnly, *ship, None, Extra::Device(device.id)));
            }
        }
        Event::DamageRepaired {
            ship,
            card,
            kind,
            discarded,
        } => {
            if !discarded && kind.is_some_and(|k| !k.is_pilot()) {
                out.push((
                    Ev::FaceupShipRepaired,
                    *ship,
                    None,
                    Extra::Count(None, u16::from(*card)),
                ));
            }
            // Stare zapisy bez tej zdolności muszą zachować numerację momentów.
            if state.ships.values().any(|s| {
                super::iter_slots(s)
                    .filter_map(|slot| program(state, s, slot))
                    .flat_map(|p| &p.abilities)
                    .any(|a| matches!(a.when, When::Event(Ev::DamageRepaired, _)))
            }) {
                out.push((Ev::DamageRepaired, *ship, None, Extra::None));
            }
        }
        Event::DeviceDetonated { device } => {
            for (&id, s) in &state.ships {
                if device.nearby_explosive(s) {
                    out.push((Ev::NearbyDetonation, id, None, Extra::Device(device.id)));
                }
            }
        }
        Event::BombEffect { ship, owner } => {
            out.push((Ev::Detonated, *ship, None, Extra::Bomb(*owner)));
        }
        Event::Decloaked { ship } => out.push((Ev::Decloaked, *ship, None, Extra::None)),
        Event::SecretRevealedAtEnd { ship } => {
            out.push((Ev::SecretRevealedAtEnd, *ship, None, Extra::None));
        }
        Event::DialRevealed { ship, maneuver } => {
            let difficulty = state
                .ship(*ship)
                .map_or(crate::squad::Difficulty::White, |s| {
                    printed_difficulty(s, *maneuver)
                });
            out.push((
                Ev::DialRevealed,
                *ship,
                None,
                Extra::Maneuver(MomentManeuver {
                    maneuver: *maneuver,
                    difficulty,
                    full: false,
                }),
            ));
        }
        Event::Moved {
            ship,
            kind,
            maneuver: Some(run),
            touched,
            bumped,
            ..
        } if *kind != MoveKind::Blocked => {
            let m = MomentManeuver {
                maneuver: run.maneuver,
                difficulty: run.difficulty,
                full: *kind == MoveKind::Full,
            };
            out.push((Ev::ManeuverExecuted, *ship, None, Extra::Maneuver(m)));
            if state.phase != Phase::Setup && state.ship(*ship).is_some() {
                if !touched.is_empty() {
                    out.push((Ev::ObstacleHit, *ship, None, Extra::Maneuver(m)));
                }
                for &other in bumped {
                    out.push((Ev::Overlapped, *ship, Some(other), Extra::Maneuver(m)));
                    out.push((Ev::Bumped, other, Some(*ship), Extra::Maneuver(m)));
                }
            }
        }
        Event::CacheAction {
            ship,
            transmitted,
            success: true,
            ..
        } => out.push((
            Ev::ActionPerformed,
            *ship,
            None,
            Extra::Action(
                if *transmitted {
                    ActionKind::Transmit
                } else {
                    ActionKind::Tow
                },
                Difficulty::White,
            ),
        )),
        Event::Scrambled { ship, .. } => out.push((
            Ev::ActionPerformed,
            *ship,
            None,
            Extra::Action(ActionKind::Scramble, Difficulty::White),
        )),
        Event::ActionFailed {
            ship,
            action,
            difficulty,
        } => out.push((
            Ev::ActionFailed,
            *ship,
            None,
            Extra::Action(action.kind(), *difficulty),
        )),
        Event::ScrambleFailed { ship }
        | Event::CacheAction {
            ship,
            success: false,
            ..
        } => {
            out.push((Ev::ActionFailed, *ship, None, Extra::None));
        }
        Event::ActionPerformed {
            ship,
            action,
            difficulty,
        } => out.push((
            Ev::ActionPerformed,
            *ship,
            action.target().filter(|id| state.ship(*id).is_some()),
            Extra::Action(action.kind(), *difficulty),
        )),
        Event::AbilityStarted {
            ship,
            card,
            ability,
            action: Some(d),
            ..
        } => out.push((
            Ev::ActionPerformed,
            *ship,
            None,
            Extra::Action(
                ActionKind::Card {
                    card: *card,
                    ability: *ability,
                },
                *d,
            ),
        )),
        Event::ManeuverSkipped { ship } => {
            out.push((Ev::ManeuverSkipped, *ship, None, Extra::None));
        }
        Event::ObstacleToken { ship, token } => {
            out.push((Ev::ObstacleToken, *ship, None, Extra::Token(*token)));
        }
        Event::TokenAdded { ship, token, .. } => {
            out.push((Ev::TokenGained, *ship, None, Extra::Token(*token)));
        }
        Event::TokenSpent { ship, token } => {
            out.push((Ev::TokenSpent, *ship, None, Extra::Token(*token)));
        }
        Event::ForceSpent { ship, count } => {
            out.push((Ev::ForceSpent, *ship, None, Extra::Count(None, *count)));
        }
        Event::TokenRemoved { ship, token, .. } => {
            out.push((Ev::TokenRemoved, *ship, None, Extra::Token(*token)));
        }
        Event::TokensCleared { ship, tokens } => {
            // Jeden moment na rodzaj, niezależnie od liczby kopii żetonu.
            for &(token, count) in tokens {
                out.push((
                    Ev::TokenCleared,
                    *ship,
                    None,
                    Extra::Count(Some(token), count),
                ));
            }
        }
        Event::AttackFinished {
            attacker, defender, ..
        } => {
            out.push((Ev::AttackEnd, *attacker, Some(*defender), Extra::None));
            out.push((Ev::Defended, *defender, Some(*attacker), Extra::None));
        }
        Event::FacedownDealt { ship } => {
            out.push((Ev::DamageCardDealt, *ship, None, Extra::Faceup(false)));
        }
        Event::FaceupDealt { ship, .. } => {
            out.push((Ev::DamageCardDealt, *ship, None, Extra::Faceup(true)));
        }
        Event::CounterChanged {
            ship,
            counter: Counter::Shields,
            from,
            to,
        } if from > to => out.push((Ev::ShieldLost, *ship, None, Extra::Count(None, from - to))),
        Event::DamageSuffered {
            ship,
            cards,
            shields_lost,
            hits,
            crits,
            replaced,
            ..
        } => {
            // Direct Hit i Fuel Leak dokładają obrażenia w tej samej kolejce.
            // Przy pełnej liście kart pozostaje co najmniej wartość rzutu.
            let count = shields_lost
                .saturating_add(cards.len() as u16)
                .max(u16::from(*hits) + u16::from(*crits))
                .saturating_sub(u16::from(*replaced));
            if count > 0 {
                out.push((Ev::DamageSuffered, *ship, None, Extra::Count(None, count)));
            }
            for _ in 0..crits.saturating_sub(*replaced) {
                out.push((Ev::CriticalDamageSuffered, *ship, None, Extra::None));
            }
            // Krok P.13.2: karta uszkodzeń rozdana (moment na zdarzenie; `faceup` z kart).
            if !cards.is_empty() {
                out.push((
                    Ev::DamageCardDealt,
                    *ship,
                    None,
                    Extra::Faceup(cards.iter().any(|c| c.faceup)),
                ));
            }
        }
        // Krok P.13.2: koordynacja i zagłuszenie (akcja albo skutek akcji z karty), namierzenie
        // (każde zdobyte namierzenie).
        Event::ActionEffect { ship, action } => match action {
            ShipAction::Coordinate { target } => {
                out.push((Ev::Coordinated, *ship, Some(*target), Extra::None));
            }
            ShipAction::Jam { target } => {
                out.push((Ev::Jammed, *ship, Some(*target), Extra::None));
            }
            _ => {}
        },
        // Krok P.13.3: atak zadeklarowany (otwarty przez `Engage`).
        Event::Engaged {
            ship,
            target,
            dice: Some(_),
        } if state.attack.as_ref().is_some_and(|a| a.attacker == *ship) => {
            out.push((Ev::AttackDeclared, *ship, Some(*target), Extra::None));
        }
        // Krok P.13.3: trafienie albo pudło przy zamrożeniu wyniku ("Apply damage" obrońcy,
        // `RollCommit(Damage)`), przed zadaniem obrażeń.
        Event::RollCommitted {
            spec: crate::state::RollSpec::Damage { ship, .. },
            ..
        } => {
            if let Some(a) = state.attack.as_ref()
                && a.step == crate::state::AttackStep::Damage
                && a.defender == *ship
            {
                let ev = if a.result.is_some_and(|r| r.hit) {
                    Ev::AttackHit
                } else {
                    Ev::AttackMissed
                };
                out.push((ev, a.attacker, Some(a.defender), Extra::None));
            }
        }
        _ => {}
    }
    if let Event::ActionPerformed {
        ship,
        action: ShipAction::Reposition(mv),
        difficulty: Difficulty::Red,
    }
    | Event::ActionFailed {
        ship,
        action: ShipAction::Reposition(mv),
        difficulty: Difficulty::Red,
    } = ev
        && super::steps_move::red_turn(state, *ship, *mv)
    {
        out.push((Ev::RedTurnTemplate, *ship, None, Extra::None));
    }
    if let Event::ActionPerformed {
        ship,
        action: action @ ShipAction::Reposition(_),
        difficulty,
    } = ev
    {
        out.push((
            Ev::Repositioned,
            *ship,
            None,
            Extra::Action(action.kind(), *difficulty),
        ));
    }
    if let Event::CardMove {
        ship,
        action,
        source,
    } = ev
    {
        out.push((
            Ev::Repositioned,
            *ship,
            None,
            Extra::Action(action.kind(), Difficulty::White),
        ));
        if *source == crate::signal::CardSlot::ShipAbility {
            out.push((
                Ev::ShipAbilityMove,
                *ship,
                None,
                Extra::Action(action.kind(), Difficulty::White),
            ));
        }
    }
    // Akcja koordynacji i zagłuszenia daje też moment `Coordinated`/`Jammed`.
    if let Event::ActionPerformed { ship, action, .. } = ev {
        match action {
            ShipAction::Coordinate { target } => {
                out.push((Ev::Coordinated, *ship, Some(*target), Extra::None));
            }
            ShipAction::Jam { target } => out.push((Ev::Jammed, *ship, Some(*target), Extra::None)),
            _ => {}
        }
    }
    if let Event::TokenAdded {
        ship,
        token: Token::Lock { target },
        ..
    } = ev
    {
        // Other jest odwołaniem do statku. Namierzenie żetonu to również
        // LockAcquired, lecz nie wolno potraktować znacznika jak statku.
        let other = state.ship(*target).map(|_| *target);
        out.push((Ev::LockAcquired, *ship, other, Extra::None));
    }
    out
}

enum Extra {
    Device(ObjectId),
    Bomb(PlayerId),
    None,
    Token(Token),
    Count(Option<Token>, u16),
    Maneuver(MomentManeuver),
    Action(ActionKind, Difficulty),
    Faceup(bool),
}

impl Moment {
    fn new(id: u32, ev: Ev, subject: ObjectId, other: Option<ObjectId>) -> Self {
        Self {
            id,
            ev,
            subject,
            other,
            token: None,
            event_count: 0,
            maneuver: None,
            action: None,
            used: Vec::new(),
            faceup: false,
            fight: None,
            dealt: false,
            device: None,
            bomb_owner: None,
            destroyed: None,
            destroyed_for: Vec::new(),
            in_action_step: false,
            acted_stressed: false,
            pilot_damage: false,
            deployed: false,
            crossed_obstacle: false,
            passed_obstacle: false,
            carrier_locks: Vec::new(),
            crossed: Vec::new(),
        }
    }

    fn record(mut self, state: &mut GameState) {
        // Po zdjęciu modelu nie da się ustalić strony ani zmierzyć zasięgu.
        // Pozostałe warunki i koszty May sprawdzamy po kliknięciu karty.
        if self.destroyed == Some(self.subject) {
            each_ability(state, Mode::May, |src, owner, a| {
                if let When::Event(ev, subject) = &a.when
                    && *ev == self.ev
                    && subject_ok(state, src, owner, subject, &self)
                {
                    self.destroyed_for.push(src);
                }
            });
        }
        state.abilities.next_moment = self.id.wrapping_add(1);
        if state.abilities.moments.len() >= MAX_MOMENTS {
            state.abilities.moments.remove(0);
        }
        state.abilities.moments.push(self);
    }
}

/// Same otrzymane karty, bez strat osłon.
fn dealt_cards(events: &[Event], defender: ObjectId) -> u16 {
    events
        .iter()
        .filter_map(|event| match event {
            Event::DamageSuffered { ship, cards, .. } if *ship == defender => {
                Some(u16::try_from(cards.len()).unwrap_or(u16::MAX))
            }
            _ => None,
        })
        .fold(0, u16::saturating_add)
}

/// Liczymy jednostki obrażeń, łącznie z tymi przyjętymi na osłony. Samo
/// wydanie osłony lub przydzielenie zakrytej karty nie jest obrażeniem.
fn suffered(events: &[Event], defender: ObjectId) -> u16 {
    events
        .iter()
        .filter_map(|e| match e {
            Event::DamageSuffered {
                ship,
                cards,
                shields_lost,
                hits,
                crits,
                replaced,
                ..
            } if *ship == defender => Some(
                shields_lost
                    .saturating_add(cards.len() as u16)
                    .max(u16::from(*hits) + u16::from(*crits))
                    .saturating_sub(u16::from(*replaced)),
            ),
            _ => None,
        })
        .fold(0, u16::saturating_add)
}

/// Zapisuje momenty ze zdarzeń; zwraca numery nowych momentów. `fight_before` = atak sprzed
/// akcji (fakty ataku zakończonego tą akcją dla `AttackEnd`/`Defended`).
pub(crate) fn record(
    state: &mut GameState,
    events: &[Event],
    fight_before: Option<&crate::state::Attack>,
    action_step: Option<ObjectId>,
    stressed: &[ObjectId],
) -> Vec<u32> {
    // Wydanie żetonu: jego `TokenRemoved` nie jest osobnym momentem zdjęcia.
    let mut spent: Vec<(ObjectId, Token)> = events
        .iter()
        .filter_map(|e| match e {
            Event::TokenSpent { ship, token } => Some((*ship, *token)),
            _ => None,
        })
        .collect();
    // Obrońca dostał odkrytą kartę uszkodzeń w tej samej akcji co koniec ataku.
    let faceup_to: Vec<ObjectId> = events
        .iter()
        .filter_map(|e| match e {
            Event::DamageSuffered { ship, cards, .. } if cards.iter().any(|c| c.faceup) => {
                Some(*ship)
            }
            _ => None,
        })
        .collect();
    // Krok P.13.3: obrońca dostał jakąkolwiek kartę uszkodzeń w tej akcji.
    let dealt_to: Vec<ObjectId> = events
        .iter()
        .filter_map(|e| match e {
            Event::DamageSuffered { ship, cards, .. } if !cards.is_empty() => Some(*ship),
            _ => None,
        })
        .collect();
    let mut ids = Vec::new();
    for e in events {
        if let Event::DamageRepaired {
            ship,
            card,
            discarded: true,
            ..
        } = e
        {
            // Drugie naprawienie dotyczy dokładnie tej karty, również
            // gdy równocześnie odrzucono inną kartę o mniejszym indeksie.
            for m in &mut state.abilities.moments {
                if m.ev == Ev::FaceupShipRepaired && m.subject == *ship && m.event_count != u16::MAX
                {
                    if m.event_count == u16::from(*card) {
                        m.event_count = u16::MAX;
                    } else if m.event_count > u16::from(*card) {
                        m.event_count -= 1;
                    }
                }
            }
        }
        if let Event::TokenRemoved { ship, token, .. } = e {
            // Zdobyty żeton zużyty albo zdjęty (zagłuszenie, wydanie, `ResolveJam`): moment jego
            // zdobycia się zamyka (recenzja P.13.2: `ReplaceEvent` nie może cofnąć żetonu,
            // którego już nie ma).
            if let Some(i) = state.abilities.moments.iter().rposition(|m| {
                m.ev == Ev::TokenGained && m.subject == *ship && m.token == Some(*token)
            }) {
                state.abilities.moments.remove(i);
            }
            if let Some(i) = spent.iter().position(|k| *k == (*ship, *token)) {
                spent.remove(i);
                continue;
            }
        }
        let mut moments = moment_of(state, e);
        // Przy JAM-2 i JAM-3 po zielonym żetonie znika ostatni Jam. Odtwórz
        // stan w chwili zdjęcia z kolejności zmian, także przy kilku Jam.
        if let Event::TokenRemoved { ship, token, .. } = e
            && super::super::tokens::color(*token) == super::super::tokens::TokenColor::Green
        {
            let mut count = state
                .ship(*ship)
                .map_or(0, |s| i32::from(s.token_count(Token::Jam)));
            for later in events.iter().rev().take_while(|v| !std::ptr::eq(*v, e)) {
                match later {
                    Event::TokenRemoved {
                        ship: id,
                        token: Token::Jam,
                        ..
                    } if id == ship => count += 1,
                    Event::TokenAdded {
                        ship: id,
                        token: Token::Jam,
                        ..
                    } if id == ship => count -= 1,
                    _ => {}
                }
            }
            if count > 0 {
                moments.push((Ev::JammedGreenRemoved, *ship, None, Extra::Token(*token)));
            }
        }
        for (ev, subject, other, extra) in moments {
            let id = state.abilities.next_moment;
            let mut m = Moment::new(id, ev, subject, other);
            if let Event::AttackFinished {
                attacker, defender, ..
            } = e
            {
                m.faceup = faceup_to.contains(defender);
                m.pilot_damage = events.iter().any(|e| {
                    matches!(e, Event::DamageSuffered { ship, cards, .. } if ship == defender
                        && cards.iter().any(|c| c.faceup && c.kind.is_some_and(|k| k.is_pilot())))
                });
                m.dealt = dealt_to.contains(defender);
                if state.ship(*defender).is_some_and(super::super::destroyed) {
                    m.destroyed = Some(*defender);
                }
                m.fight = fight_before
                    .filter(|a| a.attacker == *attacker && a.defender == *defender)
                    .cloned()
                    .map(Box::new);
                if ev == Ev::AttackEnd {
                    m.event_count = dealt_cards(events, *defender)
                        .saturating_add(m.fight.as_ref().map_or(0, |a| a.damage_cards_dealt));
                    m.dealt |= m.event_count > 0;
                }
                if ev == Ev::Defended {
                    m.event_count = suffered(events, *defender)
                        .saturating_add(m.fight.as_ref().map_or(0, |a| a.suffered));
                }
            }
            if matches!(
                ev,
                Ev::AttackDeclared
                    | Ev::AttackHit
                    | Ev::AttackMissed
                    | Ev::CombatRoll
                    | Ev::CombatReroll
            ) {
                m.fight = state.attack.clone().map(Box::new);
            }
            // Jostero sprawdza rolę poszkodowanego w chwili obrażeń. Gdy
            // odsłonięcie rzutu zakończyło atak, w stanie nie ma już obrońcy.
            if ev == Ev::DamageSuffered {
                m.fight = fight_before
                    .or(state.attack.as_ref())
                    .cloned()
                    .map(Box::new);
            }
            match extra {
                Extra::None => {}
                Extra::Device(id) => m.device = Some(id),
                Extra::Bomb(p) => m.bomb_owner = Some(p),
                Extra::Faceup(f) => m.faceup = f,
                Extra::Token(t) => m.token = Some(t),
                Extra::Count(token, count) => {
                    m.token = token;
                    m.event_count = count;
                }
                Extra::Maneuver(x) => {
                    if ev == Ev::ManeuverExecuted {
                        m.event_count = u16::from(x.maneuver.speed);
                    }
                    m.maneuver = Some(x);
                }
                Extra::Action(k, d) => {
                    m.action = Some((k, d));
                    // Hux i Battle Meditation rozliczają pierwszego odbiorcę
                    // w grupie, nawet gdy nie wybrano żadnych dodatkowych.
                    if k == ActionKind::Coordinate
                        && ev == Ev::ActionPerformed
                        && let Some(f) = state.abilities.runs.iter().rev().find(|f| {
                            f.src.ship == subject
                                && f.ctx.granted_target == other
                                && f.steps
                                    .iter()
                                    .any(|s| matches!(s, crate::ability::Step::CoordinateGroup(_)))
                        })
                    {
                        m.used.push(f.src);
                    }
                    // Obiekt wskazany przy akcji musi przetrwać zmianę namierzenia,
                    // nawet jeśli nim była przeszkoda albo urządzenie.
                    if let Event::ActionPerformed {
                        action: ShipAction::Lock { target },
                        ..
                    } = e
                    {
                        m.token = Some(Token::Lock { target: *target });
                    }
                    m.in_action_step = action_step == Some(subject);
                    m.acted_stressed = stressed.contains(&subject);
                    // SLAM ma osobny moment po manewrze oraz po akcji.
                    // Advanced SLAM i Kineso Switch sprawdzają oba fakty naraz.
                    if k == ActionKind::Slam {
                        m.maneuver = events.iter().find_map(|e| match e {
                            Event::Moved {
                                ship,
                                kind,
                                maneuver: Some(run),
                                ..
                            } if *ship == subject => Some(MomentManeuver {
                                maneuver: run.maneuver,
                                difficulty: run.difficulty,
                                full: *kind == MoveKind::Full,
                            }),
                            _ => None,
                        });
                    }
                }
            }
            // W zdarzeniach po dopalaczu ActionPerformed poprzedza Moved.
            if matches!(ev, Ev::ManeuverExecuted | Ev::ActionPerformed)
                && let Some(crossed) = events.iter().find_map(|e| match e {
                    Event::Moved { ship, crossed, .. } if *ship == subject => Some(crossed),
                    _ => None,
                })
            {
                m.crossed.clone_from(crossed);
            }
            if ev == Ev::Repositioned
                && let Event::ActionPerformed {
                    action: ShipAction::Reposition(mv),
                    ..
                }
                | Event::CardMove {
                    action: ShipAction::Reposition(mv),
                    ..
                } = e
                && let Some(s) = state.ship(subject)
                && let Some((from, to)) = events.iter().find_map(|e| match e {
                    Event::Moved {
                        ship,
                        from,
                        to,
                        kind: MoveKind::Full,
                        ..
                    } if *ship == subject => Some((*from, *to)),
                    _ => None,
                })
                && let Ok(Some(path)) = crate::geometry::template_shape(from, *mv, s.size)
            {
                for (id, shape) in super::super::obstacle::shapes(state) {
                    if shape.overlaps(&path) {
                        m.crossed_obstacle = true;
                        if !super::super::obstacle::at_zero_of(state, to, s.size, id) {
                            m.passed_obstacle = true;
                        }
                    }
                }
            }
            if ev == Ev::Deployed
                && let Some(carrier) = other.and_then(|id| state.ship(id))
            {
                m.carrier_locks = carrier
                    .tokens
                    .keys()
                    .filter_map(|t| match t {
                        Token::Lock { target } => Some(*target),
                        _ => None,
                    })
                    .collect();
            }
            if ev == Ev::ManeuverExecuted
                && let Event::Moved {
                    ship,
                    from,
                    kind: MoveKind::Full,
                    maneuver: Some(run),
                    ..
                } = e
                && let Some(s) = state.ship(*ship)
            {
                m.deployed = events
                    .iter()
                    .any(|e| matches!(e,Event::DeployedFrom{ship:id,success:true,..} if id==ship));
                m.crossed_obstacle = crate::geometry::template_shape(*from, run.maneuver, s.size)
                    .ok()
                    .flatten()
                    .is_some_and(|path| {
                        super::super::obstacle::shapes(state)
                            .any(|(_, shape)| shape.overlaps(&path))
                    });
            }
            m.record(state);
            ids.push(id);
        }
    }
    ids
}

/// Kontekst przebiegu z momentu.
fn ctx_of(m: &Moment) -> RunCtx {
    RunCtx {
        device: m.device,
        bomb_owner: m.bomb_owner,
        destroyed: m.destroyed,
        ev: Some(m.subject),
        ev_other: m.other,
        ev_token: m.token,
        event_count: m.event_count,
        maneuver: m.maneuver,
        action: m.action,
        moment: Some(m.id),
        faceup: m.faceup,
        attack: match (m.ev, m.other) {
            (Ev::AttackEnd | Ev::AttackDeclared | Ev::AttackHit | Ev::AttackMissed, Some(d)) => {
                Some((m.subject, d))
            }
            (Ev::Defended, Some(a)) => Some((a, m.subject)),
            (Ev::DamageSuffered, _) => m.fight.as_ref().map(|a| (a.attacker, a.defender)),
            _ => None,
        },
        fight: m.fight.clone(),
        dealt: m.dealt,
        ..RunCtx::default()
    }
}

/// Czyje zdarzenie (`Subject`) względem karty `src`.
fn subject_ok(
    state: &GameState,
    src: AbilityRef,
    owner: PlayerId,
    s: &Subject,
    m: &Moment,
) -> bool {
    if *s == Subject::This {
        return m.subject == src.ship;
    }
    matches_subject(
        &Env {
            st: state,
            src,
            owner,
            ctx: &ctx_of(m),
        },
        s,
        m.subject,
    )
}

pub(super) fn matches_subject(env: &Env, s: &Subject, id: ObjectId) -> bool {
    let (set, side) = match s {
        Subject::This => return id == env.src.ship,
        Subject::Friendly(set) => (set, Some(true)),
        Subject::Enemy(set) => (set, Some(false)),
        Subject::Any(set) => (set, None),
    };
    let Some(ship) = env.st.ship(id) else {
        return false;
    };
    if side.is_some_and(|f| {
        if f {
            !super::hooks::friendly(env.st, env.src.ship, id)
        } else {
            ship.owner == env.owner
        }
    }) {
        return false;
    }
    super::set_ok(set) && env.why_not(set, id).is_none()
}

fn owner_of(state: &GameState, src: AbilityRef) -> Option<PlayerId> {
    state.ship(src.ship).map(|s| s.owner)
}

/// Okno z bieżącego kroku gry dla statku zdolności. Okna ataku (krok P.13.3, decyzja P.13.3
/// wg 12b-1): przed rzutem kośćmi ataku / obrony dla kart wszystkich statków, dopóki rzut nie
/// został wysłany; okna modyfikacji kości tylko dla gracza, którego jest okno (zdolności na
/// kościach przeciwnika działają w oknie strony, która wg RR modyfikuje te kości). Rzut kośćmi
/// w toku zamyka każde okno ataku do ujawnienia.
pub(crate) fn window_open(state: &GameState, ship: ObjectId, w: Window) -> bool {
    use crate::state::AttackStep as S;
    let Some(s) = state.ship(ship) else {
        return false;
    };
    if w == Window::StartingDamage {
        return state.abilities.runs.last().is_some_and(
            |p| matches!(p.wait,Some((_,super::Wait::StartingDamage{ship:id})) if id==ship),
        );
    }
    if w == Window::AfterActivate {
        return super::super::activation::can_finish(state, ship);
    }
    if w == Window::BeforeDrop {
        return state.phase == Phase::System
            || super::super::devices::equipment::special_drop(state, ship);
    }
    if w == Window::BeforeDetonation {
        return super::super::devices::equipment::before_detonation(state, ship);
    }
    if w == Window::SelectExposure {
        // Kliknięcie karty zamiast ręcznego Expose Damage albo podczas
        // obowiązku odkrycia karty tego statku.
        return s.damage.iter().any(|c| !c.faceup)
            && super::super::damage_roll_pending(state).is_none();
    }
    if let Window::ReplaceAction(kind) = w {
        let own_step = state.phase == Phase::Activation
            && super::super::activation::open(state, ship)
            && super::super::actions::has_action(state, ship, kind);
        let allowed = super::grant_for(state, ship, Some(kind.into())).is_some();
        return (own_step || allowed)
            && (kind != ActionKind::Slam || super::super::activation::can_slam(state, ship))
            && !s.actions.contains(&kind)
            && super::super::actions::check_grant(state, ship, Some(kind.into())).is_ok();
    }
    if let Some(a) = state.attack.as_ref() {
        if super::super::dice_roll_pending(state).is_some() {
            return false;
        }
        let mine = super::super::step_player(state) == Some(s.owner);
        return match w {
            Window::BeforeNeutralize => mine && a.step.before_neutralize(),
            Window::Neutralize => {
                mine && matches!(
                    a.step,
                    S::DefenderBeforeNeutralize | S::DefenderNeutralizing
                )
            }
            Window::AfterNeutralize => mine && a.step.after_neutralize(),
            Window::BeforeAttackRoll => a.step == S::RollAttack && a.attack_roll.is_none(),
            Window::BeforeDefenseRoll => a.step == S::RollDefense && a.defense_roll.is_none(),
            Window::AttackerChoice => a.step == S::AttackerModifiesAttack,
            Window::ModifyAttackDice => {
                mine && matches!(
                    a.step,
                    S::DefenderModifiesAttack | S::AttackerModifiesAttack
                )
            }
            Window::ModifyDefenseDice => {
                mine && matches!(
                    a.step,
                    S::AttackerModifiesDefense | S::DefenderModifiesDefense
                )
            }
            _ => false,
        };
    }
    match w {
        Window::BeforeActivate => {
            state.phase == Phase::Activation
                && !s.activated
                && state.dials.get(&ship).is_none_or(|d| d.revealed.is_none())
                && current_for_window(state, ship)
        }
        Window::DeclareAttack => {
            super::attack_grant(state, ship).is_some()
                || window_open(state, ship, Window::BeforeEngage)
        }
        Window::BeforeEngage => {
            state.phase == Phase::Engagement && !s.engaged && current_for_window(state, ship)
        }
        // Krok P.13.3: krok walki inicjatywy `n` trwa od chwili, gdy zaatakowały (albo
        // spasowały) wszystkie statki o wyższej inicjatywie, do pierwszego ataku statku o
        // niższej (także gdy żaden statek nie ma inicjatywy `n`, np. "at initiative 0").
        Window::AtInitiative(n) => {
            state.phase == Phase::Engagement
                && crate::rules::queue(state)
                    .iter()
                    .all(|q| (q.initiative <= n || q.done) && (q.initiative >= n || !q.done))
        }
        _ => false,
    }
}

/// Okno ataku (krok P.13.3): `PerMoment` = raz na atak.
fn attack_window(w: &When) -> bool {
    matches!(
        w,
        When::Window(
            Window::BeforeAttackRoll
                | Window::ModifyAttackDice
                | Window::AttackerChoice
                | Window::BeforeDefenseRoll
                | Window::ModifyDefenseDice
                | Window::BeforeNeutralize
                | Window::Neutralize
                | Window::AfterNeutralize
        )
    )
}

/// Faza otwarta dla chwili `at`.
pub(crate) fn phase_open(state: &GameState, p: Phase, at: PhaseAt) -> bool {
    state.phase == p
        && match at {
            PhaseAt::Start => state.abilities.phase_start,
            PhaseAt::During => true,
            PhaseAt::End => super::super::can_advance(state).is_ok(),
        }
}

/// Chwila zdolności `May` otwarta teraz: kontekst (z momentem przy zdarzeniu) albo powód
/// odmowy. Przy zdarzeniu bierze najstarszy otwarty moment, który pasuje, nie był użyty przez
/// tę zdolność i spełnia warunek.
pub(crate) fn open_ctx(
    state: &GameState,
    src: AbilityRef,
    a: &AbilitySpec,
) -> Result<RunCtx, ActionError> {
    open_for(state, src, a, None)
}

/// Wiele statków może równocześnie odczuć skutki tej samej bomby.
/// Po kliknięciu karty gracz może wybrać zdarzenie wskazując statek.
pub(super) fn open_for(
    state: &GameState,
    src: AbilityRef,
    a: &AbilitySpec,
    target: Option<ObjectId>,
) -> Result<RunCtx, ActionError> {
    let not_now = ActionError::AbilityDenied {
        reason: AbilityDeny::NotNow,
    };
    let owner = owner_of(state, src).ok_or(ActionError::UnknownObject(src.ship))?;
    let open = match &a.when {
        When::Action(_) => true,
        When::Setup => state.phase == Phase::Setup,
        When::Window(w @ (Window::ObstacleReview | Window::BeforeDifficulty)) => {
            let Some(frame) = state.abilities.runs.last() else {
                return Err(not_now);
            };
            if !matches!(frame.wait, Some((who, super::Wait::MoveReview { ship, obstacle }))
                    if who==owner && ship==src.ship && obstacle.is_some()==(*w==Window::ObstacleReview))
            {
                return Err(not_now);
            }
            return Ok(frame.ctx.clone());
        }
        When::Window(Window::AfterAbilityRoll) => {
            let Some(frame) = state.abilities.runs.last() else {
                return Err(not_now);
            };
            if !matches!(frame.wait, Some((who, super::Wait::DiceReview { ship, .. }))
                if who == owner && ship == src.ship)
            {
                return Err(not_now);
            }
            let mut rolled = frame.ctx.rolled.clone();
            // Lando może przerzucać tylko nieprzerzucone puste wyniki.
            // U Hana ponowne rzucenie wszystkimi kośćmi to osobny efekt.
            if let Some((
                _,
                super::Wait::DiceReview {
                    rerolled: Some(i), ..
                },
            )) = frame.wait
                && a.steps
                    .iter()
                    .any(|s| matches!(s, crate::ability::Step::RepeatAbilityRoll(Some(_))))
                && usize::from(i) < rolled.len()
            {
                rolled.remove(usize::from(i));
            }
            return Ok(RunCtx {
                rolled,
                ..Default::default()
            });
        }
        When::Phase(p, at) => phase_open(state, *p, *at),
        When::Window(Window::AtInitiative(n)) => {
            window_open(state, src.ship, Window::AtInitiative(*n))
                && super::hooks::extra_step(state, src, *n)
        }
        When::Window(w) if window_open(state, src.ship, *w) => true,
        When::Window(w) => return late_dice(state, src, owner, a, *w).ok_or(not_now),
        When::Event(ev, subj) => {
            let mut reason = AbilityDeny::NotNow;
            for m in &state.abilities.moments {
                let fuse = a.steps == [crate::ability::Step::FuseDevice];
                // Po zmianie kroku lub pierwszej modyfikacji nie wracamy do
                // chwili tuż po rzucie, nawet w tym samym ataku.
                if matches!(m.ev, Ev::CombatRoll | Ev::CombatReroll)
                    && !m
                        .fight
                        .as_ref()
                        .zip(state.attack.as_ref())
                        .is_some_and(|(then, now)| {
                            // Ręczne odtworzenie wyniku na tacy (SetDieFace, klasa c)
                            // nie jest modyfikacją przez gracza w rozumieniu kart.
                            then.seq == now.seq
                                && then.step == now.step
                                && then.modified == now.modified
                        })
                {
                    continue;
                }
                if m.ev != *ev
                    || (fuse
                        && !m
                            .device
                            .and_then(|id| state.devices.token(id))
                            .is_some_and(|d| d.kind.is_bomb() || d.kind.is_mine()))
                    || target.is_some_and(|id| {
                        if fuse {
                            Some(id) != m.device
                        } else {
                            id != m.subject
                        }
                    })
                {
                    continue;
                }
                let matches_subject = if m.destroyed == Some(m.subject) {
                    m.destroyed_for.contains(&src)
                } else {
                    subject_ok(state, src, owner, subj, m)
                };
                if !matches_subject {
                    continue;
                }
                if m.used.contains(&src) {
                    reason = AbilityDeny::Limit;
                    continue;
                }
                let ctx = ctx_of(m);
                let env = Env {
                    st: state,
                    src,
                    owner,
                    ctx: &ctx,
                };
                if env.cond(&a.cond) {
                    return Ok(ctx);
                }
                // "Już użyty" mówi graczowi więcej niż "warunek" innego momentu.
                if reason != AbilityDeny::Limit {
                    reason = AbilityDeny::Condition;
                }
            }
            return Err(ActionError::AbilityDenied { reason });
        }
    };
    if open {
        Ok(RunCtx::default())
    } else {
        Err(not_now)
    }
}

/// Wyjątek graczy dla pominiętej karty. Nie otwieramy całego okna „przed
/// rzutem”, np. anulowania rzutu, zgadywania ani zmniejszania puli rywala.
/// Ocenę warunków, limit i opłacenie karty przeprowadza zwykły przebieg.
fn late_dice(
    st: &GameState,
    src: AbilityRef,
    owner: PlayerId,
    a: &AbilitySpec,
    w: Window,
) -> Option<RunCtx> {
    use crate::state::AttackStep::*;
    let attack = st.attack.as_ref()?;
    let side = match (w, attack.step) {
        (Window::BeforeAttackRoll, DefenderModifiesAttack | AttackerModifiesAttack) => 0,
        (Window::BeforeDefenseRoll, AttackerModifiesDefense | DefenderModifiesDefense) => 1,
        _ => return None,
    };
    if a.mode != Mode::May
        || super::super::dice_roll_pending(st).is_some()
        || st.unit_owner([attack.attacker, attack.defender][side]) != Some(owner)
        || super::super::combat::extra_room(st, side) == 0
    {
        return None;
    }
    fn adds(env: &Env<'_>, steps: &[Step], side: usize, rolled: u8) -> bool {
        steps.iter().any(|s| match s {
            Step::AttackDiceMod(n) if side == 0 => {
                env.num(n) > 0
                    || (matches!(n, crate::ability::Num::Chosen)
                        && steps
                            .iter()
                            .any(|s| matches!(s, Step::ChooseNumber(max) if env.num(max)>0)))
            }
            Step::AddAttackDieUpTo(limit) => side == 0 && rolled < *limit,
            Step::DefenseDiceMod(n) if side == 1 => env.num(n) > 0,
            Step::If(c, yes, no) => adds(env, if env.cond(c) { yes } else { no }, side, rolled),
            Step::May(_, inner) => adds(env, inner, side, rolled),
            _ => false,
        })
    }
    let mut ctx = RunCtx::default();
    if side == 1 {
        // Fakty ataku z przejścia do obrony, także gdy rzut zerem został
        // pominięty. Późniejsze zmiany zielonych kości przez atakującego
        // nie spełniają warunku Kallusa o zmodyfikowanych czerwonych.
        let attacker = st.unit_owner(attack.attacker)?;
        ctx.fight = st
            .player(attacker)
            .undo
            .iter()
            .rev()
            .take_while(|entry| entry.seq >= attack.seq)
            .flat_map(|entry| &entry.ops)
            .find_map(|op| match op {
                UndoOp::Attack {
                    before: Some(before),
                    after: Some(after),
                } if after.seq == attack.seq
                    && before.step == AttackerModifiesAttack
                    && matches!(after.step, RollDefense | AttackerModifiesDefense) =>
                {
                    Some(after.clone())
                }
                _ => None,
            });
    }
    adds(
        &Env {
            st,
            src,
            owner,
            ctx: &ctx,
        },
        &a.steps,
        side,
        attack.rolled_dice[side],
    )
    .then_some(ctx)
}

/// Limit użyć (`PerMoment` przy zdarzeniu pilnuje `Moment::used`).
pub(crate) fn limit_ok(
    state: &GameState,
    src: AbilityRef,
    a: &AbilitySpec,
    moment: Option<u32>,
) -> bool {
    // Przy zdarzeniu pilnuje Moment::used, przy "Action:" ekonomia akcji.
    if a.limit == Limit::PerMoment && (moment.is_some() || matches!(a.when, When::Action(_))) {
        return true;
    }
    let fight = state.attack.as_ref().map_or(0, |x| x.seq);
    !state
        .abilities
        .used
        .iter()
        .any(|u| u.src == src && in_scope(u, a, state.round, state.phase, fight))
}

pub(crate) fn in_scope(
    u: &Used,
    a: &AbilitySpec,
    round: u16,
    phase: crate::state::Phase,
    fight: u64,
) -> bool {
    match a.limit {
        Limit::Unlimited => false,
        // Okno ataku: raz na atak (krok P.13.3).
        Limit::PerMoment if attack_window(&a.when) => u.round == round && u.attack == fight,
        Limit::PerMoment | Limit::PerPhase => u.round == round && u.phase == phase,
        Limit::PerRound => u.round == round,
        Limit::PerGame => true,
    }
}

/// Zapis użycia przy rozpoczęciu (koszt opłacony).
pub(crate) fn mark_used(state: &mut GameState, src: AbilityRef, limit: Limit, moment: Option<u32>) {
    if let Some(id) = moment
        && let Some(m) = state.abilities.moments.iter_mut().find(|m| m.id == id)
        && !m.used.contains(&src)
    {
        m.used.push(src);
    }
    if limit == Limit::Unlimited || (limit == Limit::PerMoment && moment.is_some()) {
        return;
    }
    let used = &mut state.abilities.used;
    if used.len() >= MAX_USED
        && let Some(i) = used.iter().position(|u| u.limit != Limit::PerGame)
    {
        used.remove(i);
    }
    used.push(Used {
        src,
        limit,
        round: state.round,
        phase: state.phase,
        attack: state.attack.as_ref().map_or(0, |a| a.seq),
    });
}

/// Nowa runda: zapisy limitów z poprzednich rund (poza `PerGame`) znikają.
pub(crate) fn prune_used(state: &mut GameState) {
    let round = state.round;
    state
        .abilities
        .used
        .retain(|u| u.limit == Limit::PerGame || u.round == round);
}

pub(super) fn card_action_color(state: &GameState, src: AbilityRef, d: Difficulty) -> Difficulty {
    super::super::actions::action_difficulty(
        state,
        src.ship,
        ActionKind::Card {
            card: src.card,
            ability: src.ability,
        },
        d,
    )
}

/// Zdolność "Action:" jako akcja statku (ekonomia akcji z 12a, ACT-1..ACT-8): blokady stresu,
/// jonizacji, Damaged Sensor Array, "raz na rundę", Mocy; zapis w rundzie i koszt koloru.
pub(crate) fn card_action_check(
    state: &GameState,
    src: AbilityRef,
    d: Difficulty,
) -> Result<(), ActionError> {
    let id = src.ship;
    let kind = ActionKind::Card {
        card: src.card,
        ability: src.ability,
    };
    let ship = state.ship(id).ok_or(ActionError::UnknownObject(id))?;
    let rule = |e: RuleError| Err(ActionError::Rule(e));
    super::super::actions::check_grant(state, id, Some(kind.into()))?;
    super::super::activation::check_overlap(state, id, kind)?;
    let color = card_action_color(state, src, d);
    let damage = matches!(src.card, crate::signal::CardSlot::Damage(_));
    let exception = |hook: crate::ability::Hook| {
        damage && super::hooks::last(state, id, ship, |h| (*h == hook).then_some(())).is_some()
    };
    if super::super::actions::stress_blocks(state, id, ship, kind, color)
        && !exception(crate::ability::Hook::DamageActionWhileStressed)
    {
        return rule(RuleError::Stressed { ship: id });
    }
    if (ionized(ship) || (state.phase == Phase::Activation && ship.ion_maneuver))
        && !exception(crate::ability::Hook::DamageActionWhileIonized)
    {
        return rule(RuleError::Ionized { ship: id });
    }
    if !damage && crit_active(ship, DamageKind::DamagedSensorArray) {
        return rule(RuleError::SensorsDamaged { ship: id });
    }
    if ship.actions.contains(&kind) {
        return rule(RuleError::ActionRepeated { ship: id });
    }
    if color == Difficulty::Purple && super::hooks::spendable_force(state, id, ship) == 0 {
        return rule(RuleError::NoForce { ship: id });
    }
    Ok(())
}

/// Koszt koloru i zapis akcji "Action:" (przy rozpoczęciu przebiegu; blokady sprawdził
/// [`card_action_check`] przy kliknięciu).
pub(crate) fn card_action_pay(
    state: &mut GameState,
    actor: PlayerId,
    src: AbilityRef,
    d: Difficulty,
    fx: &mut Effects,
) {
    let id = src.ship;
    let kind = ActionKind::Card {
        card: src.card,
        ability: src.ability,
    };
    let Some(ship) = state.ships.get_mut(&id) else {
        return;
    };
    ship.actions.insert(kind);
    fx.ops.push(UndoOp::ActionPerformed { ship: id, kind });
    match d {
        Difficulty::Red => {
            if gain(ship, id, Token::Stress, fx) {
                gained(state, actor, id, Token::Stress, fx);
            }
        }
        Difficulty::Purple => {
            fx.spend_force(ship, id, 1);
        }
        Difficulty::White | Difficulty::Blue => {}
    }
}

/// Zdolności statków w stałej kolejności (P-D14 pkt 6): gracze od pierwszego
/// (bez rzutu: host), statki rosnąco, pilot, ulepszenia po indeksie, zdolności po indeksie.
fn each_ability(
    state: &GameState,
    mode: Mode,
    mut f: impl FnMut(AbilityRef, PlayerId, &AbilitySpec),
) {
    let first = state.first_player.unwrap_or(PlayerId::Host);
    for p in [first, first.opponent()] {
        for (&id, ship) in state.ships.iter().filter(|(_, s)| s.owner == p) {
            for card in slots(ship) {
                let Some(prog) = program(state, ship, card) else {
                    continue;
                };
                for (i, a) in prog.abilities.iter().enumerate() {
                    let Ok(ability) = u8::try_from(i) else {
                        continue;
                    };
                    if a.mode == mode && supported(a) {
                        f(
                            AbilityRef {
                                ship: id,
                                card,
                                ability,
                            },
                            p,
                            a,
                        );
                    }
                }
            }
        }
    }
}

type Start = (AbilityRef, PlayerId, AbilitySpec, RunCtx);

fn each_must(state: &GameState, f: impl FnMut(AbilityRef, PlayerId, &AbilitySpec)) {
    each_ability(state, Mode::Must, f);
}

/// Akcję zapamiętujemy tylko przy zgodności z paskiem odbiorcy.
pub(super) fn remember_action(state: &mut GameState, id: ObjectId, kind: crate::state::ActionKind) {
    if let Some(entry) = crate::rules::action_bar(state, id)
        .into_iter()
        .find(|e| e.kind == kind.into())
    {
        let mut m = Moment::new(state.abilities.next_moment, Ev::MatchingAction, id, None);
        m.action = Some((kind, entry.color));
        m.record(state);
    }
}

/// Skutki przed usunięciem są późniejsze od momentu zniszczenia.
/// Podczas dodatkowego rzutu model zostaje na stole. Limit chroni przed
/// ponownym uruchomieniem przy kolejnych krokach protokołu rzutu.
pub(crate) fn before_removal(state: &mut GameState, ship: ObjectId, fx: &mut Effects) {
    let mut effects = Vec::new();
    // Opcjonalne skutki wymagające modelu rozstrzyga gracz, również
    // gdy zniszczenie i zdjęcie przypadają w tym samym wpisie.
    if !state
        .abilities
        .moments
        .iter()
        .any(|m| m.subject == ship && m.ev == Ev::BeforeRemoval)
    {
        let mut m = Moment::new(state.abilities.next_moment, Ev::BeforeRemoval, ship, None);
        m.destroyed = Some(ship);
        let mut present = false;
        each_ability(state, Mode::May, |src, owner, a| {
            if let When::Event(Ev::BeforeRemoval, subject) = &a.when
                && subject_ok(state, src, owner, subject, &m)
            {
                present = true;
            }
        });
        // Mercenary pobiera żeton, gdy oba modele nadal stoją na stole.
        // Ten sam odbiorca może rozliczyć kilka strat w jednej fazie. Do
        // kolejki dopisujemy obowiązek tylko przy tworzeniu tego momentu.
        each_must(state, |src, owner, a| {
            if let When::Event(Ev::BeforeRemoval, subject) = &a.when
                && *subject != Subject::This
                && subject_ok(state, src, owner, subject, &m)
                && limit_ok(state, src, a, Some(m.id))
            {
                let ctx = ctx_of(&m);
                let env = Env {
                    st: state,
                    src,
                    owner,
                    ctx: &ctx,
                };
                if env.cond(&a.cond) {
                    effects.push((src, owner, a.clone(), ctx));
                }
            }
        });
        if present || !effects.is_empty() {
            m.record(state);
        }
    }
    each_must(state, |src, owner, a| {
        if src.ship != ship
            || !matches!(a.when, When::Event(Ev::BeforeRemoval, Subject::This))
            || !limit_ok(state, src, a, None)
        {
            return;
        }
        let ctx = RunCtx {
            ev: Some(ship),
            destroyed: Some(ship),
            ..Default::default()
        };
        let env = Env {
            st: state,
            src,
            owner,
            ctx: &ctx,
        };
        if env.cond(&a.cond) {
            effects.push((src, owner, a.clone(), ctx));
        }
    });
    if !effects.is_empty() {
        enqueue(state, effects, fx);
        run::drive(state, fx);
    }
}

/// Moment zniszczenia przypada przy utracie ostatniego kadłuba. Zdarzenie
/// `Event::ShipDestroyed` oznacza późniejsze zdjęcie figurki (ogień jednoczesny).
fn destruction(state: &mut GameState, ship: ObjectId) -> u32 {
    let id = state.abilities.next_moment;
    let mut m = Moment::new(id, Ev::ShipDestroyed, ship, None);
    m.destroyed = Some(ship);
    m.record(state);
    id
}

/// Wznów skutki końca ataku i, tylko po rezygnacji, uruchom zniszczenie.
pub(crate) fn resolve_destruction(
    state: &mut GameState,
    ship: ObjectId,
    replaced: bool,
    fx: &mut Effects,
) {
    state
        .abilities
        .moments
        .retain(|m| !(m.subject == ship && m.ev == Ev::WouldBeDestroyed));
    let mut ids = Vec::new();
    for m in &mut state.abilities.moments {
        if m.destroyed == Some(ship) && matches!(m.ev, Ev::AttackEnd | Ev::Defended) {
            if replaced {
                m.destroyed = None;
                m.destroyed_for.clear();
            }
            ids.push(m.id);
        }
    }
    if !replaced {
        ids.push(destruction(state, ship));
    }
    let musts = ids
        .into_iter()
        .flat_map(|id| moment_musts(state, id))
        .collect();
    enqueue(state, musts, fx);
}

/// Obowiązki wyzwolone momentem `id`.
fn moment_musts(state: &GameState, id: u32) -> Vec<Start> {
    let Some(m) = state.abilities.moments.iter().find(|m| m.id == id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    each_must(state, |src, owner, a| {
        let When::Event(ev, subj) = &a.when else {
            return;
        };
        if *ev != m.ev || m.used.contains(&src) || !subject_ok(state, src, owner, subj, m) {
            return;
        }
        let ctx = ctx_of(m);
        let env = Env {
            st: state,
            src,
            owner,
            ctx: &ctx,
        };
        if limit_ok(state, src, a, Some(m.id)) && env.cond(&a.cond) {
            out.push((src, owner, a.clone(), ctx));
        }
    });
    out
}

/// Przy odroczonym sprawdzeniu trudności warunki obowiązkowe „po manewrze”
/// oceniamy dopiero po uzyskaniu stresu. Pierwotny moment przechowuje
/// przecięcia szablonu i faktyczny manewr także po akcji z przemieszczeniem.
pub(super) fn resume_maneuver(
    state: &mut GameState,
    ship: ObjectId,
    id: Option<u32>,
    fx: &mut Effects,
) {
    state
        .abilities
        .timed
        .retain(|rule| rule.until != Until::ManeuverExecuted || rule.ship != ship);
    if let Some(id) = id {
        let musts = moment_musts(state, id);
        enqueue(state, musts, fx);
    }
}

/// Karty zapisane w logu definiują też moment ponownego sprawdzenia.
/// Dawne programy sprawdzały tylko pojedyncze DiceChange. Nowe mogą
/// przewidywać automatyczną zamianę także w jednej z gałęzi wyboru.
fn recheck_weapon_change(steps: &[Step]) -> bool {
    fn automatic(steps: &[Step]) -> bool {
        match steps {
            [Step::DiceChangeFirst { .. }] => true,
            [Step::If(_, yes, no)] => automatic(yes) || automatic(no),
            [Step::Choose(options)] => options.iter().any(|o| automatic(&o.steps)),
            _ => false,
        }
    }
    matches!(steps, [Step::DiceChange { .. }]) || automatic(steps)
}

/// Obowiązki okien ataku (krok P.13.3): przy wejściu ataku w nowy krok każde okno, które się
/// otworzyło dla karty (`window_open`), uruchamia jej `Must` z tym oknem.
/// W trwającym oknie ponawiamy sprawdzenie obowiązkowej zmiany wyników broni,
/// gdy np. pierwsze trafienie uzyskano dopiero przez skupienie lub przerzut.
fn attack_musts(state: &GameState, entering: bool) -> Vec<Start> {
    let mut out = Vec::new();
    each_must(state, |src, owner, a| {
        let When::Window(w) = a.when else {
            return;
        };
        if !entering {
            let Some(attack) = state.attack.as_ref() else {
                return;
            };
            let super::super::Weapon::Card { card } = attack.weapon else {
                return;
            };
            if src.ship != attack.attacker
                || src.card != crate::signal::CardSlot::Upgrade(card)
                || w != Window::ModifyAttackDice
                || a.limit != Limit::PerMoment
                || !recheck_weapon_change(&a.steps)
                || state.abilities.queue.iter().any(|q| q.src == src)
                || state.abilities.runs.iter().any(|f| f.src == src)
            {
                return;
            }
        }
        if !attack_window(&a.when) || !window_open(state, src.ship, w) {
            return;
        }
        let ctx = RunCtx::default();
        let env = Env {
            st: state,
            src,
            owner,
            ctx: &ctx,
        };
        if limit_ok(state, src, a, None) && env.cond(&a.cond) {
            out.push((src, owner, a.clone(), ctx));
        }
    });
    out
}

/// Zdolność obowiązkowa okna statku przed aktywacją albo walką (krok P.13.5).
fn window_must(a: &AbilitySpec) -> Option<Window> {
    match a.when {
        When::Window(w @ (Window::BeforeActivate | Window::BeforeEngage))
            if a.mode == Mode::Must =>
        {
            Some(w)
        }
        _ => None,
    }
}

/// Obowiązki okien "before you activate/engage" (krok P.13.5, P-D14 pkt 6): okno otwarte dla
/// statku karty (statek na kolejce przed aktywacją albo walką, bez ataku w toku), zdolność
/// jeszcze nieużyta w tej fazie (`limit_ok` bez momentu), nie czeka w kolejce ani na stosie,
/// a jej cele i koszt są osiągalne ("if able"; inaczej obowiązek nie startuje i nie wraca w
/// pętli `after`). Sprawdzane po każdej akcji, więc karta odkryta, zanim statek zaatakował,
/// też działa (Console Fire rozdany w tej samej inicjatywie).
fn window_musts(state: &GameState) -> Vec<Start> {
    let mut out = Vec::new();
    each_must(state, |src, owner, a| {
        let Some(w) = window_must(a) else {
            return;
        };
        if !window_open(state, src.ship, w)
            || !limit_ok(state, src, a, None)
            || state.abilities.queue.iter().any(|q| q.src == src)
            || state.abilities.runs.iter().any(|f| f.src == src)
        {
            return;
        }
        let ctx = RunCtx::default();
        let env = Env {
            st: state,
            src,
            owner,
            ctx: &ctx,
        };
        let targets_ok = a
            .targets
            .first()
            .is_none_or(|t| env.set(t).len() >= usize::from(t.count.0.max(1)));
        if env.cond(&a.cond) && targets_ok && env.can_pay(&a.cost) {
            out.push((src, owner, a.clone(), ctx));
        }
    });
    out
}

/// Statek ma nierozpatrzony obowiązek okna "before you activate/engage" (w kolejce albo na
/// stosie): jego krok kolejki (odsłonięcie, manewr, atak, pas) czeka (krok P.13.5).
pub(crate) fn window_pending(state: &GameState, ship: ObjectId) -> bool {
    let rt = &state.abilities;
    rt.queue
        .iter()
        .filter(|q| q.steps.is_none())
        .map(|q| q.src)
        .chain(
            rt.runs
                .iter()
                .filter(|f| f.root && f.mode == Mode::Must)
                .map(|f| f.src),
        )
        .any(|src| src.ship == ship && spec(state, src).is_some_and(|a| window_must(a).is_some()))
}

/// Obowiązki momentu `id` jednej karty do kolejki (krok P.13.5: karta stanu odkryta w trakcie
/// zdarzenia, np. tajny stan Zam Wesell po obronie).
pub(crate) fn enqueue_card_musts(
    state: &mut GameState,
    id: u32,
    ship: ObjectId,
    card: crate::signal::CardSlot,
    fx: &mut Effects,
) {
    let musts: Vec<Start> = moment_musts(state, id)
        .into_iter()
        .filter(|(src, ..)| src.ship == ship && src.card == card)
        .collect();
    enqueue(state, musts, fx);
}

/// Zwykłe wejście w fazę łączy początek i trwanie. Przy opcjonalnym
/// początku fazy końcowej sprzątanie rozdziela te dwie chwile.
fn phase_matches(at: PhaseAt, part: Option<PhaseAt>) -> bool {
    part.map_or(at != PhaseAt::End, |p| at == p)
}

fn phase_musts(state: &GameState, p: Phase, part: Option<PhaseAt>) -> Vec<Start> {
    let mut out = Vec::new();
    for pass in 0..2 {
        each_must(state, |src, owner, a| {
            let hit = match (&a.when, pass) {
                (When::Phase(x, at), 0) => *x == p && phase_matches(*at, part),
                (When::Setup, 1) => p == Phase::Setup && part == Some(PhaseAt::End),
                _ => false,
            };
            if !hit || !limit_ok(state, src, a, None) {
                return;
            }
            let ctx = RunCtx::default();
            let env = Env {
                st: state,
                src,
                owner,
                ctx: &ctx,
            };
            if env.cond(&a.cond) {
                out.push((src, owner, a.clone(), ctx));
            }
        });
    }
    out
}

/// Sam tekst karty wystarczy. Nie sprawdzamy warunków ani zasobów gracza
/// i nie tworzymy podpowiedzi czy obowiązkowego pytania o użycie zdolności.
fn has_end_start_may(state: &GameState) -> bool {
    let mut found = false;
    each_ability(state, Mode::May, |_, _, a| {
        found |= a.when == When::Phase(Phase::End, PhaseAt::Start);
    });
    found
}

/// Pierwsza późniejsza zdolność albo przejście do planowania zamyka
/// początek fazy końcowej. Sprzątanie i odnowienie są częścią tej samej akcji.
fn finish_end_start(state: &mut GameState, fx: &mut Effects) {
    if !state.abilities.deferred_end || state.abilities.busy() {
        return;
    }
    state.abilities.deferred_end = false;
    close(state);
    super::super::on_phase_start(state, Phase::End, fx);
    let part = Some(PhaseAt::During);
    let musts = phase_musts(state, Phase::End, part);
    enqueue_delayed(state, Phase::End, part);
    enqueue(state, musts, fx);
    run::drive(state, fx);
}

pub(crate) fn before_click(state: &mut GameState, src: AbilityRef, fx: &mut Effects) {
    if state.abilities.deferred_end
        && spec(state, src).is_some_and(|a| {
            matches!(
                a.when,
                When::Phase(Phase::End, PhaseAt::During | PhaseAt::End)
            )
        })
    {
        finish_end_start(state, fx);
    }
}

/// Po akcji (P-D14 pkt 5-6): momenty ze zdarzeń, obowiązki momentów i przejścia
/// fazy, wykonanie przebiegów; skutki obowiązków dokładają kolejne zdarzenia i momenty (do 32
/// kolejek). Obowiązek bez wyboru kończy się w tym samym wpisie logu co akcja.
pub(crate) fn after(
    state: &mut GameState,
    new_phase: Option<Phase>,
    fx: &mut Effects,
    mut destroyed: Vec<ObjectId>,
    fight_before: Option<&crate::state::Attack>,
    mut timing: super::super::activation::Timing,
    stressed: &[ObjectId],
) {
    let mut idx = 0;
    let mut new_phase = new_phase;
    // Krok P.13.3: atak wszedł w nowy krok (deklaracja, ujawnienie rzutu, koniec okna).
    let key = |a: &crate::state::Attack| (a.seq, a.step);
    let mut window_moved =
        state.attack.as_ref().map(key) != fight_before.map(key) && state.attack.is_some();
    let mut fight_before = fight_before;
    if let Some(p) = new_phase {
        state.abilities.phase_start = true;
        let until = if p == Phase::Planning {
            Until::EndOfRound
        } else {
            Until::EndOfPhase
        };
        expire_timed(state, until);
        if p == Phase::Planning {
            prune_used(state);
            state.abilities.tractored_this_round.clear();
        }
    }
    for _ in 0..32 {
        if let Some(a) = state.attack.as_ref() {
            let count = suffered(&fx.events[idx..], a.defender);
            let dealt = dealt_cards(&fx.events[idx..], a.defender);
            if count != 0 || dealt != 0 {
                super::super::combat::card_attack(state, fx, |attack| {
                    attack.damage_cards_dealt = attack.damage_cards_dealt.saturating_add(dealt);
                    attack.suffered = attack.suffered.saturating_add(count);
                });
            }
        }
        let mut ids = record(
            state,
            &fx.events[idx..],
            fight_before.take(),
            timing.action_step.take(),
            stressed,
        );
        // Zachowujemy właściwe ActionPerformed również dla efektów kart.
        // Znacznik ogranicza tylko możliwość ponownego łączenia.
        if let Some(ship) = timing.linked.take()
            && fx.events[idx..]
                .iter()
                .any(|e| matches!(e, Event::ActionPerformed { ship: id, .. } if *id == ship))
        {
            Moment::new(state.abilities.next_moment, Ev::LinkedAction, ship, None).record(state);
        }
        if state.phase != Phase::Setup {
            let seen = destroyed.len();
            for (&id, ship) in &state.ships {
                if super::super::destroyed(ship) && !destroyed.contains(&id) {
                    destroyed.push(id);
                }
            }
            for &ship in &destroyed[seen..] {
                if super::super::tel::can_replace(&state.ships[&ship]) {
                    Moment::new(
                        state.abilities.next_moment,
                        Ev::WouldBeDestroyed,
                        ship,
                        None,
                    )
                    .record(state);
                } else {
                    ids.push(destruction(state, ship));
                }
            }
        }
        let finished = fx.events[idx..]
            .iter()
            .any(|e| matches!(e, Event::AttackFinished { .. }));
        if finished {
            expire_timed(state, Until::EndOfAttack);
        }
        ids.retain(|id| {
            let Some(m) = state
                .abilities
                .moments
                .iter()
                .find(|m| m.id == *id && m.ev == Ev::ManeuverExecuted)
            else {
                return true;
            };
            let Some(q) = state.abilities.queue.iter_mut().find(|q| {
                q.src.ship == m.subject
                    && q.ctx.moment.is_none()
                    && q.steps.as_deref()
                        == Some(&[
                            crate::ability::Step::ReviewMotion,
                            crate::ability::Step::CheckRedDifficulty,
                        ])
            }) else {
                return true;
            };
            q.ctx.moment = Some(*id);
            false
        });
        // Zmiana trudności dotyczy ujawnionego manewru, nie kolejnego ruchu
        // (np. SLAM). Beczki i dopalacze nie zużywają jej przed manewrem.
        for event in &fx.events[idx..] {
            if let Event::Moved {
                ship,
                maneuver: Some(_),
                ..
            } = event
                && !state.abilities.queue.iter().any(|q| {
                    q.src.ship == *ship
                        && q.steps.as_deref()
                            == Some(&[
                                crate::ability::Step::ReviewMotion,
                                crate::ability::Step::CheckRedDifficulty,
                            ])
                })
            {
                state
                    .abilities
                    .timed
                    .retain(|rule| rule.until != Until::ManeuverExecuted || rule.ship != *ship);
            }
        }
        let dice_changed = state.attack.as_ref().is_some_and(|a| {
            a.step == crate::state::AttackStep::AttackerModifiesAttack
                && fx.events[idx..].iter().any(|event| match event {
                    Event::DiceModified { roll, .. }
                    | Event::DiceRerolled { of: roll, .. }
                    | Event::DieFaceSet { roll, .. } => Some(*roll) == a.attack_roll,
                    _ => false,
                })
        });
        idx = fx.events.len();
        // Krok P.13.3: przebieg czekający na koniec swojego ataku dodatkowego idzie dalej, a
        // obrażenia z kart odłożone w trakcie ataku idą do kolejki (przed obowiązkami po ataku).
        super::run::bonus_finished(state);
        if state.attack.is_none() {
            enqueue_after_attack(state);
        }
        let mut musts = Vec::new();
        if let Some(p) = new_phase.take() {
            let part = (state.abilities.deferred_end && has_end_start_may(state))
                .then_some(PhaseAt::Start);
            musts.extend(phase_musts(state, p, part));
            enqueue_delayed(state, p, part);
        }
        let entering = core::mem::take(&mut window_moved);
        if entering || dice_changed {
            musts.extend(attack_musts(state, entering));
        }
        for id in ids {
            // Atak rozliczamy po ostatecznej decyzji o zniszczeniu obrońcy.
            if !state.abilities.moments.iter().any(|m| {
                m.id == id
                    && matches!(m.ev, Ev::AttackEnd | Ev::Defended)
                    && m.destroyed
                        .is_some_and(|ship| super::super::tel::unresolved(state, ship))
            }) {
                musts.extend(moment_musts(state, id));
            }
        }
        if !timing.defer_next {
            musts.extend(window_musts(state));
        }
        enqueue(state, musts, fx);
        run::drive(state, fx);
        // Sprzątanie początku fazy końcowej po obowiązkach "at the start of the End Phase".
        if state.abilities.deferred_end && !state.abilities.busy() && !has_end_start_may(state) {
            state.abilities.deferred_end = false;
            super::super::on_phase_start(state, Phase::End, fx);
        }
        if fx.events.len() == idx {
            break;
        }
    }
}

/// Obowiązki końca fazy `from` (i "Setup:" przy wyjściu z rozstawienia) przed skutkami
/// przejścia (`NextPhase`). Gdy któryś czeka na gracza, faza się jeszcze nie zmienia.
pub(crate) fn phase_end(state: &mut GameState, from: Phase, fx: &mut Effects) {
    if from == Phase::End {
        finish_end_start(state, fx);
        if state.abilities.busy() {
            return;
        }
    }
    // Raz na przejście (recenzja P.13.2): obowiązek czekający na gracza nie odpala się przy
    // kolejnym `NextPhase` tej samej fazy.
    let key = (state.round, from);
    if state.abilities.phase_end_done == Some(key) {
        return;
    }
    state.abilities.phase_end_done = Some(key);
    if from == Phase::Activation {
        super::super::devices::bombs(state);
    } else if from == Phase::Engagement {
        super::super::devices::swarms(state, fx);
    }
    let musts = phase_musts(state, from, Some(PhaseAt::End));
    enqueue(state, musts, fx);
    enqueue_delayed(state, from, Some(PhaseAt::End));
    run::drive(state, fx);
}

/// Chwila "po bieżącym ataku" skutku odroczonego (krok P.13.3: obrażenia z kart w trakcie
/// ataku idą po ataku, decyzja P.13.2).
pub(crate) fn after_attack() -> When {
    When::Event(
        Ev::AttackEnd,
        Subject::Any(crate::ability::ShipSet::default()),
    )
}

/// Skutki odroczone "po ataku" do kolejki (atak się skończył).
fn enqueue_after_attack(state: &mut GameState) {
    let at = after_attack();
    if !state.abilities.delayed.iter().any(|d| d.at == at) {
        return;
    }
    let mut keep = Vec::new();
    for d in core::mem::take(&mut state.abilities.delayed) {
        if d.at == at && state.abilities.queue.len() < MAX_QUEUE {
            state.abilities.queue.push(super::Queued {
                src: d.src,
                owner: d.owner,
                ctx: d.ctx,
                steps: Some(d.steps),
            });
        } else {
            keep.push(d);
        }
    }
    state.abilities.delayed = keep;
}

/// Reguły czasowe kończące się w tej chwili znikają (`EndOfRound` kończy też fazę).
fn expire_timed(state: &mut GameState, until: Until) {
    state.abilities.timed.retain(|t| match until {
        Until::EndOfAttack | Until::ManeuverExecuted => t.until != until,
        Until::EndOfPhase => {
            t.until == Until::EndOfRound
                || (t.until == Until::EndOfActivation && state.phase == Phase::Activation)
        }
        Until::EndOfActivation => t.until != until,
        Until::EndOfRound => false,
    });
}

/// Skutki odroczone (`Later`) z chwilą fazy `p` (koniec albo początek/trwanie) do kolejki.
fn enqueue_delayed(state: &mut GameState, p: Phase, part: Option<PhaseAt>) {
    let mut keep = Vec::new();
    for d in core::mem::take(&mut state.abilities.delayed) {
        let hit = matches!(d.at, When::Phase(x, at) if x == p && phase_matches(at, part));
        if hit && state.abilities.queue.len() < MAX_QUEUE {
            state.abilities.queue.push(super::Queued {
                src: d.src,
                owner: d.owner,
                ctx: d.ctx,
                steps: Some(d.steps),
            });
        } else {
            keep.push(d);
        }
    }
    state.abilities.delayed = keep;
}

/// Obowiązki do kolejki w podanej kolejności (P-D14 pkt 6); nadmiar ponad [`MAX_QUEUE`] to
/// jawne zdarzenie `AbilityOverflow`, nie ciche pominięcie.
fn enqueue(state: &mut GameState, musts: Vec<Start>, fx: &mut Effects) {
    for (src, owner, _, ctx) in musts {
        if state.abilities.queue.len() >= MAX_QUEUE {
            fx.events.push(Event::AbilityOverflow {
                ship: src.ship,
                card: src.card,
                ability: src.ability,
            });
            continue;
        }
        state.abilities.queue.push(super::Queued {
            src,
            owner,
            ctx,
            steps: None,
        });
    }
}
