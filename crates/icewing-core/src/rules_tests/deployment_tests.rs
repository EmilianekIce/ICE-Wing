//! Rozstawienie załogi Boba Fett na koniec Setup (XWA, RR DEPLOYMENT).
use super::*;
use rules::{deployment, mission::Scenario};

fn crew(initiative: u8) -> ShipCard {
    let mut ship = card(initiative);
    let mut crew = upgrade("bobafett", 0, 0, false);
    crew.slot = "Crew".into();
    ship.upgrades.push(crew);
    ship
}

fn setup(enemy: ShipCard) -> G {
    let mut g = G::new();
    g.squad_of(HOST, vec![crew(1)]);
    g.squad_of(GUEST, vec![enemy]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200_000, 0, 0));
    g
}

fn at(object: ObjectId, x: i32, y: i32) -> Action {
    Action::SetPose {
        object,
        pose: Pose::new(x, y, 0),
    }
}

fn test_enemy(x: i32, y: i32) -> Action {
    Action::SpawnTestShip {
        owner: GUEST,
        size: BaseSize::Small,
        pose: Pose::new(x, y, 0),
        name: "Test".into(),
    }
}

fn verify(g: &G) {
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    let save = SaveFile::new(restored, Vec::new());
    assert_eq!(
        SaveFile::from_bytes(&save.to_bytes())
            .unwrap()
            .checked_restore()
            .unwrap(),
        g.s
    );
}

#[test]
fn xwa_boba_crew_waits_until_all_normal_ships_and_measures_from_tiles() {
    let mut enemy = card(6);
    enemy.pilot.xws = "bobafett".into();
    let mut gunner = upgrade("bobafett-gunner", 0, 0, false);
    gunner.slot = "Gunner".into();
    enemy.upgrades.push(gunner);
    let mut g = setup(enemy);
    assert!(deployment::reserve(&g.s.ships[&1]));
    assert!(!deployment::reserve(&g.s.ships[&2]));
    assert!(deployment::current(&g.s, 2));
    assert!(!deployment::current(&g.s, 1));
    let gas = at(1, -200_000, 37_200);
    assert_eq!(g.rule(HOST, gas.clone()), RuleError::DeployTurn);
    assert_eq!(
        g.rule(GUEST, at(2, -200_000, 0)),
        RuleError::ObstacleOverlap
    );
    g.ok(GUEST, at(2, -200_000, 377_200));
    assert!(deployment::current(&g.s, 1));
    assert_eq!(g.rule(GUEST, gas.clone()), RuleError::DeployOwner);
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::DeployTurn);
    assert_eq!(
        g.rule(HOST, at(1, 0, -400_000)),
        RuleError::DeployReserveObstacle
    );
    // Odległość od przeciwnika dokładnie 300 mm jest za mała.
    assert_eq!(g.rule(HOST, gas.clone()), RuleError::DeployReserveEnemy);
    g.ok(GUEST, at(2, -200_000, 377_201));
    g.ok(HOST, gas.clone());
    assert!(g.s.ships[&1].tokens.is_empty());
    assert!(g.s.ships[&1].damage.is_empty());
    assert_eq!(
        g.rule(GUEST, at(2, -200_000, 377_200)),
        RuleError::DeployReserveEnemy
    );
    assert_eq!(
        g.rule(GUEST, test_enemy(0, 90_000)),
        RuleError::DeployReserveEnemy
    );
    // Cofnięcie zmiany położenia wroga byłoby sprzeczne z nową pozycją rezerwy.
    assert!(!g.undo(GUEST));
    verify(&g);
    let mut bad = g.s.clone();
    bad.deployed.swap(0, 1);
    assert!(bad.validate().is_err());
    let mut bad = g.s.clone();
    bad.ships.get_mut(&1).unwrap().pose = Pose::default();
    assert!(bad.validate().is_err());
    assert!(g.undo(HOST));
    assert!(deployment::current(&g.s, 1));
    g.ok(HOST, gas);
    g.ok(GUEST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::Planning);
    assert!(!g.undo(HOST));
    verify(&g);
}

#[test]
fn xwa_boba_crew_may_touch_gas_and_earlier_obstacles_remain_locked() {
    let mut g = setup(card(3));
    g.ok(GUEST, at(2, 0, 400_000));
    // Najbardziej lewy wierzchołek obrysu gazu GasCloud2.
    assert_eq!(
        g.rule(HOST, at(1, -245_012, -4_141)),
        RuleError::DeployReserveObstacle
    );
    g.ok(HOST, at(1, -245_011, -4_141));
    let token = &g.s.obstacles.tokens[0];
    let actor = token.placer().unwrap();
    let edit = Action::PlaceObstacle {
        id: token.id,
        pose: Pose::new(0, -195_000, 0),
    };
    assert_eq!(g.rule(actor, edit.clone()), RuleError::ObstacleTurn);
    g.ok(HOST, at(1, 200_000, -190_000));
    assert_eq!(g.rule(actor, edit), RuleError::ObstacleTurn);
    verify(&g);
}

#[test]
fn xwa_two_boba_crews_use_setup_player_order_and_exclude_unplaced_ships() {
    let mut g = setup(crew(6));
    let first = g.s.first_player.unwrap();
    let (a, b) = if first == HOST { (1, 2) } else { (2, 1) };
    assert!(deployment::current(&g.s, a));
    assert_eq!(
        g.rule(first.opponent(), at(b, 200_000, 0)),
        RuleError::DeployTurn
    );
    g.ok(first, at(a, -200_000, 0));
    assert_eq!(
        g.rule(first.opponent(), at(b, -200_000, -190_000)),
        RuleError::DeployReserveEnemy
    );
    g.ok(first.opponent(), at(b, 200_000, 0));
    assert!(!g.undo(first));
    assert!(g.undo(first.opponent()));
    assert!(deployment::current(&g.s, b));
    verify(&g);
}

#[test]
fn xwa_boba_crew_falls_back_to_own_zone_if_all_obstacles_are_covered() {
    let mut g = setup(card(3));
    g.ok(GUEST, at(2, 0, 400_000));
    g.ok(GUEST, test_enemy(0, 100_000));
    let zone = at(1, 0, -400_000);
    assert_eq!(g.rule(HOST, zone.clone()), RuleError::DeployReserveObstacle);
    g.ok(GUEST, test_enemy(0, -100_000));
    assert_eq!(
        g.rule(HOST, at(1, 0, -370_000)),
        RuleError::DeployReserveObstacle
    );
    g.ok(HOST, zone);
    assert_eq!(
        g.rule(GUEST, at(4, 420_000, -100_000)),
        RuleError::DeployReserveObstacle
    );
    assert!(!g.undo(GUEST));
    g.ok(HOST, Action::NextPhase);
    verify(&g);
}

#[test]
fn user_no_obstacles_keeps_training_free_for_boba_crew() {
    let mut g = G::new();
    g.squad_of(HOST, vec![crew(3)]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.ok(HOST, at(1, -170_000, 52_000));
    assert!(!deployment::active(&g.s));
    assert!(g.s.deployed.is_empty());
    verify(&g);
}

#[test]
fn xwa_boba_crew_two_enemy_ranges_cover_different_halves_of_one_cloud() {
    let mut g = setup(card(3));
    g.ok(GUEST, at(2, 200_000, 400_000));
    g.ok(GUEST, test_enemy(315_000, 0));
    g.ok(GUEST, test_enemy(-200_000, -310_000));
    g.ok(GUEST, test_enemy(-200_000, 400_000));
    let zone = at(1, 0, -400_000);
    assert_eq!(g.rule(HOST, zone.clone()), RuleError::DeployReserveObstacle);
    // Między dwoma R3 zostaje 20 mm. Część przeszkody jest odkryta,
    // ale żaden obrót płytki o boku 40 mm nie pozwala jej tam ustawić.
    g.ok(GUEST, at(5, -200_000, 350_000));
    g.ok(HOST, zone.clone());
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    g.ok(GUEST, at(5, -200_000, 310_000));
    g.ok(HOST, zone);
    assert!(!g.undo(GUEST));
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    assert_eq!(
        g.rule(HOST, at(1, 0, -400_000)),
        RuleError::DeployReserveObstacle
    );
    verify(&g);
}

#[test]
fn xwa_boba_crew_friendly_base_blocks_the_last_cloud_and_must_stay_there() {
    // Dwa statki z taką samą regułą rezerwy symulują przyjazny statek
    // już rozstawiony na przeszkodzie. Zwykła eskadra nie powtarza Boba Fetta.
    let mut g = G::new();
    let mut ally = crew(2);
    ally.size = BaseSize::Large;
    g.squad_of(HOST, vec![crew(1), ally]);
    g.squad_of(GUEST, vec![card(3)]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200_000, 0, 0));
    g.ok(GUEST, at(3, -200_000, 400_000));
    g.ok(GUEST, test_enemy(315_000, 0));
    g.ok(GUEST, test_enemy(-200_000, -400_000));
    let zone = at(1, 0, -400_000);
    assert_eq!(g.rule(HOST, zone.clone()), RuleError::DeployReserveObstacle);
    g.ok(HOST, at(2, -200_000, 0));
    g.ok(HOST, zone);
    assert_eq!(
        g.rule(HOST, at(2, -160_000, 0)),
        RuleError::DeployReserveObstacle
    );
    g.ok(HOST, Action::NextPhase);
    verify(&g);
}

#[test]
fn xwa_han_setup_measures_only_earlier_enemies_and_checks_the_whole_base() {
    let mut g = G::new();
    let mut han = card(6);
    han.size = BaseSize::Large;
    han.pilot.xws = "hansolo-scavengedyt1300".into();
    g.squad_of(HOST, vec![han]);
    g.squad(GUEST, &[2]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200000, 0, 0));
    g.ok(GUEST, at(2, 0, 400000));
    assert_eq!(g.rule(HOST, at(1, 0, 40000)), RuleError::DeployReserveEnemy);
    assert_eq!(g.rule(HOST, at(1, 420000, 0)), RuleError::DeployEdge);
    g.ok(HOST, at(1, 0, 39999));
    g.err(GUEST, at(2, 0, 399999));
    g.next();
    verify(&g);
}

#[test]
fn xwa_dormitz_setup_checks_size_distance_and_later_edits() {
    let mut g = G::new();
    let mut dormitz = card(2);
    dormitz.pilot.xws = "lieutenantdormitz".into();
    dormitz.size = BaseSize::Large;
    let mut medium = card(4);
    medium.size = BaseSize::Medium;
    g.squad_of(HOST, vec![dormitz, card(3), medium]);
    g.squad(GUEST, &[5]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200000, 0, 0));
    g.ok(HOST, at(1, 0, -410000));
    g.err(HOST, at(2, 0, -149999));
    g.ok(HOST, at(2, 0, -150000));
    g.err(HOST, at(1, 0, -410001));
    g.err(HOST, at(3, 0, -240000));
    g.ok(HOST, at(3, 120000, -400000));
    g.ok(GUEST, at(4, 0, 400000));
    g.next();
    verify(&g);
}

#[test]
fn xwa_beckett_relocates_opponents_obstacle_and_preserves_original_owner_on_undo() {
    let mut g = G::new();
    let mut ship = card(2);
    let mut crew = upgrade("tobiasbeckett", 0, 0, false);
    crew.program = ron::from_str(
        r#"(abilities:[(label:"Move",when:Setup,cond:AfterForces,limit:PerGame,
        steps:[Timed(hook:RelocateObstacle,who:This,value:1,until:EndOfPhase)])])"#,
    )
    .unwrap();
    ship.upgrades.push(crew);
    g.squad_of(HOST, vec![ship]);
    g.squad(GUEST, &[5]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    let id = g.setup_obstacles("gascloud2", Pose::new(-200000, 0, 0)) + 1;
    let click = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Upgrade(0),
        ability: 0,
    };
    g.err(HOST, click.clone());
    g.ok(HOST, at(1, 0, -400000));
    g.ok(GUEST, at(2, 0, 400000));
    let place = |y| Action::PlaceObstacle {
        id,
        pose: Pose::new(0, y, 0),
    };
    assert_eq!(g.s.obstacles.token(id).unwrap().placer(), Some(GUEST));
    g.err(HOST, place(-120000));
    g.ok(HOST, click.clone());
    g.err(HOST, place(-195000));
    let before = norm(&g.s);
    g.ok(
        HOST,
        Action::PlaceObstacleFlipped {
            id,
            pose: Pose::new(0, -120000, 0),
        },
    );
    let token = g.s.obstacles.token(id).unwrap();
    assert!(token.flipped());
    assert_eq!(token.placer(), Some(GUEST));
    assert!(g.undo(HOST));
    assert_eq!(before, norm(&g.s));
    g.ok(HOST, place(-120000));
    g.err(HOST, place(-140000));
    g.err(GUEST, place(-140000));
    g.err(HOST, click);
    assert!(g.undo(HOST));
    assert_eq!(before, norm(&g.s));
    g.ok(HOST, place(-130000));
    g.next();
    verify(&g);
}
