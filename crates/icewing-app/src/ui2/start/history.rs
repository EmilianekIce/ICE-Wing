//! Zapisy graczy w menu. Dzielimy odtworzenie długiego logu na kilka klatek
//! także na WWW, gdzie wczytywanie i rysowanie dzielą jeden wątek.

use std::{collections::BTreeSet, path::PathBuf, time::Duration, vec::IntoIter};

use bevy::platform::time::Instant;
use icewing_core::{
    GameId, GameState, LogEntry, PlayerId, SaveFile,
    log::replay_saved_entry,
    rules::mission::{self, Scenario},
};

use crate::{
    game::solo::Config,
    profile::{self, Profile, SaveEntry},
    text as t,
};

pub(super) fn started(st: &GameState) -> bool {
    st.squads_ready() || st.ships.values().any(|ship| ship.card.is_none())
}

pub(super) struct SaveRow {
    pub(super) path: PathBuf,
    pub(super) line: String,
    pub(super) age: String,
    pub(super) resumable: bool,
    pub(super) solo_battle: Option<(Scenario, u16)>,
    pub(super) online_battle: bool,
    pub(super) mirror_match: bool,
}

impl SaveRow {
    fn new(entry: SaveEntry, state: &GameState) -> Self {
        let scenario = if state.phase == icewing_core::state::Phase::Setup
            && state.mission.scenario == Scenario::Manual
        {
            crate::game::online_battle(&entry.path).unwrap_or(Scenario::Manual)
        } else {
            state.mission.scenario
        };
        let campaign = scenario.is_campaign().then_some((scenario, state.round));
        let factions =
            PlayerId::ALL.map(|p| state.player(p).squad.as_ref().map(|q| q.faction.as_str()));
        // Earlier trilogy saves keep the two original squads on Continue.
        let mirror_match = matches!(
            (scenario, factions),
            (Scenario::Trilogy(_), [Some(a), Some(b)]) if a == b
        );
        let mut line = if let Some((battle, round)) = campaign {
            let result = if state.mission.finished() && matches!(battle, Scenario::Trilogy(_)) {
                let [a, b] = [entry.role, entry.role.opponent()].map(|p| state.player(p).score);
                let label = match mission::result(state).and_then(|r| r.winner()) {
                    Some(p) if p == entry.role => "Victory",
                    Some(_) => "Defeat",
                    None => "Draw",
                };
                format!("{label} {a}–{b} · ")
            } else if state.mission.finished() {
                match mission::result(state)
                    .and_then(|r| r.winner())
                    .and_then(|p| state.player(p).squad.as_ref())
                {
                    Some(squad) => format!("{} victory · ", t::faction(&squad.faction)),
                    None => "Final · ".to_owned(),
                }
            } else {
                String::new()
            };
            format!("{} · {result}Round {round}", t::scenario_name(battle))
        } else {
            let line = t::save_line(state.round, state.phase, factions);
            if state.mission.finished() {
                let [a, b] = PlayerId::ALL.map(|p| state.player(p).score);
                format!("Final · {a}–{b} · {line}")
            } else {
                line
            }
        };
        if mirror_match {
            line.push_str(" · Mirror match");
        }
        let solo = Config::from_path(&entry.path);
        let blitz =
            scenario == Scenario::Blitzwing || solo.as_ref().is_some_and(Config::is_blitzwing);
        if blitz {
            line = format!("Blitzwing · {line}");
        }
        let online_battle = (campaign.is_some() || blitz) && solo.is_none();
        if online_battle {
            let role = if entry.role == PlayerId::Host {
                "Host"
            } else {
                t::GUEST
            };
            line = format!("Online · {role} · {line}");
        } else if entry.role == PlayerId::Guest {
            line = format!("{} · {line}", t::GUEST);
        } else if let Some(config) = &solo {
            let prefix = if campaign.is_some() { "Solo · " } else { "" };
            line = format!("{prefix}{} · {line}", config.name());
        }
        let age = entry
            .modified
            .and_then(|m| m.elapsed().ok())
            .map_or_else(String::new, |d| t::ago(d.as_secs()));
        Self {
            path: entry.path,
            line,
            age,
            // End zamyka każdą rundę. Dopiero potwierdzenie wyniku kończy partię.
            resumable: entry.role == PlayerId::Host && !state.mission.finished(),
            solo_battle: campaign.filter(|_| solo.is_some()),
            online_battle,
            mirror_match,
        }
    }
}

struct Reading {
    entry: SaveEntry,
    state: GameState,
    log: IntoIter<LogEntry>,
    legacy_until: u64,
}

impl Reading {
    fn open(entry: SaveEntry) -> Option<Box<Self>> {
        let save = SaveFile::from_bytes(&profile::read(&entry.path).ok()?).ok()?;
        // Jak w SaveFile::checked_restore, sprawdzamy też migawkę i granicę
        // starszych reguł. Wadliwy log wyklucza cały zapis, także z Continue.
        save.snapshot.validate().ok()?;
        let log = save.log_since_snapshot;
        if save.legacy_setup_until > log.last().map_or(0, |e| e.seq) {
            return None;
        }
        save.snapshot.seq.checked_add(log.len() as u64)?;
        Some(Box::new(Self {
            entry,
            state: save.snapshot,
            log: log.into_iter(),
            legacy_until: save.legacy_setup_until,
        }))
    }
}

#[derive(Default)]
pub(super) struct History {
    files: IntoIter<SaveEntry>,
    reading: Option<Box<Reading>>,
    rows: Vec<SaveRow>,
    guest_games: BTreeSet<GameId>,
}

impl History {
    pub(super) fn refresh(&mut self, profile: &Profile) {
        *self = Self {
            files: profile.game_saves().into_iter(),
            ..Self::default()
        };
    }

    pub(super) fn rows(&self) -> &[SaveRow] {
        &self.rows
    }

    pub(super) fn latest(&self) -> Option<&SaveRow> {
        self.rows.iter().find(|row| row.resumable)
    }

    pub(super) fn loading(&self) -> bool {
        self.reading.is_some() || self.files.len() > 0
    }

    /// Zwraca true, dopóki potrzeba kolejnej klatki. Dodajemy tylko sprawdzone
    /// wiersze od najnowszego, więc pierwszy dostępny Continue już się nie zmieni.
    pub(super) fn advance(&mut self) -> bool {
        let start = Instant::now();
        while self.loading() {
            self.step();
            if start.elapsed() >= Duration::from_millis(2) {
                break;
            }
        }
        self.loading()
    }

    fn step(&mut self) {
        let Some(mut item) = self.reading.take() else {
            self.reading = self.files.next().and_then(Reading::open);
            return;
        };
        if let Some(entry) = item.log.next() {
            if let Ok((state, _)) = replay_saved_entry(item.state, &entry, item.legacy_until) {
                item.state = state;
                self.reading = Some(item);
            }
            return;
        }
        let st = &item.state;
        // Pusty stół, czat i czekanie na pierwszą eskadrę nie są partią.
        // W trybie diagnostycznym statki testowe nie mają kart ani listy.
        if !started(st) {
            return;
        }
        if st.validate().is_err() {
            return;
        }
        // Migracja zachowuje starsze zapisy gościa z tą samą partią.
        if item.entry.role == PlayerId::Guest && !self.guest_games.insert(st.game_id) {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        let host = item.entry.role == PlayerId::Host;
        let row = SaveRow::new(item.entry, st);
        #[cfg(target_arch = "wasm32")]
        if host {
            crate::web::mark_resume(&row.path, row.resumable);
        }
        self.rows.push(row);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use icewing_core::{Action, execute, rules::mission, squad::Squad, state::Phase};
    use std::fs;

    fn setup() -> SaveFile {
        let mut st = GameState::new(GameId([4; 16]));
        let mut save = SaveFile::new(st.clone(), vec![]);
        for player in PlayerId::ALL {
            let ship = crate::testships::test_card("Kestrel", 4, &["Front Arc"]);
            let squad = Squad {
                faction: ship.faction.clone(),
                points: ship.points,
                name: String::new(),
                points_set: String::new(),
                ships: vec![ship],
                extras: vec![],
            };
            let (entry, _) =
                execute(&mut st, player, Action::SpawnSquad { player, squad }).unwrap();
            save.log_since_snapshot.push(entry);
        }
        save
    }

    fn append(save: &mut SaveFile, action: Action) {
        let mut st = save.checked_restore().unwrap();
        let (entry, _) = execute(&mut st, PlayerId::Host, action).unwrap();
        save.log_since_snapshot.push(entry);
    }

    fn finished() -> SaveFile {
        let mut save = setup();
        append(
            &mut save,
            Action::SetPhase {
                phase: Phase::End,
                round: mission::LAST_ROUND,
            },
        );
        append(&mut save, Action::NextPhase);
        assert!(save.checked_restore().unwrap().mission.finished());
        save
    }

    #[test]
    fn only_a_confirmed_finish_removes_continue_even_for_solo() {
        let row = |save: &SaveFile| {
            SaveRow::new(
                SaveEntry {
                    role: PlayerId::Host,
                    path: "host-ai-ace-empire-0123456789abcdef.icesave".into(),
                    modified: None,
                },
                &save.checked_restore().unwrap(),
            )
        };
        let mut save = setup();
        assert!(row(&save).resumable);
        append(
            &mut save,
            Action::SetPhase {
                phase: Phase::End,
                round: 1,
            },
        );
        assert!(row(&save).resumable);
        let mut save = finished();
        let final_row = row(&save);
        assert!(!final_row.resumable);
        assert!(final_row.line.starts_with("AI · Ace · Final"));
        assert!(final_row.age.is_empty());
        append(&mut save, Action::Undo);
        let st = save.checked_restore().unwrap();
        assert!(mission::result(&st).is_some());
        assert!(row(&save).resumable);
    }

    #[test]
    fn continue_skips_lobbies_corruption_guest_replays_and_newer_completed_games() {
        let dir = std::env::temp_dir().join(format!(
            "icewing-history-{}",
            profile::hex(&icewing_net::random_bytes::<8>())
        ));
        let profile = Profile::new(Some(&dir));
        fs::create_dir_all(profile.saves_dir()).unwrap();
        let write = |name: &str, save: &SaveFile| {
            fs::write(profile.saves_dir().join(name), save.to_bytes()).unwrap();
        };
        let mut empty = SaveFile::new(GameState::new(GameId::default()), vec![]);
        write("host-lobby.icesave", &empty);
        append(
            &mut empty,
            Action::Chat {
                text: "hello".into(),
            },
        );
        write("host-chat.icesave", &empty);
        let mut bad = setup();
        bad.log_since_snapshot[1].hash_after[0] ^= 1;
        write("host-corrupt.icesave", &bad);
        fs::write(profile.saves_dir().join("host-short.icesave"), [1]).unwrap();
        let mut history = History::default();
        history.refresh(&profile);
        while history.advance() {}
        assert!(history.rows().is_empty());
        assert!(history.latest().is_none());

        let ongoing = setup();
        let path = profile.host_save(ongoing.snapshot.game_id);
        fs::write(&path, ongoing.to_bytes()).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let done = finished();
        for i in 0..5 {
            write(&format!("host-{i}.icesave"), &done);
        }
        write("guest-v26-old.icesave", &ongoing);
        write("guest-v27-old.icesave", &ongoing);
        write("unknown.icesave", &ongoing);
        history.refresh(&profile);
        assert!(history.loading());
        while history.advance() {}
        assert_eq!(history.rows().len(), 7);
        assert_eq!(history.latest().unwrap().path, path);
        assert!(history.rows()[..6].iter().all(|row| !row.resumable));
        assert!(
            history
                .rows()
                .iter()
                .any(|row| row.line.starts_with("Guest"))
        );

        fs::write(path, done.to_bytes()).unwrap();
        history.refresh(&profile);
        while history.advance() {}
        assert!(history.latest().is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
