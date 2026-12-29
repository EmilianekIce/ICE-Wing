//! System phase. Compare ordinary device placements before spending a charge.
//! Only the bot's own plan is known. Forecast the other side from printed
//! maneuvers and public effects, including collisions, stress and ionization.
use crate::{Decision, Level, choices};
use icewing_core::{
    Action, Event, GameState, PlayerId,
    ability::{AbilitySpec, Cost, Mode, PhaseAt, Step, When},
    geometry::{
        self, Blocker, Maneuver, MoveResult, ObjectId, Pose, Shape,
        device::{self, DeviceKind},
    },
    rules::{self, RANGE_BAND_UM, ability},
    squad::Difficulty,
    state::{Counter, Phase, Ship, Token},
};

struct Route {
    maneuver: Maneuver,
    end: MoveResult,
    weight: f64,
}

struct Target<'a> {
    ship: &'a Ship,
    routes: Vec<Route>,
    friendly: bool,
    value: f64,
}

struct Forecast<'a> {
    ships: Vec<Target<'a>>,
    rocks: Vec<Blocker>,
}

fn forecast<'a>(st: &'a GameState, me: PlayerId, plan: &[(ObjectId, Maneuver)]) -> Forecast<'a> {
    let rocks = rules::obstacles(st);
    let mut order: Vec<_> = st
        .ships
        .iter()
        .filter(|(_, s)| !rules::destroyed(s))
        .collect();
    order.sort_by_key(|&(&id, s)| {
        (
            rules::initiative(st, id),
            st.first_player != Some(s.owner),
            id,
        )
    });
    let mut blockers = rocks.clone();
    blockers.extend(
        order
            .iter()
            .map(|&(&id, s)| Blocker::ship(id, s.pose, s.size)),
    );
    let mut ships = vec![];
    for (&id, s) in order {
        blockers.retain(|b| b.id != id);
        let friendly = s.owner == me;
        // After a restart a friendly dial can also be unknown. In that case
        // protect all its plausible routes, without consulting either session.
        let planned = plan.iter().find(|p| friendly && p.0 == id).map(|p| p.1);
        let mut routes: Vec<Route> = vec![];
        for entry in s.card.iter().flat_map(|c| &c.dial) {
            if planned.is_some_and(|m| m != entry.maneuver) {
                continue;
            }
            let (maneuver, color) = if rules::ionized(s) {
                (rules::ion_maneuver(entry.maneuver), Difficulty::Blue)
            } else {
                let d = rules::maneuver_difficulty(st, id, entry.maneuver);
                let run = rules::maneuver_run(st, id, s, entry.maneuver, d, false);
                (run.maneuver, run.difficulty)
            };
            if routes.iter().any(|r| r.maneuver == maneuver) {
                continue;
            }
            let Ok(end) = geometry::resolve_move(s.pose, maneuver, s.size, &blockers) else {
                continue;
            };
            if !friendly && rules::off_mat(end.pose, s.size) {
                continue;
            }
            let weight = if !end.touched.is_empty() {
                0.12
            } else if !end.bumped.is_empty() {
                0.4
            } else if color == Difficulty::Blue && s.token_count(Token::Stress) > 0 {
                2.
            } else if color == Difficulty::Red {
                0.65
            } else {
                1.
            };
            routes.push(Route {
                maneuver,
                end,
                weight,
            });
        }
        let total: f64 = routes.iter().map(|r| r.weight).sum();
        for route in &mut routes {
            route.weight /= total;
        }
        if let [r] = routes.as_slice() {
            blockers.push(Blocker::ship(id, r.end.pose, s.size));
        }
        let hp = s
            .counter(Counter::Hull)
            .saturating_add(s.counter(Counter::Shields));
        let carrier = st.mission.knows(id) || st.mission.towing(id).is_some();
        let value = 1. + 0.7 * f64::from(hp <= 1) + 0.35 * f64::from(carrier);
        ships.push(Target {
            ship: s,
            routes,
            friendly,
            value,
        });
    }
    Forecast { ships, rocks }
}

impl Forecast<'_> {
    // Mines trigger immediately on placement or on the first crossing.
    // Several potential victims still consume just one mine.
    fn mine(&self, kind: DeviceKind, pose: Pose) -> Option<f64> {
        let mut immediate = 0_f64;
        let mut crossed = 0_f64;
        for t in &self.ships {
            let s = t.ship;
            if device::overlaps_ship(kind, pose, s.pose, s.size) {
                if t.friendly {
                    return None;
                }
                immediate = immediate.max(t.value);
            }
        }
        if immediate > 0. {
            return Some(immediate);
        }
        let mut miss = 1.;
        for t in &self.ships {
            let s = t.ship;
            let probability: f64 = t
                .routes
                .iter()
                .filter(|r| {
                    device::hit_in_move(kind, pose, s.pose, s.size, r.maneuver.into(), &r.end)
                })
                .map(|r| r.weight)
                .sum();
            if t.friendly && probability > 0. {
                return None;
            }
            crossed += miss * probability * t.value;
            miss *= 1. - probability;
        }
        Some(crossed)
    }

    // A bomb resolves at the end of Activation. Its template crossing
    // doesn't matter. Include remotes and avoid friendly blast exposure.
    fn blast(&self, st: &GameState, me: PlayerId, shape: &Shape) -> Option<f64> {
        let mut score = 0.;
        for t in &self.ships {
            let inside = |p| shape.ship_distance_um(p, t.ship.size) <= RANGE_BAND_UM;
            if t.friendly && t.routes.is_empty() && inside(t.ship.pose) {
                return None;
            }
            for r in &t.routes {
                if inside(r.end.pose) {
                    if t.friendly {
                        return None;
                    }
                    score += r.weight * t.value;
                }
            }
        }
        for d in st.devices.tokens.iter().filter(|d| d.kind.is_remote()) {
            if device::distance_um(d.kind, d.pose, shape) <= RANGE_BAND_UM {
                if d.owner == me {
                    return None;
                }
                score += 0.45;
            }
        }
        Some(score)
    }

    fn score(&self, st: &GameState, me: PlayerId, kind: DeviceKind, pose: Pose) -> Option<f64> {
        use DeviceKind::*;
        if kind.is_mine() {
            let damage = match kind {
                ProximityMine => 2.,
                ConnerNet => 1.6,
                _ => 1.,
            };
            return Some(damage * self.mine(kind, pose)?);
        }
        let shape = device::shape(kind, pose);
        if kind == SeismicCharge {
            // Choose the actual obstacle later, after ships have moved.
            return self
                .rocks
                .iter()
                .filter(|o| shape.distance_um(&o.shape) <= RANGE_BAND_UM)
                .filter_map(|o| self.blast(st, me, &o.shape))
                .max_by(f64::total_cmp);
        }
        let value = match kind {
            ProtonBomb => 1.15,
            Bomblet => 1.,
            IonBomb => 0.8,
            ThermalDetonator => 0.62,
            // Delayed, chained and persistent effects need a longer forecast.
            _ => return None,
        };
        Some(value * self.blast(st, me, &shape)?)
    }
}

fn ordinary(a: &AbilitySpec) -> bool {
    if a.mode != Mode::May
        || a.when != When::Phase(Phase::System, PhaseAt::During)
        || !a.targets.is_empty()
    {
        return false;
    }
    use Step::*;
    matches!(
        (a.steps.as_slice(), a.cost.as_slice()),
        ([Drop { .. } | Launch { .. }], [Cost::Charge(1)])
            | ([LaunchBomb(_)], [])
            | (
                [
                    Drop {
                        kind: DeviceKind::ThermalDetonator,
                        ..
                    },
                    Drop {
                        kind: DeviceKind::ThermalDetonator,
                        ..
                    }
                ],
                [Cost::Charge(2)]
            )
    )
}

// Most cards produce all their placement events immediately, including
// the two sides of a cluster mine. Follow at most one placement prompt for
// paired thermals or Trajectory Simulator. Use the same response the pilot
// will give when asked. No random effect or other choice is resolved here.
fn placements(
    st: &GameState,
    me: PlayerId,
    action: &Action,
    steps: &[Step],
) -> Option<Vec<(DeviceKind, Pose)>> {
    let Action::UseCardAbility { ship, .. } = action else {
        return None;
    };
    rules::validate_live(st, me, action).ok()?;
    let events = if steps.len() == 2 || matches!(steps, [Step::LaunchBomb(_)]) {
        let mut next = st.clone();
        let mut events = icewing_core::apply(&mut next, me, action).ok()?;
        if steps.len() == 2
            || !events
                .iter()
                .any(|e| matches!(e, Event::DevicePlaced { .. }))
        {
            let Decision::Play(
                answer @ (Action::ResolveDevice { .. }
                | Action::AbilityInput {
                    input: icewing_core::action::AbilityInput::Card(_),
                }),
            ) = choices::required(&next, me, Level::Master)?
            else {
                return None;
            };
            rules::validate_live(&next, me, &answer).ok()?;
            events.extend(rules::check_with_events(&next, me, &answer).ok()?);
        }
        events
    } else {
        rules::check_with_events(st, me, action).ok()?
    };
    let tokens: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::DevicePlaced { device: d, .. } if d.ship == *ship => Some((d.kind, d.pose)),
            _ => None,
        })
        .collect();
    (tokens.len() >= steps.len()).then_some(tokens)
}

pub(super) fn deploy(
    st: &GameState,
    me: PlayerId,
    plan: &[(ObjectId, Maneuver)],
) -> Option<Decision> {
    if st.phase != Phase::System {
        return None;
    }
    let mut board = None;
    let mut best = None;
    let mut best_score = 0.;
    for (&ship, s) in st
        .ships
        .iter()
        .filter(|(_, s)| s.owner == me && !rules::destroyed(s))
    {
        if st.devices.adjustments(ship).next().is_some() {
            continue;
        }
        for card in ability::slots(s) {
            let Some(program) = ability::program(st, s, card) else {
                continue;
            };
            for (i, a) in program
                .abilities
                .iter()
                .enumerate()
                .filter(|(_, a)| ordinary(a))
            {
                let action = Action::UseCardAbility {
                    ship,
                    card,
                    ability: i as u8,
                };
                let Some(tokens) = placements(st, me, &action, &a.steps) else {
                    continue;
                };
                let forecast = board.get_or_insert_with(|| forecast(st, me, plan));
                let Some(total) = tokens
                    .into_iter()
                    .map(|(k, p)| forecast.score(st, me, k, p))
                    .sum::<Option<f64>>()
                else {
                    continue;
                };
                // Keep scarce charges for a later pass if this is only a
                // speculative hit. The three cluster tokens cost one charge.
                let score = total - 0.31 * a.steps.len() as f64;
                if score > best_score {
                    best = Some(Decision::Play(action));
                    best_score = score;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::tests::squad;
    use icewing_core::{
        ability::{CardProgram, Ev, ExtraCard, ExtraKind, Num, ShipRef, Subject},
        apply,
        signal::CardSlot,
        state::Dial,
    };

    const ME: PlayerId = PlayerId::Host;
    const FOE: PlayerId = PlayerId::Guest;
    const ONE: Maneuver = Maneuver::straight(1);
    const FIVE: Maneuver = Maneuver::straight(5);

    fn table(kind: DeviceKind, enemy_y: i32, enemy_move: Maneuver) -> GameState {
        let mut st = GameState::new(Default::default());
        squad(
            &mut st,
            ME,
            &[Pose::default(), Pose::new(350_000, 0, 0)],
            &[ONE, FIVE],
        );
        squad(&mut st, FOE, &[Pose::new(0, enemy_y, 0)], &[enemy_move]);
        st.phase = Phase::System;
        st.round = 2;
        st.first_player = Some(ME);
        let pilot = st.ships.get_mut(&1).unwrap();
        let card = pilot.card.as_mut().unwrap();
        card.charges = 2;
        pilot.counters.insert(Counter::Charges, 2);
        let drop = AbilitySpec {
            label: "Drop".into(),
            mode: Mode::May,
            when: When::Phase(Phase::System, PhaseAt::During),
            cost: vec![Cost::Charge(1)],
            steps: vec![Step::Drop { kind, speed: 1 }],
            cond: Default::default(),
            targets: vec![],
            limit: Default::default(),
        };
        card.program.abilities.push(drop.clone());
        if kind == DeviceKind::ThermalDetonator {
            let second = Step::Drop { kind, speed: 2 };
            card.program.abilities.push(AbilitySpec {
                steps: vec![second.clone()],
                ..drop.clone()
            });
            card.program.abilities.push(AbilitySpec {
                cost: vec![Cost::Charge(2)],
                steps: vec![drop.steps[0].clone(), second],
                ..drop.clone()
            });
        }
        let effect = AbilitySpec {
            label: "Detonate".into(),
            when: When::Event(Ev::Detonated, Subject::This),
            mode: Mode::Must,
            cost: vec![],
            steps: vec![Step::Damage {
                who: ShipRef::This,
                hits: Num::N(1),
                crits: Num::N(0),
            }],
            ..drop
        };
        st.players[usize::from(ME.index())].extras.push(ExtraCard {
            kind: ExtraKind::Device,
            xws: kind.xws().into(),
            name: kind.name().into(),
            program: CardProgram {
                abilities: vec![effect],
                passives: vec![],
            },
        });
        st
    }

    fn drop_card(ability: u8) -> Action {
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability,
        }
    }

    #[test]
    fn forecast_ignores_commitments_and_spends_only_one_legal_charge() {
        let mut st = table(DeviceKind::ProtonBomb, -240_000, ONE);
        for commit in [[0; 32], [226; 32]] {
            st.dials.insert(
                3,
                Dial {
                    owner: FOE,
                    commit,
                    revealed: None,
                    executed: false,
                    shown: None,
                },
            );
            let before = st.clone();
            assert_eq!(
                deploy(&st, ME, &[(1, ONE)]),
                Some(Decision::Play(drop_card(0)))
            );
            assert_eq!(st, before);
        }
        apply(&mut st, ME, &drop_card(0)).unwrap();
        assert_eq!(st.ships[&1].counter(Counter::Charges), 1);
        assert_eq!(st.devices.tokens.len(), 1);
        assert_eq!(deploy(&st, ME, &[(1, ONE)]), None);
    }

    #[test]
    fn ally_entering_blast_vetoes_a_drop_even_without_its_plan() {
        let mut st = table(DeviceKind::ProtonBomb, -240_000, ONE);
        st.ships.get_mut(&2).unwrap().pose = Pose::new(110_000, -180_000, 0);
        assert_eq!(deploy(&st, ME, &[(1, ONE), (2, ONE)]), None);
        assert_eq!(deploy(&st, ME, &[(1, ONE)]), None);
        assert_eq!(
            deploy(&st, ME, &[(1, ONE), (2, FIVE)]),
            Some(Decision::Play(drop_card(0)))
        );
    }

    #[test]
    fn mines_count_template_crossings_and_bombs_only_count_endpoints() {
        let mine = table(DeviceKind::ProximityMine, -165_000, FIVE);
        let bomb = table(DeviceKind::ProtonBomb, -165_000, FIVE);
        assert_eq!(
            deploy(&mine, ME, &[(1, FIVE)]),
            Some(Decision::Play(drop_card(0)))
        );
        assert_eq!(deploy(&bomb, ME, &[(1, FIVE)]), None);
        let immediate = table(DeviceKind::ProximityMine, -95_000, FIVE);
        assert_eq!(
            deploy(&immediate, ME, &[(1, ONE)]),
            Some(Decision::Play(drop_card(0)))
        );
    }

    #[test]
    fn thermal_pair_keeps_the_engines_second_placement_window() {
        let mut st = table(DeviceKind::ThermalDetonator, -240_000, ONE);
        assert_eq!(
            deploy(&st, ME, &[(1, ONE)]),
            Some(Decision::Play(drop_card(2)))
        );
        apply(&mut st, ME, &drop_card(2)).unwrap();
        assert_eq!(st.devices.tokens.len(), 1);
        let Some(Decision::Play(Action::ResolveDevice { target })) =
            crate::choices::required(&st, ME, crate::Level::Master)
        else {
            panic!("missing second placement")
        };
        apply(&mut st, ME, &Action::ResolveDevice { target }).unwrap();
        assert_eq!(st.devices.tokens.len(), 2);
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn trajectory_simulator_with_two_bomb_cards_waits_for_the_pilots_choice() {
        use icewing_data::{PackData, squad::import};
        let path = std::path::PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let data = PackData::load(&path).unwrap();
        let mut st = GameState::new(Default::default());
        let json = include_str!("../../../docs/scripts/solo/tournaments/11783-4.json");
        let fleet = import(json, &data, None).unwrap().1.squad;
        apply(
            &mut st,
            ME,
            &Action::SpawnSquad {
                player: ME,
                squad: fleet,
            },
        )
        .unwrap();
        squad(&mut st, FOE, &[Pose::new(0, 330_000, 180_000)], &[ONE]);
        st.ships.get_mut(&1).unwrap().pose = Pose::new(-380_000, -290_000, 0);
        st.ships.get_mut(&2).unwrap().pose = Pose::new(380_000, -290_000, 0);
        st.ships.get_mut(&3).unwrap().pose = Pose::default();
        st.phase = Phase::System;
        st.round = 2;
        st.first_player = Some(ME);
        assert_eq!(deploy(&st, ME, &[(3, Maneuver::straight(2))]), None);
        let turn = Maneuver::turn(geometry::Direction::Left, 2);
        let Some(Decision::Play(a)) = deploy(&st, ME, &[(3, turn)]) else {
            panic!("missed the launch")
        };
        apply(&mut st, ME, &a).unwrap();
        assert!(st.devices.tokens.is_empty());
        let Some(Decision::Play(choice)) = choices::required(&st, ME, Level::Master) else {
            panic!("missing card choice")
        };
        apply(&mut st, ME, &choice).unwrap();
        assert_eq!(st.devices.tokens.len(), 1);
        assert!(st.devices.tokens[0].pose.y > 200_000);
    }
}
