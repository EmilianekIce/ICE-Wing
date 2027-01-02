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
    squad::{BarEntry, Difficulty},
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
                    for d in &data.dial {
                        list.push(ShipAction::Slam(d.maneuver));
                        if d.maneuver.tallon_offset().is_some() {
                            for offset in [RollOffset::Forward, RollOffset::Backward] {
                                list.push(ShipAction::Slam(d.maneuver.with_tallon_offset(offset)));
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    list
}

fn mission_actions(
    state: &GameState,
    id: ObjectId,
    level: Level,
    options: &mut Vec<(f64, Action)>,
) {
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
        let (mut value, action) = match m.scenario {
            Scenario::Scramble if m.control(i) != Some(s.owner) => {
                let score = if m.control(i).is_some() { 3.2 } else { 2.2 };
                (
                    score,
                    Action::Scramble {
                        ship: id,
                        satellite: cache,
                    },
                )
            }
            Scenario::Salvage if m.on_table(i) => (2.3, Action::Tow { ship: id, cache }),
            Scenario::AncientKnowledge if m.charged(i) => {
                (2.3, Action::Transmit { ship: id, cache })
            }
            _ => continue,
        };
        if level == Level::Master && state.round == mission::LAST_ROUND {
            // W ostatniej rundzie wartość przejęcia zależy od faktycznej
            // zmiany punktów obu stron. Zapas pomaga, jeśli wróg może
            // odbić cel lub zniszczyć nosiciela przed naliczeniem punktów.
            let [ours, theirs] = held(state, s.owner, None);
            let stolen = m.scenario == Scenario::Scramble && m.control(i).is_some();
            let [a, b] = awarded([ours, theirs]);
            let [c, d] = awarded([ours + 1, theirs.saturating_sub(u16::from(stolen))]);
            let swing = (c - a) + (b - d);
            let contested = m.scenario != Scenario::Scramble
                || state
                    .ships
                    .values()
                    .any(|e| e.owner != s.owner && !e.activated && !rules::destroyed(e));
            value = 1.1 * f64::from(swing) + 0.65 * f64::from(contested);
        }
        if value > 0. {
            options.push((value, action));
        }
    }
}

/// Aktualne znaczniki kontrolowane przez obie strony. Przy ocenie
/// strzału możemy wyłączyć z liczenia pojedynczy zniszczony statek.
fn held(state: &GameState, me: PlayerId, exclude: Option<ObjectId>) -> [u16; 2] {
    let m = &state.mission;
    let ships = || {
        state
            .ships
            .iter()
            .filter(|(id, s)| Some(**id) != exclude && !rules::destroyed(s))
    };
    let mut count = [0; 2];
    match m.scenario {
        Scenario::Manual | Scenario::Yavin | Scenario::Coruscant | Scenario::Endor => return count,
        Scenario::Trilogy(battle) => {
            let held = battle.control_except(state, exclude);
            return [me, me.opponent()].map(|p| u16::from(held[usize::from(p.index())]));
        }
        Scenario::Scramble => {
            for i in 0..m.satellites().len() {
                if let Some(owner) = m.control(i) {
                    count[usize::from(owner != me)] += 1;
                }
            }
            return count;
        }
        Scenario::AncientKnowledge | Scenario::Salvage => {
            for (&id, s) in ships() {
                if m.knows(id) || m.towing(id).is_some() {
                    count[usize::from(s.owner != me)] += 1;
                }
            }
            return count;
        }
        Scenario::Assault | Scenario::ChanceEngagement | Scenario::Blitzwing => {}
    }
    let assault = m.scenario == Scenario::Assault;
    let range = if assault { 1 } else { 2 } * rules::RANGE_BAND_UM;
    for i in 0..m.satellites().len() {
        let Some(marker) = m.objective_pose(i) else {
            continue;
        };
        let mut weights = [0i32; 2];
        for (_, s) in ships() {
            if mission::satellite_distance(s, marker) <= range {
                weights[usize::from(s.owner != me)] +=
                    if s.size == BaseSize::Small { 1 } else { 2 };
            }
        }
        if assault {
            if weights[0] != weights[1] {
                count[usize::from(weights[0] < weights[1])] += 1;
            }
        } else {
            count = weights.map(|w| u16::from(w > 0));
        }
    }
    count
}

pub(super) fn awards(state: &GameState, me: PlayerId, exclude: Option<ObjectId>) -> [u16; 2] {
    if state.round < 2 {
        return [0; 2];
    }
    awarded(held(state, me, exclude))
}

fn awarded([a, b]: [u16; 2]) -> [u16; 2] {
    let award = |us, them| {
        if us == 0 {
            0
        } else if us > them {
            4
        } else {
            2
        }
    };
    [award(a, b), award(b, a)]
}

fn control(state: &GameState, me: PlayerId, level: Level) -> f64 {
    if !matches!(
        state.mission.scenario,
        Scenario::Assault | Scenario::ChanceEngagement | Scenario::Blitzwing | Scenario::Trilogy(_)
    ) {
        return 0.;
    }
    let [a, b] = held(state, me, None);
    let margin = f64::from(a) - f64::from(b);
    if level == Level::Master && state.round >= 2 {
        // Po osiągnięciu przewagi zostaw mniejszą premię za zapas.
        let [ours, theirs] = awarded([a, b]);
        0.16 * margin + 0.44 * (f64::from(ours) - f64::from(theirs))
    } else if matches!(
        state.mission.scenario,
        Scenario::ChanceEngagement | Scenario::Blitzwing
    ) {
        f64::from(a)
    } else {
        margin
    }
}

#[derive(Default)]
struct Position {
    offense: f64,
    danger: f64,
    control: f64,
}

impl Position {
    // Ocena tej samej decyzji przy kilku możliwych ustawieniach eskadr.
    // Po ruchu rywala jego rzeczywista pozycja zastępuje prognozę.
    fn under(state: &GameState, id: ObjectId, level: Level, estimates: &mut [GameState]) -> Self {
        let mut value = Self::evaluate(state, id, level);
        if estimates.is_empty() {
            return value;
        }
        let ship = &state.ships[&id];
        let share = 0.76 / estimates.len() as f64;
        value.offense *= 0.24;
        value.danger *= 0.24;
        value.control *= 0.24;
        for table in estimates {
            table.ships.get_mut(&id).unwrap().clone_from(ship);
            let guess = Self::evaluate(table, id, level);
            value.offense += share * guess.offense;
            value.danger += share * guess.danger;
            value.control += share * guess.control;
            if table.ships.iter().any(|(&other, ally)| {
                other != id
                    && ally.owner == ship.owner
                    && !state.ships[&other].activated
                    && distance(ship.pose, ally.pose) < 0.53 * (ship.size.mm() + ally.size.mm())
            }) {
                value.danger += share * 2.8;
            }
        }
        value
    }

    fn evaluate(state: &GameState, id: ObjectId, level: Level) -> Self {
        let s = &state.ships[&id];
        let offense = if s.engaged {
            0.0
        } else {
            shots(state, s.owner, id, level.clamp(Level::Pilot, Level::Expert))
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
                    let mut loss = odds.damage + 1.4 * odds.kill;
                    if level == Level::Master {
                        let points = s.card.as_ref().map_or(0., |c| f64::from(c.points));
                        let carrier = state.mission.towing(id).is_some() || state.mission.knows(id);
                        loss += 0.07 * points * (odds.kill + odds.half)
                            + 1.2 * odds.kill * f64::from(carrier);
                    }
                    worst = worst.max(loss);
                }
            }
            // Jeżeli wróg dopiero ruszy, obecny łuk jest mniej wiarygodny.
            danger += if foe.activated { worst } else { 0.35 * worst };
        }
        Self {
            offense,
            danger,
            control: control(state, s.owner, level),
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
    estimates: &mut [GameState],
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
            if level != Level::Master || state.round < state.mission.scenario.last_round() {
                gain = if existing { -0.07 } else { 0.21 };
                gain += 0.12 * f64::from(s.counter(Counter::Force) > 0);
                gain -= 0.00025 * distance(s.pose, state.ships[&target].pose);
            }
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
            if level == Level::Master {
                let bar = rules::action_bar(state, target);
                let direct = bar.iter().copied().filter(|e| !e.linked);
                // Przed aktywacją sam cel może jeszcze obrócić łuk.
                let certainty = if ally.activated { 0.94 } else { 0.64 };
                return certainty * extension(state, target, direct);
            }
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
    let future = Position::under(board, id, level, estimates);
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

fn cost(difficulty: Difficulty, state: &GameState) -> f64 {
    match difficulty {
        Difficulty::Red if state.round < state.mission.scenario.last_round() => 0.32,
        Difficulty::Purple => 0.25,
        _ => 0.0,
    }
}

/// Wartość jednej dodatkowej akcji. Łączenie oceniamy na przybliżonym
/// położeniu po pierwszej akcji. Nie rozstrzygamy kolizji ani nie
/// wykonujemy żadnej akcji w sesji. Po rzeczywistym ruchu liczymy od nowa.
fn extension(state: &GameState, ship: ObjectId, entries: impl Iterator<Item = BarEntry>) -> f64 {
    let s = &state.ships[&ship];
    let baseline = Position::evaluate(state, ship, Level::Master);
    let mut board = state.clone();
    let mut best = 0.0_f64;
    for entry in entries {
        let Some(kind) = entry.kind.action_kind() else {
            continue;
        };
        // Jedna warstwa, bez rekurencyjnego koordynowania skrzydłowych.
        if matches!(
            kind,
            ActionKind::Coordinate | ActionKind::Slam | ActionKind::Reload
        ) {
            continue;
        }
        let difficulty = entry.color;
        for action in variants(kind, state, ship) {
            let intent = Action::PerformAction {
                ship,
                action,
                difficulty,
            };
            if rules::validate(state, s.owner, &intent).is_err() {
                continue;
            }
            let mut score = evaluate_action(
                state,
                &mut board,
                ship,
                action,
                &baseline,
                Level::Master,
                &mut [],
            ) - cost(difficulty, state);
            if state.round < state.mission.scenario.last_round()
                && (difficulty == Difficulty::Red || matches!(action, ShipAction::Reposition(_)))
            {
                let stress = s.token_count(Token::Stress) > 0;
                let after = board.ships[&ship].pose;
                score += crate::flight::exit_penalty(s, s.pose, stress)
                    - crate::flight::exit_penalty(
                        s,
                        after,
                        stress || difficulty == Difficulty::Red,
                    );
            }
            best = best.max(score);
        }
    }
    best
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
        || state.round >= state.mission.scenario.last_round()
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
    let (benefit, _) = best_action(&offer, me, ship, level, &mut [])?;
    (benefit > 0.28 || state.round == state.mission.scenario.last_round()).then_some(act)
}

pub(crate) fn activate_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
) -> Option<Decision> {
    best_action(state, me, ship, level, &mut []).map(|(_, action)| Decision::Play(action))
}

pub(crate) fn planned_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    outlook: &crate::flight::Outlook,
) -> Option<Decision> {
    granted_action(state, me, ship, outlook).map(|(_, a)| Decision::Play(a))
}

fn estimates(
    state: &GameState,
    ship: ObjectId,
    outlook: &crate::flight::Outlook,
) -> Vec<GameState> {
    let mut estimates = vec![];
    if matches!(state.phase, Phase::System | Phase::Activation)
        && state
            .ships
            .iter()
            .any(|(&id, s)| id != ship && !s.activated)
    {
        for line in &outlook.lines {
            let mut table = state.clone();
            crate::flight::Outlook::project(&mut table, ship, line);
            estimates.push(table);
        }
    }
    estimates
}

/// Use the same forecasts for the cost of a card and the opportunity it buys.
pub(crate) fn power_value(
    state: &GameState,
    ship: ObjectId,
    outlook: &crate::flight::Outlook,
) -> f64 {
    Position::under(
        state,
        ship,
        Level::Master,
        &mut estimates(state, ship, outlook),
    )
    .value(state.round)
}

pub(crate) fn granted_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    outlook: &crate::flight::Outlook,
) -> Option<(f64, Action)> {
    best_action(
        state,
        me,
        ship,
        Level::Master,
        &mut estimates(state, ship, outlook),
    )
}

fn best_action(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
    estimates: &mut [GameState],
) -> Option<(f64, Action)> {
    let s = state.ship(ship)?;
    if s.owner != me || !rules::action_window(state, ship) {
        return None;
    }
    let mut options = vec![];
    let required = rules::action_required(state) == Some(ship);
    if required {
        mission_actions(state, ship, level, &mut options);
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
        let baseline = Position::under(state, ship, level, estimates);
        let next_round =
            level >= Level::Expert && state.round < state.mission.scenario.last_round();
        let exits = next_round
            .then(|| crate::flight::exit_penalty(s, s.pose, s.token_count(Token::Stress) > 0));
        let mut board = state.clone();
        let bar = if level == Level::Master && required {
            rules::action_bar(state, ship)
        } else {
            Vec::new()
        };
        for entry in available {
            let Some(kind) = entry.kind.action_kind() else {
                continue;
            };
            if entry.linked && level < Level::Ace {
                continue;
            }
            let difficulty = entry.color;
            let links: Vec<_> = bar
                .windows(2)
                .filter(|pair| pair[0] == entry && pair[1].linked)
                .map(|pair| pair[1])
                .collect();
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
                    evaluate_action(state, &mut board, ship, action, &baseline, level, estimates)
                        - cost(difficulty, state);
                // Porównuj z pozostaniem w miejscu. Beczka lub dopalacz
                // mogą zarówno zamknąć ostatnie wyjście, jak i je otworzyć.
                if let Some(before) = exits
                    && (matches!(action, ShipAction::Reposition(_) | ShipAction::Slam(_))
                        || difficulty == Difficulty::Red)
                {
                    let mut stress = s.token_count(Token::Stress);
                    if let ShipAction::Slam(mv) = action {
                        match rules::maneuver_difficulty(state, ship, mv.on_dial()) {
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
                if !links.is_empty() && difficulty == Difficulty::White && score > -1.0 {
                    board.ships.get_mut(&ship).unwrap().actions.insert(kind);
                    score += 0.88 * extension(&board, ship, links.iter().copied());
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
