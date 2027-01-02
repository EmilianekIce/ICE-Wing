//! Project the change in mission-point difference when adding a move to
//! the squad. The forecast of enemy presence is approximate. Given two
//! sets of occupiers, use the same award thresholds as mission::start_end.
use super::*;

pub(super) struct Scoring {
    scenario: Scenario,
    round: u16,
    carriers: [u8; 2],
    claimed: [Option<usize>; 5],
    enemy: [u8; 5],
}

pub(super) fn weight(scenario: Scenario, round: u16, index: usize) -> u8 {
    match scenario {
        Scenario::Trilogy(battle) => battle.zones(round)[index].weight,
        _ => 1,
    }
}

fn award(scenario: Scenario, own: u8, other: u8) -> i8 {
    if own == 0 {
        0
    } else if own > other {
        4
    } else {
        scenario.contested() as i8
    }
}

impl Scoring {
    pub(super) fn new(board: &Board, me: PlayerId, pressure: [f64; 5]) -> Self {
        let st = board.state;
        let m = &st.mission;
        let mut carriers = [0; 2];
        for (&id, s) in &st.ships {
            if !rules::destroyed(s) && (m.towing(id).is_some() || m.knows(id)) {
                carriers[usize::from(s.owner != me)] += 1;
            }
        }
        let mut claimed = [None; 5];
        for (i, (index, _)) in board.goals.iter().enumerate() {
            claimed[i] = m.control(*index).map(|p| usize::from(p != me));
        }
        Self {
            scenario: m.scenario,
            round: st.round,
            carriers,
            claimed,
            enemy: pressure.map(|n| libm::round(n) as u8),
        }
    }

    pub(super) fn protect(&self, st: &GameState, id: ObjectId) -> bool {
        self.carriers[0] <= self.carriers[1] + 1
            && (st.mission.towing(id).is_some() || st.mission.knows(id))
    }

    pub(super) fn margin(&self, ours: [u8; 5]) -> f64 {
        let [a, b] = self.points([ours, self.enemy], [0, 0]);
        a - b
    }

    pub(super) fn points(&self, control: [[u8; 5]; 2], lost: [u8; 2]) -> [f64; 2] {
        // For action objectives a contested token may go either way. Never
        // count a single cache twice. Ancient Knowledge scores all holders
        // *before* the 4-point side forgets one at the end of the round.
        let score = |tie: usize| {
            let mut n =
                std::array::from_fn::<_, 2, _>(|i| self.carriers[i].saturating_sub(lost[i]));
            for (i, (us, them)) in control[0].into_iter().zip(control[1]).enumerate() {
                match self.scenario {
                    Scenario::Manual | Scenario::Yavin | Scenario::Coruscant | Scenario::Endor => {
                        return [0; 2];
                    }
                    Scenario::ChanceEngagement | Scenario::Blitzwing => {
                        n = [u8::from(us > 0), u8::from(them > 0)];
                        break;
                    }
                    Scenario::Assault | Scenario::Trilogy(_) => {
                        if us != them {
                            n[usize::from(us < them)] += weight(self.scenario, self.round, i);
                        }
                    }
                    Scenario::Scramble | Scenario::Salvage | Scenario::AncientKnowledge => {
                        let owner = match (us > 0, them > 0) {
                            (true, true) => Some(tie),
                            (true, false) => Some(0),
                            (false, true) => Some(1),
                            (false, false) => self.claimed[i],
                        };
                        if let Some(side) = owner {
                            n[side] += 1;
                        }
                    }
                }
            }
            [
                award(self.scenario, n[0], n[1]),
                award(self.scenario, n[1], n[0]),
            ]
        };
        let (a, b) = (score(0), score(1));
        std::array::from_fn(|i| 0.5 * f64::from(a[i] + b[i]))
    }
}

#[test]
fn majority_not_number_of_extra_markers_decides_the_award() {
    let one = [1, 0, 0, 0, 0];
    let mut m = Scoring {
        scenario: Scenario::Scramble,
        round: 2,
        carriers: [0; 2],
        claimed: [None, Some(0), Some(1), None, None],
        enemy: [0; 5],
    };
    assert_eq!(m.margin([0; 5]), 0.);
    assert_eq!(m.margin(one), 2.);
    m.claimed[2] = Some(0);
    assert_eq!(m.margin([0; 5]), 4.);
    assert_eq!(m.margin(one), 4.);
    m.scenario = Scenario::Assault;
    m.enemy = one;
    assert_eq!(m.margin(one), 0.);
    assert_eq!(m.margin([2, 0, 0, 0, 0]), 4.);
    m.scenario = Scenario::ChanceEngagement;
    assert_eq!(m.margin([2, 0, 0, 0, 0]), 0.);
}

#[test]
fn trilogy_awards_weight_after_counting_ships_and_leaves_ties_unclaimed() {
    let mut m = Scoring {
        scenario: Scenario::Trilogy(mission::trilogy::Battle::Bunker),
        round: 4,
        carriers: [0; 2],
        claimed: [None; 5],
        enemy: [1, 0, 1, 0, 0],
    };
    // Both flanks balance the double-weight center.
    assert_eq!(m.margin([0, 1, 0, 0, 0]), 0.);
    m.enemy = [1, 1, 0, 0, 0];
    assert_eq!(m.margin([0, 1, 0, 0, 0]), -4.);
    assert_eq!(m.margin([0, 2, 0, 0, 0]), 2.);
}

#[test]
fn carrier_points_include_previous_holders_and_spend_each_cache_once() {
    for scenario in [Scenario::AncientKnowledge, Scenario::Salvage] {
        let mut m = Scoring {
            scenario,
            round: 2,
            carriers: [1, 1],
            claimed: [None; 5],
            enemy: [0; 5],
        };
        assert_eq!(m.margin([0; 5]), 0.);
        assert_eq!(m.margin([1, 0, 0, 0, 0]), 2.);
        m.enemy[0] = 1;
        assert_eq!(m.margin([1, 0, 0, 0, 0]), 0.);
        m.carriers = [1, 0];
        assert_eq!(m.margin([1, 0, 0, 0, 0]), 2.);
    }
}
