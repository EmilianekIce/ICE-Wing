//! Karty po zdjęciu statku ze stołu. W punktacji pozostają tylko nazwa i koszt.
//! Zapamiętujemy wersję z chwili zdjęcia, zanim wpis wypadnie ze stosu cofania.

use std::collections::BTreeMap;

use icewing_core::action::Event;
use icewing_core::geometry::ObjectId;
use icewing_core::rules::mission::lost_ships;
use icewing_core::state::{GameState, PlayerId, Ship, UndoOp};

#[derive(Default)]
pub(crate) struct LostShips(BTreeMap<ObjectId, Ship>);

impl LostShips {
    pub(crate) fn get(&self, id: ObjectId) -> Option<&Ship> {
        self.0.get(&id)
    }

    pub(super) fn restore_snapshot(&mut self, state: &GameState) {
        self.0.clear();
        for owner in PlayerId::ALL {
            for (id, _, _) in lost_ships(state, owner) {
                self.capture(state, id);
            }
        }
    }

    /// Sesja przekazuje stan po całej serii zdarzeń. Brak danych świeżej
    /// straty oznacza, że trzeba odtworzyć serię wpis po wpisie.
    pub(super) fn observe(&mut self, state: &GameState, events: &[Event]) -> bool {
        for event in events {
            match *event {
                Event::ShipDestroyed { ship, owner, .. } | Event::ShipFled { ship, owner, .. }
                    if lost_ships(state, owner).any(|(id, ..)| id == ship) =>
                {
                    if !self.capture(state, ship) {
                        return false;
                    }
                }
                Event::Undone { applied: true, .. } => {
                    self.0.retain(|&id, ship| {
                        lost_ships(state, ship.owner).any(|(key, ..)| key == id)
                    });
                }
                _ => {}
            }
        }
        true
    }

    fn capture(&mut self, state: &GameState, id: ObjectId) -> bool {
        // Rozliczenie może pochodzić od drugiego gracza, np. po ataku.
        let removed = state
            .players
            .iter()
            .flat_map(|p| &p.undo)
            .filter_map(|entry| {
                entry.ops.iter().find_map(|op| match op {
                    UndoOp::ShipRemoved { ship, data, .. } if *ship == id => {
                        Some((entry.seq, data))
                    }
                    _ => None,
                })
            });
        let Some((_, data)) = removed.max_by_key(|(seq, _)| *seq) else {
            return false;
        };
        // Bez tarcz manewrów, zakrytych uszkodzeń i tajnych kart stanu.
        let mut ship = data.as_ref().clone();
        ship.damage.retain(|d| d.faceup);
        ship.conditions.retain(|c| c.secret.is_none());
        self.0.insert(id, ship);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;
    use crate::script::{Script, Step};
    use PlayerId::{Guest, Host};
    use icewing_core::action::MAX_UNDO;
    use icewing_core::state::{Counter, Token};
    use icewing_core::{Action, GameId, SaveFile, execute};

    #[test]
    fn lost_ship_survives_undo_limit_and_replay_but_not_restoration() {
        let initial = GameState::new(GameId([42; 16]));
        let mut st = initial.clone();
        let mut log = Vec::new();
        let mut cache = LostShips::default();
        let mut run = |state: &mut GameState, cards: &mut LostShips, who, act| {
            let (entry, events) = execute(state, who, act).unwrap();
            log.push(entry);
            assert!(cards.observe(state, &events));
            events
        };
        let script = Script::parse(include_str!(
            "../../../../docs/scripts/uip-ability-multi.ron"
        ))
        .unwrap();
        for step in script.steps {
            match step {
                Step::Act(a) => run(&mut st, &mut cache, Host, a),
                Step::Guest(step) => match *step {
                    Step::Act(a) => run(&mut st, &mut cache, Guest, a),
                    _ => continue,
                },
                _ => continue,
            };
        }
        let destroy = Action::SetCounter {
            ship: 1,
            counter: Counter::Hull,
            value: 0,
        };
        run(&mut st, &mut cache, Guest, destroy.clone());
        assert_eq!(cache.get(1).unwrap().owner, Host);
        let mut snapshot = LostShips::default();
        snapshot.restore_snapshot(&st);
        assert_eq!(snapshot.get(1), cache.get(1));
        run(
            &mut st,
            &mut cache,
            Host,
            Action::Chat {
                text: "Undo".into(),
            },
        );
        let undo = run(&mut st, &mut cache, Guest, Action::Undo);
        assert!(st.ship(1).is_some(), "{undo:?}");
        assert!(cache.get(1).is_none());
        let charge = Counter::UpgradeCharges(0);
        run(
            &mut st,
            &mut cache,
            Host,
            Action::SetCounter {
                ship: 1,
                counter: charge,
                value: 1,
            },
        );
        let events = run(&mut st, &mut cache, Guest, destroy);
        assert_eq!(cache.get(1).unwrap().counter(charge), 1);
        for _ in 0..MAX_UNDO {
            run(
                &mut st,
                &mut cache,
                Guest,
                Action::AddToken {
                    ship: 2,
                    token: Token::Focus,
                },
            );
        }
        st.validate().unwrap();
        assert!(!LostShips::default().observe(&st, &events));
        let mut game = Game::default();
        game.rebuild_journal(&SaveFile::new(initial.clone(), log));
        assert_eq!(game.lost.get(1), cache.get(1));
        assert_eq!(game.lost.get(1).unwrap().counter(charge), 1);
        game.rebuild_journal(&SaveFile::new(initial, vec![]));
        assert!(game.lost.get(1).is_none());
    }
}
