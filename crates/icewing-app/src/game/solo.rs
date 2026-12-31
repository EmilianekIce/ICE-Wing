//! Adapter between the opponent's public view and its own guest session.
use super::{Game, NetSettings, Pack, Profile, TOAST_SECONDS, Toast, hex, host_config};
use crate::{
    data_update::AppSettings,
    dice3d::DiceTable,
    pointer::Pointers,
    table::{FrozenFlight, ShipAnim},
    ui2::{card_dock::CardsUi, game_menu::Overlays},
};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use icewing_ai::{Decision, Level, Pilot};
use icewing_core::{
    Action, GameId, PlayerId,
    rules::obstacle::valid_selection,
    squad::Squad,
    state::Phase,
    xws::{Resolved, SquadList},
};
use icewing_net::Session;
use std::path::{Path, PathBuf};

mod catalog;
mod pace;
pub(crate) mod random;
mod tournaments;

pub use pace::Prompt;

pub(crate) fn lists() -> &'static [(&'static str, &'static str)] {
    catalog::LISTS
}

pub(crate) fn tournaments() -> &'static [(&'static str, &'static str)] {
    tournaments::LISTS
}

pub const LEVELS: [Level; 5] = [
    Level::Cadet,
    Level::Pilot,
    Level::Ace,
    Level::Expert,
    Level::Master,
];

// Older saves can still need the original opponent before squad exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Squadron {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    level: Level,
    source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Patrol(Squadron),
    // The chosen squad, never an instruction to draw again. Once exchanged,
    // both complete squads are part of the shared save.
    Imported {
        selection: Option<Box<Squad>>,
        obstacles: Vec<String>,
    },
}

impl Config {
    pub fn imported(level: Level, list: &SquadList, resolved: &Resolved) -> Self {
        Self {
            level,
            source: Source::Imported {
                selection: Some(Box::new(resolved.squad.clone())),
                obstacles: if valid_selection(&list.obstacles) {
                    list.obstacles.clone()
                } else {
                    Vec::new()
                },
            },
        }
    }

    pub fn name(&self) -> String {
        format!("AI · {:?}", self.level)
    }

    // Keep solo saves in Continue without changing the replay or wire formats.
    pub(super) fn save_path(&self, profile: &Profile, id: GameId) -> PathBuf {
        // A save between squad exchange and obstacle selection needs the
        // guest's three setup choices. Only fixed IDs in the rules catalog
        // can enter the filename. Never persist URLs, list names or indices.
        let squad = match &self.source {
            Source::Patrol(p) => format!("{p:?}"),
            Source::Imported { obstacles, .. } if valid_selection(obstacles) => {
                format!("custom_{}", obstacles.join("_"))
            }
            Source::Imported { .. } => "custom".into(),
        };
        let tag = format!("host-ai-{:?}-{squad}", self.level).to_lowercase();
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
        let source = match parts.next()? {
            "empire" => Source::Patrol(Squadron::Empire),
            "rebels" => Source::Patrol(Squadron::Rebels),
            tag if tag == "custom" || tag.starts_with("custom_") => {
                let obstacles: Vec<String> = tag.split('_').skip(1).map(String::from).collect();
                if !obstacles.is_empty() && !valid_selection(&obstacles) {
                    return None;
                }
                Source::Imported {
                    selection: None,
                    obstacles,
                }
            }
            _ => return None,
        };
        Some(Self { level, source })
    }
}

pub struct Opponent {
    pilot: Pilot,
    task: Option<Task<(Pilot, Option<Decision>)>>,
    // A reply to a position superseded by a human action (including Undo)
    // must never be submitted. Idle positions are evaluated just once.
    position: Option<u64>,
    waiting: Option<pace::Waiting>,
    retry: Option<u64>,
}

impl Opponent {
    pub(super) fn new(pilot: Pilot) -> Self {
        Self {
            pilot,
            task: None,
            position: None,
            waiting: None,
            retry: None,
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
    let (cfg, path) = host_config(settings, load, pack, Some(&config))?;
    let (host, mut guest) = Session::local_pair(
        cfg,
        &config.name(),
        Some(path.with_extension("ai.icesecret")),
    )
    .map_err(|e| e.to_string())?;
    let (selection, obstacles) = match config.source {
        Source::Patrol(p) => {
            let (list, resolved) = icewing_data::squad::import(p.xws(), data, None)
                .map_err(|e| format!("{} · {e}", p.label()))?;
            (Some(Box::new(resolved.squad)), list.obstacles)
        }
        Source::Imported {
            selection,
            obstacles,
        } => (selection, obstacles),
    };
    if !host.state().squads_ready() {
        // The guest is still synchronizing. Stage the list after receiving
        // the host snapshot, including on resume before squad exchange.
        guest.poll();
        if !guest.is_live() {
            return Err("Could not start the AI player.".into());
        }
        guest.propose(Action::SpawnSquad {
            player: PlayerId::Guest,
            squad: *selection.ok_or("This save predates squad exchange. Start a new solo game.")?,
        });
        if guest.pending_squad().is_none() {
            return Err("Could not verify the AI squad.".into());
        }
    }
    game.solo = Some(Opponent::new(Pilot::new(config.level, obstacles)));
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

#[allow(clippy::too_many_arguments)] // Bevy system parameters
pub(super) fn think(
    mut game: ResMut<Game>,
    time: Res<Time>,
    settings: Res<AppSettings>,
    dice: Option<Res<DiceTable>>,
    flights: Query<(), (With<ShipAnim>, Without<FrozenFlight>)>,
    overlays: Option<Res<Overlays>>,
    cards: Option<Res<CardsUi>>,
    net: Res<NetSettings>,
    pointers: ResMut<Pointers>,
) {
    if game.solo.is_none() {
        return;
    }
    let practice = game.practice;
    let blocked = !practice
        && (!flights.is_empty()
            || !game.anims.is_empty()
            || dice.is_some_and(|d| !d.all_settled() || !game.dice_events.is_empty())
            || cards.is_some_and(|c| c.menu.is_some())
            || overlays.is_some_and(|o| o.settings || o.menu || o.help));
    let Game {
        solo: Some(ai),
        bot: Some(guest),
        session: Some(host),
        dice_queue,
        rolling_to,
        toasts,
        ..
    } = &mut *game
    else {
        return;
    };
    let st = guest.state();
    if !guest.is_live()
        || !guest.is_live_game()
        || guest.clock_paused()
        || host.clock_paused()
        || host.state().seq != st.seq
        || !dice_queue.is_empty()
        || rolling_to.is_some()
        || guest.pending_proposals() != 0
        || guest.phase_ready(PlayerId::Guest)
        || !st.rolls.is_empty()
        || !st.squads_ready()
        || st.mission.finished()
    {
        ai.interrupted();
        return;
    }
    if ai.new_position(st.seq) {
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
    if let Some(task) = &mut ai.task
        && let Some((pilot, decision)) = check_ready(task)
    {
        ai.task = None;
        ai.pilot = pilot;
        ai.waiting = decision
            .or_else(|| {
                guest
                    .can_confirm_phase()
                    .is_ok()
                    .then_some(Decision::Play(Action::NextPhase))
            })
            .map(pace::Waiting::new);
    }
    let Some(d) = ai.advance(st, settings.bot_pace, practice, blocked, time.delta_secs()) else {
        return;
    };
    if !submit(guest, d) {
        toasts.push(Toast {
            text: "The AI player's private save is missing or incomplete.".into(),
            left: TOAST_SECONDS * 2.,
        });
    } else if !practice {
        // Local proposals are already in the host's queue. Sequence this one
        // before the next UI input can change the position it was approved for.
        // Use the ordinary poll path for validation, replay, and animation.
        super::poll_sessions(game, net, pointers);
    }
}

#[cfg(test)]
mod arena;

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn custom_squad_is_locked_before_player_import_and_resumes_with_its_obstacles() {
        let data = icewing_data::PackData::load(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack"),
        )
        .unwrap();
        let xws = r#"{
            "name":"private/source", "faction":"rebelalliance",
            "obstacles":["gascloud3","yt2400debris0","pomdebris3"],
            "pilots":[{"id":"aceone"},{"id":"novapilot-xwa"}]
        }"#;
        let (list, resolved) = icewing_data::squad::import(xws, &data, None).unwrap();
        let pack = Pack {
            active: crate::pack::active_from(data),
            ..Pack::default()
        };
        let dir = std::env::temp_dir().join(format!(
            "solo-import-{:x}",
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
        let config = Config::imported(Level::Master, &list, &resolved);
        let (mut host, path) = start(&mut game, &settings, None, &pack, config).unwrap();
        assert_eq!(path.parent(), Some(settings.profile.saves_dir().as_path()));
        assert!(
            !path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .contains("private")
        );
        let guest = game.bot.as_mut().unwrap();
        assert_eq!(guest.pending_squad(), Some(&resolved.squad));
        host.poll();
        assert!(host.state().ships.is_empty());
        host.propose(Action::SpawnSquad {
            player: PlayerId::Host,
            squad: resolved.squad,
        });
        for _ in 0..3 {
            guest.poll();
            host.poll();
        }
        assert!(host.state().squads_ready());
        let hash = host.confirmed_hash();
        assert_eq!(hash, guest.confirmed_hash());
        drop((host, game));

        let resumed = Config::from_path(&path).unwrap();
        assert_eq!(resumed.level, Level::Master);
        let mut game = Game::default();
        let (mut host, _) = start(&mut game, &settings, Some(&path), &pack, resumed).unwrap();
        let guest = game.bot.as_mut().unwrap();
        guest.poll();
        assert_eq!(host.confirmed_hash(), hash);
        assert_eq!(guest.confirmed_hash(), hash);
        assert!(guest.pending_squad().is_none());
        guest.poll();
        let decision = game
            .solo
            .as_mut()
            .unwrap()
            .pilot
            .decide(guest.state(), PlayerId::Guest);
        assert_eq!(
            decision,
            Some(Decision::Play(Action::SelectObstacles {
                xws: list.obstacles
            }))
        );
        // A submitted reply reaches both sessions in this same update,
        // through a single ordinary log entry.
        host.poll();
        let seq = host.state().seq;
        let ai = game.solo.as_mut().unwrap();
        ai.new_position(seq);
        ai.waiting = decision.map(pace::Waiting::new);
        game.session = Some(host);
        let mut world = World::new();
        world.insert_resource(game);
        world.insert_resource(settings);
        world.init_resource::<Time>();
        world.init_resource::<AppSettings>();
        world.init_resource::<Pointers>();
        world.run_system_once(think).unwrap();
        let game = world.resource::<Game>();
        let host = game.session.as_ref().unwrap();
        let guest = game.bot.as_ref().unwrap();
        assert_eq!(host.state().seq, seq + 1);
        assert_eq!(guest.state().seq, seq + 1);
        assert_eq!(guest.pending_proposals(), 0);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        assert_eq!(host.log().last().unwrap().actor, PlayerId::Guest);
        assert_eq!(
            crate::hud::undo_session(host, Some(guest)).me(),
            PlayerId::Guest
        );
        use crate::data_update::{CardData, DataOptions};
        use crate::game::{GameCmd, GameInbox, handle_inbox};
        world.insert_resource(CardData::init(&DataOptions {
            profile_dir: &dir,
            explicit_dir: true,
            bundle_only: true,
            pack_dir: None,
            no_pack: true,
            offline: true,
            headless: true,
            check_updates: false,
        }));
        world.insert_resource(pack);
        world.insert_resource(GameInbox(vec![GameCmd::Propose(Action::Undo)]));
        assert!(!world.resource::<AppSettings>().bot_pace.manual);
        world.run_system_once(handle_inbox).unwrap();
        assert!(world.resource::<AppSettings>().bot_pace.manual);
        let mut game = world.resource_mut::<Game>();
        let Game {
            session: Some(host),
            bot: Some(guest),
            ..
        } = &mut *game
        else {
            unreachable!()
        };
        guest.poll();
        host.poll();
        guest.poll();
        // The confirmed obstacle selection is final even when undoing the bot's last action.
        assert_eq!(host.state().seq, seq + 1);
        assert_eq!(host.state().obstacles.tokens.len(), 3);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        host.state().validate().unwrap();
        assert_eq!(
            host.save_file().checked_live_restore().unwrap(),
            *host.state()
        );
        drop(world);
        std::fs::remove_dir_all(dir).unwrap();
    }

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
        let xws = random::draw(pack.data().unwrap(), Some("galacticempire"), "").unwrap();
        let (list, opponent) =
            icewing_data::squad::import(&xws, pack.data().unwrap(), None).unwrap();
        let config = Config::imported(Level::default(), &list, &opponent);
        let (mut host, path) = start(&mut game, &settings, None, &pack, config).unwrap();
        assert!(Config::from_path(&path).is_some());
        let guest = game.bot.as_mut().unwrap();
        assert_eq!(guest.pending_squad(), Some(&opponent.squad));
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
        assert_eq!(host.state().ships.len(), 4 + opponent.squad.ships.len());
        assert_eq!(
            host.state().player(PlayerId::Guest).squad,
            Some(opponent.squad.info())
        );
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
                let config = Config {
                    level,
                    source: Source::Patrol(squad),
                };
                assert_eq!(
                    Config::from_path(&config.save_path(&profile, game)),
                    Some(config)
                );
            }
        }
    }
}
