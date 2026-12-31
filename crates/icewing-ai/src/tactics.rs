//! Wybór celu, wydawanie zasobów oraz akcje w oknie własnego statku.
//! Kandydaci pochodzą ze stanu stołu. O powodzeniu decyduje zwykły silnik.

mod actions;
mod cards;
mod dice;
mod odds;
mod volley;

pub(crate) use actions::{activate_action, granted_action, planned_action, power_value};
pub(crate) use cards::{after_attack, combat_choice};
pub(crate) use dice::combat;

use icewing_core::{
    Action, GameState, PlayerId,
    geometry::ObjectId,
    rules::{self, ArcKind, AttackDice, Weapon, WeaponStats, mission},
    squad::OnHit,
    state::{Counter, Phase, Token},
};

use crate::{Decision, Level};

fn legal(state: &GameState, me: PlayerId, action: &Action) -> bool {
    rules::validate_live(state, me, action).is_ok() && rules::check(state, me, action).is_ok()
}

fn priority(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    dice: &AttackDice,
    weapon: WeaponStats,
    level: Level,
) -> f64 {
    let Some(s) = state.ship(target) else {
        return 0.1 * f64::from(dice.attack);
    };
    let defense = crate::campaign::Defense::for_table(state);
    if level == Level::Cadet {
        let simple = 10.0 - f64::from(dice.range)
            + f64::from(matches!(dice.weapon, Weapon::Primary { .. })) * 4.0;
        return simple * defense.map_or(1., |goal| goal.threat(target, s));
    }
    // Concentrate fire on a runner that can still threaten the port.
    // Only public positions, round status and tokens enter this estimate.
    let threat = if state.mission.scenario == mission::Scenario::Yavin
        && s.owner == PlayerId::Host
        && !s.engaged
        && mission::yavin::in_trench(s.pose)
        && s.pose.y >= 0
        && s.pose.y <= mission::yavin::MAX_Y
    {
        if s.token_count(Token::Focus) > 0 {
            1.8
        } else {
            1.35
        }
    } else if let Some(goal) = defense {
        goal.threat(target, s)
    } else {
        1.
    };
    if level == Level::Master && state.phase == Phase::Engagement {
        return threat * volley::priority(state, ship, target, dice, weapon);
    }
    let odds = odds::forecast(state, ship, target, dice, weapon.on_hit);
    let mut score = odds.damage
        + odds.effects
            * match weapon.on_hit {
                OnHit::Ion => 0.35,
                OnHit::Tractor => 0.24,
                OnHit::Jam => 0.14,
                _ => 0.0,
            };
    if matches!(state.mission.scenario, mission::Scenario::Trilogy(_))
        && state.phase == Phase::Engagement
        && odds.kill > 0.
    {
        // Master already compares both awards in its volley forecast.
        let me = s.owner.opponent();
        let [a, b] = actions::awards(state, me, None);
        let [c, d] = actions::awards(state, me, Some(target));
        score += 0.35 * odds.kill * (f64::from(c + b) - f64::from(a + d));
    }
    if level >= Level::Ace {
        let value = s.card.as_ref().map_or(0.0, |c| f64::from(c.points));
        score += odds.kill * (0.6 + 0.10 * value) + odds.half * 0.04 * value;
        // Dokończ rozpoczęty ostrzał i wymuszaj wydawanie żetonów.
        score += 0.1 * odds.damage / odds::health(s).max(1) as f64;
        score -= 0.04 * f64::from(weapon.charge_cost);
    }
    if level >= Level::Expert {
        let deny_attack =
            !s.engaged && rules::initiative(state, ship) > rules::initiative(state, target);
        let carrier = state.mission.towing(target).is_some() || state.mission.knows(target);
        let late = crate::campaign::closing(state, state.player(s.owner.opponent()).score, 6);
        score += odds.kill * (0.8 * f64::from(deny_attack) + 1.3 * f64::from(carrier));
        if late {
            score += odds.kill + odds.half;
        }
        // Przy remisie zostaw namierzenie na przyszłą rundę.
        if state
            .ship(ship)
            .is_some_and(|a| a.token_count(Token::Lock { target }) > 0)
        {
            score -= 0.02;
        }
        if s.counter(Counter::Shields) == 0 && weapon.on_hit == OnHit::Damage {
            score += 0.08 * odds.damage;
        }
        if state.phase == Phase::Engagement && odds.damage > 0.0 && odds.kill < 1.0 {
            // Jeden najlepszy strzał od każdego sojusznika, który jeszcze
            // czeka na swoją kolej. Największa premia, kiedy właśnie nasz
            // strzał może domknąć wspólny ostrzał.
            let support = follow_up(state, ship, target);
            let left = (odds::health(s) as f64 - support).max(0.0);
            let finish = 1.0 - (left - odds.damage).abs().min(1.0);
            score += 0.55 * support.min(1.0) * finish * (1.0 - odds.kill);
        }
    }
    threat * score
}

fn follow_up(state: &GameState, shooter: ObjectId, target: ObjectId) -> f64 {
    let owner = state.ships[&target].owner.opponent();
    let mut support = 0.0;
    for (&id, s) in &state.ships {
        if id == shooter || s.owner != owner || s.engaged {
            continue;
        }
        let mut best = 0.0_f64;
        for (weapon, stats) in rules::weapons(s) {
            if let Ok(Some(dice)) = rules::declare(state, id, target, weapon) {
                best = best.max(odds::forecast(state, id, target, &dice, stats.on_hit).damage);
            }
        }
        support += best;
    }
    support
}

/// Potencjał ostrzału z bieżącej geometrii, również w fazie aktywacji.
/// Dodatkowe ograniczenia kolejki i konkretnej karty sprawdzamy przy deklaracji.
fn shots(state: &GameState, me: PlayerId, ship: ObjectId, level: Level) -> Vec<(f64, Action)> {
    let weapons = if let Some(s) = state.ship(ship) {
        rules::weapons(s)
    } else if state.devices.remote(ship).is_some_and(|d| d.kind.is_team()) {
        vec![(Weapon::default(), WeaponStats::primary(ArcKind::Front, 2))]
    } else {
        return vec![];
    };
    let enemy_ships = state
        .ships
        .iter()
        .filter(|(_, s)| s.owner != me && !rules::destroyed(s))
        .map(|(&id, _)| id);
    let remotes = state
        .devices
        .tokens
        .iter()
        .filter(|d| d.owner != me && d.kind.is_remote())
        .map(|d| d.id);
    let mut options = vec![];
    for target in enemy_ships.chain(remotes) {
        for &(weapon, stats) in &weapons {
            if let Ok(Some(dice)) = rules::declare(state, ship, target, weapon) {
                let score = priority(state, ship, target, &dice, stats, level);
                options.push((
                    score,
                    Action::Engage {
                        ship,
                        target,
                        weapon,
                    },
                ));
            }
        }
    }
    options
}

pub(crate) fn engage(
    state: &GameState,
    me: PlayerId,
    ship: ObjectId,
    level: Level,
) -> Option<Decision> {
    if state.unit_owner(ship) != Some(me) {
        return None;
    }
    if level >= Level::Ace
        && let Some(action) = actions::before_engage(state, me, ship, level)
    {
        return Some(Decision::Play(action));
    }
    let mut options = shots(state, me, ship, level);
    options.sort_by(|a, b| b.0.total_cmp(&a.0));
    options
        .into_iter()
        .map(|(_, action)| action)
        .chain([Action::Pass { ship }])
        .find(|act| legal(state, me, act))
        .map(Decision::Play)
}

/// Przy remisie inicjatywy strzela najpierw statek z najmniejszą
/// elastycznością wyboru celu. Skrzydłowy z kilkoma celami może zmienić
/// zamiar po poznaniu wyniku. Nie pomijamy opcji BeforeEngage ani Pass.
pub(crate) fn engage_order(state: &GameState, me: PlayerId, level: Level) -> Option<Decision> {
    let order = rules::live_queue(state);
    let mut current = order
        .iter()
        .filter(|q| q.current && q.owner == me)
        .peekable();
    let first = current.next()?.ship;
    if current.peek().is_none() {
        return engage(state, me, first, level);
    }
    let mut choices = Vec::new();
    for id in std::iter::once(first).chain(current.map(|q| q.ship)) {
        let mut targets = std::collections::BTreeMap::new();
        for (value, shot) in shots(state, me, id, Level::Ace) {
            if let Action::Engage { target, .. } = shot {
                let best = targets.entry(target).or_insert(0.0_f64);
                *best = best.max(value);
            }
        }
        let mut scores: Vec<_> = targets.into_values().collect();
        scores.sort_by(|a, b| b.total_cmp(a));
        let urgency = scores.first().copied().unwrap_or(-1.) - scores.get(1).copied().unwrap_or(0.);
        choices.push((urgency, id));
    }
    choices.sort_by(|a, b| b.0.total_cmp(&a.0));
    choices
        .into_iter()
        .find_map(|(_, id)| engage(state, me, id, level))
}

#[cfg(test)]
mod tests;
