//! Adapter between the opponent's public view and its own guest session.
use super::{Game, NetSettings, Pack, Profile, TOAST_SECONDS, Toast, hex, host_config};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use icewing_ai::{Decision, Level, Pilot};
use icewing_core::{Action, GameId, PlayerId, state::Phase};
use icewing_net::Session;
use std::path::{Path, PathBuf};

pub const LEVELS: [Level; 4] = [Level::Cadet, Level::Pilot, Level::Ace, Level::Expert];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Squadron {
    #[default]
    Empire,
    Rebels,
}

impl Squadron {
    pub fn label(self) -> &'static str {
        match self {
            Self::Empire => "Imperial patrol",
            Self::Rebels => "Rebel patrol",
        }
    }

    pub fn xws(self) -> &'static str {
        match self {
            Self::Empire => include_str!("../../../../docs/scripts/solo-empire.json"),
            Self::Rebels => include_str!("../../../../docs/scripts/solo-rebels.json"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    pub level: Level,
    pub squad: Squadron,
}

impl Config {
    pub fn name(self) -> String {
        format!("AI · {:?}", self.level)
    }

    // Keep solo saves in Continue without changing the replay or wire formats.
    pub(super) fn save_path(self, profile: &Profile, id: GameId) -> PathBuf {
        let tag = format!("host-ai-{:?}-{:?}", self.level, self.squad).to_lowercase();
        profile
            .saves_dir()
            .join(format!("{tag}-{}.icesave", hex(&id.0[..8])))
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let mut parts = path
            .file_stem()?
            .to_str()?
            .strip_prefix("host-ai-")?
            .split('-');
        let name = parts.next()?;
        let level = LEVELS
            .into_iter()
            .find(|l| format!("{l:?}").eq_ignore_ascii_case(name))?;
        let squad = match parts.next()? {
            "empire" => Squadron::Empire,
            "rebels" => Squadron::Rebels,
            _ => return None,
        };
        Some(Self { level, squad })
    }
}

pub struct Opponent {
    pilot: Pilot,
    task: Option<Task<(Pilot, Option<Decision>)>>,
    // A reply to a position superseded by a human action (including Undo)
    // must never be submitted. Idle positions are evaluated just once.
    position: Option<u64>,
    delay: f32,
}

impl Opponent {
    pub(super) fn new(pilot: Pilot) -> Self {
        Self {
            pilot,
            task: None,
            position: None,
            delay: 0.,
        }
    }
}

pub(super) fn start(
    game: &mut Game,
    settings: &NetSettings,
    load: Option<&Path>,
    pack: &Pack,
    config: Config,
) -> Result<(Session, PathBuf), String> {
    let data = pack.data().ok_or("AI play requires the card pack.")?;
    let (list, resolved) = icewing_data::squad::import(config.squad.xws(), data, None)
        .map_err(|e| format!("{} · {e}", config.squad.label()))?;
    let (cfg, path) = host_config(settings, load, pack, Some(config))?;
    let (host, mut guest) = Session::local_pair(
        cfg,
        &config.name(),
        Some(path.with_extension("ai.icesecret")),
    )
    .map_err(|e| e.to_string())?;
    if !host.state().squads_ready() {
        // The guest is still synchronizing. Stage the list after receiving
        // the host snapshot, including on resume before squad exchange.
        guest.poll();
        if !guest.is_live() {
            return Err("Could not start the AI player.".into());
        }
        guest.propose(Action::SpawnSquad {
            player: PlayerId::Guest,
            squad: resolved.squad,
        });
        if guest.pending_squad().is_none() {
            return Err("Could not verify the AI squad.".into());
        }
    }
    game.solo = Some(Opponent::new(Pilot::new(config.level, list.obstacles)));
    game.bot = Some(guest);
    Ok((host, path))
}

pub(super) fn submit(guest: &mut Session, decision: Decision) -> bool {
    match decision {
        Decision::Play(action) => guest.propose(action),
        Decision::Roll(spec) => guest.roll(spec),
        Decision::CommitDial(ship, maneuver) => guest.commit_dial(ship, maneuver),
        Decision::RevealDial(ship) => return guest.reveal_dial(ship),
        Decision::CommitCondition(xws) => return guest.commit_condition(&xws),
        Decision::RevealCondition => {
            let Some(input) = guest.reveal_card_input() else {
                return false;
            };
            guest.propose(Action::AbilityInput { input });
        }
    }
    true
}

pub(super) fn think(mut game: ResMut<Game>, time: Res<Time>) {
    let practice = game.practice;
    let Game {
        solo: Some(ai),
        bot: Some(guest),
        toasts,
        ..
    } = &mut *game
    else {
        return;
    };
    if !guest.is_live()
        || !guest.is_live_game()
        || guest.clock_paused()
        || guest.pending_proposals() != 0
        || guest.phase_ready(PlayerId::Guest)
    {
        return;
    }
    let st = guest.state();
    if !st.rolls.is_empty() || !st.squads_ready() || st.mission.finished() {
        return;
    }
    if ai.position != Some(st.seq) {
        ai.position = Some(st.seq);
        ai.delay = if st.phase == Phase::Planning {
            0.06
        } else if st.attack.is_some() {
            0.30
        } else {
            0.46
        };
        let mut pilot = ai.pilot.clone();
        let st = st.clone();
        ai.task = Some(AsyncComputeTaskPool::get().spawn(async move {
            let decision = if practice {
                super::practice::decide(&mut pilot, &st)
            } else {
                pilot.decide(&st, PlayerId::Guest)
            };
            (pilot, decision)
        }));
    }
    ai.delay -= time.delta_secs();
    if ai.delay > 0. {
        return;
    }
    if let Some(task) = &mut ai.task
        && let Some((pilot, decision)) = check_ready(task)
    {
        ai.task = None;
        ai.pilot = pilot;
        if let Some(d) = decision {
            if !submit(guest, d) {
                toasts.push(Toast {
                    text: "The AI player's private save is missing or incomplete.".into(),
                    left: TOAST_SECONDS * 2.,
                });
            }
        } else if guest.can_confirm_phase().is_ok() {
            guest.propose(Action::NextPhase);
        }
    }
}

#[cfg(test)]
mod arena;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn fresh_game_stages_the_opponent_before_the_human_import() {
        let data = icewing_data::PackData::load(&PathBuf::from(
            std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap(),
        ))
        .unwrap();
        let pack = Pack {
            active: crate::pack::active_from(data),
            ..Pack::default()
        };
        let dir = std::env::temp_dir().join(format!(
            "solo-{:x}",
            u64::from_le_bytes(icewing_net::random_bytes())
        ));
        let settings = NetSettings {
            profile: Profile::new(Some(&dir)),
            name: "Player".into(),
            relay: icewing_net::RelayChoice::Disabled,
            bind: None,
            ticket_file: None,
        };
        let mut game = Game::default();
        let (mut host, path) = start(&mut game, &settings, None, &pack, Config::default()).unwrap();
        assert_eq!(Config::from_path(&path), Some(Config::default()));
        let guest = game.bot.as_mut().unwrap();
        assert!(guest.pending_squad().is_some());
        host.poll();
        assert!(host.state().ships.is_empty());
        assert!(host.ticket().is_none());
        let (_, rebels) =
            icewing_data::squad::import(Squadron::Rebels.xws(), pack.data().unwrap(), None)
                .unwrap();
        host.propose(Action::SpawnSquad {
            player: PlayerId::Host,
            squad: rebels.squad,
        });
        for _ in 0..3 {
            guest.poll();
            host.poll();
        }
        assert!(host.state().squads_ready());
        assert_eq!(host.state().ships.len(), 10);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        assert!(!dir.join("host.key").exists());
        drop((host, game));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn continue_keeps_difficulty_and_squad_and_leaves_network_games_alone() {
        let profile = Profile::new(None);
        let game = GameId([23; 16]);
        assert_eq!(Config::from_path(&profile.host_save(game)), None);
        for level in LEVELS {
            for squad in [Squadron::Empire, Squadron::Rebels] {
                let config = Config { level, squad };
                assert_eq!(
                    Config::from_path(&config.save_path(&profile, game)),
                    Some(config)
                );
            }
        }
    }
}
