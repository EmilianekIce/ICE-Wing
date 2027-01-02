//! Widok stołu dla osoby trzeciej. Źródłem jest wyłącznie potwierdzony stan
//! oraz zdarzenia reduktora. Klient nie dostaje migawki do wznowienia gry.
//! Każda nowa część stanu wymaga jawnego dopisania do projekcji.

use std::collections::BTreeMap;

use icewing_core::{
    Action, Event, GameState, PlayerId,
    action::{AbilityInput, ShipAction},
    geometry::{Maneuver, MoveKind, ObjectId, Pose},
    log::LogEntry,
    rules::{self, TurretFacing, Weapon},
    signal::CardSlot,
    squad::{ShipCard, UpgradeCard},
    state::{AttackStep, DieColor, DieFace, Phase, Ship},
};
use serde::{Deserialize, Serialize};

use crate::text::{self, PlayerNames};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub state: GameState,
    pub roster: BTreeMap<ObjectId, Ship>,
    pub names: [String; 2],
    pub attack: Option<Combat>,
    pub dice: [Vec<DieFace>; 2],
    pub result: Option<String>,
    // Only public mission markers, never the underlying roll log or private dials.
    pub(crate) campaign: crate::game::CampaignView,
    pub cue: Option<Cue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combat {
    pub attacker: ObjectId,
    pub defender: ObjectId,
    pub weapon: String,
    pub range: u8,
    pub step: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub kind: Kind,
    pub actor: Option<ObjectId>,
    pub target: Option<ObjectId>,
    pub title: String,
    pub detail: String,
    pub maneuver: Option<Maneuver>,
    pub difficulty: Option<icewing_core::squad::Difficulty>,
    pub action: Option<icewing_core::state::ActionKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Move,
    Action,
    Attack,
    Damage,
    Ability,
    Phase,
    Score,
    Roll,
    Setup,
    Undo,
}

// Zachowaj numery slotów i publiczne cechy potrzebne do grafiki karty,
// wyboru siatki konfiguracji, obrotu wieżyczki i wyświetlania zasobów.
// Tajny wybór Illicit znajduje się poza kartą. Nie wysyłamy też jego katalogu.
fn upgrade(u: &UpgradeCard) -> UpgradeCard {
    UpgradeCard {
        card: u.card.clone(),
        slot: u.slot.clone(),
        points: u.points,
        charges: u.charges,
        dual: u.dual,
        charges_b: u.charges_b,
        attack: u.attack.clone(),
        illicit_options: vec![],
        charge_recover: 0,
        charge_recover_b: 0,
        program: Default::default(),
        program_b: Default::default(),
        bar: Default::default(),
    }
}

fn pilot(c: &ShipCard) -> ShipCard {
    ShipCard {
        pilot: c.pilot.clone(),
        ship: c.ship.clone(),
        faction: c.faction.clone(),
        size: c.size,
        initiative: c.initiative,
        points: c.points,
        loadout: c.loadout,
        limited: c.limited,
        attacks: c.attacks.clone(),
        agility: c.agility,
        hull: c.hull,
        shields: c.shields,
        charges: c.charges,
        force: c.force,
        upgrades: c.upgrades.iter().map(upgrade).collect(),
        turret_front_rear: c.turret_front_rear,
        turret_slots: c.turret_slots.clone(),
        dial: vec![],
        charge_recover: 0,
        force_recover: 0,
        program: Default::default(),
        ship_program: Default::default(),
        bar: None,
        ship_ability_name: None,
        droid: false,
    }
}

fn on_table(st: &GameState, id: ObjectId) -> bool {
    st.ships.contains_key(&id) && (st.phase != Phase::Setup || rules::deployment::placed(st, id))
}

fn display_ship(st: &GameState, id: ObjectId, s: &Ship) -> Ship {
    let placed = on_table(st, id);
    let mut card = s.card.as_ref().map(pilot);
    if placed && let Some(c) = &mut card {
        c.initiative = rules::initiative(st, id);
    }
    Ship {
        owner: s.owner,
        name: s.name.clone(),
        size: s.size,
        pose: if placed { s.pose } else { Pose::default() },
        turret: if placed {
            s.turret
        } else {
            TurretFacing::Front
        },
        counters: s.counters.clone(),
        tokens: s.tokens.clone(),
        card,
        flipped: s.flipped.clone(),
        activated: s.activated,
        engaged: s.engaged,
        actions: Default::default(),
        ion_maneuver: false,
        damage: s.damage.iter().filter(|c| c.faceup).cloned().collect(),
        // Only public markers and faceup damage.
        card_state: s
            .card_state
            .iter()
            .filter(|(slot, _)| matches!(slot, CardSlot::Pilot | CardSlot::Upgrade(_)))
            .map(|(&slot, markers)| {
                (
                    slot,
                    icewing_core::state::CardState {
                        tokens: markers.tokens.clone(),
                        fuses: markers.fuses,
                    },
                )
            })
            .collect(),
        conditions: vec![],
        attacks_round: vec![],
    }
}

fn combat_step(step: AttackStep) -> String {
    use AttackStep::*;
    match step {
        AttackerModifiesAttack
        | AttackerModifiesDefense
        | AttackerBeforeNeutralize
        | AttackerAfterNeutralize => format!("Attacker · {}", text::combat_step(step)),
        DefenderModifiesAttack
        | DefenderModifiesDefense
        | DefenderBeforeNeutralize
        | DefenderAfterNeutralize => format!("Defender · {}", text::combat_step(step)),
        _ => text::combat_step(step).to_owned(),
    }
}

pub fn project(st: &GameState, names: &PlayerNames) -> Frame {
    // Bez identyfikatora partii, seq, treści i metadanych czatu, dziennika,
    // sekretów, stosu Undo, oczekujących decyzji, rzutów ani tarcz.
    let mut state = GameState::new(Default::default());
    state.phase = st.phase;
    state.round = st.round;
    state.first_player = st.first_player;
    state.mission = st.mission.public_board(|id| st.squad_ship(id).is_some());
    for (out, player) in state.players.iter_mut().zip(&st.players) {
        out.score = player.score;
    }
    state.obstacles.tokens.extend(
        st.obstacles
            .tokens
            .iter()
            .filter(|o| o.pose.is_some())
            .cloned(),
    );
    state.devices.tokens.clone_from(&st.devices.tokens);
    let mut roster = BTreeMap::new();
    for (&id, s) in st.ships.iter().chain(st.reserve.ships()) {
        let public = display_ship(st, id, s);
        if on_table(st, id) {
            state.ships.insert(id, public.clone());
        }
        roster.insert(id, public);
    }
    let attack = st.attack.as_ref().map(|a| Combat {
        attacker: a.attacker,
        defender: a.defender,
        weapon: text::weapon_label(&state, a.attacker, a.weapon),
        range: a.range,
        step: combat_step(a.step),
    });
    let dice = [DieColor::Red, DieColor::Green].map(|color| {
        crate::ui2::dice::tray_result(st, color)
            .map(|(_, _, faces)| faces.to_vec())
            .unwrap_or_default()
    });
    let result = st
        .mission
        .finished()
        .then(|| names.result(rules::mission::result(st).and_then(|r| r.winner())));
    Frame {
        state,
        roster,
        names: PlayerId::ALL.map(|p| names.get(p).to_owned()),
        attack,
        dice,
        result,
        campaign: crate::game::CampaignView::project(st),
        cue: None,
    }
}

impl Cue {
    fn new(kind: Kind, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            kind,
            actor: None,
            target: None,
            title: title.into(),
            detail: detail.into(),
            maneuver: None,
            difficulty: None,
            action: None,
        }
    }

    fn for_ship(mut self, actor: ObjectId, target: Option<ObjectId>) -> Self {
        self.actor = Some(actor);
        self.target = target;
        self
    }
}

fn card_title(st: &GameState, id: ObjectId, slot: CardSlot) -> Option<String> {
    let ship = st.squad_ship(id)?;
    let pilot = ship.card.as_ref()?;
    Some(match slot {
        CardSlot::Pilot => pilot.pilot.name.clone(),
        CardSlot::ShipAbility => pilot.ship.name.clone(),
        CardSlot::Upgrade(i) => {
            let u = pilot.upgrades.get(usize::from(i))?;
            if u.assigned_away() {
                return None;
            }
            u.card.name.clone()
        }
        CardSlot::Condition(n) => {
            let c = ship.conditions.iter().find(|c| c.id == n)?;
            if c.secret.is_some() || c.xws.is_empty() {
                return None;
            }
            text::condition_name(&c.xws).to_owned()
        }
        // Emitujemy sumy obrażeń. Nazwy i indeksy kart uszkodzeń nie opuszczają gry.
        CardSlot::Damage(_) => return None,
        CardSlot::Obstacle(kind) => text::obstacle_kind(kind).to_owned(),
        CardSlot::Tractor => "Tractor".into(),
        CardSlot::Device(kind) => kind.name().to_owned(),
    })
}

fn action_label(st: &GameState, ship: ObjectId, action: ShipAction) -> String {
    match action {
        ShipAction::RotateArc(f) => format!("Rotate arc · {}", text::turret_name(f)),
        ShipAction::Reinforce { aft } => {
            format!("Reinforce · {}", if aft { "aft" } else { "fore" })
        }
        ShipAction::Slam(m) => format!("SLAM · {}", text::maneuver_name(&m)),
        ShipAction::Reload { card } => card_title(st, ship, CardSlot::Upgrade(card))
            .map_or_else(|| "Reload".into(), |name| format!("Reload · {name}")),
        other => text::action_kind(other.kind()).to_owned(),
    }
}

fn damage(events: &[Event], id: ObjectId) -> Option<String> {
    let mut shields = 0;
    let mut cards = 0;
    let mut critical = Vec::new();
    for event in events {
        match event {
            Event::DamageSuffered {
                ship,
                shields_lost,
                cards: dealt,
                ..
            } if *ship == id => {
                shields += usize::from(*shields_lost);
                cards += dealt.len();
                critical.extend(dealt.iter().filter(|c| c.faceup).filter_map(|c| c.kind));
            }
            Event::FacedownDealt { ship } if *ship == id => cards += 1,
            Event::FaceupDealt { ship, kind } if *ship == id => {
                cards += 1;
                critical.push(*kind);
            }
            _ => {}
        }
    }
    let mut summary = match (shields, cards) {
        (0, 0) => None,
        (0, n) => Some(format!("Damage ×{n}")),
        (n, 0) => Some(format!("Shields −{n}")),
        (s, n) => Some(format!("Shields −{s} · Damage ×{n}")),
    }?;
    for kind in critical {
        summary.push_str(" / ");
        summary.push_str(kind.title());
    }
    Some(summary)
}

fn faces_label(faces: &[DieFace]) -> String {
    faces
        .iter()
        .map(|&face| text::face_short(face))
        .collect::<Vec<_>>()
        .join("  ")
}

/// Jeden podpis na potwierdzoną zmianę. Wybór według skutku, nie pozycji
/// w tablicy zdarzeń (np. obrażenia i koniec ataku przypadają na ten sam wpis).
pub fn cue(
    before: &GameState,
    after: &GameState,
    entry: &LogEntry,
    events: &[Event],
) -> Option<Cue> {
    // Nawet zatwierdzone wpisy mogą dotyczyć wyłącznie strony prywatnej.
    // Nigdy nie formatujemy Action, LogEntry, UndoOp ani surowego Event.
    match &entry.action {
        Action::Chat { .. }
        | Action::DialCommit { .. }
        | Action::DialReveal { .. }
        | Action::RollCommit { .. }
        | Action::RollContribute { .. }
        | Action::SelectObstacles { .. }
        | Action::AbilityInput {
            input: AbilityInput::Commit(_) | AbilityInput::Reveal { .. },
        } => return None,
        Action::Undo => {
            if !events
                .iter()
                .any(|e| matches!(e, Event::Undone { applied: true, .. }))
            {
                return None;
            }
            let names = PlayerNames::default();
            return (project(before, &names) != project(after, &names))
                .then(|| Cue::new(Kind::Undo, "Undo", "Action reversed"));
        }
        _ => {}
    }
    let name = |id| {
        let st = if after.squad_ship(id).is_some() || after.devices.remote(id).is_some() {
            after
        } else {
            before
        };
        text::ship_label(st, id)
    };
    let one = |kind, id, label: String| Cue::new(kind, name(id), label).for_ship(id, None);
    let pair = |kind, id, target, label: String| {
        Cue::new(kind, format!("{} → {}", name(id), name(target)), label).for_ship(id, Some(target))
    };
    let campaign = after.mission.scenario.is_strike();
    let score = || format!("{} – {}", after.players[0].score, after.players[1].score);
    let moved = |ship| match entry.action {
        Action::ExecuteManeuver {
            ship: id, maneuver, ..
        }
        | Action::ExecuteManeuverAs {
            ship: id, maneuver, ..
        } if ship == id => Some(maneuver),
        _ => None,
    };
    let dice = |roll, title: &str, faces: &[DieFace]| {
        let who = before.attack.as_ref().and_then(|a| {
            if a.attack_roll == Some(roll) {
                Some(a.attacker)
            } else if a.defense_roll == Some(roll) {
                Some(a.defender)
            } else {
                None
            }
        });
        let mut c = Cue::new(Kind::Roll, title, faces_label(faces));
        if let Some(id) = who {
            c.actor = Some(id);
            c.title = format!("{} · {title}", name(id));
        }
        c
    };
    let mut chosen = None;
    let mut rank = 0;
    for event in events {
        let (priority, note) = match *event {
            Event::GameEnded { .. } if matches!(entry.action, Action::Concede) => (
                100,
                Cue::new(
                    Kind::Score,
                    "Surrender",
                    format!("Player {} conceded", entry.actor.index() + 1),
                ),
            ),
            Event::GameEnded { winner, .. } if campaign => (
                100,
                Cue::new(
                    Kind::Score,
                    text::scenario_name(after.mission.scenario),
                    text::campaign_outcome(after.mission.scenario, winner == Some(PlayerId::Host)),
                ),
            ),
            Event::GameEnded { .. } => (100, Cue::new(Kind::Score, "Final score", score())),
            Event::AttackFinished {
                attacker,
                defender,
                ref result,
            } => {
                let mut summary = if result.hit {
                    text::combat_result(result)
                } else {
                    "Miss".into()
                };
                if let Some(loss) = damage(events, defender) {
                    summary.push_str(&format!(" · {loss}"));
                }
                if events
                    .iter()
                    .any(|e| matches!(e, Event::ShipDestroyed { ship, .. } if *ship == defender))
                {
                    summary.push_str(" · Destroyed");
                }
                (95, pair(Kind::Damage, attacker, defender, summary))
            }
            Event::Engaged {
                ship,
                target,
                ref dice,
            } => {
                let mut detail = if let Some(a) = after
                    .attack
                    .as_ref()
                    .filter(|a| a.attacker == ship && a.defender == target)
                {
                    format!(
                        "{} · Range {}",
                        text::weapon_label(after, ship, a.weapon),
                        a.range
                    )
                } else if let Some(d) = dice {
                    format!(
                        "{} · Range {}",
                        text::weapon_label(before, ship, d.weapon),
                        d.range
                    )
                } else {
                    let weapon = match entry.action {
                        Action::Engage { weapon, .. } | Action::EngageObstructed { weapon, .. } => {
                            weapon
                        }
                        _ => Weapon::default(),
                    };
                    text::weapon_label(before, ship, weapon)
                };
                if after.attack.as_ref().is_some_and(|a| a.bonus) {
                    detail = format!("Bonus attack · {detail}");
                }
                (90, pair(Kind::Attack, ship, target, detail))
            }
            Event::Moved {
                ship,
                kind,
                maneuver,
                ..
            } => {
                let Some(m) = maneuver.map(|run| run.maneuver).or_else(|| moved(ship)) else {
                    continue;
                };
                let mut detail = text::maneuver_name(&m);
                if let Some(run) = maneuver {
                    detail = format!("{} {detail}", text::difficulty_name(run.difficulty));
                }
                match kind {
                    MoveKind::Partial { .. } => detail.push_str(" · Partial"),
                    MoveKind::Blocked => detail.push_str(" · Blocked"),
                    MoveKind::Full => {}
                }
                let mut item = one(Kind::Move, ship, detail);
                item.maneuver = Some(m);
                item.difficulty = maneuver.map(|run| run.difficulty);
                (85, item)
            }
            Event::ManeuverSkipped { ship } => {
                (85, one(Kind::Move, ship, "Maneuver skipped".into()))
            }
            Event::ActionSkipped { ship } => (85, one(Kind::Action, ship, "Action skipped".into())),
            Event::ShipDestroyed { ship, .. } => (84, one(Kind::Damage, ship, "Destroyed".into())),
            Event::ShipFled { ship, .. } => (84, one(Kind::Move, ship, "Fled".into())),
            Event::DamageSuffered { ship, .. }
            | Event::FacedownDealt { ship }
            | Event::FaceupDealt { ship, .. } => {
                let Some(loss) = damage(events, ship) else {
                    continue;
                };
                (82, one(Kind::Damage, ship, loss))
            }
            Event::DamageRepaired { ship, .. } => {
                (63, one(Kind::Damage, ship, "Damage repaired".into()))
            }
            Event::ActionPerformed { ship, action, .. }
            | Event::ActionFailed { ship, action, .. }
            | Event::ActionEffect { ship, action }
            | Event::CardMove { ship, action, .. } => {
                let mut detail = action_label(before, ship, action);
                if matches!(event, Event::ActionFailed { .. }) {
                    detail.push_str(" · Failed");
                }
                let mut item = if let Some(target) = action.target() {
                    pair(Kind::Action, ship, target, detail)
                } else {
                    one(Kind::Action, ship, detail)
                };
                if !matches!(action.kind(), icewing_core::state::ActionKind::Card { .. }) {
                    item.action = Some(action.kind());
                }
                (80, item)
            }
            Event::TurretRotated { ship, to, .. } if on_table(after, ship) => (
                61,
                one(
                    Kind::Action,
                    ship,
                    format!("Rotate arc · {}", text::turret_name(to)),
                ),
            ),
            Event::DiceRolled { roll, .. }
                if let Some(roll) = after
                    .roll_results
                    .get(&roll)
                    .and_then(|r| crate::game::MissionRoll::read(&r.outcome)) =>
            {
                (
                    95,
                    one(Kind::Roll, roll.ship, text::mission_roll_result(roll)),
                )
            }
            Event::DiceRolled {
                roll,
                color,
                ref faces,
                ..
            } => (
                75,
                dice(roll, &format!("{} dice", text::color(color)), faces),
            ),
            Event::DiceAdded { of, ref faces, .. } => (75, dice(of, "Extra dice", faces)),
            Event::DiceRerolled { of, ref faces, .. } => (75, dice(of, "Reroll", faces)),
            Event::DiceModified {
                ship, ref after, ..
            } => (
                75,
                one(
                    Kind::Roll,
                    ship,
                    format!("Modified · {}", faces_label(after)),
                ),
            ),
            Event::DiceStepEnded { ship, to, .. } => (50, one(Kind::Roll, ship, combat_step(to))),
            Event::FirstPlayerRolled {
                ref host,
                ref guest,
                ..
            } => (
                75,
                Cue::new(
                    Kind::Roll,
                    "First player",
                    format!("{} / {}", faces_label(host), faces_label(guest)),
                ),
            ),
            Event::AbilityFinished {
                ship,
                card,
                cancelled: false,
                ..
            }
            | Event::AbilityUsed { ship, card, .. }
            | Event::AbilityStarted {
                ship,
                card,
                action: Some(_),
                ..
            } => {
                let Some(label) =
                    card_title(before, ship, card).or_else(|| card_title(after, ship, card))
                else {
                    continue;
                };
                (60, one(Kind::Ability, ship, format!("Ability · {label}")))
            }
            Event::CardFlipped { ship, card, side_b } => {
                let Some(label) = card_title(after, ship, CardSlot::Upgrade(card)) else {
                    continue;
                };
                (
                    70,
                    one(
                        Kind::Ability,
                        ship,
                        format!("{label} · Side {}", if side_b { "B" } else { "A" }),
                    ),
                )
            }
            Event::PhaseChanged { phase, round } => (
                77,
                Cue::new(
                    Kind::Phase,
                    text::phase_name(phase),
                    format!("Round {round}"),
                ),
            ),
            Event::ObjectivesScored { .. } => {
                (78, Cue::new(Kind::Score, "Objectives scored", score()))
            }
            Event::ScenarioSet { scenario } => (
                40,
                Cue::new(Kind::Setup, "Scenario", text::scenario_name(scenario)),
            ),
            Event::MissionDrawn { scenario, draw, .. } => (
                40,
                Cue::new(
                    Kind::Setup,
                    format!("{} #{draw}", text::mission_draw_title(draw)),
                    text::scenario_name(scenario),
                ),
            ),
            Event::SatellitePlaced { index, .. } => (
                40,
                Cue::new(
                    Kind::Setup,
                    "Objective placed",
                    format!("#{}", u16::from(index) + 1),
                ),
            ),
            Event::ObstaclePlaced { id, .. } => {
                let Some(rock) = after.obstacles.token(id).filter(|o| o.pose.is_some()) else {
                    continue;
                };
                (
                    40,
                    Cue::new(
                        Kind::Setup,
                        "Obstacle placed",
                        text::obstacle_key(&rock.xws),
                    ),
                )
            }
            Event::PoseSet { object, .. } if on_table(after, object) => {
                (40, one(Kind::Setup, object, "Deployed".into()))
            }
            Event::ReservePlaced { ship } => (40, one(Kind::Setup, ship, "Deployed".into())),
            Event::DevicePlaced {
                ship, ref device, ..
            } => (65, one(Kind::Action, ship, device.kind.name().to_owned())),
            Event::DeviceDetonated { ref device } => {
                (65, Cue::new(Kind::Action, device.kind.name(), "Detonated"))
            }
            Event::Scrambled { ship, .. } => (65, one(Kind::Action, ship, "Scramble".into())),
            Event::ScrambleFailed { ship } => {
                (65, one(Kind::Action, ship, "Scramble · Failed".into()))
            }
            Event::CacheAction {
                ship,
                transmitted,
                success,
                ..
            } => {
                let action = if transmitted { "Transmit" } else { "Tow" };
                let outcome = if success { "Success" } else { "Failed" };
                (65, one(Kind::Action, ship, format!("{action} · {outcome}")))
            }
            _ => continue,
        };
        if priority > rank {
            rank = priority;
            chosen = Some(note);
        }
    }
    if !campaign
        && (before.players[0].score != after.players[0].score
            || before.players[1].score != after.players[1].score)
    {
        match &mut chosen {
            Some(cue) if cue.kind != Kind::Score => cue.detail.push_str(&format!(" · {}", score())),
            None => chosen = Some(Cue::new(Kind::Score, "Score", score())),
            _ => {}
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        fair::{Secrets, contribute},
        geometry::BaseSize,
        log::{apply_entry, execute},
        squad::Difficulty,
        state::{
            AttackResult, Counter, DamageCard, DamageKind, Dial, GameId, RollOutcome, RollResult,
            RollSpec, ShipCondition, Token,
        },
    };

    const HOST: PlayerId = PlayerId::Host;
    const GUEST: PlayerId = PlayerId::Guest;
    const PRIVATE: &str = "private-observer-canary";

    fn game() -> GameState {
        let mut st = GameState::new(GameId([31; 16]));
        for (owner, name, pose) in [
            (HOST, "Alpha", Pose::new(0, -180_000, 0)),
            (GUEST, "Bravo", Pose::new(0, 100_000, 180_000)),
        ] {
            execute(
                &mut st,
                owner,
                Action::SpawnTestShip {
                    owner,
                    name: name.into(),
                    size: BaseSize::Small,
                    pose,
                },
            )
            .unwrap();
        }
        st
    }

    fn entry(action: Action) -> LogEntry {
        LogEntry {
            action,
            actor: HOST,
            seq: 119_990,
            hash_after: [82; 32],
        }
    }

    fn confirmed(st: &mut GameState, actor: PlayerId, action: Action) -> Option<Cue> {
        let mut replayed = st.clone();
        let before = st.clone();
        let (entry, events) = execute(st, actor, action).unwrap();
        let item = cue(&before, st, &entry, &events);
        let replay_events = apply_entry(&mut replayed, &entry).unwrap();
        assert_eq!(cue(&before, &replayed, &entry, &replay_events), item);
        assert_eq!(
            project(st, &PlayerNames::default()),
            project(&replayed, &PlayerNames::default())
        );
        item
    }

    #[test]
    fn different_secrets_and_undeployed_positions_give_identical_public_bytes() {
        let mut st = game();
        let mut names = PlayerNames::default();
        names.set(HOST, "Falcon");
        let mut pilot = crate::testships::test_card("Alpha", 4, &["Double Turret Arc"]);
        let config: UpgradeCard = ron::from_str(
            r#"(card:(xws:"servomotorsfoils",name:"Servomotor S-foils"),slot:"Configuration",points:0,charges:0,dual:true)"#
        ).unwrap();
        pilot.upgrades.push(config);
        let s = st.ships.get_mut(&1).unwrap();
        s.card = Some(pilot);
        s.flipped.insert(0);
        s.counters.insert(Counter::Hull, 3);
        s.tokens.insert(Token::Focus, 1);
        s.card_state
            .entry(CardSlot::Upgrade(0))
            .or_default()
            .tokens
            .insert(Token::Calculate, 2);
        let original = project(&st, &names);
        assert!(original.state.ships.is_empty());
        assert_eq!(original.roster[&1].pose, Pose::default());
        assert_eq!(original.names[0], "Falcon");
        assert_eq!(original.state.game_id, GameId::default());
        assert!(original.state.players[0].undo.is_empty());
        let mut different = st.clone();
        execute(
            &mut different,
            HOST,
            Action::Chat {
                text: PRIVATE.into(),
            },
        )
        .unwrap();
        different.game_id = GameId([23; 16]);
        different.dials.insert(
            1,
            Dial {
                owner: HOST,
                commit: [92; 32],
                shown: Some(Maneuver::straight(2)),
                revealed: None,
                executed: false,
            },
        );
        different.abilities.illicit.insert(1, [56; 32]);
        different.roll_results.insert(
            1,
            RollResult {
                owner: HOST,
                outcome: RollOutcome::Index { n: 300, value: 254 },
            },
        );
        let s = different.ships.get_mut(&1).unwrap();
        s.card_state
            .entry(CardSlot::Condition(2))
            .or_default()
            .fuses = 1;
        s.pose = Pose::new(124_000, 222_000, 77_000);
        s.turret = TurretFacing::Left;
        s.conditions.push(ShipCondition {
            id: 2,
            from: HOST,
            secret: Some([60; 32]),
            xws: PRIVATE.into(),
            pilot_damage: None,
            mission_points: 0,
        });
        s.damage.push(DamageCard {
            faceup: false,
            kind: Some(DamageKind::ConsoleFire),
        });
        let c = s.card.as_mut().unwrap();
        let mut hidden = c.upgrades[0].clone();
        hidden.card.xws = PRIVATE.into();
        c.upgrades[0].illicit_options.push(hidden);
        c.program =
            ron::from_str(r#"(abilities:[(label:"private-observer-canary",when:Setup)])"#).unwrap();
        c.upgrades[0].program_b = c.program.clone();
        let frame = project(&different, &names);
        let bytes = postcard::to_allocvec(&frame).unwrap();
        assert_eq!(postcard::to_allocvec(&original).unwrap(), bytes);
        assert_eq!(postcard::from_bytes::<Frame>(&bytes).unwrap(), original);
        assert!(
            !bytes
                .windows(PRIVATE.len())
                .any(|w| w == PRIVATE.as_bytes())
        );
        different.phase = Phase::Activation;
        let table = project(&different, &names);
        let shown = &table.state.ships[&1];
        assert_eq!(shown.pose, different.ships[&1].pose);
        assert_eq!(shown.turret, TurretFacing::Left);
        assert!(rules::has_turret(shown) && shown.flipped.contains(&0));
        assert_eq!(shown.counter(Counter::Hull), 3);
        assert_eq!(shown.token_count(Token::Focus), 1);
        assert_eq!(shown.card_state.len(), 1);
        assert_eq!(
            shown.card_state[&CardSlot::Upgrade(0)].tokens[&Token::Calculate],
            2
        );
        assert!(shown.conditions.is_empty() && shown.damage.is_empty());
        assert_eq!(shown, &table.roster[&1]);
        assert!(!format!("{table:?}").contains(PRIVATE));
    }

    #[test]
    fn chat_and_dial_do_not_appear_even_on_undo_or_reveal() {
        let mut st = game();
        let names = PlayerNames::default();
        let public = project(&st, &names);
        let mut secrets = Secrets::new(st.game_id);
        assert_eq!(
            confirmed(
                &mut st,
                HOST,
                Action::Chat {
                    text: PRIVATE.into()
                }
            ),
            None
        );
        let commit = secrets.commit_dial(1, Maneuver::straight(1), [86; 32]);
        assert_eq!(confirmed(&mut st, HOST, commit), None);
        assert_eq!(confirmed(&mut st, HOST, Action::Undo), None);
        let commit = secrets.commit_dial(1, Maneuver::straight(1), [21; 32]);
        assert_eq!(confirmed(&mut st, HOST, commit), None);
        assert_eq!(
            confirmed(
                &mut st,
                HOST,
                Action::DialReveal {
                    ship: 1,
                    maneuver: Maneuver::straight(1),
                    nonce: [21; 32]
                }
            ),
            None
        );
        assert_eq!(project(&st, &names), public);
    }

    #[test]
    fn objective_heading_survives_without_private_log_counters() {
        let names = PlayerNames::default();
        let mut a = game();
        let scenario = rules::mission::Scenario::Scramble;
        confirmed(&mut a, HOST, Action::SetScenario { scenario });
        a.first_player = Some(HOST);
        let mut b = a.clone();
        assert_eq!(
            confirmed(
                &mut b,
                HOST,
                Action::Chat {
                    text: PRIVATE.into()
                }
            ),
            None
        );
        let placement = Action::PlaceSatellite {
            center: rules::Point {
                x: 200_000,
                y: 200_000,
            },
            heading: 47_000,
        };
        let note = confirmed(&mut a, HOST, placement.clone()).unwrap();
        assert_eq!(note.kind, Kind::Setup);
        assert_eq!(confirmed(&mut b, HOST, placement), Some(note));
        assert_ne!(a.mission, b.mission);
        let frame = project(&a, &names);
        assert_eq!(project(&b, &names), frame);
        assert_eq!(
            frame.state.mission.objective_pose(1),
            a.mission.objective_pose(1)
        );
        assert_eq!(frame.state.mission.heading(1), 47_000);
    }

    #[test]
    fn phase_and_score_use_confirmed_values() {
        let mut st = game();
        let turn = confirmed(&mut st, HOST, Action::NextPhase).unwrap();
        assert_eq!(turn.kind, Kind::Phase);
        assert_eq!(turn.title, text::phase_name(st.phase));
        let mut after = st.clone();
        after.players[1].score = 4;
        let item = cue(
            &st,
            &after,
            &entry(Action::SetObjectives { points: 4 }),
            &[Event::ObjectivesScored {
                player: GUEST,
                round: 2,
                points: 4,
            }],
        )
        .unwrap();
        assert_eq!((item.kind, item.detail.as_str()), (Kind::Score, "0 – 4"));
        let frame = project(&after, &PlayerNames::default());
        assert_eq!(frame.state.player(GUEST).score, 4);
    }

    #[test]
    fn mission_cue_distinguishes_manual_selection_from_confirmed_draws() {
        let mut st = game();
        let mut secrets = Secrets::new(st.game_id);
        let manual = confirmed(
            &mut st,
            HOST,
            Action::SetScenario {
                scenario: rules::mission::Scenario::Salvage,
            },
        )
        .unwrap();
        assert_eq!(manual, Cue::new(Kind::Setup, "Scenario", "Salvage Mission"));
        for (roll, title) in [(1, "Random mission #1"), (2, "Mission rerolled #2")] {
            let commit = secrets.commit_roll(RollSpec::Mission, [roll as u8; 32]);
            assert_eq!(confirmed(&mut st, HOST, commit), None);
            assert_eq!(confirmed(&mut st, GUEST, contribute(roll, [98; 32])), None);
            let reveal = secrets.reveal_roll(&st, roll).unwrap();
            let note = confirmed(&mut st, HOST, reveal).unwrap();
            assert_eq!(
                note,
                Cue::new(Kind::Setup, title, text::scenario_name(st.mission.scenario))
            );
            let public = project(&st, &PlayerNames::default());
            assert!(public.state.roll_results.is_empty() && public.state.rolls.is_empty());
        }
    }

    #[test]
    fn roll_status_exposes_faces_only_after_confirmed_reveal() {
        let mut st = game();
        let names = PlayerNames::default();
        let public = project(&st, &names);
        let mut secrets = Secrets::new(st.game_id);
        let commit = secrets.commit_roll(
            RollSpec::Dice {
                color: DieColor::Green,
                count: 3,
            },
            [7; 32],
        );
        assert_eq!(confirmed(&mut st, HOST, commit), None);
        assert_eq!(confirmed(&mut st, GUEST, contribute(1, [98; 32])), None);
        assert_eq!(project(&st, &names), public);
        let reveal = secrets.reveal_roll(&st, 1).unwrap();
        assert_eq!(confirmed(&mut st, HOST, reveal).unwrap().kind, Kind::Roll);
        let frame = project(&st, &names);
        assert!(frame.dice[0].is_empty());
        assert_eq!(frame.dice[1].len(), 3);
        assert!(frame.state.roll_results.is_empty() && frame.state.rolls.is_empty());
    }

    #[test]
    fn actual_maneuver_action_and_undo_follow_reducer_and_replay() {
        let mut st = game();
        let m = Maneuver::straight(1);
        let commit = Secrets::new(st.game_id).commit_dial(1, m, [46; 32]);
        assert_eq!(confirmed(&mut st, HOST, commit), None);
        st.phase = Phase::Activation;
        assert_eq!(
            confirmed(
                &mut st,
                HOST,
                Action::DialReveal {
                    ship: 1,
                    maneuver: m,
                    nonce: [46; 32]
                }
            ),
            None
        );
        let item = confirmed(
            &mut st,
            HOST,
            Action::ExecuteManeuver {
                ship: 1,
                maneuver: m,
            },
        )
        .unwrap();
        assert_eq!(
            (item.kind, item.actor, item.maneuver),
            (Kind::Move, Some(1), Some(m))
        );
        assert!(item.title.contains("Alpha") && item.detail.contains("1 straight"));
        let item = confirmed(
            &mut st,
            HOST,
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            },
        )
        .unwrap();
        assert_eq!(item.kind, Kind::Action);
        assert_eq!(item.detail, "focus");
        let undo = confirmed(&mut st, HOST, Action::Undo).unwrap();
        assert_eq!(undo.kind, Kind::Undo);
        assert!(!undo.detail.contains(&st.seq.to_string()));
    }

    #[test]
    fn public_ability_only_after_resolution_and_never_from_a_private_slot() {
        let mut st = game();
        let s = st.ships.get_mut(&1).unwrap();
        s.card = Some(crate::testships::test_card("Alpha", 3, &["Front Arc"]));
        s.conditions.push(ShipCondition {
            id: 2,
            from: HOST,
            secret: Some([60; 32]),
            xws: PRIVATE.into(),
            pilot_damage: None,
            mission_points: 0,
        });
        let card = CardSlot::Pilot;
        let e = entry(Action::UseCardAbility {
            ship: 1,
            card,
            ability: 0,
        });
        let finish = |card, cancelled| Event::AbilityFinished {
            ship: 1,
            card,
            ability: 0,
            cancelled,
        };
        for event in [
            finish(CardSlot::Condition(2), false),
            finish(CardSlot::Damage(0), false),
            finish(card, true),
            Event::AbilityWaiting {
                ship: 1,
                card,
                ability: 0,
                who: HOST,
            },
        ] {
            assert_eq!(cue(&st, &st, &e, &[event]), None);
        }
        let note = cue(&st, &st, &e, &[finish(card, false)]).unwrap();
        assert_eq!(note.kind, Kind::Ability);
        assert!(note.detail.contains("Alpha"));
        for input in [
            AbilityInput::Commit([9; 32]),
            AbilityInput::Reveal {
                xws: PRIVATE.into(),
                nonce: [8; 32],
            },
        ] {
            assert_eq!(
                cue(
                    &st,
                    &st,
                    &entry(Action::AbilityInput { input }),
                    &[finish(card, false)]
                ),
                None
            );
        }
    }

    #[test]
    fn attack_names_weapon_and_combines_result_with_damage_without_card_identity() {
        let mut st = game();
        let mut pilot = crate::testships::test_card("Alpha", 3, &["Front Arc"]);
        pilot.upgrades.push(ron::from_str(
            r#"(card:(xws:"protontorpedoes",name:"Proton Torpedoes"),slot:"Torpedo",points:3,charges:2,dual:false)"#
        ).unwrap());
        st.ships.get_mut(&1).unwrap().card = Some(pilot);
        let attack = entry(Action::Engage {
            ship: 1,
            target: 2,
            weapon: Weapon::Card { card: 0 },
        });
        let item = cue(
            &st,
            &st,
            &attack,
            &[Event::Engaged {
                ship: 1,
                target: 2,
                dice: None,
            }],
        )
        .unwrap();
        assert_eq!(
            (item.kind, item.actor, item.target),
            (Kind::Attack, Some(1), Some(2))
        );
        assert!(item.title.contains("Alpha") && item.title.contains("Bravo"));
        assert_eq!(item.detail, "Proton Torpedoes");
        let damage = |kind| Event::DamageSuffered {
            roll: 3,
            ship: 2,
            hits: 2,
            crits: 0,
            shields_lost: 1,
            cards: vec![DamageCard {
                faceup: false,
                kind: Some(kind),
            }],
            replaced: 0,
        };
        let finish = Event::AttackFinished {
            attacker: 1,
            defender: 2,
            result: AttackResult {
                hits: 2,
                hit: true,
                ..Default::default()
            },
        };
        let roll = entry(Action::RollReveal {
            roll: 3,
            seed_a: [77; 32],
        });
        let item = cue(
            &st,
            &st,
            &roll,
            &[damage(DamageKind::ConsoleFire), finish.clone()],
        )
        .unwrap();
        assert_eq!(item.kind, Kind::Damage);
        assert!(
            item.detail.contains("2 hit")
                && item.detail.contains("Shields −1")
                && item.detail.contains("Damage ×1")
        );
        assert_eq!(
            cue(&st, &st, &roll, &[finish, damage(DamageKind::StunnedPilot)]),
            Some(item)
        );
    }
}
