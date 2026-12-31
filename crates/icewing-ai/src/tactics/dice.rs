use icewing_core::{
    Action, GameState, PlayerId,
    ability::{
        AbilitySpec, AttackFlag, CardSel, Cost, Ev, Limit, Mode, Num, Res, ShipRef, Step, TokenSel,
        TokenType, When, Window,
    },
    rules,
    squad::OnHit,
    state::{Attack, AttackStep, Counter, DieFace, ModSource, RollOutcome, RollSpec, Ship, Token},
};

use super::{legal, odds};
use crate::{Decision, Level};

pub(super) mod master;

pub(super) fn faces(state: &GameState) -> &[DieFace] {
    let Some((id, _)) = rules::dice_target(state) else {
        return &[];
    };
    match state.roll_results.get(&id).map(|r| &r.outcome) {
        Some(RollOutcome::Dice { faces, .. }) => faces,
        _ => &[],
    }
}

fn failures(dice: &[DieFace], rerolled: u16, conversions: usize) -> Vec<u8> {
    let mut blanks = Vec::new();
    let mut eyes = Vec::new();
    let mut kept = 0;
    for (i, face) in dice.iter().enumerate() {
        if rerolled & (1 << i) != 0 {
            kept += usize::from(*face == DieFace::Focus);
        } else if *face == DieFace::Blank {
            blanks.push(i as u8);
        } else if *face == DieFace::Focus {
            eyes.push(i as u8);
        }
    }
    blanks.extend(eyes.into_iter().skip(conversions.saturating_sub(kept)));
    blanks
}

fn lock(
    state: &GameState,
    me: PlayerId,
    a: &Attack,
    ship: &Ship,
    dice: &[DieFace],
) -> Option<Decision> {
    let source = ModSource::Token(Token::Lock { target: a.defender });
    let mut chosen = vec![];
    // Najpierw puste. Karta może narzucić mniejszy limit przerzutu
    // albo zablokować wydanie namierzenia mimo jego obecności na stole.
    for index in failures(dice, a.rerolled[0], odds::conversions(ship)) {
        chosen.push(index);
        if rules::can_modify(state, me, source, &chosen).is_err() {
            chosen.pop();
        }
    }
    let dice = rules::reroll_dice(state, me, source, &chosen).ok()?;
    Some(Decision::Roll(RollSpec::ModReroll { source, dice }))
}

fn modify(state: &GameState, me: PlayerId, a: &Attack, level: Level) -> Option<Decision> {
    let attack = a.step == AttackStep::AttackerModifiesAttack;
    if !attack && (a.step != AttackStep::DefenderModifiesDefense || !rules::outcome(state)?.hit) {
        return None;
    }
    let dice = faces(state);
    let eye = dice.iter().position(|&f| f == DieFace::Focus);
    let blank = dice.iter().position(|&f| f == DieFace::Blank);
    let ship = state.ship(if attack { a.attacker } else { a.defender });
    if attack && level == Level::Master && enough_hits(state, a, dice) {
        return None;
    }
    if attack
        && level >= Level::Pilot
        && let Some(s) = ship
        && let Some(reroll) = lock(state, me, a, s, dice)
    {
        return Some(reroll);
    }
    let change = |source, index: usize| {
        let dice = vec![index as u8];
        rules::can_modify(state, me, source, &dice).ok()?;
        Some(Decision::Play(Action::ModifyDice { source, dice }))
    };
    let evade = ModSource::Token(Token::Evade);
    if !attack && level == Level::Master {
        let result = rules::outcome(state)?;
        let threats = usize::from(result.hits)
            + usize::from(result.crits)
            + usize::from(result.reinforced)
            + result.tokens.map_or(0, |(_, n)| usize::from(n));
        if a.flags.contains(&AttackFlag::CritsProtected)
            && result.hits == 0
            && result.crits > 0
            && result.tokens.is_none()
        {
            return None;
        }
        // Jedno skupienie zamiast uniku i dopiero potem skupienia.
        if threats >= 2
            && dice.iter().filter(|&&d| d == DieFace::Focus).count() >= 2
            && let Some(d) = change(ModSource::Token(Token::Focus), eye?)
        {
            return Some(d);
        }
    }
    if !attack
        && let Some(i) = blank
        && let Some(decision) = change(evade, i)
    {
        return Some(decision);
    }
    if let Some(i) = eye {
        if attack && level >= Level::Expert && odds::save_for_defense(state, a, dice) {
            return None;
        }
        let mut sources = [
            ModSource::Commando,
            ModSource::Token(Token::Focus),
            ModSource::Token(Token::Calculate),
            ModSource::Force,
            evade,
        ];
        if dice.iter().filter(|&&f| f == DieFace::Focus).count() == 1 {
            // Kalkulacja wystarczy. Zachowaj skupienie na kolejny atak.
            sources.swap(1, 2);
            if !attack {
                sources.swap(1, 4);
            }
        }
        if let Some(d) = sources.into_iter().find_map(|source| change(source, i)) {
            return Some(d);
        }
    }
    // Warunek Ancient Knowledge daje punkty co rundę. Oddaj go tylko
    // przy ryzyku utraty nosiciela, kiedy i tak utracilibyśmy warunek.
    let outcome = rules::outcome(state)?;
    if attack
        && level == Level::Master
        && state.round == rules::mission::LAST_ROUND
        && state.mission.knows(a.attacker)
        && super::actions::awards(state, me, None)
            == super::actions::awards(state, me, Some(a.attacker))
    {
        // W ostatniej rundzie nadmiarowa wiedza nie obniży punktacji.
        return change(ModSource::AncientKnowledge, blank.or(eye)?);
    }
    if !attack
        && level >= Level::Ace
        && usize::from(outcome.hits) + usize::from(outcome.crits) >= odds::health(ship?)
    {
        return change(ModSource::AncientKnowledge, blank.or(eye)?);
    }
    None
}

/// Czy nawet wszystkie naturalne uniki i wzmocnienia pozostawiają dość
/// trafień? Nie zużywaj wtedy namierzenia ani skupienia na zwykłej broni.
fn enough_hits(state: &GameState, a: &Attack, dice: &[DieFace]) -> bool {
    let Some((attacker, defender)) = state.ship(a.attacker).zip(state.ship(a.defender)) else {
        return false;
    };
    if !rules::weapon(attacker, a.weapon).is_some_and(|w| w.on_hit == OnHit::Damage)
        || a.flags.contains(&AttackFlag::IonizeCriticalHits)
        || a.flags.contains(&AttackFlag::CancelAllResults)
    {
        return false;
    }
    let hits = dice
        .iter()
        .filter(|f| matches!(f, DieFace::Hit | DieFace::Crit))
        .count();
    hits >= odds::health(defender)
        + usize::from(rules::defense_dice(state))
        + odds::reinforce(defender, attacker)
}

pub(super) fn face_rank(face: DieFace) -> u8 {
    match face {
        DieFace::Blank => 0,
        DieFace::Focus => 1,
        DieFace::Hit | DieFace::Evade => 2,
        DieFace::Crit => 3,
    }
}

/// Biggs przejmuje jedno obrażenie, jeśli ratuje sojusznika albo
/// osłoną chroni jego kadłub. Przy pudle i nieuchronnym zniszczeniu
/// przejmowanie obrażeń nie poprawi wyniku.
fn protect(state: &GameState, a: &Attack, ally: &Ship) -> bool {
    if a.step != AttackStep::DefenderBeforeNeutralize || odds::health(ally) < 2 {
        return false;
    }
    let Some(defender) = state.ship(a.defender) else {
        return false;
    };
    let Some(r) = rules::outcome(state) else {
        return false;
    };
    let damage = usize::from(r.hits) + usize::from(r.crits);
    let life = odds::health(defender);
    if damage == 0 || damage > life || defender.owner != ally.owner {
        return false;
    }
    damage == life
        || (ally.counter(Counter::Shields) > 0
            && usize::from(defender.counter(Counter::Shields)) < damage)
}

/// Tylko proste, korzystne efekty bez dodatkowych wyborów celu. Złożone
/// programy i efekty z kosztami w postaci uszkodzeń nie są domyślnie dobre.
fn useful(
    state: &GameState,
    a: &Attack,
    s: &Ship,
    attack: bool,
    ability: &AbilitySpec,
    level: Level,
) -> bool {
    if ability.mode != Mode::May
        || ability.limit == Limit::Unlimited
        || !ability.targets.is_empty()
        || !matches!(ability.when, When::Window(_))
    {
        return false;
    }
    let [step] = ability.steps.as_slice() else {
        return false;
    };
    let master = level == Level::Master;
    let useful_cost = |c: &Cost| match c {
        Cost::Charge(_) | Cost::Force(_) => true,
        Cost::ChargeOf(CardSel::Weapon, 1) => master && matches!(step, Step::RerollRequired { .. }),
        Cost::Token(TokenSel::Kind(TokenType::Calculate), 1) => {
            master
                && matches!(
                    step,
                    Step::DiceChange {
                        from: DieFace::Focus,
                        to: DieFace::Crit,
                        ..
                    }
                )
        }
        _ => false,
    };
    if !ability.cost.iter().all(useful_cost) {
        return false;
    }
    // Przed rzutem może działać także przeciwnik rzucającego.
    // W oknie modyfikacji czekamy wyłącznie na własną kolej.
    if a.step.defender_acts() == attack
        && !matches!(a.step, AttackStep::RollAttack | AttackStep::RollDefense)
    {
        return false;
    }
    let own = matches!(
        a.step,
        AttackStep::AttackerModifiesAttack | AttackStep::DefenderModifiesDefense
    );
    let dice = faces(state);
    if master && attack && own && !ability.cost.is_empty() && enough_hits(state, a, dice) {
        return false;
    }
    match *step {
        Step::DiceReroll { ref faces, ref max } if own => {
            let picks = failures(dice, a.rerolled[usize::from(!attack)], odds::conversions(s));
            let free = master
                && ability.cost.is_empty()
                && matches!(max, Num::N(n) if *n > 0 && *n as usize >= picks.len());
            if attack
                && picks.len() > 1
                && !free
                && s.token_count(Token::Lock { target: a.defender }) > 0
            {
                return false;
            }
            picks
                .iter()
                .any(|&i| faces.is_empty() || faces.contains(&dice[usize::from(i)]))
        }
        Step::DiceReroll { ref faces, .. } if master && !own && a.step.is_modify() => {
            dice.iter().enumerate().any(|(i, face)| {
                a.rerolled[usize::from(attack)] & (1 << i) == 0
                    && face_rank(*face) >= 2
                    && (faces.is_empty() || faces.contains(face))
            })
        }
        // Po opłaceniu zdolności (np. Elusive) trzeba wykonać przerzut.
        // Nie poświęcaj trafienia ani oka, które można zmienić żetonem.
        Step::RerollRequired { min, max } if own => {
            let picks = failures(dice, a.rerolled[usize::from(!attack)], odds::conversions(s));
            picks.len() >= usize::from(min)
                && (!attack
                    || picks.len() <= usize::from(max)
                    || s.token_count(Token::Lock { target: a.defender }) == 0)
        }
        Step::RerollRequired { min, .. }
            if master && attack && a.step == AttackStep::AttackerModifiesDefense =>
        {
            dice.iter()
                .enumerate()
                .filter(|(i, face)| **face == DieFace::Evade && a.rerolled[1] & (1 << i) == 0)
                .count()
                >= usize::from(min)
        }
        Step::AddAttackDieUpTo(limit) if master && attack => rules::attack_dice(state) < limit,
        Step::DiceChangeAny(to) if own => dice.iter().any(|from| face_rank(to) > face_rank(*from)),
        Step::DiceChange { from, to, .. } | Step::DiceChangeFirst { from, to } => {
            dice.contains(&from)
                && if own {
                    face_rank(to) > face_rank(from)
                } else {
                    face_rank(to) < face_rank(from)
                }
        }
        Step::DiceCancel {
            face: DieFace::Evade,
            ..
        } if attack => a
            .result
            .is_some_and(|r| r.evades > 0 && r.evades <= r.hits + r.crits),
        Step::DiceAdd(DieFace::Focus) if master && own => {
            let force_cost: usize = ability
                .cost
                .iter()
                .map(|c| match c {
                    Cost::Force(n) => usize::from(*n),
                    _ => 0,
                })
                .sum();
            let eyes = dice.iter().filter(|&&f| f == DieFace::Focus).count();
            odds::conversions(s) > force_cost + eyes
        }
        Step::DiceAdd(face) => own && face_rank(face) >= 2,
        Step::AttackDiceMod(Num::N(delta)) => {
            if attack {
                delta > 0
            } else {
                delta < 0
            }
        }
        Step::DefenseDiceMod(Num::N(delta)) => {
            if attack {
                delta < 0
            } else {
                delta > 0
            }
        }
        Step::AttackFlag(AttackFlag::CritsProtected | AttackFlag::NoDefenseMods) => attack,
        Step::AttackFlag(AttackFlag::CritsFirst | AttackFlag::NoAttackMods) => !attack,
        _ => false,
    }
}

fn card(state: &GameState, me: PlayerId, a: &Attack, level: Level) -> Option<Decision> {
    if a.step == AttackStep::DefenderModifiesDefense && !rules::outcome(state)?.hit {
        return None;
    }
    let attack = state.unit_owner(a.attacker) == Some(me);
    let active = if attack { a.attacker } else { a.defender };
    let actor = state.ship(active).filter(|s| s.owner == me);
    let mut ranked = vec![];
    for (&ship, s) in state.ships.iter().filter(|(_, s)| s.owner == me) {
        let Some(data) = &s.card else {
            continue;
        };
        for card in rules::ability::slots(s) {
            let Some(program) = rules::ability::program(state, s, card) else {
                continue;
            };
            for (i, spec) in program.abilities.iter().enumerate() {
                // Dorzut po obejrzeniu wyników służy graczowi do poprawienia
                // przeoczenia. Bot podejmuje decyzję w zwykłym oknie karty.
                if a.step.is_modify()
                    && matches!(
                        spec.when,
                        When::Window(Window::BeforeAttackRoll | Window::BeforeDefenseRoll)
                    )
                {
                    continue;
                }
                let action = Action::UseCardAbility {
                    ship,
                    card,
                    ability: i as u8,
                };
                if level == Level::Master
                    && let Some(actor) = actor
                    && let Some(value) = master::priority(state, a, actor, attack, spec, &action)
                {
                    if value > 0 {
                        ranked.push((value, action));
                    }
                    continue;
                }
                // Po deklaracji (np. Luke) zasób może odzyskać również
                // obrońca, zanim nadejdzie jego pierwsze okno modyfikacji.
                let recover = spec.mode == Mode::May
                    && spec.limit != Limit::Unlimited
                    && spec.cost.is_empty()
                    && spec.targets.is_empty()
                    && matches!(spec.when, When::Event(Ev::AttackDeclared, _))
                    && matches!(
                        spec.steps.as_slice(),
                        [Step::Recover(ShipRef::This, Res::Force, _)]
                    )
                    && s.counter(Counter::Force) < data.force;
                // Efekt sojusznika (np. Howlrunner) działa na kościach
                // walczącego statku. To jego żetony wyznaczają przerzut.
                let cover = ship != a.defender
                    && spec.mode == Mode::May
                    && spec.limit != Limit::Unlimited
                    && spec.cost.is_empty()
                    && spec.targets.is_empty()
                    && matches!(spec.steps.as_slice(), [Step::SufferToCancel(ShipRef::This)])
                    && protect(state, a, s);
                if recover
                    || cover
                    || actor.is_some_and(|owner| useful(state, a, owner, attack, spec, level))
                {
                    if level == Level::Master {
                        ranked.push((if spec.cost.is_empty() { 50 } else { 35 }, action));
                    } else if legal(state, me, &action) {
                        return Some(Decision::Play(action));
                    }
                }
            }
        }
    }
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    ranked
        .into_iter()
        .map(|(_, action)| action)
        .find(|act| legal(state, me, act))
        .map(Decision::Play)
}

pub(crate) fn combat(state: &GameState, me: PlayerId, level: Level) -> Option<Decision> {
    let a = state.attack.as_ref()?;
    if !state.rolls.is_empty() || rules::ability::blocks_attack(state).is_some() {
        return None;
    }
    if level >= Level::Ace
        && let Some(d) = card(state, me, a, level)
    {
        return Some(d);
    }
    if rules::step_player(state) != Some(me) {
        return None;
    }
    if a.step.is_modify()
        && let Some(d) = modify(state, me, a, level)
    {
        return Some(d);
    }
    if level == Level::Master
        && let Some(d) = master::failsafe(state, me, a)
    {
        return Some(d);
    }
    match a.step {
        AttackStep::RollAttack | AttackStep::ExtraAttack(_) if rules::attack_dice(state) > 0 => {
            Some(Decision::Roll(RollSpec::Attack {
                count: rules::attack_dice(state),
            }))
        }
        AttackStep::RollDefense | AttackStep::ExtraDefense(_) if rules::defense_dice(state) > 0 => {
            Some(Decision::Roll(RollSpec::Defense {
                count: rules::defense_dice(state),
            }))
        }
        AttackStep::DefenderAfterNeutralize => {
            let r = rules::outcome(state)?;
            Some(Decision::Roll(RollSpec::Damage {
                ship: a.defender,
                hits: r.hits,
                crits: r.crits,
            }))
        }
        AttackStep::Damage => None,
        _ => Some(Decision::Play(Action::EndDiceStep)),
    }
}
