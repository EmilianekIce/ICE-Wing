//! Korekta niezależna od legalności deklaracji. Nie wykonuje rzutu ani
//! przerzutu i nie wydaje za graczy żetonów, ładunków ani Mocy.

use super::*;
use crate::rules::{AttackDice, Sector};
use crate::state::RollOutcome;

pub(super) fn start(
    st: &mut GameState,
    ship: ObjectId,
    target: ObjectId,
    weapon: Weapon,
) -> Result<(), Problem> {
    if st.attack.is_some() || ship == target || st.abilities.busy() || st.phase == Phase::Setup {
        return Err(Problem::Attack);
    }
    let attacker = st.ship(ship).ok_or(Problem::Ship)?;
    let defender = st.ship(target).ok_or(Problem::Ship)?;
    let stats = rules::weapon(attacker, weapon).ok_or(Problem::Card)?;
    let from = (attacker.pose, attacker.size);
    let to = (defender.pose, defender.size);
    let obstacles = rules::obstacles(st);
    let mut shot = rules::measure(from, to, &stats.arc.sectors(attacker.turret), &obstacles);
    if !shot.in_arc {
        shot = rules::measure(from, to, &[Sector::Full], &obstacles);
    }
    let dice = AttackDice {
        weapon,
        arc: stats.arc,
        range: shot.range.unwrap_or(rules::MAX_RANGE + 1),
        attack: 0,
        defense: 0,
        bullseye: rules::measure(from, to, &[Sector::Bullseye], &[]).in_arc,
        obstructed_by: shot.obstructed_by,
        notes: Vec::new(),
    };
    st.attack = Some(rules::combat::declared_attack(
        st, ship, target, &dice, false,
    ));
    if rules::attack_dice(st) == 0 {
        set_step(st, AttackStep::DefenderModifiesAttack)?;
    }
    Ok(())
}

pub(super) fn clear(st: &mut GameState) -> Result<(), Problem> {
    if st.attack.is_none() || st.abilities.damage_review.is_some() || st.abilities.busy() {
        return Err(Problem::Attack);
    }
    st.attack = None;
    rules::ability::moments::close(st);
    st.abilities
        .timed
        .retain(|t| t.until != crate::ability::Until::EndOfAttack);
    let after_attack = rules::ability::moments::after_attack();
    st.abilities.delayed.retain(|d| d.at != after_attack);
    Ok(())
}

pub(super) fn set_step(st: &mut GameState, step: AttackStep) -> Result<(), Problem> {
    use AttackStep::*;
    let mut a = st.attack.clone().ok_or(Problem::Attack)?;
    if st.abilities.damage_review.is_some()
        || st.abilities.busy()
        || a.step == Damage
        || matches!(step, Damage | ExtraAttack(_) | ExtraDefense(_))
        || (step == RollAttack && (a.attack_roll.is_some() || rules::attack_dice(st) == 0))
        || (step == RollDefense && rules::defense_dice(st) == 0)
        || (a.defense_roll.is_some()
            && matches!(
                step,
                RollAttack | DefenderModifiesAttack | AttackerModifiesAttack | RollDefense
            ))
    {
        return Err(Problem::Attack);
    }
    if a.step != step {
        rules::ability::moments::close(st);
        if step.unpaired() {
            if !a.step.unpaired() {
                a.result = Some(rules::combat::rolled_results(st, &a));
            }
        } else if step.after_neutralize() {
            if !a.step.after_neutralize() {
                a.result = Some(rules::combat::neutralize(st, &a));
            }
        } else {
            a.result = None;
        }
        a.step = step;
        a.spent_focus_results = 0;
        st.attack = Some(a);
    }
    Ok(())
}

/// Indeksy odnoszą się do kości pozostałych po wykonaniu poprzednich wierszy.
/// Usunięcie kości przesuwa maskę przerzutów pozostałych kości.
pub(super) fn dice(
    st: &mut GameState,
    roll: RollId,
    die: Option<u8>,
    face: Option<DieFace>,
) -> Result<(), Problem> {
    let a = st.attack.as_mut().ok_or(Problem::Attack)?;
    let side = [a.attack_roll, a.defense_roll]
        .iter()
        .position(|&id| id == Some(roll))
        .ok_or(Problem::Dice)?;
    if a.result.is_some() || st.abilities.damage_review.is_some() {
        return Err(Problem::Attack);
    }
    let RollOutcome::Dice { color, faces } =
        &mut st.roll_results.get_mut(&roll).ok_or(Problem::Dice)?.outcome
    else {
        return Err(Problem::Dice);
    };
    if face.is_some_and(|f| !color.has_face(f))
        || die.is_some_and(|i| usize::from(i) >= faces.len())
    {
        return Err(Problem::Dice);
    }
    match (die, face) {
        (Some(i), Some(f)) => faces[usize::from(i)] = f,
        (Some(i), None) => {
            faces.remove(usize::from(i));
            a.rerolled[side] = rules::combat::drop_bit(a.rerolled[side], usize::from(i));
        }
        (None, Some(f)) if faces.len() < usize::from(crate::action::MAX_DICE) => faces.push(f),
        _ => return Err(Problem::Dice),
    }
    a.mods = a.mods.wrapping_add(1);
    Ok(())
}
