//! The same row wording is used for both players, the journal and resync offers.
use crate::text::{self as t, PlayerNames};
use icewing_core::{
    GameState,
    geometry::{Move, Pose},
    manual::ManualOp,
    signal::CardSlot,
    state::Counter,
};

fn position(pose: Pose) -> String {
    let mm = |v: i32| f64::from(v) / 1000.;
    format!(
        "({:.3}, {:.3}) mm · {:.3}°",
        mm(pose.x),
        mm(pose.y),
        mm(pose.heading)
    )
}

pub fn describe(names: &PlayerNames, st: &GameState, op: ManualOp) -> String {
    use ManualOp::*;
    let label = |id| t::ship_label(st, id);
    let flag = |value| if value { "yes" } else { "no" };
    let upgrade = |id, slot| {
        format!(
            "{} · upgrade {} ({})",
            label(id),
            usize::from(slot) + 1,
            t::card_name(st, id, CardSlot::Upgrade(slot))
        )
    };
    match op {
        ChangeToken { ship, token, delta } => format!(
            "{} · {delta:+} {}",
            label(ship),
            t::token_label(names, st, &token)
        ),
        SetCounter {
            ship,
            counter,
            value,
        } => {
            let item = match counter {
                Counter::UpgradeCharges(i) => upgrade(ship, i),
                _ => label(ship),
            };
            format!("{item} · {} → {value}", t::counter_name(counter))
        }
        MoveByTemplate { ship, movement } => {
            let description = match movement {
                Move::Maneuver(m) => t::maneuver_name(&m),
                Move::Action(a) => t::action_move(&a),
            };
            format!("{} · Move {description}", label(ship))
        }
        SetPose { ship, pose } => format!("{} · Place at {}", label(ship), position(pose)),
        AdvancePhase => "Next phase · no automatic effects".into(),
        RotateTurret { ship, facing } => format!("{} · Rotate turret to {facing:?}", label(ship)),
        FlipCard { ship, card } => format!("{} · Flip", upgrade(ship, card)),
        SetActivated { ship, value } => format!("{} · Activated · {}", label(ship), flag(value)),
        SetEngaged { ship, value } => format!("{} · Engaged · {}", label(ship), flag(value)),
        SetAction { ship, kind, value } => format!(
            "{} · {} performed · {}",
            label(ship),
            t::action_kind(kind),
            flag(value)
        ),
        SetActionStep { ship, open } => format!(
            "{} · {} action step",
            label(ship),
            if open { "Open" } else { "Close" }
        ),
        SetHalfPoints { ship, value } => format!("{} · Half points · {}", label(ship), flag(value)),
        SetFirstPlayer { player } => format!("First player → {}", names.get(player)),
        SetObjectives { player, points } => {
            format!("{} · Objective points → {points}", names.get(player))
        }
        AddDamage { ship, card } => format!(
            "{} · Deal damage · {}{}",
            label(ship),
            if card.faceup { "faceup " } else { "facedown " },
            card.kind.map_or("", |k| k.title())
        ),
        RemoveDamage { ship, card } => format!(
            "{} · Remove damage card {}",
            label(ship),
            usize::from(card) + 1
        ),
        SetCardToken {
            ship,
            card,
            token,
            value,
        } => format!(
            "{} · {} · {} → {value}",
            label(ship),
            t::card_name(st, ship, card),
            t::token_label(names, st, &token)
        ),
        StartAttack {
            ship,
            target,
            weapon,
        } => format!(
            "{} · Attack {} with {}",
            label(ship),
            label(target),
            t::weapon_label(st, ship, weapon)
        ),
        SetAttackStep { step } => format!("Attack → {step:?}"),
        ClearAttack => "End the attack".into(),
        SetDieFace { roll, die, face } => format!(
            "Roll #{roll} · Die {} → {}",
            usize::from(die) + 1,
            t::face(face)
        ),
        AddDie { roll, face } => format!("Roll #{roll} · Add {}", t::face(face)),
        RemoveDie { roll, die } => format!("Roll #{roll} · Remove die {}", usize::from(die) + 1),
        SetObstaclePose { id, pose } => format!("Obstacle #{id} · Place at {}", position(pose)),
        SetDevicePose { id, pose } => format!("Device #{id} · Place at {}", position(pose)),
        AddDevice {
            id,
            ship,
            kind,
            pose,
        } => format!(
            "{} · Add #{} {} at {}",
            label(ship),
            id,
            kind.name(),
            position(pose)
        ),
        RemoveDevice { id } => format!("Remove device #{id}"),
        SetDeviceFuses { id, value } => format!("Device #{id} · Fuses → {value}"),
        SetAbilityUsed {
            ship,
            card,
            ability,
            value,
        } => format!(
            "{} · {} · Ability {} used · {}",
            label(ship),
            t::card_name(st, ship, card),
            usize::from(ability) + 1,
            flag(value)
        ),
        SetObjectivePose { index, pose } => {
            format!("Objective #{index} · Place at {}", position(pose))
        }
        SkipPending { ship } => format!("{} · Skip pending effect", label(ship)),
        SkipAbility { ship } => format!("{} · Skip ability decision", label(ship)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{GameId, geometry::parse_code, state::Token};

    #[test]
    fn exact_maneuver_has_no_destination_but_public_placement_does() {
        let state = GameState::new(GameId([7; 16]));
        let row = |op| describe(&PlayerNames::default(), &state, op);
        let movement = parse_code("s1").unwrap();
        let text = row(ManualOp::MoveByTemplate { ship: 42, movement });
        assert!(text.contains("#42") && text.contains("straight") && !text.contains("mm"));
        assert!(
            row(ManualOp::SetPose {
                ship: 42,
                pose: Pose::new(-1001, 500, 15120)
            })
            .contains("(-1.001, 0.500) mm · 15.120°")
        );
        assert!(
            row(ManualOp::ChangeToken {
                ship: 42,
                token: Token::Focus,
                delta: 1
            })
            .contains("+1 focus")
        );
    }
}
