//! Fazy rundy: kolejność, warunki `NextPhase`, punkty zaczepienia początku i końca fazy
//! (kroki 10c.1 i 10c.1b).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Phases\Phases.cs`,
//! `Phases\MainPhases\*.cs`, `Phases\SubPhases\*.cs`, `Rules\RulesList\EndPhaseCleanupRule.cs`
//! (gałęzie PH-1..PH-20, END-2, END-3 w docs/flycasual-port.md, sekcja 3).
//!
//! Fazy zmienia wyłącznie gracz przyciskiem `NextPhase` (klasa (b)): silnik sam fazy nie
//! zmienia i nie pomija fazy System, nawet gdy nikt nie ma w niej zdolności (PH-5; pominięcie
//! zdradzałoby "nic nie masz"). Skutki przejścia (klasa (a)) idą w tym samym wpisie logu co
//! `NextPhase`: najpierw [`on_phase_end`] fazy opuszczanej, potem [`on_phase_start`] fazy
//! nowej. Kolejność w FlyCasual (PH-17) różni się od XWA w fazie końcowej; obowiązuje XWA
//! (docs/rules-notes.md p. 1): zdjęcie okrągłych żetonów, potem odnawianie (krok 10c.2).
//!
//! Znaczniki rundy i tarcze (END-2, END-3; w FlyCasual przy `OnRoundEnd` na początku fazy
//! końcowej) zerujemy na końcu fazy końcowej, bo do kliknięcia `NextPhase` gracze wciąż widzą
//! przebieg rundy; liczby są te same, różni się tylko moment w dzienniku.

use super::{count, dials_missing, end_phase, pending};
use crate::action::Event;
use crate::geometry::ObjectId;
use crate::reducer::set_round;
use crate::state::{Counter, GameState, Phase, Ship, UndoOp};

/// Skutki uboczne przejścia fazy w jednym wpisie logu: zdarzenia i odwrócenia (dopisywane do
/// wpisu cofania `NextPhase` po `UndoOp::Phase`).
pub(crate) struct Effects {
    pub events: Vec<Event>,
    pub ops: Vec<UndoOp>,
}

impl Effects {
    /// Wywołujący sprawdził legalność kosztu. Utratę bez wydawania
    /// rozlicza set_counter bez dodatkowego zdarzenia.
    pub(super) fn spend_force(&mut self, ship: &mut Ship, id: ObjectId, count: u16) -> bool {
        let Some(to) = ship.counter(Counter::Force).checked_sub(count) else {
            return false;
        };
        if count > 0 {
            self.set_counter(ship, id, Counter::Force, to);
            self.events.push(Event::ForceSpent { ship: id, count });
        }
        true
    }

    pub(super) fn set_counter(&mut self, ship: &mut Ship, id: ObjectId, counter: Counter, to: u16) {
        let from = ship.counter(counter);
        if from == to {
            return;
        }
        crate::reducer::set_counter(ship, counter, to);
        self.ops.push(UndoOp::Counter {
            ship: id,
            counter,
            from,
            to,
        });
        self.events.push(Event::CounterChanged {
            ship: id,
            counter,
            from,
            to,
        });
    }
}

/// Następna faza i runda po `NextPhase` (tabela przejść z PLAN.md, krok 10c.1).
///
/// FlyCasual: `SetupPhase.cs:27-40` i `RoundStartSubPhase.cs:18-31` (PH-1, PH-2),
/// `PlanningPhase.cs:24-41` (PH-5), `EndPhase.cs:22-35` (PH-18).
pub fn advance(phase: Phase, round: u16) -> (Phase, u16) {
    match phase {
        Phase::Setup => (Phase::Planning, 1),
        Phase::Planning => (Phase::System, round),
        Phase::System => (Phase::Activation, round),
        Phase::Activation => (Phase::Engagement, round),
        Phase::Engagement => (Phase::End, round),
        Phase::End => (Phase::Planning, round.saturating_add(1)),
    }
}

/// Czy `NextPhase` przejdzie (warunki z tabeli przejść). Atak w toku i zobowiązanie blokują
/// każde przejście.
pub fn can_advance(state: &GameState) -> Result<(), super::RuleError> {
    use super::RuleError;
    if state.devices.choice.is_some() {
        return Err(RuleError::ChooseDeviceTarget);
    }
    if state.mission.finished() {
        return Err(RuleError::GameOver);
    }
    if state.mission.must_forget().is_some() {
        return Err(RuleError::ChooseKnowledge);
    }
    if state.mission.dropping().is_some() {
        return Err(RuleError::PlaceCache);
    }
    // Krok 12b.2 (R2): atak w toku trzeba dokończyć.
    if state.attack.is_some() {
        return Err(RuleError::AttackInProgress);
    }
    if let Some(ship) = pending::first(state) {
        return Err(RuleError::Pending { ship });
    }
    // Krok P.13.1: przebieg zdolności czekający na gracza blokuje jak zobowiązanie.
    if let Some((ship, _)) = state.abilities.waiting() {
        return Err(RuleError::Pending { ship });
    }
    match state.phase {
        // Wynik rozpoczętego rzutu należy do rozstawienia, nie do rundy 1.
        Phase::Setup if state.first_player_roll().is_some() => Err(RuleError::FirstPlayerMissing),
        Phase::Setup if !state.mission.ready() => Err(RuleError::PlaceObjectives),
        Phase::Setup if !state.obstacles.ready() => Err(RuleError::PlaceObstacles),
        Phase::Setup => super::deployment::ready(state),
        Phase::System | Phase::End => Ok(()),
        // PH-4 (tarcza od każdego statku, także zjonizowanego: XWA, RR ION, docs/rules-notes.md
        // p. 15; FlyCasual nie daje mu tarczy; krok 12a), PH-6.
        Phase::Planning => {
            let missing = dials_missing(state);
            if missing > 0 {
                Err(RuleError::DialsMissing {
                    count: count(missing),
                })
            } else if state.first_player.is_none() {
                Err(RuleError::FirstPlayerMissing)
            } else {
                Ok(())
            }
        }
        // PH-11: `ActivationSubPhase.cs:118-138`.
        Phase::Activation => match state.ships.values().filter(|s| !s.activated).count() {
            0 => Ok(()),
            n => Err(RuleError::NotActivated { count: count(n) }),
        },
        // PH-16: `CombatSubPhase.cs:129-149`.
        Phase::Engagement => match super::initiative::queue(state)
            .iter()
            .filter(|s| !s.done)
            .count()
        {
            0 => Ok(()),
            n => Err(RuleError::NotEngaged { count: count(n) }),
        },
    }
}

/// Skutki wejścia w fazę `phase` (stan ma już nową fazę i rundę).
///
/// - `Planning` (PH-2 początek rundy, `RoundStartSubPhase.cs:18-31`; PH-3
///   `PlanningStartSubPhase.cs:18-23`): pierwszy gracz od nowa, bo rzut jest co rundę, także
///   w rundzie 1 po rzucie o kolejność rozstawienia (XWA, docs/rules-notes.md p. 2).
/// - `System` (`SystemsPhase.cs`), `Activation` (PH-8, `ActivationStartSubPhase.cs`),
///   `Engagement` (PH-12, `CombatPhase.cs:13-41`): na razie tylko moment dla kart, bez skutków.
/// - `End` (PH-17, `EndStartSubPhase.cs:17-29`; kolejność XWA): najpierw zdjęcie żetonów
///   okrągłych ze wszystkich statków, potem odnawianie ładunków i Mocy (`rules\end_phase.rs`,
///   krok 10c.2).
pub(crate) fn on_phase_start(state: &mut GameState, phase: Phase, fx: &mut Effects) {
    match phase {
        Phase::Planning => {
            // Także przy braku wcześniejszego wyniku cofnięcie fazy wymaga,
            // żeby gracze nie mieli jeszcze wyniku rzutu tej rundy.
            fx.ops.push(UndoOp::FirstPlayer {
                from: state.first_player.take(),
                to: None,
            });
        }
        Phase::End => {
            end_phase::cleanup(state, fx);
            end_phase::recover(state, fx);
            state.reserve.cleanup(fx);
        }
        Phase::Setup | Phase::System | Phase::Activation | Phase::Engagement => {}
    }
}

/// Skutki wyjścia z fazy `phase` (stan ma już nową fazę i rundę).
///
/// - `End` (PH-18, END-2 `EndPhaseCleanupRule.cs:48-66, 76-103`, END-3 `:51, 105-108`):
///   wszystkim statkom `activated = false`, `engaged = false`, wszystkie tarcze zdjęte.
/// - `Activation` (PH-11, `OnActivationPhaseEnd`): detonacje bomb czasowych w etapie 14.
/// - `Engagement` (PH-16, `OnCombatPhaseEnd`): moment dla kart.
/// - Pozostałe: bez skutków.
pub(crate) fn on_phase_end(state: &mut GameState, phase: Phase, fx: &mut Effects) {
    state.devices.clear_adjustments();
    match phase {
        Phase::End => {
            let ids: Vec<ObjectId> = state.ships.keys().copied().collect();
            state.reserve.reset();
            super::devices::end_round(state, fx);
            for id in ids {
                fx.ops
                    .extend(set_round(state, id, Some(false), Some(false)));
            }
            // END-4 (krok 12a): akcje rundy i znacznik manewru jonowego.
            fx.ops.extend(super::actions::reset_round(state));
            // Krok P.13.3: historia ataków rundy (`Cond::AttackedThisRound`, atak dodatkowy).
            super::combat::clear_attack_history(state, fx);
            let dials = core::mem::take(&mut state.dials);
            let removed = count(dials.len());
            fx.ops.extend(
                dials
                    .into_iter()
                    .map(|(ship, dial)| UndoOp::DialRemoved { ship, dial }),
            );
            fx.events.push(Event::RoundReset {
                round: state.round,
                dials: removed,
            });
        }
        Phase::System => {
            state.devices.end_system();
            state.reserve.end_system();
            state.activation = None;
        }
        Phase::Engagement => {
            super::devices::clear_destroyed(state, fx);
            state.devices.end_engagement();
        }
        Phase::Activation => {}
        Phase::Setup | Phase::Planning => {}
    }
}
