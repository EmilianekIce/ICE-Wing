use icewing_core::{
    Action, GameState, PlayerId,
    ability::{ActionFilter, Cost, Limit, Mode, Num, Res, ShipRef, Step, TokenType, When, Window},
    action::ShipAction,
    geometry::{self, ActionMove, BaseSize, Bearing, Direction, ObjectId, Pose, RollOffset, Slant},
    rules::{
        self, TurretFacing,
        mission::{self, Scenario},
    },
    signal::CardSlot,
    squad::Difficulty,
    state::{ActionKind, Counter, DamageKind, Phase, Ship, Token},
};

use super::{legal, odds, shots};
use crate::{Decision, Level};

fn variants(kind: ActionKind, state: &GameState, id: ObjectId) -> Vec<ShipAction> {
    let ship = &state.ships[&id];
    let others = state
        .ships
        .iter()
        .filter(|(other, s)| **other != id && !rules::destroyed(s));
    let mut list = Vec::new();
    match kind {
        ActionKind::Focus => list.push(ShipAction::Focus),
        ActionKind::Calculate => list.push(ShipAction::Calculate),
        ActionKind::Evade => list.push(ShipAction::Evade),
        ActionKind::Lock | ActionKind::Jam | ActionKind::Coordinate => {
            for (&target, s) in others {
                if s.owner == ship.owner {
                    if kind == ActionKind::Coordinate && s.token_count(Token::Stress) == 0 {
                        list.push(ShipAction::Coordinate { target });
                    }
                } else if kind == ActionKind::Jam {
                    list.push(ShipAction::Jam { target });
                } else if kind == ActionKind::Lock && ship.token_count(Token::Lock { target }) == 0
                {
                    list.push(ShipAction::Lock { target });
                }
            }
        }
        ActionKind::Reinforce => {
            list.extend([false, true].map(|aft| ShipAction::Reinforce { aft }))
        }
        ActionKind::RotateArc => list.extend(TurretFacing::ALL.map(ShipAction::RotateArc)),
        ActionKind::Boost | ActionKind::BarrelRoll => {
            let mut add = |mv| {
                if rules::action_template_allowed(state, id, mv) {
                    list.push(ShipAction::Reposition(mv));
                }
            };
            if kind == ActionKind::Boost {
                add(ActionMove::Boost {
                    bearing: Bearing::Straight,
                    direction: None,
                    speed: 1,
                });
                for dir in [Direction::Left, Direction::Right] {
                    for bearing in [Bearing::Bank, Bearing::Turn] {
                        add(ActionMove::Boost {
                            bearing,
                            direction: Some(dir),
                            speed: 1,
                        });
                    }
                }
            } else {
                for direction in [Direction::Left, Direction::Right] {
                    for offset in [
                        RollOffset::Center,
                        RollOffset::Forward,
                        RollOffset::Backward,
                    ] {
                        add(ActionMove::BarrelRoll {
                            direction,
                            length: 1,
                            offset,
                        });
                        for slant in [Slant::Forward, Slant::Backward] {
                            add(ActionMove::ViperRoll {
                                direction,
                                slant,
                                length: 1,
                                offset,
                            });
                        }
                    }
                }
            }
        }
        ActionKind::Reload | ActionKind::Slam => {
            if let Some(data) = ship.card.as_ref() {
                if kind == ActionKind::Reload {
                    list.extend(
                        (0..data.upgrades.len()).map(|i| ShipAction::Reload { card: i as u8 }),
                    );
                } else {
                    list.extend(data.dial.iter().map(|d| ShipAction::Slam(d.maneuver)));
                }
            }
        }
        _ => {}
    }
    list
}

fn mission_actions(state: &GameState, id: ObjectId, options: &mut Vec<(f64, Action)>) {
    let m = &state.mission;
    let s = &state.ships[&id];
    if state.round < 2 {
        return;
    }
    for i in 0..m.satellites().len() {
        let Some(pose) = m.objective_pose(i) else {
            continue;
        };
        if mission::satellite_distance(s, pose) > rules::RANGE_BAND_UM {
            continue;
        }
        let cache = i as u8;
        match m.scenario {
            Scenario::Scramble if m.control(i) != Some(s.owner) => {
                let score = if m.control(i).is_some() { 3.2 } else { 2.2 };
                options.push((
                    score,
                    Action::Scramble {
                        ship: id,
                        satellite: cache,
                    },
                ));
            }
            Scenario::Salvage if m.on_table(i) => {
                options.push((2.3, Action::Tow { ship: id, cache }))
            }
            Scenario::AncientKnowledge if m.charged(i) => {
                options.push((2.3, Action::Transmit { ship: id, cache }))
            }
            _ => {}
        }
    }
}

/// Wartość pozycji wynika ze zmiany kontroli, nie z liczby własnych
/// statków zgromadzonych wokół już bezpiecznego celu.
fn control(state: &GameState, me: PlayerId) -> f64 {
    let m = &state.mission;
    if !matches!(m.scenario, Scenario::Assault | Scenario::ChanceEngagement) {
        return 0.0;
    }
    let assault = m.scenario == Scenario::Assault;
    let range = if assault { 1 } else { 2 } * rules::RANGE_BAND_UM;
    let mut advantage = 0.0;
    for i in 0..m.satellites().len() {
        let Some(marker) = m.objective_pose(i) else {
            continue;
        };
        let mut weights = [0i32; 2];
        for s in state.ships.values().filter(|s| !rules::destroyed(s)) {
            if mission::satellite_distance(s, marker) <= range {
                weights[usize::from(s.owner != me)] +=
                    if s.size == BaseSize::Small { 1 } else { 2 };
            }
        }
        advantage += if assault {
            f64::from((weights[0] - weights[1]).signum())
        } else {
            f64::from(weights[0] > 0)
        };
    }
    advantage
}

#[derive(Default)]
struct Position {
    offense: f64,
    danger: f64,
    control: f64,
}

impl Position {
    fn evaluate(state: &GameState, id: ObjectId, level: Level) -> Self {
        let s = &state.ships[&id];
        let offense = if s.engaged {
            0.0
        } else {
            shots(state, s.owner, id, level.max(Level::Pilot))
                .into_iter()
                .map(|(score, _)| score)
                .fold(0.0, f64::max)
        };
        let mut danger = 0.0;
        for (&enemy, foe) in &state.ships {
            if foe.owner == s.owner || foe.engaged || rules::destroyed(foe) {
                continue;
            }
            let mut worst = 0.0_f64;
            for (weapon, stats) in rules::weapons(foe) {
                if let Ok(Some(dice)) = rules::declare(state, enemy, id, weapon) {
                    let odds = odds::forecast(state, enemy, id, &dice, stats.on_hit);
                    worst = worst.max(odds.damage + 1.4 * odds.kill);
                }
            }
            // Jeżeli wróg dopiero ruszy, obecny łuk jest mniej wiarygodny.
            danger += if foe.activated { worst } else { 0.35 * worst };
        }
        Self {
            offense,
            danger,
            control: control(state, s.owner),
        }
    }

    fn value(&self, round: u16) -> f64 {
        let objective = if round < 2 { 0.2 } else { 1.45 };
        self.offense - 0.88 * self.danger + objective * self.control
    }
}

fn distance(a: Pose, b: Pose) -> f64 {
    let dx = f64::from(a.x - b.x) * 0.001;
    let dy = f64::from(a.y - b.y) * 0.001;
    libm::sqrt(dx * dx + dy * dy)
}

/// Przybliżony zapas miejsca na podstawie widocznych środków obiektów.
/// Nie sprawdzamy wyniku próby ani kolizji szablonu przed wyborem akcji.
fn crowding(state: &GameState, ship: ObjectId, pose: Pose) -> f64 {
    let size = state.ships[&ship].size;
    if rules::off_mat(pose, size) {
        return 100.0;
    }
    let gaps = state
        .ships
        .iter()
        .filter(|(id, _)| **id != ship)
        .map(|(_, s)| distance(s.pose, pose) - 0.55 * (s.size.mm() + size.mm()));
    let rocks = state
        .obstacles
        .tokens
        .iter()
        .filter_map(|o| o.pose)
        .map(|center| distance(center, pose) - 0.55 * size.mm() - 34.0);
    let space = gaps.chain(rocks).fold(100.0, f64::min);
    if space < 0.0 {
        4.0
    } else if space < 10.0 {
        0.55
    } else {
        0.0
    }
}

/// Ocena spodziewanego skutku na kopii pozycji. Nie odtwarzamy z niej
/// partii, nie pobieramy zdarzeń ani nie rozstrzygamy żadnych rzutów.
fn evaluate_action(
    state: &GameState,
    board: &mut GameState,
    id: ObjectId,
    action: ShipAction,
    baseline: &Position,
    level: Level,
) -> f64 {
    let s = &state.ships[&id];
    let projected = board.ships.get_mut(&id).unwrap();
    projected.clone_from(s);
    let mut gain = 0.0;
    let token = match action {
        ShipAction::Focus | ShipAction::Calculate => {
            let focus = action == ShipAction::Focus;
            gain = if level == Level::Cadet {
                2.0
            } else if s.token_count(Token::Focus) > 0 {
                0.02
            } else {
                0.14
            };
            Some(if focus {
                Token::Focus
            } else {
                Token::Calculate
            })
        }
        ShipAction::Evade => {
            gain = if baseline.danger > 0.0 { 0.14 } else { 0.04 };
            Some(Token::Evade)
        }
        ShipAction::Reinforce { aft } => Some(if aft {
            Token::ReinforceAft
        } else {
            Token::ReinforceFore
        }),
        ShipAction::RotateArc(turret) => {
            projected.turret = turret;
            None
        }
        ShipAction::Lock { target } => {
            let existing = s.tokens.keys().any(|t| matches!(t, Token::Lock { .. }));
            if existing {
                projected
                    .tokens
                    .retain(|t, _| !matches!(t, Token::Lock { .. }));
            }
            // Trwały żeton także na późniejszą rundę, zwłaszcza gdy mamy Moc.
            gain = if existing { -0.07 } else { 0.21 };
            gain += 0.12 * f64::from(s.counter(Counter::Force) > 0);
            gain -= 0.00025 * distance(s.pose, state.ships[&target].pose);
            Some(Token::Lock { target })
        }
        ShipAction::Jam { target } => {
            let enemy = &state.ships[&target];
            return if enemy.tokens.keys().copied().any(rules::jammable) {
                0.52
            } else {
                0.02
            };
        }
        ShipAction::Coordinate { target } => {
            let ally = &state.ships[&target];
            return if ally.activated
                && ally.token_count(Token::Focus) == 0
                && ally.token_count(Token::Calculate) == 0
            {
                0.48
            } else {
                0.10
            };
        }
        ShipAction::Reload { .. } => return 0.36 - baseline.offense,
        ShipAction::Reposition(_) | ShipAction::Slam(_) => {
            let pose = match action {
                ShipAction::Reposition(mv) => geometry::final_pose(s.pose, mv, s.size),
                ShipAction::Slam(mv) => {
                    projected.tokens.insert(Token::Disarm, 1);
                    geometry::final_pose(s.pose, mv, s.size)
                }
                _ => unreachable!(),
            };
            let Ok(pose) = pose else {
                return -1.0;
            };
            projected.pose = pose;
            gain = -0.09 - crowding(state, id, pose);
            if level < Level::Ace {
                gain -= 0.7;
            }
            None
        }
        _ => return -1.0,
    };
    if let Some(t) = token {
        projected
            .tokens
            .insert(t, s.token_count(t).saturating_add(1));
    }
    let future = Position::evaluate(board, id, level);
    // Jeden żeton można wydać tylko na jeden rzut. Koszt podwójnego
    // liczenia przy wielu zagrożeniach ograniczamy do korzyści jednej obrony.
    let mut delta = future.value(state.round) - baseline.value(state.round);
    if matches!(token, Some(Token::Focus | Token::Calculate | Token::Evade)) {
        let offensive = (future.offense - baseline.offense).max(0.0);
        let defensive = (0.88 * (baseline.danger - future.danger)).clamp(0.0, 1.15);
        delta = offensive.max(defensive) + 0.18 * offensive.min(defensive);
    }
    gain + delta
}

fn repairs(s: &Ship, id: ObjectId, options: &mut Vec<(f64, Action)>) {
    for (index, damage) in s.damage.iter().enumerate().filter(|(_, c)| c.faceup) {
        let Some(kind) = damage.kind else {
            continue;
        };
        let Some(ability) = rules::repair_action(kind) else {
            continue;
        };
        let score = match kind {
            DamageKind::ConsoleFire if odds::health(s) == 1 => 2.5,
            DamageKind::ConsoleFire | DamageKind::WeaponsFailure | DamageKind::LooseStabilizer => {
                0.95
            }
            DamageKind::DamagedSensorArray | DamageKind::BlindedPilot => 0.63,
            _ => 0.43,
        };
        options.push((
            score,
            Action::UseCardAbility {
                ship: id,
                card: CardSlot::Damage(index as u8),
                ability,
            },
        ));
    }
}

/// Vult Skerris. Nabierz strain tylko przy spokojnym dolocie. Później
/// można wydać ładunek na akcję już po manewrach wszystkich przeciwników.
fn recharge(state: &GameState, id: ObjectId) -> Option<Action> {
    let s = state.ship(id)?;
    let card = s.card.as_ref()?;
    if s.counter(Counter::Charges) >= card.charges
        || state.round >= mission::LAST_ROUND
        || state
            .ships
            .values()
            .any(|e| e.owner != s.owner && distance(s.pose, e.pose) <= 460.0)
    {
        return None;
    }
    let ability = card.program.abilities.iter().position(|spec| {
        spec.mode == Mode::May
            && spec.targets.is_empty()
            && spec.cost.is_empty()
            && spec.when == When::Action(Difficulty::White)
            && matches!(
                spec.steps.as_slice(),
                [
                    Step::Gain(ShipRef::This, TokenType::Strain, Num::N(1)),
                    Step::Recover(ShipRef::This, Res::Charge, Num::N(1))
                ]
            )
    })?;
    Some(Action::UseCardAbility {
        ship: id,
        card: CardSlot::Pilot,
        ability: ability as u8,
    })
}

pub(super) fn before_engage(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
) -> Option<Action> {
    if state.abilities.busy() {
        return None;
    }
    let s = state.ship(ship)?;
    if s.counter(Counter::Charges) == 0 {
        return None;
    }
    let ability = s.card.as_ref()?.program.abilities.iter().position(|spec| {
        spec.mode == Mode::May
            && spec.limit != Limit::Unlimited
            && spec.targets.is_empty()
            && spec.when == When::Window(Window::BeforeEngage)
            && matches!(spec.cost.as_slice(), [Cost::Charge(1)])
            && matches!(
                spec.steps.as_slice(),
                [Step::GrantAction {
                    who: ShipRef::This,
                    filter: ActionFilter::Any,
                    gain_on_attempt: None,
                    ..
                }]
            )
    })?;
    let act = Action::UseCardAbility {
        ship,
        card: CardSlot::Pilot,
        ability: ability as u8,
    };
    // Oceń samą ofertę akcji. Ładunek zostaje, jeśli nowa akcja niewiele daje.
    rules::validate_live(state, me, &act).ok()?;
    let mut offer = state.clone();
    icewing_core::apply(&mut offer, me, &act).ok()?;
    let (benefit, _) = best_action(&offer, me, ship, level)?;
    (benefit > 0.28 || state.round == mission::LAST_ROUND).then_some(act)
}

pub(crate) fn activate_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
) -> Option<Decision> {
    best_action(state, me, ship, level).map(|(_, action)| Decision::Play(action))
}

fn best_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
) -> Option<(f64, Action)> {
    let s = state.ship(ship)?;
    if s.owner != me || !rules::action_window(state, ship) {
        return None;
    }
    let mut options = vec![];
    let required = rules::action_required(state) == Some(ship);
    if required {
        mission_actions(state, ship, &mut options);
        if level >= Level::Pilot {
            repairs(s, ship, &mut options);
        }
        if level >= Level::Ace
            && let Some(act) = recharge(state, ship)
        {
            options.push((0.55, act));
        }
    }
    let available = rules::available_actions(state, ship);
    if !available.is_empty() {
        let baseline = Position::evaluate(state, ship, level);
        let next_round = level == Level::Expert && state.round < mission::LAST_ROUND;
        let exits = next_round
            .then(|| crate::flight::exit_penalty(s, s.pose, s.token_count(Token::Stress) > 0));
        let mut board = state.clone();
        for entry in available {
            let Some(kind) = entry.kind.action_kind() else {
                continue;
            };
            if entry.linked && level < Level::Ace {
                continue;
            }
            let difficulty = entry.color;
            let cost = match difficulty {
                Difficulty::Red if state.round < mission::LAST_ROUND => 0.32,
                Difficulty::Purple => 0.25,
                _ => 0.0,
            };
            for action in variants(kind, state, ship) {
                let act = Action::PerformAction {
                    ship,
                    action,
                    difficulty,
                };
                if rules::validate(state, me, &act).is_err() {
                    continue;
                }
                let mut score =
                    evaluate_action(state, &mut board, ship, action, &baseline, level) - cost;
                // Porównuj z pozostaniem w miejscu. Beczka lub dopalacz
                // mogą zarówno zamknąć ostatnie wyjście, jak i je otworzyć.
                if let Some(before) = exits
                    && (matches!(action, ShipAction::Reposition(_) | ShipAction::Slam(_))
                        || difficulty == Difficulty::Red)
                {
                    let mut stress = s.token_count(Token::Stress);
                    if let ShipAction::Slam(mv) = action {
                        match rules::maneuver_difficulty(state, ship, mv) {
                            Difficulty::Red => stress = stress.saturating_add(1),
                            Difficulty::Blue => stress = stress.saturating_sub(1),
                            _ => {}
                        }
                    }
                    let stressed = stress > 0 || difficulty == Difficulty::Red;
                    let pose = board.ships[&ship].pose;
                    let after = crate::flight::exit_penalty(s, pose, stressed);
                    score += before - after;
                }
                if score > 0.0 {
                    options.push((score, act));
                }
            }
        }
    }
    options.sort_by(|a, b| b.0.total_cmp(&a.0));
    if required && state.phase == Phase::Activation {
        options.push((0.0, Action::SkipAction { ship }));
    }
    options.into_iter().find(|(_, act)| legal(state, me, act))
}
