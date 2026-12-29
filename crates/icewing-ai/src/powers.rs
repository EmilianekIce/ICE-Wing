//! Optional non-combat powers. Evaluate the click and its own deterministic
//! choices as a unit. The live game still receives one normal input at a time.
use crate::{Decision, flight::Outlook, tactics};
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{
        AbilitySpec, CardSel, Cost, Ev, Hook, Limit, LockOp, Mode, PhaseAt, RepairSel, SetRef,
        Step, Subject, TokenType, When, Window,
    },
    action::AbilityInput as Input,
    geometry::ObjectId,
    rules::{
        self,
        ability::{self, AbilityRef, Wait},
        mission,
    },
    signal::CardSlot,
    squad::Difficulty,
    state::{Counter, Phase, Ship, Token},
};

/// Discard the rest of a line on interruption, undo or a different prompt.
#[derive(Clone, Debug, Default)]
pub(super) struct Replies {
    pending: Vec<(u64, AbilityRef, Action)>,
}

struct Line {
    value: f64,
    pending: Vec<(u64, AbilityRef, Action)>,
}

impl Replies {
    pub(super) fn answer(&mut self, st: &GameState, me: PlayerId) -> Option<Decision> {
        let (seq, src, action) = self.pending.pop()?;
        if seq == st.seq
            && st.abilities.runs.last().is_some_and(|f| {
                f.src == src && f.wait.as_ref().is_some_and(|(player, _)| *player == me)
            })
            && rules::validate_live(st, me, &action).is_ok()
            && rules::check(st, me, &action).is_ok()
        {
            return Some(Decision::Play(action));
        }
        self.pending.clear();
        None
    }

    pub(super) fn consider(
        &mut self,
        st: &GameState,
        me: PlayerId,
        outlook: &Outlook,
    ) -> Option<Decision> {
        let mut best = None;
        let mut value = 0.025;
        for (&ship, s) in st
            .ships
            .iter()
            .filter(|(_, s)| s.owner == me && !rules::destroyed(s))
        {
            for card in ability::slots(s) {
                let Some(program) = ability::program(st, s, card) else {
                    continue;
                };
                for (i, spec) in program.abilities.iter().enumerate() {
                    if !relevant(st, ship, spec) {
                        continue;
                    }
                    let src = AbilityRef {
                        ship,
                        card,
                        ability: i as u8,
                    };
                    let action = Action::UseCardAbility {
                        ship,
                        card,
                        ability: src.ability,
                    };
                    let Some(next) = simulate(st, me, &action) else {
                        continue;
                    };
                    let search = Search {
                        start: st,
                        me,
                        src,
                        outlook,
                    };
                    if let Some(line) = search.follow(&next, 0, &mut 64)
                        && line.value > value
                    {
                        value = line.value;
                        best = Some(Decision::Play(action));
                        self.pending = line.pending;
                    }
                }
            }
        }
        best
    }
}

// Fast filter only. The reducer checks the precise event, range, owner,
// charges, conditions, timing and once-per-round limits for every candidate.
fn relevant(st: &GameState, id: ObjectId, a: &AbilitySpec) -> bool {
    if a.mode != Mode::May
        || a.targets.len() > 2
        || a.targets.iter().any(|t| t.count.0 > 1)
        || !a.cost.iter().all(|c| {
            matches!(
                c,
                Cost::Charge(_)
                    | Cost::Force(_)
                    | Cost::Token(..)
                    | Cost::ChargePerTarget
                    | Cost::Shield(_)
            )
        })
    {
        return false;
    }
    if a.limit == Limit::Unlimited
        && !matches!(
            a.steps.as_slice(),
            [Step::FinishReview(_), Step::GrantAction { .. }]
                | [
                    Step::Timed {
                        hook: Hook::AbilityMarker,
                        ..
                    },
                    Step::Remove(..)
                ]
        )
    {
        return false;
    }
    let active = match &a.when {
        When::Phase(p, at) => *p == st.phase && (*at != PhaseAt::Start || st.abilities.phase_start),
        When::Event(ev, owner) => {
            !matches!(ev, Ev::AttackEnd | Ev::Defended)
                && st
                    .abilities
                    .moments
                    .iter()
                    .any(|m| m.ev == *ev && (*owner != Subject::This || m.subject == id))
        }
        When::Window(Window::BeforeActivate | Window::AfterActivate) => {
            st.phase == Phase::Activation
        }
        When::Window(Window::BeforeDifficulty) => st.abilities.busy(),
        When::Window(Window::BeforeEngage) => st.phase == Phase::Engagement,
        _ => false,
    };
    active && supported(&a.steps)
}

/// Do not start a power to sample a die, reveal information, replace an
/// opponent's choice or blindly accept a side effect. Only score known steps.
fn supported(steps: &[Step]) -> bool {
    steps.iter().all(|step| match step {
        Step::Gain(..)
        | Step::Remove(..)
        | Step::Recover(..)
        | Step::Transfer { .. }
        | Step::Lock(LockOp::Acquire { .. })
        | Step::ChooseCard(_)
        | Step::Repair {
            what: RepairSel::Faceup,
            ..
        }
        | Step::RotateShip(..)
        | Step::SetTurret(..)
        | Step::FinishReview(_)
        | Step::GrantAction {
            gain_on_attempt: None,
            ..
        }
        | Step::Timed {
            hook:
                Hook::DefenseDice
                | Hook::ManeuverSwap(..)
                | Hook::SegnorSwap(_)
                | Hook::StopAndStress
                | Hook::KeepEndTokens(Some(TokenType::Calculate))
                | Hook::AbilityMarker
                | Hook::DialDifficulty
                | Hook::IgnoreObstaclesMoving(_),
            ..
        } => true,
        Step::May(_, yes) => supported(yes),
        Step::ForEach(SetRef::Targets, group) => matches!(
            group.as_slice(),
            [Step::GrantAction {
                gain_on_attempt: None,
                ..
            }] | [Step::Timed {
                hook: Hook::KeepEndTokens(Some(TokenType::Calculate)),
                ..
            }]
        ),
        Step::If(_, yes, no) => supported(yes) && supported(no),
        Step::Choose(opts) => opts
            .iter()
            .all(|opt| opt.cost.is_empty() && supported(&opt.steps)),
        Step::Flip(CardSel::This) => true,
        _ => false,
    })
}

fn keeps_calculates(steps: &[Step]) -> bool {
    let [Step::ForEach(SetRef::Targets, group)] = steps else {
        return false;
    };
    matches!(
        group.as_slice(),
        [Step::Timed {
            hook: Hook::KeepEndTokens(Some(TokenType::Calculate)),
            ..
        }]
    )
}

fn simulate(st: &GameState, me: PlayerId, action: &Action) -> Option<GameState> {
    rules::validate_live(st, me, action).ok()?;
    let mut next = st.clone();
    icewing_core::apply(&mut next, me, action).ok()?;
    Some(next)
}

struct Search<'a> {
    start: &'a GameState,
    me: PlayerId,
    src: AbilityRef,
    outlook: &'a Outlook,
}

impl Search<'_> {
    /// Explore only this power's prompts, never a new triggered effect.
    fn follow(&self, st: &GameState, depth: u8, budget: &mut usize) -> Option<Line> {
        if st.attack.is_some() || !st.rolls.is_empty() || depth > 4 {
            return None;
        }
        let Some(f) = st.abilities.runs.last() else {
            return Some(Line {
                value: self.delta(st),
                pending: vec![],
            });
        };
        let (owner, wait) = f.wait.as_ref()?;
        if f.src != self.src || *owner != self.me {
            return None;
        }
        let answers: Vec<Input> = match wait {
            Wait::Action { ship, .. } => {
                let (gain, action) = tactics::granted_action(st, self.me, *ship, self.outlook)?;
                let Action::PerformAction { action: act, .. } = action else {
                    return None;
                };
                // Don't reposition before an unrevealed move using a score
                // that only describes the position immediately after the boost.
                if matches!(st.phase, Phase::Activation | Phase::System)
                    && !st.ship(*ship)?.activated
                    && matches!(act, icewing_core::action::ShipAction::Reposition(_))
                {
                    return None;
                }
                return Some(Line {
                    value: self.delta(st) + gain,
                    pending: vec![(st.seq, f.src, action)],
                });
            }
            Wait::Targets if keeps_calculates(&f.steps) => {
                // Kraken has no per-recipient cost. Keep a calculate on
                // every eligible ship up to the printed maximum.
                let mut ships = vec![];
                for (&id, s) in &st.ships {
                    if ships.len() >= usize::from(f.targets.first()?.count.1) {
                        break;
                    }
                    if s.owner == self.me && s.token_count(Token::Calculate) > 0 {
                        ships.push(id);
                        let input = Input::Ships(ships.clone());
                        if rules::check(st, self.me, &Action::AbilityInput { input }).is_err() {
                            ships.pop();
                        }
                    }
                }
                vec![Input::Ships(ships)]
            }
            // For an optional group action paid per ship, choose the
            // strongest single recipient and reserve the other charges.
            Wait::Targets => st.ships.keys().map(|&id| Input::Ships(vec![id])).collect(),
            Wait::Option(opts) => (0..opts.len() as u8).map(Input::Option).collect(),
            Wait::YesNo(_) => vec![Input::Yes, Input::No],
            Wait::Token { ship, .. } => st
                .ship(*ship)?
                .tokens
                .keys()
                .copied()
                .map(Input::Token)
                .collect(),
            Wait::Card { cards, .. } => cards.iter().copied().map(Input::Card).collect(),
            Wait::Repair {
                ship,
                what: RepairSel::Faceup,
                ..
            } => ability::repair_choices(st, *ship, RepairSel::Faceup)
                .faceup
                .into_iter()
                .map(|i| Input::Card(CardSlot::Damage(i)))
                .collect(),
            _ => return None,
        };
        let mut best: Option<Line> = None;
        for input in answers {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            let a = Action::AbilityInput { input };
            if let Some(next) = simulate(st, self.me, &a)
                && let Some(mut line) = self.follow(&next, depth + 1, budget)
                && best.as_ref().is_none_or(|b| line.value > b.value)
            {
                line.pending.push((st.seq, f.src, a));
                best = Some(line);
            }
        }
        best
    }

    fn delta(&self, after: &GameState) -> f64 {
        let before = self.start;
        let mut benefit = 0.;
        for (&id, s) in &before.ships {
            let Some(t) = after.ship(id) else { continue };
            let sign = if s.owner == self.me { 1. } else { -1. };
            let mut measure = s.tokens != t.tokens || s.turret != t.turret || s.pose != t.pose;
            if s.counters != t.counters || s.tokens != t.tokens || s.damage != t.damage {
                benefit += sign * (resources(after, t) - resources(before, s));
            }
            if s.flipped != t.flipped {
                // Open S-foils to restore primary fire. Other two-sided
                // cards need specific flight plans before they can be used.
                let CardSlot::Upgrade(i) = self.src.card else {
                    return f64::NEG_INFINITY;
                };
                if !t.flipped.contains(&i)
                    || !s
                        .card
                        .as_ref()
                        .and_then(|c| c.upgrades.get(usize::from(i)))
                        .is_some_and(|u| {
                            matches!(u.card.xws.as_str(), "integratedsfoils" | "servomotorsfoils")
                        })
                {
                    return f64::NEG_INFINITY;
                }
                benefit += 0.22;
            }
            for rule in after
                .abilities
                .timed
                .iter()
                .skip(before.abilities.timed.len())
                .filter(|r| r.ship == id)
            {
                match rule.hook {
                    Hook::DefenseDice => measure = true,
                    Hook::KeepEndTokens(Some(TokenType::Calculate))
                        if s.token_count(Token::Calculate) > 0
                            && after.round < mission::LAST_ROUND =>
                    {
                        benefit += sign * 0.18;
                    }
                    Hook::DialDifficulty
                    | Hook::StopAndStress
                    | Hook::ManeuverSwap(..)
                    | Hook::SegnorSwap(_)
                    | Hook::IgnoreObstaclesMoving(_)
                        if s.owner == self.me =>
                    {
                        benefit += self.flight(after, id) - self.flight(before, id);
                    }
                    _ => {}
                }
            }
            if measure {
                benefit += sign
                    * (tactics::power_value(after, id, self.outlook)
                        - tactics::power_value(before, id, self.outlook));
            }
        }
        benefit
    }

    // The pilot may change a revealed friendly maneuver. Compare the
    // resulting arcs and stress with continuing on its original course.
    fn flight(&self, st: &GameState, id: ObjectId) -> f64 {
        let s = &st.ships[&id];
        let Some(dial) = st.dials.get(&id).and_then(|d| d.revealed) else {
            return 0.;
        };
        let color = rules::maneuver_difficulty(st, id, dial);
        let run = rules::maneuver_run(st, id, s, dial, color, false);
        let Ok(end) = rules::resolve_ship_move(st, id, run.maneuver) else {
            return -50.;
        };
        if rules::off_mat(end.pose, s.size) {
            return -50.;
        }
        let mut board = st.clone();
        let projected = board.ships.get_mut(&id).unwrap();
        projected.pose = end.pose;
        projected.activated = true;
        let stress = match run.difficulty {
            Difficulty::Blue if s.token_count(Token::Stress) > 0 => -0.62,
            Difficulty::Red => 0.62,
            _ if st
                .abilities
                .timed
                .iter()
                .any(|r| r.ship == id && r.hook == Hook::StopAndStress) =>
            {
                0.62
            }
            _ => 0.,
        };
        tactics::power_value(&board, id, self.outlook)
            - stress
            - crate::flight::passage_cost(st, id, &end)
            - f64::from(!end.bumped.is_empty())
    }
}

fn resources(st: &GameState, s: &Ship) -> f64 {
    let mut value = 0.;
    for (&token, &count) in &s.tokens {
        let weight = match token {
            Token::Stress => -0.52,
            Token::Deplete | Token::Strain => -0.22,
            Token::Jam | Token::Tractor | Token::Ion => -0.35,
            Token::Disarm => -0.4,
            Token::Focus | Token::Calculate | Token::Evade => 0.12,
            Token::Lock { target } if st.unit_owner(target) == Some(s.owner.opponent()) => 0.25,
            Token::Lock { .. } => -0.4,
            _ => 0.,
        };
        value += weight * f64::from(count);
    }
    for (&counter, &n) in &s.counters {
        let rate = match counter {
            Counter::Shields | Counter::Hull => 1.,
            Counter::Force => 0.20,
            Counter::Charges | Counter::UpgradeCharges(_) if st.round >= mission::LAST_ROUND => 0.,
            Counter::Charges => {
                if s.card.as_ref().is_some_and(|c| c.charge_recover > 0) {
                    0.06
                } else {
                    0.22
                }
            }
            Counter::UpgradeCharges(_) => 0.22,
        };
        value += rate * f64::from(n);
    }
    value += 0.18 * f64::from(s.counter(Counter::Force) > 0);
    value - 0.6 * s.damage.iter().filter(|d| d.faceup).count() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Level, Pilot, flight::tests::squad};
    use icewing_core::{
        ability::{ActionFilter, Num, ShipRef, ShipSet, Side, Until},
        action::ShipAction,
        apply,
        geometry::{Maneuver, ManeuverExtra, Pose},
        squad::BarEntry,
        state::{ActionKind, Dial},
    };

    const ME: PlayerId = PlayerId::Host;
    const FOE: PlayerId = PlayerId::Guest;
    const ONE: Maneuver = Maneuver::straight(1);

    fn table(phase: Phase, effect: Step) -> GameState {
        let mut st = GameState::new(Default::default());
        squad(
            &mut st,
            ME,
            &[
                Pose::new(280_000, 0, 0),
                Pose::new(-330_000, 0, 0),
                Pose::default(),
            ],
            &[ONE],
        );
        squad(&mut st, FOE, &[Pose::new(0, 160_000, 180_000)], &[ONE]);
        st.phase = phase;
        st.first_player = Some(ME);
        st.round = 2;
        for s in st.ships.values_mut() {
            s.card.as_mut().unwrap().bar = Some(vec![BarEntry {
                kind: ActionKind::Focus.into(),
                color: Difficulty::White,
                linked: false,
            }]);
        }
        let source = st.ships.get_mut(&1).unwrap();
        let card = source.card.as_mut().unwrap();
        card.charges = 1;
        source.counters.insert(Counter::Charges, 1);
        card.program.abilities.push(AbilitySpec {
            label: "Test".into(),
            when: When::Phase(phase, PhaseAt::During),
            mode: Mode::May,
            limit: Limit::PerRound,
            cond: Default::default(),
            cost: vec![Cost::Charge(1)],
            targets: vec![ShipSet {
                side: Side::Friendly,
                other: true,
                ..Default::default()
            }],
            steps: vec![effect],
        });
        st
    }

    fn offer() -> GameState {
        table(
            Phase::Engagement,
            Step::GrantAction {
                who: ShipRef::Target(0),
                filter: ActionFilter::Kinds(vec![ActionKind::Focus]),
                color: Some(Difficulty::White),
                even_stressed: false,
                gain_on_attempt: None,
            },
        )
    }

    fn click(id: ObjectId) -> Action {
        Action::UseCardAbility {
            ship: id,
            card: CardSlot::Pilot,
            ability: 0,
        }
    }

    #[test]
    fn master_grants_focus_to_the_ship_with_a_shot_and_rechecks_each_prompt() {
        let mut st = offer();
        let mut pilot = Pilot::new(Level::Master, vec![]);
        for a in [
            click(1),
            Action::AbilityInput {
                input: Input::Ships(vec![3]),
            },
            Action::PerformAction {
                ship: 3,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            },
        ] {
            let before = st.clone();
            assert_eq!(pilot.decide(&st, ME), Some(Decision::Play(a.clone())));
            assert_eq!(st, before);
            assert!(rules::validate_live(&st, ME, &a).is_ok());
            apply(&mut st, ME, &a).unwrap();
        }
        assert_eq!(st.ships[&3].token_count(Token::Focus), 1);
        assert_eq!(st.ships[&1].counter(Counter::Charges), 0);
        assert!(pilot.replies.pending.is_empty());
    }

    #[test]
    fn master_saves_a_charge_when_neither_wingman_can_use_a_focus() {
        let mut st = offer();
        st.ships.get_mut(&4).unwrap().pose = Pose::new(0, -400_000, 180_000);
        assert_eq!(
            Replies::default().consider(&st, ME, &Outlook::default()),
            None
        );
        assert_eq!(st.ships[&1].counter(Counter::Charges), 1);
    }

    #[test]
    fn interrupted_target_plan_is_discarded() {
        let mut st = offer();
        let mut replies = Replies::default();
        assert!(replies.consider(&st, ME, &Outlook::default()).is_some());
        apply(&mut st, ME, &click(1)).unwrap();
        st.seq += 1;
        assert_eq!(replies.answer(&st, ME), None);
        assert!(replies.pending.is_empty());
    }

    #[test]
    fn charge_per_target_selects_the_wingman_with_a_shot() {
        let mut st = offer();
        let spec = &mut st
            .ships
            .get_mut(&1)
            .unwrap()
            .card
            .as_mut()
            .unwrap()
            .program
            .abilities[0];
        spec.cost = vec![Cost::ChargePerTarget];
        spec.targets[0].count = (1, 32);
        let Step::GrantAction { who, .. } = &mut spec.steps[0] else {
            panic!()
        };
        *who = ShipRef::Each;
        spec.steps = vec![Step::ForEach(SetRef::Targets, spec.steps.clone())];
        let mut pilot = Pilot::new(Level::Master, vec![]);
        assert_eq!(pilot.decide(&st, ME), Some(Decision::Play(click(1))));
        apply(&mut st, ME, &click(1)).unwrap();
        assert_eq!(
            pilot.decide(&st, ME),
            Some(Decision::Play(Action::AbilityInput {
                input: Input::Ships(vec![3])
            }))
        );
    }

    #[test]
    fn spends_a_shield_to_stop_before_leaving_the_table() {
        let mut st = table(
            Phase::Activation,
            Step::Timed {
                hook: Hook::StopAndStress,
                value: 0,
                who: ShipRef::This,
                until: Until::ManeuverExecuted,
                per: None,
            },
        );
        let source = st.ships.get_mut(&1).unwrap();
        source.counters.insert(Counter::Shields, 1);
        let card = source.card.as_mut().unwrap();
        card.shields = 1;
        let spec = &mut card.program.abilities[0];
        spec.targets.clear();
        spec.cost = vec![Cost::Shield(1)];
        st.dials.insert(
            1,
            Dial {
                owner: ME,
                commit: [1; 32],
                revealed: Some(ONE),
                executed: false,
                shown: None,
            },
        );
        let mut replies = Replies::default();
        assert_eq!(replies.consider(&st, ME, &Outlook::default()), None);
        st.ships.get_mut(&1).unwrap().pose = Pose::new(0, 390_000, 0);
        assert_eq!(
            replies.consider(&st, ME, &Outlook::default()),
            Some(Decision::Play(click(1)))
        );
    }

    #[test]
    fn swaps_revealed_maneuver_only_when_it_brings_the_enemy_into_arc() {
        let mut st = table(
            Phase::Activation,
            Step::Timed {
                hook: Hook::ManeuverSwap(ManeuverExtra::Koiogran, None),
                value: 0,
                who: ShipRef::This,
                until: Until::ManeuverExecuted,
                per: None,
            },
        );
        let pilot = st.ships.get_mut(&1).unwrap();
        let spec = &mut pilot.card.as_mut().unwrap().program.abilities[0];
        spec.targets.clear();
        spec.cost.clear();
        st.dials.insert(
            1,
            Dial {
                owner: ME,
                commit: [0; 32],
                revealed: Some(ONE),
                executed: false,
                shown: None,
            },
        );
        let mut replies = Replies::default();
        st.ships.get_mut(&4).unwrap().pose = Pose::new(280_000, 200_000, 180_000);
        assert_eq!(replies.consider(&st, ME, &Outlook::default()), None);
        st.ships.get_mut(&4).unwrap().pose = Pose::new(280_000, -110_000, 180_000);
        assert_eq!(
            replies.consider(&st, ME, &Outlook::default()),
            Some(Decision::Play(click(1)))
        );
    }

    #[test]
    fn never_explores_a_card_that_can_roll_or_inspect_a_dial() {
        let st = table(
            Phase::System,
            Step::Gain(ShipRef::Target(0), TokenType::Focus, Num::N(1)),
        );
        let mut spec = st.ships[&1].card.as_ref().unwrap().program.abilities[0].clone();
        assert!(relevant(&st, 1, &spec));
        spec.steps.push(Step::Roll {
            color: icewing_core::state::DieColor::Red,
            count: Num::N(1),
        });
        assert!(!relevant(&st, 1, &spec));
        spec.steps.pop();
        spec.steps.push(Step::InspectDial(ShipRef::Target(0)));
        assert!(!relevant(&st, 1, &spec));
    }

    fn duel(json: &str, index: usize, phase: Phase) -> GameState {
        let path = std::path::PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let data = icewing_data::PackData::load(&path).unwrap();
        let mut fleet = icewing_data::squad::import(json, &data, None)
            .unwrap()
            .1
            .squad;
        fleet.ships = vec![fleet.ships.swap_remove(index)];
        fleet.points = fleet.ships[0].points;
        let mut st = GameState::new(Default::default());
        apply(
            &mut st,
            ME,
            &Action::SpawnSquad {
                player: ME,
                squad: fleet,
            },
        )
        .unwrap();
        st.ships.get_mut(&1).unwrap().pose = Pose::default();
        squad(&mut st, FOE, &[Pose::new(0, 200_000, 0)], &[ONE]);
        st.phase = phase;
        st.first_player = Some(ME);
        st.round = 2;
        st
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn kraken_keeps_calculates_only_for_eligible_wingmen() {
        let mut st = duel(
            include_str!("../../../docs/scripts/solo/tournaments/11565-10.json"),
            0,
            Phase::End,
        );
        st.abilities.phase_start = true;
        for id in 1..=5 {
            if id > 2 {
                let mut ship = st.ships[&2].clone();
                ship.owner = ME;
                ship.pose = Pose::new(
                    if id == 5 {
                        410_000
                    } else {
                        (id as i32 - 2) * 90_000
                    },
                    0,
                    0,
                );
                st.ships.insert(id, ship);
            }
            st.ships
                .get_mut(&id)
                .unwrap()
                .tokens
                .insert(Token::Calculate, 1);
        }
        let mut pilot = Pilot::new(Level::Master, vec![]);
        let Some(Decision::Play(a @ Action::UseCardAbility { .. })) = pilot.decide(&st, ME) else {
            panic!()
        };
        apply(&mut st, ME, &a).unwrap();
        let a = Action::AbilityInput {
            input: Input::Ships(vec![1, 3, 4]),
        };
        assert_eq!(pilot.decide(&st, ME), Some(Decision::Play(a.clone())));
        apply(&mut st, ME, &a).unwrap();
        assert_eq!(st.abilities.timed.len(), 3);
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn vonreg_gives_strain_to_a_target_facing_away_in_his_bullseye() {
        let mut st = duel(
            include_str!("../../../docs/scripts/solo/practice/first-order-spearhead.json"),
            1,
            Phase::System,
        );
        let mut pilot = Pilot::new(Level::Master, vec![]);
        for action in [
            click(1),
            Action::AbilityInput {
                input: Input::Ships(vec![2]),
            },
            Action::AbilityInput {
                input: Input::Option(1),
            },
        ] {
            assert_eq!(pilot.decide(&st, ME), Some(Decision::Play(action.clone())));
            apply(&mut st, ME, &action).unwrap();
        }
        assert_eq!(st.ships[&2].token_count(Token::Strain), 1);
        assert_eq!(pilot.decide(&st, ME), None);
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn vader_uses_force_after_focus_for_a_lock_before_shooting() {
        let mut st = duel(
            include_str!("../../../docs/scripts/solo/practice/advanced-wing.json"),
            0,
            Phase::Activation,
        );
        st.ships.get_mut(&2).unwrap().activated = true;
        st.dials.insert(
            1,
            Dial {
                owner: ME,
                commit: [1; 32],
                revealed: Some(ONE),
                executed: false,
                shown: None,
            },
        );
        apply(
            &mut st,
            ME,
            &Action::ExecuteManeuver {
                ship: 1,
                maneuver: ONE,
            },
        )
        .unwrap();
        apply(
            &mut st,
            ME,
            &Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            },
        )
        .unwrap();
        let mut pilot = Pilot::new(Level::Master, vec![]);
        for action in [
            click(1),
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Lock { target: 2 },
                difficulty: Difficulty::White,
            },
        ] {
            assert_eq!(pilot.decide(&st, ME), Some(Decision::Play(action.clone())));
            apply(&mut st, ME, &action).unwrap();
        }
        assert_eq!(st.ships[&1].counter(Counter::Force), 2);
        assert_eq!(st.ships[&1].token_count(Token::Lock { target: 2 }), 1);
    }
}
