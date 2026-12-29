//! Master. Porównujemy salwę eskadry z tą samą salwą bez bieżącego
//! strzału. Dla każdej gałęzi zachowujemy pozostałą wytrzymałość i zasoby
//! obrońcy. To model zwykłych kości, bez próbek z sesji i efektów talii.
use std::collections::BTreeMap;

use super::*;
use icewing_core::state::Ship;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Guard {
    life: usize,
    focus: usize,
    evade: usize,
    singles: usize,
}

impl Guard {
    fn new(ship: &Ship) -> Self {
        Self {
            life: odds::health(ship),
            focus: ship.token_count(Token::Focus).into(),
            evade: ship.token_count(Token::Evade).into(),
            singles: usize::from(ship.token_count(Token::Calculate))
                + usize::from(ship.counter(Counter::Force)),
        }
    }

    fn defend(mut self, hits: usize, eyes: usize, blanks: usize, shot: &Shot) -> Self {
        // Zakładamy oszczędną obronę. Jedno skupienie może zastąpić
        // kilka osobnych zmian, ale nie zużywamy go bez potrzeby.
        let convert = eyes.min(hits);
        let mut left = hits;
        if self.focus > 0 && convert >= 2 {
            self.focus -= 1;
            left -= convert;
        } else {
            let singles = self.singles.min(convert);
            self.singles -= singles;
            left -= singles;
            if convert > singles && self.focus > 0 {
                self.focus -= 1;
                left -= convert - singles;
            }
        }
        let evade = self.evade.min(left).min((eyes + blanks) - (hits - left));
        self.evade -= evade;
        left -= evade;
        if left > 0 {
            let net = left.saturating_sub(shot.armor).max(1);
            let damage = match shot.effect {
                OnHit::Damage => net,
                OnHit::Ion => 1,
                _ => 0,
            };
            self.life = self.life.saturating_sub(damage);
        }
        self
    }
}

struct Shot {
    red: odds::Distribution,
    green: usize,
    armor: usize,
    effect: OnHit,
    before_target: bool,
}

impl Shot {
    fn new(
        st: &GameState,
        ship: ObjectId,
        target: ObjectId,
        dice: &AttackDice,
        effect: OnHit,
        before_target: bool,
    ) -> Self {
        let attacker = st.ship(ship);
        Self {
            red: odds::attack_roll(attacker, target, dice),
            green: dice.defense.into(),
            armor: attacker.map_or(0, |s| odds::reinforce(&st.ships[&target], s)),
            effect,
            before_target,
        }
    }

    fn resolve(&self, branches: &mut BTreeMap<Guard, f64>) {
        let mut next = BTreeMap::new();
        odds::rolls(self.green, 0.375, |evades, eyes, q| {
            let blanks = self.green - evades - eyes;
            for (hits, p) in self.red.iter().enumerate().filter(|(_, p)| **p > 0.0) {
                let successes = hits.saturating_sub(evades);
                for (&guard, &mass) in branches.iter().filter(|(g, _)| g.life > 0) {
                    let after = guard.defend(successes, eyes, blanks, self);
                    *next.entry(after).or_default() += mass * p * q;
                }
            }
        });
        for (&guard, &p) in branches.iter().filter(|(g, _)| g.life == 0) {
            *next.entry(guard).or_default() += p;
        }
        *branches = next;
    }
}

/// Najgroźniejszy standardowy strzał z aktualnego położenia. W salwie
/// każdy sprzymierzeniec może wesprzeć nas tylko jedną bronią.
fn strongest(st: &GameState, id: ObjectId, target: ObjectId) -> Option<(f64, AttackDice, OnHit)> {
    rules::weapons(st.ship(id)?)
        .into_iter()
        .filter_map(|(weapon, stats)| {
            let dice = rules::declare(st, id, target, weapon).ok()??;
            let odds = odds::forecast(st, id, target, &dice, stats.on_hit);
            let value = odds.damage + 1.6 * odds.kill + 0.4 * odds.half;
            (value > 0.0).then_some((value, dice, stats.on_hit))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

struct Stakes {
    initial: Guard,
    half: usize,
    partial: f64,
    full: f64,
    denial: f64,
    hull: f64,
}

impl Stakes {
    fn new(st: &GameState, target: ObjectId, can_deny: bool) -> Self {
        let s = &st.ships[&target];
        let me = s.owner.opponent();
        let initial = Guard::new(s);
        let (half, points) = s.card.as_ref().map_or((0, 0), |c| {
            ((usize::from(c.hull) + usize::from(c.shields)) / 2, c.points)
        });
        // Naprawa nie cofa punktów zdobytych w poprzedniej rundzie.
        let already_half = initial.life <= half
            || (1..st.round.min(mission::LAST_ROUND + 1)).any(|round| {
                st.mission.round_score(round, me).is_some_and(|row| {
                    row.ships
                        .iter()
                        .any(|loss| loss.ship == target && !loss.full)
                })
            });
        let paid = if already_half { points / 2 } else { 0 };
        let [own, foe] = actions::awards(st, me, None);
        let [after, other] = actions::awards(st, me, Some(target));
        let ours = st.player(me).score.saturating_add(own);
        let theirs = st.player(s.owner).score.saturating_add(foe);
        let closing = st.round >= mission::LAST_ROUND || ours.max(theirs) >= mission::TARGET - 4;
        let reward = |score: u16, a: u16, b: u16| {
            let points = score - paid;
            let advantage =
                i32::from(points) + i32::from(a) - i32::from(own) + i32::from(foe) - i32::from(b);
            let new_score = st.player(me).score.saturating_add(a).saturating_add(points);
            let opponent = st.player(s.owner).score.saturating_add(b);
            let winning = new_score > opponent
                && (st.round >= mission::LAST_ROUND || new_score >= mission::TARGET)
                && (ours <= theirs || (st.round < mission::LAST_ROUND && ours < mission::TARGET));
            f64::from(advantage) * if closing { 0.36 } else { 0.17 } + 3.5 * f64::from(winning)
        };
        // Ogień równoczesny nie przepada. Przed niższą inicjatywą
        // uwzględnij, czy przeciwnik faktycznie miałby do kogo strzelać.
        let denial = if can_deny {
            st.ships
                .iter()
                .filter(|(_, a)| a.owner == me && !rules::destroyed(a))
                .filter_map(|(&id, _)| strongest(st, target, id).map(|p| p.0))
                .fold(0., f64::max)
                * 0.82
        } else {
            0.
        };
        Self {
            initial,
            half,
            partial: reward(points / 2, own, foe),
            full: reward(points, after, other) + 0.9,
            denial,
            hull: if closing { 0.42 } else { 0.82 },
        }
    }

    fn value(&self, shots: &[Shot]) -> f64 {
        let mut branches = BTreeMap::from([(self.initial, 1.)]);
        let mut denied = 0.0_f64;
        for shot in shots {
            shot.resolve(&mut branches);
            if shot.before_target {
                denied = branches
                    .iter()
                    .filter(|(g, _)| g.life == 0)
                    .map(|(_, p)| p)
                    .sum();
            }
        }
        denied * self.denial
            + branches
                .into_iter()
                .map(|(guard, mass)| {
                    let points = if guard.life == 0 {
                        self.full
                    } else if guard.life <= self.half {
                        self.partial
                    } else {
                        0.
                    };
                    mass * (points + self.hull * (self.initial.life - guard.life) as f64)
                })
                .sum::<f64>()
    }
}

pub(super) fn priority(
    st: &GameState,
    ship: ObjectId,
    target: ObjectId,
    dice: &AttackDice,
    weapon: WeaponStats,
) -> f64 {
    let order = rules::queue(st);
    let enemy = &st.ships[&target];
    let init = |id| {
        order
            .iter()
            .find(|q| q.ship == id)
            .map_or(0, |q| q.initiative)
    };
    let can_deny = !enemy.engaged && init(ship) > init(target);
    let stakes = Stakes::new(st, target, can_deny);
    let mut shots = vec![Shot::new(st, ship, target, dice, weapon.on_hit, can_deny)];
    for ally in order
        .iter()
        .filter(|q| !q.done && q.ship != ship && q.owner != enemy.owner)
    {
        if let Some((_, dice, effect)) = strongest(st, ally.ship, target) {
            shots.push(Shot::new(
                st,
                ally.ship,
                target,
                &dice,
                effect,
                ally.initiative > init(target),
            ));
        }
    }
    let immediate = stakes.value(&shots[..1]);
    // Sojusznik może też wybrać inny cel. Część oceny pozostawiamy
    // samemu strzałowi, zamiast zakładać, że cała eskadra na pewno pomoże.
    let marginal = if shots.len() == 1 {
        immediate
    } else {
        stakes.value(&shots) - stakes.value(&shots[1..])
    };
    let control = match weapon.on_hit {
        OnHit::Ion if !rules::ionized(enemy) && st.round < mission::LAST_ROUND => 0.42,
        OnHit::Tractor if !rules::tractored(enemy) && shots.len() > 1 => 0.45,
        OnHit::Jam if enemy.tokens.keys().copied().any(rules::jammable) => 0.26,
        _ => 0.,
    };
    let effects = if control > 0. {
        odds::forecast(st, ship, target, dice, weapon.on_hit).effects
    } else {
        0.
    };
    0.42 * immediate + 0.58 * marginal + control * effects
        - 0.04 * f64::from(weapon.charge_cost) * f64::from(st.round < mission::LAST_ROUND)
}

#[test]
fn each_branch_spends_the_defensive_token_at_most_once() {
    let guard = Guard {
        life: 1,
        focus: 0,
        evade: 1,
        singles: 0,
    };
    let mut red = odds::Distribution::default();
    red[1] = 1.;
    let shot = Shot {
        red,
        green: 1,
        armor: 0,
        effect: OnHit::Damage,
        before_target: false,
    };
    let mut states = BTreeMap::from([(guard, 1.)]);
    shot.resolve(&mut states);
    assert_eq!(states[&guard], 3. / 8.);
    assert_eq!(states[&Guard { evade: 0, ..guard }], 5. / 8.);
    shot.resolve(&mut states);
    assert_eq!(
        states[&Guard {
            life: 0,
            evade: 0,
            ..guard
        }],
        25. / 64.
    );
    assert_eq!(states.values().sum::<f64>(), 1.);
}
