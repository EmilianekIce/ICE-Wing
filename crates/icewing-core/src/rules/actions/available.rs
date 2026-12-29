//! Ikony akcji w zwykłej partii. Źródło i kolor sprawdza ta sama reguła
//! co w sekwencerze. Nie uruchamiamy reducera ani symulacji ruchu.

use super::{action_bar, action_difficulty, check_target};
use crate::action::{Action, ShipAction};
use crate::geometry::{ActionMove, Bearing, Direction, ObjectId, RollOffset, Slant};
use crate::rules::{self, TurretFacing, ability::Wait, live};
use crate::squad::{BarEntry, Difficulty};
use crate::state::{ActionKind, GameState, Ship};

/// Akcje do wyboru przez właściciela statku w bieżącym kroku, w kolejności
/// paska. Każda para rodzaj–kolor występuje najwyżej raz. Akcje z nagłówków
/// kart i przyciski scenariusza pozostają osobne. Zwracamy prawo do próby,
/// bez wskazywania celu, kierunku i wyniku ruchu.
pub fn available_actions(st: &GameState, id: ObjectId) -> Vec<BarEntry> {
    let Some(ship) = st.ship(id) else {
        return Vec::new();
    };
    if !rules::action_window(st, id) || !st.rolls.is_empty() || rules::destroyed(ship) {
        return Vec::new();
    }
    let mut candidates = action_bar(st, id);
    // Wskazany rodzaj, np. obrót wieżyczki albo darmowy dopalacz, może
    // pochodzić wyłącznie z karty. Samo uprawnienie Any nie dodaje akcji.
    if let Some((
        _,
        Wait::Action {
            ship: target,
            kinds: Some(kinds),
            color,
            ..
        },
    )) = st.abilities.runs.last().and_then(|f| f.wait.as_ref())
        && *target == id
    {
        for &kind in kinds {
            if !candidates.iter().any(|e| !e.linked && e.kind == kind)
                && let Some(k) = kind.action_kind()
            {
                candidates.push(BarEntry {
                    kind,
                    color: action_difficulty(st, id, k, color.unwrap_or(Difficulty::White)),
                    linked: false,
                });
            }
        }
    }
    let mut out = Vec::new();
    for mut entry in candidates {
        let Some(kind) = entry.kind.action_kind() else {
            continue;
        };
        let Ok(linked) = live::action_source(st, ship.owner, id, kind, Some(entry.color)) else {
            continue;
        };
        entry.linked = linked;
        if !out.contains(&entry) && has_variant(st, id, ship, kind, entry.color) {
            out.push(entry);
        }
    }
    out
}

fn has_variant(
    st: &GameState,
    id: ObjectId,
    ship: &Ship,
    kind: ActionKind,
    difficulty: Difficulty,
) -> bool {
    let can_attempt = |action| {
        let intent = Action::PerformAction {
            ship: id,
            action,
            difficulty,
        };
        rules::validate(st, ship.owner, &intent).is_ok()
    };
    let legal = |action| can_attempt(action) && check_target(st, id, ship, action).is_ok();
    let reposition = |mv| {
        rules::action_template_for_color(st, id, mv, difficulty)
            && legal(ShipAction::Reposition(mv))
    };
    let ships = st.ships.keys().copied().filter(|&t| t != id);
    let devices = st.devices.tokens.iter().map(|d| d.id);
    match kind {
        ActionKind::Focus => legal(ShipAction::Focus),
        ActionKind::Evade => legal(ShipAction::Evade),
        ActionKind::Calculate => legal(ShipAction::Calculate),
        ActionKind::Cloak => legal(ShipAction::Cloak),
        ActionKind::Reinforce => legal(ShipAction::Reinforce { aft: false }),
        ActionKind::RotateArc => TurretFacing::ALL
            .into_iter()
            .any(|face| legal(ShipAction::RotateArc(face))),
        ActionKind::Lock => ships
            .chain(devices)
            .chain(st.obstacles.tokens.iter().map(|t| t.id))
            .any(|target| legal(ShipAction::Lock { target })),
        // RR Coordinate: brak celu po pomiarze oznacza nieudaną próbę.
        // Nie ujawniamy zasięgu przez samą widoczność ikony.
        ActionKind::Coordinate => can_attempt(ShipAction::CoordinateNoTarget),
        ActionKind::Jam => st
            .ships
            .keys()
            .any(|&target| legal(ShipAction::Jam { target })),
        ActionKind::Reload => ship.card.as_ref().is_some_and(|c| {
            (0..c.upgrades.len()).any(|i| legal(ShipAction::Reload { card: i as u8 }))
        }),
        ActionKind::Slam => ship
            .card
            .as_ref()
            .is_some_and(|c| c.dial.iter().any(|d| legal(ShipAction::Slam(d.maneuver)))),
        // Uprawnienie może narzucać konkretny kierunek dopalacza.
        ActionKind::Boost => [
            (Bearing::Straight, None),
            (Bearing::Bank, Some(Direction::Left)),
            (Bearing::Bank, Some(Direction::Right)),
            (Bearing::Turn, Some(Direction::Left)),
            (Bearing::Turn, Some(Direction::Right)),
        ]
        .into_iter()
        .any(|(bearing, direction)| {
            reposition(ActionMove::Boost {
                bearing,
                direction,
                speed: 1,
            })
        }),
        // Strona i wyrównanie nie zmieniają uprawnienia do beczki.
        ActionKind::BarrelRoll => {
            reposition(ActionMove::BarrelRoll {
                direction: Direction::Left,
                length: 1,
                offset: RollOffset::Center,
            }) || reposition(ActionMove::ViperRoll {
                direction: Direction::Left,
                slant: Slant::Forward,
                length: 1,
                offset: RollOffset::Center,
            })
        }
        ActionKind::Card { .. } | ActionKind::Scramble | ActionKind::Transmit | ActionKind::Tow => {
            false
        }
    }
}
