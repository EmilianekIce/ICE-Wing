//! Rozkłady dla zwykłych kości oraz żetonów. Karty zmieniające liczbę
//! kości uwzględnia deklaracja w silniku. Pozostałe efekty kart rozpatrujemy
//! dopiero w ich oknie. Obliczenia w żaden sposób nie próbkują rzutu partii.
use icewing_core::{
    GameState,
    geometry::ObjectId,
    rules::{self, AttackDice, Sector, Weapon},
    squad::OnHit,
    state::{Attack, Counter, DamageKind, DieFace, Ship, Token},
};

const BINS: usize = rules::MAX_ATTACK_DICE as usize + 1;
pub(super) type Distribution = [f64; BINS];

/// Wspólny rozkład naturalnych sukcesów oraz symboli skupienia.
pub(super) fn rolls(n: usize, p: f64, mut visit: impl FnMut(usize, usize, f64)) {
    let mut ways = [[0.0; BINS]; BINS];
    ways[0][0] = 1.0;
    for die in 0..n {
        for hits in (0..=die).rev() {
            for eyes in (0..=die - hits).rev() {
                let mass = ways[hits][eyes];
                ways[hits + 1][eyes] += mass * p;
                ways[hits][eyes + 1] += mass * 0.25;
                ways[hits][eyes] *= 0.75 - p;
            }
        }
    }
    for (hits, row) in ways.into_iter().take(n + 1).enumerate() {
        for (eyes, mass) in row.into_iter().take(n + 1 - hits).enumerate() {
            visit(hits, eyes, mass);
        }
    }
}

fn successes(n: u8, p: f64, conversions: usize, evade: usize, lock: bool) -> Distribution {
    let n = usize::from(n);
    let mut out = [0.0; BINS];
    rolls(n, p, |hits, eyes, weight| {
        let kept = eyes.min(conversions);
        let successes = hits + kept;
        if lock {
            // Zachowaj wszystkie oczy, które da się zmienić. Po przerzucie
            // pozostaje tyle Mocy i kalkulacji, ile nie zajęły pierwsze oczy.
            rolls(n - successes, p, |extra, new_eyes, chance| {
                let total = successes + extra + new_eyes.min(conversions - kept);
                out[total] += weight * chance;
            });
        } else {
            out[n.min(successes + evade)] += weight;
        }
    });
    out
}

pub(super) fn conversions(s: &Ship) -> usize {
    if s.token_count(Token::Focus) > 0 {
        usize::MAX
    } else {
        usize::from(s.counter(Counter::Force)) + usize::from(s.token_count(Token::Calculate))
    }
}

/// Ponowny rzut całej puli. Wynik jawny porównujemy ze średnią,
/// zachowując możliwość wydania pozostałych zasobów w obu gałęziach.
pub(super) fn repeat_worthwhile(s: &Ship, a: &Attack, dice: &[DieFace], attack: bool) -> bool {
    let n = dice.len();
    if n == 0 || n >= BINS {
        return false;
    }
    let eyes = conversions(s);
    let evade = if attack {
        0
    } else {
        usize::from(s.token_count(Token::Evade))
    };
    let lock = attack && s.token_count(Token::Lock { target: a.defender }) > 0;
    let p = if attack { 0.5 } else { 0.375 };
    let mean = |dist: Distribution| {
        dist.iter()
            .enumerate()
            .map(|(i, m)| i as f64 * m)
            .sum::<f64>()
    };
    let expected = mean(successes(n as u8, p, eyes, evade, lock));
    let naturals = dice
        .iter()
        .filter(|d| matches!(d, DieFace::Hit | DieFace::Crit | DieFace::Evade))
        .count();
    let kept = eyes.min(dice.iter().filter(|&&d| d == DieFace::Focus).count());
    let current = naturals + kept;
    let improved = if lock {
        current as f64 + mean(successes((n - current) as u8, p, eyes - kept, 0, false))
    } else {
        n.min(current + evade) as f64
    };
    let crits = dice.iter().filter(|&&d| d == DieFace::Crit).count();
    expected > improved + 0.12 * crits as f64 + 0.05
}

pub(super) fn reinforce(defender: &Ship, attacker: &Ship) -> usize {
    let front = defender.token_count(Token::ReinforceFore);
    let rear = defender.token_count(Token::ReinforceAft);
    if front == 0 && rear == 0 {
        return 0;
    }
    let covers = |sector| {
        rules::measure(
            (defender.pose, defender.size),
            (attacker.pose, attacker.size),
            &[sector],
            &[],
        )
        .in_arc
    };
    match (covers(Sector::FullFront), covers(Sector::FullRear)) {
        (true, false) => front.into(),
        (false, true) => rear.into(),
        _ => 0,
    }
}

/// Czy ostatnia konwersja oka znaczy więcej w przewidywanej obronie?
/// Znamy już rzut ataku, obronę celu nadal trzeba uśrednić.
pub(super) fn save_for_defense(state: &GameState, a: &Attack, dice: &[DieFace]) -> bool {
    let (Some(shooter), Some(guard)) = (state.ship(a.attacker), state.ship(a.defender)) else {
        return false;
    };
    let focus = shooter.token_count(Token::Focus);
    if usize::from(focus)
        + usize::from(shooter.token_count(Token::Calculate))
        + usize::from(shooter.counter(Counter::Force))
        != 1
        || rules::destroyed(shooter)
    {
        return false;
    }
    let hits = dice
        .iter()
        .filter(|&&f| matches!(f, DieFace::Crit | DieFace::Hit))
        .count();
    let extra = if focus == 0 {
        1
    } else {
        dice.iter().filter(|&&f| f == DieFace::Focus).count()
    };
    let green = successes(
        rules::defense_dice(state),
        0.375,
        conversions(guard),
        guard.token_count(Token::Evade).into(),
        false,
    );
    let armor = reinforce(guard, shooter);
    let hp = health(guard);
    let value = |red: usize| {
        green
            .iter()
            .take(red)
            .enumerate()
            .map(|(evades, &p)| {
                let net = (red - evades).saturating_sub(armor).max(1);
                p * (net.min(hp) as f64 + f64::from(net >= hp))
            })
            .sum::<f64>()
    };
    let offense = value(hits + extra) - value(hits);
    // Najkorzystniejszy pojedynczy strzał przeciwnika, przed którym
    // możemy się jeszcze bronić. Nie wydajemy jednego żetonu wielokrotnie.
    for (&id, enemy) in &state.ships {
        if enemy.owner == shooter.owner || enemy.engaged || rules::destroyed(enemy) {
            continue;
        }
        for (weapon, stats) in rules::weapons(enemy) {
            let Ok(Some(d)) = rules::declare(state, id, a.attacker, weapon) else {
                continue;
            };
            if d.defense == 0 || stats.on_hit != OnHit::Damage {
                continue;
            }
            let eyes = if d.range == 0 { 0 } else { conversions(enemy) };
            let lock = d.range > 0 && enemy.token_count(Token::Lock { target: a.attacker }) > 0;
            let red = successes(d.attack, 0.5, eyes, 0, lock);
            let risk = |resource| {
                let green = successes(
                    d.defense,
                    0.375,
                    resource,
                    shooter.token_count(Token::Evade).into(),
                    false,
                );
                let odds = results(
                    red,
                    green,
                    Some(shooter),
                    reinforce(shooter, enemy),
                    OnHit::Damage,
                );
                odds.damage + 1.5 * odds.kill
            };
            if 0.85 * (risk(0) - risk(conversions(shooter))) > offense {
                return true;
            }
        }
    }
    false
}

#[derive(Default)]
pub(super) struct Odds {
    pub damage: f64,
    pub kill: f64,
    pub half: f64,
    pub effects: f64,
}

pub(super) fn health(s: &Ship) -> usize {
    usize::from(s.counter(Counter::Hull)) + usize::from(s.counter(Counter::Shields))
}

pub(super) fn attack_roll(
    shooter: Option<&Ship>,
    target: ObjectId,
    dice: &AttackDice,
) -> Distribution {
    let (eyes, lock) = match shooter {
        Some(_) if dice.range == 0 && matches!(dice.weapon, Weapon::Primary { .. }) => (0, false),
        Some(s) if rules::crit_active(s, DamageKind::BlindedPilot) => {
            (s.counter(Counter::Force).into(), false)
        }
        Some(s) => (conversions(s), s.token_count(Token::Lock { target }) > 0),
        None => (1, false), // Oddział komandosów.
    };
    successes(dice.attack, 0.5, eyes, 0, lock)
}

pub(super) fn forecast(
    state: &GameState,
    attacker: ObjectId,
    target: ObjectId,
    dice: &AttackDice,
    effect: OnHit,
) -> Odds {
    let shooter = state.ship(attacker);
    let guard = state.ship(target);
    let red = attack_roll(shooter, target, dice);
    let green = successes(
        dice.defense,
        0.375,
        guard.map_or(0, conversions),
        guard.map_or(0, |s| s.token_count(Token::Evade).into()),
        false,
    );
    let armor = guard.zip(shooter).map_or(0, |(d, a)| reinforce(d, a));
    results(red, green, guard, armor, effect)
}

fn results(
    red: Distribution,
    green: Distribution,
    guard: Option<&Ship>,
    armor: usize,
    effect: OnHit,
) -> Odds {
    let life = guard.map_or(1, health);
    let half = guard
        .and_then(|s| s.card.as_ref())
        .map_or(0, |c| (usize::from(c.hull) + usize::from(c.shields)) / 2);
    let mut estimate = Odds::default();
    for (hits, p) in red.into_iter().enumerate() {
        for (evades, q) in green.into_iter().take(hits).enumerate() {
            let net = (hits - evades).saturating_sub(armor).max(1);
            let damage = match effect {
                OnHit::Damage => net,
                OnHit::Ion => 1,
                OnHit::Tractor | OnHit::Jam | OnHit::NoDamage => 0,
            };
            let chance = p * q;
            estimate.damage += chance * damage.min(life) as f64;
            if damage >= life {
                estimate.kill += chance;
            }
            if life > half && life - half <= damage {
                estimate.half += chance;
            }
            estimate.effects += chance * (net - damage) as f64;
        }
    }
    estimate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_keeps_convertible_eyes_and_rerolls_the_rest_once() {
        let focused = successes(2, 0.5, 2, 0, true);
        assert_eq!(focused[2], (15.0 / 16.0) * (15.0 / 16.0));
        let lock = successes(2, 0.5, 0, 0, true);
        assert_eq!(lock[2], 0.75 * 0.75);
        let calculate = successes(2, 0.5, 1, 0, true);
        assert!(lock[2] < calculate[2] && calculate[2] < focused[2]);
        assert_eq!(calculate.into_iter().sum::<f64>(), 1.0);
    }

    #[test]
    fn evade_needs_a_die_and_cannot_add_more_than_the_pool() {
        assert_eq!(successes(0, 0.375, 0, 1, false)[0], 1.0);
        assert_eq!(successes(1, 0.375, 0, 1, false)[1], 1.0);
        assert_eq!(successes(2, 0.375, 2, 1, false)[1], 0.375 * 0.375);
    }
}
