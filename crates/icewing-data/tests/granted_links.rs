//! Zdolności tego samego manewru, akcje łączone i zwykły krok akcji.
use icewing_core::action::{Action, ShipAction};
use icewing_core::fair::Secrets;
use icewing_core::geometry::{ActionMove, Bearing, Maneuver, Pose};
use icewing_core::log::{execute, replay};
use icewing_core::rules::{self, TurretFacing};
use icewing_core::signal::CardSlot;
use icewing_core::squad::Difficulty::{self, Red, White};
use icewing_core::state::{Counter, GameId, GameState, Phase, PlayerId, Token};
use icewing_data::{PackData, squad::import};

const GAME: GameId = GameId([95; 16]);

fn live(st: &mut GameState, owner: PlayerId, action: Action) {
    let before = st.clone();
    rules::validate_live(st, owner, &action).unwrap();
    let (entry, _) = execute(st, owner, action).unwrap();
    st.validate().unwrap();
    assert_eq!(replay(before, &[entry]).unwrap(), *st);
}

fn fly(data: &PackData, id: &str, owner: PlayerId) -> GameState {
    let p = data.pilot(id).unwrap();
    let input = serde_json::json!({
        "faction": p.faction,
        "obstacles": ["coreasteroid0","coreasteroid1","coreasteroid2"],
        "pilots": [{"id": id, "ship": p.ship, "upgrades": {"modification": ["afterburners"]}}]
    });
    let (_, resolved) = import(&input.to_string(), data, None).unwrap();
    assert!(
        resolved
            .warnings
            .iter()
            .all(|w| w.starts_with("XWA Standard requires")),
        "{id}: {:?}",
        resolved.warnings
    );
    let mut st = GameState::new(GAME);
    live(
        &mut st,
        owner,
        Action::SpawnSquad {
            player: owner,
            squad: resolved.squad,
        },
    );
    st.ships.get_mut(&1).unwrap().pose = Pose::new(0, -200_000, 0);
    let mut secrets = Secrets::new(GAME);
    let maneuver = Maneuver::straight(3);
    st.phase = Phase::Planning;
    live(&mut st, owner, secrets.commit_dial(1, maneuver, [42; 32]));
    st.phase = Phase::Activation;
    let reveal = secrets.reveal_dial(&st, 1).unwrap();
    live(&mut st, owner, reveal);
    live(
        &mut st,
        owner,
        Action::ExecuteManeuver { ship: 1, maneuver },
    );
    st
}

fn perform(
    st: &mut GameState,
    owner: PlayerId,
    action: ShipAction,
    difficulty: Difficulty,
    linked: bool,
) {
    let actions = rules::available_actions(st, 1);
    assert!(
        actions
            .iter()
            .any(|e| e.kind.action_kind() == Some(action.kind())
                && e.color == difficulty
                && e.linked == linked),
        "{action:?} {difficulty:?} {linked} in {actions:?}"
    );
    live(
        st,
        owner,
        Action::PerformAction {
            ship: 1,
            action,
            difficulty,
        },
    );
}

fn click(card: CardSlot) -> Action {
    Action::UseCardAbility {
        ship: 1,
        card,
        ability: 0,
    }
}

fn boost(st: &mut GameState, owner: PlayerId) {
    live(st, owner, click(CardSlot::Upgrade(0)));
    perform(
        st,
        owner,
        ShipAction::Reposition(ActionMove::Boost {
            bearing: Bearing::Straight,
            direction: None,
            speed: 1,
        }),
        White,
        false,
    );
    assert_eq!(st.ships[&1].counter(Counter::UpgradeCharges(0)), 1);
    assert_eq!(rules::action_required(st), Some(1));
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn afterburners_with_full_throttle_and_linked_actions() {
    let data = PackData::load(&std::path::PathBuf::from(
        std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap(),
    ))
    .unwrap();
    for owner in PlayerId::ALL {
        for id in ["ricolie", "rexlerbrath"] {
            for boost_first in [true, false] {
                let mut st = fly(&data, id, owner);
                if boost_first {
                    boost(&mut st, owner);
                }
                live(&mut st, owner, click(CardSlot::ShipAbility));
                perform(&mut st, owner, ShipAction::Evade, White, false);
                if !boost_first {
                    boost(&mut st, owner);
                }
                assert_eq!(rules::action_required(&st), Some(1));
                for slot in [CardSlot::ShipAbility, CardSlot::Upgrade(0)] {
                    let before = st.clone();
                    assert!(execute(&mut st, owner, click(slot)).is_err());
                    assert_eq!(st, before);
                }
                perform(&mut st, owner, ShipAction::Focus, White, false);
                assert_eq!(rules::action_required(&st), None);
                assert_eq!(st.ships[&1].token_count(Token::Evade), 1);
                assert_eq!(st.ships[&1].token_count(Token::Focus), 1);
            }
        }
        let mut st = fly(&data, "709thlegionace", owner);
        boost(&mut st, owner);
        let turn = ShipAction::RotateArc(st.ships[&1].turret.opposite());
        let before = st.clone();
        perform(&mut st, owner, turn, White, true);
        assert_eq!(rules::action_required(&st), Some(1));
        live(&mut st, owner, Action::Undo);
        assert_eq!(st.abilities, before.abilities);
        assert_eq!(st.activation, before.activation);
        assert_eq!(st.ships, before.ships);
        perform(&mut st, owner, turn, White, true);
        perform(&mut st, owner, ShipAction::Focus, White, false);
        assert_eq!(rules::action_required(&st), None);
        assert!(matches!(
            st.ships[&1].turret,
            TurretFacing::Rear | TurretFacing::Front
        ));

        let mut st = fly(&data, "baronoftheempire", owner);
        boost(&mut st, owner);
        perform(&mut st, owner, ShipAction::Focus, Red, true);
        assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
        assert_eq!(rules::action_required(&st), Some(1));
        assert!(rules::available_actions(&st, 1).is_empty());
        live(&mut st, owner, Action::SkipAction { ship: 1 });
    }
}
