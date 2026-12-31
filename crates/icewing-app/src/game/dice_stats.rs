//! Szczęście w walce liczymy z ujawnień, przed wydaniem żetonów i innymi
//! zmianami ścianek. Ani końcowy stan tacek, ani skrócony tekst dziennika
//! nie wystarczą do odtworzenia tych wartości.
use std::collections::BTreeMap;

use icewing_core::{
    Event, GameState, PlayerId,
    state::{DieColor, DieFace, RollId, RollOutcome, RollSpec, UndoOp},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    points: u64,
    pub dice: u32,
}

impl Counts {
    /// Skala wyłącznie do podsumowania. Średnią odniesienia wyliczamy z
    /// ośmiu rzeczywistych ścianek, z tymi samymi wagami co wynik gracza.
    pub fn weight(face: DieFace) -> u64 {
        match face {
            DieFace::Crit | DieFace::Evade => 100,
            DieFace::Hit => 80,
            DieFace::Focus => 10,
            DieFace::Blank => 0,
        }
    }

    fn new(faces: &[DieFace]) -> Self {
        let points = faces.iter().copied().map(Self::weight).sum();
        Self {
            points,
            dice: faces.len() as u32,
        }
    }

    pub fn percent(self) -> Option<f32> {
        (self.dice > 0).then(|| self.points as f32 / self.dice as f32)
    }

    pub fn expected(color: DieColor) -> f32 {
        Self::new(&color.faces()).percent().unwrap()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Totals {
    by_color: [[Counts; 2]; 2],
    pub partial: bool,
}

impl Totals {
    pub fn players(&self, color: DieColor) -> [Counts; 2] {
        self.by_color[color as usize]
    }

    fn pool(&mut self, roll: &Roll) -> &mut Counts {
        &mut self.by_color[roll.color as usize][usize::from(roll.owner.index())]
    }
}

#[derive(Clone, Copy)]
struct Roll {
    owner: PlayerId,
    color: DieColor,
    counts: Counts,
}

#[derive(Default)]
pub(crate) struct DiceStats {
    totals: Totals,
    // Id pierwotnego rzutu określa właściciela także przy przerzucie wymuszonym
    // przez rywala. Własne id przerzutu pozwala cofnąć tylko jego wynik.
    rolls: BTreeMap<RollId, Roll>,
}

impl DiceStats {
    pub fn from_snapshot(state: &GameState) -> Self {
        let mut stats = Self::default();
        stats.totals.partial = state.seq > 0;
        for (&id, pending) in &state.rolls {
            stats.commit(id, pending.owner, &pending.spec);
        }
        // Przy migawce z połowy ataku przyszłe przerzuty nadal mają właściciela.
        // Początkowych ścianek sprzed migawki nie znamy.
        if let Some(attack) = &state.attack {
            for id in [attack.attack_roll, attack.defense_roll]
                .into_iter()
                .flatten()
            {
                if let Some(result) = state.roll_results.get(&id)
                    && let RollOutcome::Dice { color, .. } = result.outcome
                {
                    stats.rolls.insert(
                        id,
                        Roll {
                            owner: result.owner,
                            color,
                            counts: Counts::default(),
                        },
                    );
                }
            }
        }
        stats
    }

    pub fn totals(&self) -> &Totals {
        &self.totals
    }

    fn commit(&mut self, id: RollId, owner: PlayerId, spec: &RollSpec) {
        let color = match spec {
            RollSpec::Attack { .. } => DieColor::Red,
            RollSpec::Defense { .. } => DieColor::Green,
            _ => return,
        };
        self.rolls.insert(
            id,
            Roll {
                owner,
                color,
                counts: Counts::default(),
            },
        );
    }

    fn reveal(&mut self, id: RollId, of: RollId, faces: &[DieFace]) {
        let Some(&original) = self.rolls.get(&of) else {
            return;
        };
        let counts = Counts::new(faces);
        let pool = self.totals.pool(&original);
        pool.points += counts.points;
        pool.dice += counts.dice;
        self.rolls.insert(id, Roll { counts, ..original });
    }

    pub fn observe(&mut self, events: &[Event]) {
        for event in events {
            match event {
                Event::RollCommitted { roll, owner, spec } => self.commit(*roll, *owner, spec),
                Event::DiceRolled { roll, faces, .. } => self.reveal(*roll, *roll, faces),
                Event::DiceAdded {
                    roll, of, faces, ..
                }
                | Event::DiceRerolled {
                    roll, of, faces, ..
                } => self.reveal(*roll, *of, faces),
                Event::Undone {
                    applied: true, ops, ..
                } => {
                    for op in ops {
                        if let UndoOp::Roll { roll, .. } = op
                            && let Some(sample) = self.rolls.remove(roll)
                        {
                            let pool = self.totals.pool(&sample);
                            pool.points -= sample.counts.points;
                            pool.dice -= sample.counts.dice;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game::Game,
        script::{Script, Step},
    };
    use DieColor::{Green, Red};
    use DieFace::{Blank, Crit, Evade, Focus, Hit};
    use PlayerId::{Guest, Host};
    use icewing_core::{
        Action, GameId, SaveFile, execute,
        fair::{Secrets, contribute},
    };

    #[test]
    fn luck_weights_each_raw_combat_face_including_rerolls() {
        assert_eq!(Counts::expected(Red), 45.);
        assert_eq!(Counts::expected(Green), 40.);
        assert_eq!(
            [Crit, Hit, Focus, Blank, Evade].map(Counts::weight),
            [100, 80, 10, 0, 100]
        );
        assert_eq!(Counts::default().percent(), None);
        let mut stats = DiceStats::default();
        stats.observe(&[
            Event::FirstPlayerRolled {
                roll: 1,
                owner: Host,
                winner: Guest,
                host: vec![Blank; 6],
                guest: vec![Crit; 6],
            },
            Event::RollCommitted {
                roll: 2,
                owner: Guest,
                spec: RollSpec::Ability {
                    color: Red,
                    count: 1,
                },
            },
            Event::DiceRolled {
                roll: 2,
                owner: Guest,
                color: Red,
                faces: vec![Hit],
            },
            Event::RollCommitted {
                roll: 3,
                owner: Host,
                spec: RollSpec::Attack { count: 4 },
            },
            Event::DiceRolled {
                roll: 3,
                owner: Host,
                color: Red,
                faces: vec![Hit, Crit, Focus, Blank],
            },
            Event::DieFaceSet {
                roll: 3,
                die: 2,
                from: Focus,
                to: Hit,
            },
            Event::RollCommitted {
                roll: 4,
                owner: Guest,
                spec: RollSpec::Defense { count: 2 },
            },
            Event::DiceRolled {
                roll: 4,
                owner: Guest,
                color: Green,
                faces: vec![Focus, Blank],
            },
        ]);
        assert_eq!(
            stats.totals().players(Red).map(Counts::percent),
            [Some(47.5), None]
        );
        assert_eq!(
            stats.totals().players(Green).map(Counts::percent),
            [None, Some(5.)]
        );
        stats.observe(&[Event::DiceRerolled {
            roll: 5,
            of: 4,
            owner: Host,
            dice: vec![0, 1],
            faces: vec![Evade, Blank],
        }]);
        let undo = |applied| Event::Undone {
            of_seq: 20,
            ops: vec![UndoOp::Roll {
                roll: 5,
                target: 4,
                before: None,
                after: None,
            }],
            applied,
            moved: None,
        };
        stats.observe(&[undo(false)]);
        assert_eq!(
            stats.totals().players(Green).map(Counts::percent),
            [None, Some(27.5)]
        );
        stats.observe(&[undo(true)]);
        assert_eq!(
            stats.totals().players(Green)[1],
            Counts {
                points: 10,
                dice: 2
            }
        );
    }

    #[test]
    fn a_real_combat_roll_survives_reload_and_disappears_on_undo() {
        let start = GameState::new(GameId([23; 16]));
        let mut state = start.clone();
        let mut live = DiceStats::default();
        let mut log = vec![];
        let step = |st: &mut GameState, stats: &mut DiceStats, log: &mut Vec<_>, who, action| {
            let (entry, events) = execute(st, who, action).unwrap();
            log.push(entry);
            stats.observe(&events);
        };
        let script =
            Script::parse(include_str!("../../../../docs/scripts/e12b-no-pack.ron")).unwrap();
        for item in script.steps {
            let (actor, action) = match item {
                Step::Act(a) => (Host, a),
                Step::Guest(s) => match *s {
                    Step::Act(a) => (Guest, a),
                    _ => continue,
                },
                Step::Engage {
                    ship,
                    target,
                    weapon,
                } => (
                    Host,
                    Action::Engage {
                        ship,
                        target,
                        weapon: weapon.unwrap_or_default(),
                    },
                ),
                _ => continue,
            };
            step(&mut state, &mut live, &mut log, actor, action);
        }
        let seed_a = [31; 32];
        let roll = state.next_roll;
        let commit = Secrets::new(state.game_id).commit_roll(RollSpec::Attack { count: 3 }, seed_a);
        step(&mut state, &mut live, &mut log, Host, commit);
        step(
            &mut state,
            &mut live,
            &mut log,
            Guest,
            contribute(roll, [18; 32]),
        );
        let partial = state.clone();
        step(
            &mut state,
            &mut live,
            &mut log,
            Host,
            Action::RollReveal { roll, seed_a },
        );
        let RollOutcome::Dice { faces, .. } = &state.roll_results[&roll].outcome else {
            panic!()
        };
        assert_eq!(
            live.totals().players(Red),
            [Counts::new(faces), Counts::default()]
        );
        let mut game = Game::default();
        game.rebuild_journal(&SaveFile::new(partial, vec![log.last().unwrap().clone()]));
        assert!(game.dice_stats.totals().partial);
        assert_eq!(
            game.dice_stats.totals().players(Red),
            live.totals().players(Red)
        );
        step(
            &mut state,
            &mut live,
            &mut log,
            Guest,
            Action::Chat { text: "ok".into() },
        );
        game.rebuild_journal(&SaveFile::new(start.clone(), log.clone()));
        assert_eq!(game.dice_stats.totals(), live.totals());
        step(&mut state, &mut live, &mut log, Host, Action::Undo);
        state.validate().unwrap();
        let save = SaveFile::new(start, log);
        assert_eq!(save.checked_restore().unwrap(), state);
        game.rebuild_journal(&save);
        assert_eq!(game.dice_stats.totals(), live.totals());
        assert_eq!(live.totals(), &Totals::default());
    }
}
