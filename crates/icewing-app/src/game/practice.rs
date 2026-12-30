//! A disposable tutorial table. Both players use the same commands, phase
//! confirmations and dice protocol as in solo play.
use super::{Game, LineKind, NetSettings, Pack, Role, Session, SessionEvent, base_config, solo};
use icewing_ai::{Decision, Level, Pilot};
use icewing_core::{
    Action, GameState, PlayerId,
    geometry::{Maneuver, Pose},
    rules,
    signal::CardSlot,
    state::{AttackStep, Counter, Phase},
};

const TRAINER: &str = "Training opponent";
const TRAINER_MANEUVER: Maneuver = Maneuver::straight(2);
const SQUADS: [&str; 2] = [
    r#"{"faction":"rebelalliance","pilots":[{
        "id":"lukeskywalker","ship":"t65xwing",
        "upgrades":{"configuration":["servomotorsfoils"],"force-power":["heightenedperception"]}
    }]}"#,
    r#"{"faction":"galacticempire","pilots":[{"id":"deltasquadronpilot","ship":"tieddefender"}]}"#,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lesson {
    Basics,
    Gyros,
    Throttle,
    Convergence,
    Simulator,
}

impl Lesson {
    pub const ALL: [Self; 5] = [
        Self::Basics,
        Self::Gyros,
        Self::Throttle,
        Self::Convergence,
        Self::Simulator,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Basics => "Luke Skywalker · First round",
            Self::Gyros => "Resistance A-wing · Refined Gyrostabilizers",
            Self::Throttle => "Ric Olié · Full Throttle",
            Self::Convergence => "LAAT/i · Fire Convergence",
            Self::Simulator => "Captain Nym · Trajectory Simulator",
        }
    }

    fn squad(self) -> &'static str {
        match self {
            Self::Basics => SQUADS[0],
            Self::Gyros => {
                r#"{"faction":"resistance","pilots":[{"id":"bluesquadronrecruit","ship":"rz2awing"}]}"#
            }
            Self::Throttle => {
                r#"{"faction":"galacticrepublic","pilots":[{"id":"ricolie","ship":"nabooroyaln1starfighter"}]}"#
            }
            Self::Convergence => {
                r#"{"faction":"galacticrepublic","pilots":[{"id":"212thbattalionpilot","ship":"laatigunship"},{"id":"ricolie","ship":"nabooroyaln1starfighter"}]}"#
            }
            Self::Simulator => {
                r#"{"faction":"scumandvillainy","pilots":[{"id":"captainnym","ship":"scurrgh6bomber","upgrades":{"title":["havoc"],"sensor":["trajectorysimulator"],"device":["protonbombs"]}}]}"#
            }
        }
    }

    pub fn current(st: &GameState) -> Self {
        let has = |name| {
            st.ships.values().any(|s| {
                s.owner == PlayerId::Host && s.card.as_ref().is_some_and(|c| c.pilot.xws == name)
            })
        };
        if has("212thbattalionpilot") {
            Self::Convergence
        } else if has("ricolie") {
            Self::Throttle
        } else if has("bluesquadronrecruit") {
            Self::Gyros
        } else if has("captainnym") {
            Self::Simulator
        } else {
            Self::Basics
        }
    }
}

pub(super) fn start(
    game: &mut Game,
    settings: &NetSettings,
    pack: &Pack,
    lesson: Lesson,
) -> Result<(), String> {
    let (host, guest) = table(settings, pack, [lesson.squad(), SQUADS[1]])?;
    game.names.set(PlayerId::Host, &settings.name);
    game.names.set(PlayerId::Guest, TRAINER);
    game.peer_name = Some(TRAINER.into());
    game.session = Some(host);
    game.bot = Some(guest);
    game.solo = Some(solo::Opponent::new(Pilot::new(Level::Cadet, vec![])));
    game.practice = true;
    game.line(None, LineKind::Local, "Tutorial · This game is not saved.");
    Ok(())
}

fn poll(session: &mut Session) -> Result<(), String> {
    for event in session.poll() {
        match event {
            SessionEvent::Rejected { error, .. } => return Err(error.to_string()),
            SessionEvent::Fatal(msg)
            | SessionEvent::HistoryRejected(msg)
            | SessionEvent::Error(msg) => return Err(msg),
            _ => {}
        }
    }
    Ok(())
}

fn table(
    settings: &NetSettings,
    pack: &Pack,
    lists: [&str; 2],
) -> Result<(Session, Session), String> {
    let data = pack
        .data()
        .ok_or("The tutorial needs the card pack. Install the pack and restart ICE-Wing.")?;
    // Do not call host_config here. The tutorial never opens a profile key,
    // creates a save directory or persists either player's private dials.
    let mut config = base_config(settings, Role::Host, pack.data_version());
    config.squad_verifier = pack.squad_verifier();
    let (mut host, mut guest) =
        Session::local_pair(config, TRAINER, None).map_err(|e| e.to_string())?;
    poll(&mut host)?;
    poll(&mut guest)?;
    for (s, list) in [&mut host, &mut guest].into_iter().zip(lists) {
        let (_, cards) = icewing_data::squad::import(list, data, None)
            .map_err(|e| format!("Could not load the tutorial squad. {e}"))?;
        let speed = match (s.me(), list) {
            (PlayerId::Guest, _) => TRAINER_MANEUVER.speed,
            (_, x) if x == Lesson::Throttle.squad() => 3,
            (_, x) if x == SQUADS[0] || !Lesson::ALL.iter().any(|l| l.squad() == x) => 1,
            _ => 2,
        };
        if cards.squad.ships.is_empty()
            || cards.squad.ships.iter().any(|ship| {
                !ship
                    .dial
                    .iter()
                    .any(|d| d.maneuver == Maneuver::straight(speed))
            })
        {
            return Err(
                "The tutorial needs both maneuver dials. Check the installed card pack.".into(),
            );
        }
        s.propose(Action::SpawnSquad {
            player: s.me(),
            squad: cards.squad,
        });
    }
    // Deliver both commitments and the simultaneous squad reveal in memory.
    poll(&mut guest)?;
    poll(&mut host)?;
    poll(&mut guest)?;

    // Only the initial positions on the empty mat bypass deployment zones.
    // At speeds 1 and 2, the ships finish at range 2. The Defender's shields
    // let it return fire even if the player rolls three hits.
    host.set_scripted(true);
    guest.set_scripted(true);
    let lesson = Lesson::current(host.state());
    let positions: Vec<_> = host
        .state()
        .ships
        .iter()
        .map(|(&object, s)| {
            let gunship = s
                .card
                .as_ref()
                .is_some_and(|c| c.pilot.xws == "212thbattalionpilot");
            let pose = if s.owner == PlayerId::Guest {
                Pose::new(
                    0,
                    if lesson == Lesson::Simulator {
                        160_000
                    } else {
                        180_000
                    },
                    180_000,
                )
            } else if gunship {
                Pose::new(-75_000, -230_000, 0)
            } else {
                Pose::new(0, -180_000, 0)
            };
            (object, pose)
        })
        .collect();
    for (object, pose) in positions {
        host.propose(Action::SetPose { object, pose });
    }
    host.propose(Action::NextPhase);
    poll(&mut host)?;
    poll(&mut guest)?;
    host.set_scripted(false);
    guest.set_scripted(false);
    if host.state().phase != Phase::Planning
        || host.confirmed_hash() != guest.confirmed_hash()
        || !host.is_live()
        || !guest.is_live()
    {
        return Err("The tutorial could not start both local players.".into());
    }
    Ok((host, guest))
}

/// Keep Undo available for the player's own decisions, never for the preset
/// setup or the transition into the first Planning phase.
pub(super) fn at_start(session: &Session) -> bool {
    let last = session.state().player(session.me()).undo.last();
    let start = session.log().iter().find(|e| e.action == Action::NextPhase);
    last.zip(start)
        .is_none_or(|(last, start)| last.seq <= start.seq)
}

/// The three practice cards use different timing windows. Resolve slots by
/// XWS, since the importer determines upgrade order. The regular reducer
/// checks the timing and usage limit again after every decision or undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardLesson {
    OpenFoils(u8),
    HeightenedPerception(u8),
    RecoverForce,
}

impl CardLesson {
    pub(crate) fn slot(self) -> CardSlot {
        match self {
            Self::OpenFoils(i) | Self::HeightenedPerception(i) => CardSlot::Upgrade(i),
            Self::RecoverForce => CardSlot::Pilot,
        }
    }
}

pub(crate) fn card_lesson(st: &GameState) -> Option<CardLesson> {
    if st.round != 1 || !st.rolls.is_empty() {
        return None;
    }
    let (&id, ship) = st.ships.iter().find(|(_, u)| u.owner == PlayerId::Host)?;
    let card = ship.card.as_ref()?;
    if card.pilot.xws != "lukeskywalker" {
        return None;
    }
    let upgrade = |name| {
        let index = card.upgrades.iter().position(|u| u.card.xws == name)?;
        u8::try_from(index).ok()
    };
    let lesson = match (st.phase, &st.attack) {
        (Phase::Activation, None) if !ship.activated => {
            let i = upgrade("servomotorsfoils")?;
            if ship.flipped.contains(&i) {
                return None;
            }
            CardLesson::OpenFoils(i)
        }
        (Phase::Engagement, None) if !ship.engaged => {
            CardLesson::HeightenedPerception(upgrade("heightenedperception")?)
        }
        (Phase::Engagement, Some(a))
            if a.defender == id
                && a.step == AttackStep::RollAttack
                && ship.counter(Counter::Force) < card.force =>
        {
            CardLesson::RecoverForce
        }
        _ => return None,
    };
    // The Defender can still owe an action after moving. Check that live
    // restriction as well as the card's own timing before asking for a click.
    let action = Action::UseCardAbility {
        ship: id,
        card: lesson.slot(),
        ability: 0,
    };
    rules::validate_live(st, ship.owner, &action).ok()?;
    rules::check(st, ship.owner, &action).ok()?;
    Some(lesson)
}

pub(super) fn decide(pilot: &mut Pilot, st: &GameState) -> Option<Decision> {
    // Keep the first exchange predictable. Let the usual AI handle all dice
    // windows and choose between attacking and passing based on the real arc.
    if st.round == 1 {
        // The Defender must not close the A-wing's post-action window.
        if st.phase == Phase::Activation
            && Lesson::current(st) == Lesson::Gyros
            && let Some((&ship, s)) = st.ships.iter().find(|(_, s)| s.owner == PlayerId::Host)
            && s.actions.contains(&icewing_core::state::ActionKind::Focus)
            && s.actions.len() == 1
            && rules::check(
                st,
                PlayerId::Host,
                &Action::UseCardAbility {
                    ship,
                    card: CardSlot::ShipAbility,
                    ability: 0,
                },
            )
            .is_ok()
        {
            return None;
        }
        // Luke has to click *before* the attacker rolls. Wait for the
        // confirmed pilot ability, even if the player needs to reopen cards.
        if st.attack.is_some() && card_lesson(st) == Some(CardLesson::RecoverForce) {
            return None;
        }
        if st.phase == Phase::Planning
            && let Some(q) = rules::live_queue(st)
                .into_iter()
                .find(|q| q.current && q.owner == PlayerId::Guest)
        {
            return Some(Decision::CommitDial(q.ship, TRAINER_MANEUVER));
        }
        if let Some(ship) = rules::action_required(st)
            && st.unit_owner(ship) == Some(PlayerId::Guest)
        {
            return Some(Decision::Play(Action::SkipAction { ship }));
        }
    }
    pilot.decide(st, PlayerId::Guest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        abilities_ui,
        pack::active_from,
        profile::Profile,
        ui2::{
            card_dock::card_click_for,
            card_view::{CardClick, CardKey},
        },
    };
    use icewing_core::{action::ShipAction, geometry::Direction, squad::Difficulty};
    use icewing_data::PackData;
    use std::path::PathBuf;

    fn settings() -> NetSettings {
        NetSettings {
            profile: Profile::new(None),
            name: "Player".into(),
            relay: icewing_net::RelayChoice::Disabled,
            bind: None,
            ticket_file: None,
        }
    }

    fn click_lesson(host: &mut Session, pack: &Pack, lesson: CardLesson) {
        let (&ship, before) = host
            .state()
            .ships
            .iter()
            .find(|(_, s)| s.owner == PlayerId::Host)
            .unwrap();
        let force = before.counter(Counter::Force);
        let key = match lesson.slot() {
            CardSlot::Pilot => CardKey::pilot(ship),
            CardSlot::Upgrade(i) => CardKey::upgrade(ship, i),
            _ => unreachable!(),
        };
        let CardClick::Use(button) = card_click_for(host.state(), pack, host.me(), key) else {
            panic!("Expected a single click on {key:?}");
        };
        let click = abilities_ui::use_action(ship, lesson.slot(), &button);
        host.propose(click.clone());
        poll(host).unwrap();
        assert_eq!(card_lesson(host.state()), None);
        let after = &host.state().ships[&ship];
        match lesson {
            CardLesson::OpenFoils(i) => assert!(after.flipped.contains(&i)),
            CardLesson::HeightenedPerception(_) => {
                assert_eq!(after.counter(Counter::Force), force - 1);
                assert_eq!(rules::queue(host.state())[0].initiative, 7);
            }
            CardLesson::RecoverForce => assert_eq!(after.counter(Counter::Force), force + 1),
        }
        host.propose(Action::Undo);
        poll(host).unwrap();
        assert_eq!(card_lesson(host.state()), Some(lesson));
        host.propose(click);
        poll(host).unwrap();
        host.state().validate().unwrap();
    }

    fn play_round(host: &mut Session, guest: &mut Session, turn_away: bool, cards: Option<&Pack>) {
        assert!(host.is_live_game() && guest.is_live_game());
        assert!(host.ticket().is_none() && guest.ticket().is_none());
        assert_eq!(host.state().phase, Phase::Planning);
        assert!(at_start(host));
        let (&ship, _) = host
            .state()
            .ships
            .iter()
            .find(|(_, s)| s.owner == PlayerId::Host)
            .unwrap();
        let maneuver = if turn_away {
            Maneuver::turn(Direction::Right, 2)
        } else {
            Maneuver::straight(1)
        };
        host.commit_dial(ship, maneuver);
        assert!(!at_start(host));
        let mut player = Pilot::new(Level::Cadet, vec![]);
        let mut trainer = Pilot::new(Level::Cadet, vec![]);
        let mut used = Vec::new();
        for _ in 0..200 {
            poll(host).unwrap();
            poll(guest).unwrap();
            let st = host.state();
            if st.phase == Phase::End {
                assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
                st.validate().unwrap();
                let shots: Vec<_> = host
                    .log()
                    .iter()
                    .filter(|e| {
                        matches!(
                            e.action,
                            Action::Engage { .. } | Action::EngageObstructed { .. }
                        )
                    })
                    .map(|e| e.actor)
                    .collect();
                if turn_away {
                    assert!(!shots.contains(&PlayerId::Host));
                } else {
                    assert_eq!(shots, [PlayerId::Host, PlayerId::Guest]);
                }
                if cards.is_some() {
                    use CardLesson::*;
                    assert!(
                        matches!(
                            used.as_slice(),
                            [OpenFoils(_), HeightenedPerception(_), RecoverForce]
                        ),
                        "Unexpected card lessons: {used:?}"
                    );
                }
                return;
            }
            if !st.rolls.is_empty() || guest.pending_proposals() != 0 {
                continue;
            }
            if let Some(pack) = cards
                && let Some(lesson) = card_lesson(st)
            {
                if lesson == CardLesson::RecoverForce {
                    assert!(decide(&mut trainer, guest.state()).is_none());
                    assert!(guest.can_confirm_phase().is_err());
                }
                click_lesson(host, pack, lesson);
                used.push(lesson);
                continue;
            }
            for session in [&mut *host, &mut *guest] {
                let me = session.me();
                if session.phase_ready(me) {
                    continue;
                }
                let st = session.state();
                let decision = if me == PlayerId::Guest {
                    decide(&mut trainer, st)
                } else if rules::action_required(st) == Some(ship) {
                    Some(Decision::Play(if turn_away {
                        Action::SkipAction { ship }
                    } else {
                        Action::PerformAction {
                            ship,
                            action: ShipAction::Focus,
                            difficulty: Difficulty::White,
                        }
                    }))
                } else {
                    player.decide(st, me)
                };
                if let Some(d) = decision {
                    assert!(solo::submit(session, d));
                } else if session.can_confirm_phase().is_ok() {
                    session.propose(Action::NextPhase);
                } else {
                    continue;
                }
                break;
            }
        }
        panic!(
            "Tutorial stalled at {} in {:?}",
            host.state().seq,
            host.state().phase
        );
    }

    #[test]
    fn missing_cards_leave_no_session() {
        let mut game = Game::default();
        let error = start(&mut game, &settings(), &Pack::default(), Lesson::Basics).unwrap_err();
        assert!(error.contains("card pack"));
        assert!(game.session.is_none() && game.bot.is_none() && !game.practice);
    }

    #[test]
    fn training_round_with_and_without_a_target() {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        let squads = [
            r#"{"faction":"rebelalliance","pilots":[{"id":"aceone","ship":"testwing"}]}"#,
            r#"{"faction":"rebelalliance","pilots":[{"id":"novapilot-xwa","ship":"testwing"}]}"#,
        ];
        for turn_away in [false, true] {
            let (mut host, mut guest) = table(&settings(), &pack, squads).unwrap();
            play_round(&mut host, &mut guest, turn_away, None);
        }
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR"]
    fn resistance_coordinate_uses_pz4co_bar_at_range_three_and_beyond_five() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        let squad = r#"{"faction":"resistance","pilots":[{"id":"finn","ship":"resistancetransportpod","upgrades":{"crew":["c3po-crew"]}},{"id":"rosetico","ship":"resistancetransportpod","upgrades":{"crew":["pz4co"]}}]}"#;
        let (host, _) = table(&settings(), &pack, [squad, SQUADS[1]]).unwrap();
        let mut st = host.state().clone();
        st.phase = Phase::Activation;
        for distance in [300_000, 650_000] {
            st.ships.get_mut(&1).unwrap().pose = Pose::new(-distance / 2, 0, 0);
            st.ships.get_mut(&2).unwrap().pose = Pose::new(distance / 2, 0, 0);
            let act = |action| Action::PerformAction {
                ship: 1,
                action,
                difficulty: Difficulty::Red,
            };
            assert_eq!(
                rules::check(&st, PlayerId::Host, &act(ShipAction::CoordinateNoTarget)),
                Err(icewing_core::action::ActionError::CoordinateTargetRequired)
            );
            rules::check(
                &st,
                PlayerId::Host,
                &act(ShipAction::Coordinate { target: 2 }),
            )
            .unwrap();
            let mut plain = st.clone();
            plain
                .ships
                .get_mut(&2)
                .unwrap()
                .card
                .as_mut()
                .unwrap()
                .upgrades
                .clear();
            assert!(
                rules::check(
                    &plain,
                    PlayerId::Host,
                    &act(ShipAction::Coordinate { target: 2 })
                )
                .is_err()
            );
        }
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR"]
    fn advanced_lesson_clicks_with_installed_cards() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        for lesson in Lesson::ALL.into_iter().skip(1) {
            let (mut host, mut guest) =
                table(&settings(), &pack, [lesson.squad(), SQUADS[1]]).unwrap();
            assert_eq!(Lesson::current(host.state()), lesson);
            let ids: Vec<_> = host
                .state()
                .ships
                .iter()
                .filter(|(_, s)| s.owner == PlayerId::Host)
                .map(|(&id, _)| id)
                .collect();
            for id in ids {
                host.commit_dial(
                    id,
                    Maneuver::straight(if lesson == Lesson::Throttle { 3 } else { 2 }),
                );
                poll(&mut host).unwrap();
            }
            let mut player = Pilot::new(Level::Cadet, vec![]);
            let mut trainer = Pilot::new(Level::Cadet, vec![]);
            let mut clicked = false;
            for _ in 0..180 {
                poll(&mut host).unwrap();
                poll(&mut guest).unwrap();
                let st = host.state();
                if st.phase == Phase::End {
                    break;
                }
                if !st.rolls.is_empty() || guest.pending_proposals() != 0 {
                    continue;
                }
                let ship = 1;
                let slot = if lesson == Lesson::Simulator {
                    CardSlot::Upgrade(
                        st.ships[&ship]
                            .card
                            .as_ref()
                            .unwrap()
                            .upgrades
                            .iter()
                            .position(|u| u.card.xws == "trajectorysimulator")
                            .unwrap() as u8,
                    )
                } else {
                    CardSlot::ShipAbility
                };
                let click = Action::UseCardAbility {
                    ship,
                    card: slot,
                    ability: 0,
                };
                if rules::validate_live(st, PlayerId::Host, &click).is_ok()
                    && rules::check(st, PlayerId::Host, &click).is_ok()
                {
                    let key = match slot {
                        CardSlot::Upgrade(i) => CardKey::upgrade(ship, i),
                        _ => CardKey::pilot(ship),
                    };
                    let buttons = match card_click_for(st, &pack, host.me(), key) {
                        CardClick::Use(button) => vec![button],
                        CardClick::Menu(items) => items,
                        _ => panic!("Missing card click for {lesson:?}"),
                    };
                    assert!(buttons.iter().any(|b| b.program == Some((slot, 0))));
                    if lesson == Lesson::Gyros {
                        assert!(decide(&mut trainer, st).is_none());
                    }
                    host.propose(click);
                    poll(&mut host).unwrap();
                    poll(&mut guest).unwrap();
                    match lesson {
                        Lesson::Gyros | Lesson::Throttle => {
                            let (action, difficulty) = if lesson == Lesson::Gyros {
                                (
                                    ShipAction::RotateArc(rules::TurretFacing::Rear),
                                    Difficulty::Red,
                                )
                            } else {
                                (ShipAction::Evade, Difficulty::White)
                            };
                            host.propose(Action::PerformAction {
                                ship,
                                action,
                                difficulty,
                            });
                            poll(&mut host).unwrap();
                            poll(&mut guest).unwrap();
                            assert!(host.state().ships[&ship].actions.contains(&action.kind()));
                        }
                        Lesson::Simulator => assert_eq!(host.state().devices.tokens.len(), 1),
                        Lesson::Convergence => assert!(
                            host.state().ships[&ship].counter(Counter::Charges)
                                < host.state().ships[&ship].card.as_ref().unwrap().charges
                        ),
                        _ => unreachable!(),
                    }
                    host.state().validate().unwrap();
                    assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
                    clicked = true;
                    break;
                }
                for session in [&mut host, &mut guest] {
                    let me = session.me();
                    if session.phase_ready(me) {
                        continue;
                    }
                    let st = session.state();
                    let decision = if me == PlayerId::Guest {
                        decide(&mut trainer, st)
                    } else if let Some(ship) =
                        rules::action_required(st).filter(|&id| st.unit_owner(id) == Some(me))
                    {
                        Some(Decision::Play(Action::PerformAction {
                            ship,
                            action: ShipAction::Focus,
                            difficulty: Difficulty::White,
                        }))
                    } else {
                        player.decide(st, me)
                    };
                    if let Some(d) = decision {
                        assert!(solo::submit(session, d));
                    } else if session.can_confirm_phase().is_ok() {
                        session.propose(Action::NextPhase);
                    } else {
                        continue;
                    }
                    break;
                }
            }
            assert!(
                clicked,
                "{lesson:?} at {:?}: {:?}",
                host.state().phase,
                host.log()
                    .iter()
                    .map(|e| &e.action)
                    .skip(5)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn tutorial_with_installed_cards() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        let mut game = Game::default();
        start(&mut game, &settings(), &pack, Lesson::Basics).unwrap();
        assert!(game.practice && game.save_path.is_none() && game.solo.is_some());
        play_round(
            game.session.as_mut().unwrap(),
            game.bot.as_mut().unwrap(),
            false,
            Some(&pack),
        );
        game.reset();
        assert!(!game.practice && game.session.is_none() && game.bot.is_none());
    }
}
