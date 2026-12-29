//! RR DOCK / RESERVE. Próby z logiem obu graczy, również na granicy rzutu.
use super::*;

const DOCK: Action = Action::Dock {
    ship: 2,
    carrier: 1,
};
fn deploy(rear: bool, speed: u8) -> Action {
    Action::Deploy {
        ship: 2,
        rear,
        maneuver: Maneuver::straight(speed),
    }
}

fn setup(title: &str, craft: &str, pilot: &str) -> G {
    let mut g = G::new();
    let mut c = card(4);
    c.size = BaseSize::Large;
    c.ship.xws = if title == "ghost" {
        "vcx100lightfreighter"
    } else {
        "yv666lightfreighter"
    }
    .into();
    c.upgrades.push(upgrade(title, 0, 0, false));
    if title == "ghost" {
        c.ship_ability_name = Some("Tail Gun".into());
    }
    c.charges = 2;
    let s = dial_card(|s| {
        s.pilot.xws = pilot.into();
        s.ship.xws = craft.into();
        s.shields = 1;
        s.charges = 2;
        s.charge_recover = 1;
        s.upgrades.push(upgrade("test", 2, 1, false));
    });
    g.squad_of(HOST, vec![c, s]);
    g.squad(GUEST, &[5]);
    g
}

fn ghost() -> G {
    let mut g = setup("ghost", "attackshuttle", "pilot");
    g.place(1, Pose::new(0, 0, 0));
    g.place(2, Pose::new(0, -60_000, 0));
    g.place(3, Pose::new(0, 250_000, 180_000));
    g
}

fn verify(g: &G) {
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(replayed, g.s);
    let save = SaveFile::new(replayed, Vec::new());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

fn system(g: &mut G) {
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::System,
            round: 1,
        },
    );
}

#[test]
fn xwa_docked_shuttle_uses_no_dial_or_space_and_does_not_score_as_destroyed() {
    let mut g = ghost();
    g.err(GUEST, DOCK);
    g.err(
        HOST,
        Action::Dock {
            ship: 2,
            carrier: 3,
        },
    );
    g.ok(HOST, DOCK);
    assert_eq!(g.s.reserve.carrier(2), Some(1));
    assert!(g.s.ship(2).is_none());
    assert_eq!(rules::weapons(&g.s.ships[&1])[1].1.value, 3);
    assert_eq!(rules::mission::score(&g.s, GUEST).destroyed, 0);
    assert_eq!(rules::mission::score(&g.s, HOST).remaining, 2);
    g.next();
    assert_eq!(g.current().len(), 2);
    let a = g.sec[0].commit_dial(2, Maneuver::straight(2), secret(14));
    g.err(HOST, a);
    g.err(
        GUEST,
        Action::AddToken {
            ship: 3,
            token: Token::Lock { target: 2 },
        },
    );
    g.dial(1, Maneuver::straight(1));
    g.dial(3, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    g.err(GUEST, deploy(true, 1));
    g.err(HOST, deploy(false, 1));
    g.err(HOST, deploy(true, 5));
    let before = norm(&g.s);
    g.ok(HOST, deploy(true, 1));
    assert_eq!(g.s.ships[&2].pose, Pose::new(0, -100000, 180000));
    assert_eq!(rules::weapons(&g.s.ships[&1]).len(), 1);
    g.err(HOST, DOCK);
    g.give(3, Token::Focus, 1);
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), before);
    g.ok(HOST, deploy(true, 1));
    let action = |a| Action::PerformAction {
        ship: 2,
        action: a,
        difficulty: Difficulty::White,
    };
    g.ok(HOST, action(crate::action::ShipAction::Focus));
    g.err(HOST, action(crate::action::ShipAction::Evade));
    g.next();
    assert!(g.s.activation.is_none());
    assert_eq!(g.current(), [1]);
    g.ok(HOST, Action::Pass { ship: 1 });
    g.ok(GUEST, Action::Pass { ship: 3 });
    g.next();
    assert!(!g.s.ships[&2].engaged);
    verify(&g);
}

#[test]
fn xwa_system_dock_undo_restores_dial_after_secret_prune() {
    let mut g = ghost();
    g.next();
    for ship in 1..=3 {
        g.dial(ship, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.ok(HOST, DOCK);
    g.err(HOST, deploy(true, 2));
    assert!(!g.s.dials.contains_key(&2));
    g.sec[0].prune(&g.s);
    g.give(3, Token::Focus, 1);
    assert!(g.undo(HOST));
    g.next();
    g.reveal(2);
    verify(&g);
}

#[test]
fn xwa_reserve_cleanup_and_recovery_with_undo() {
    let mut g = ghost();
    g.give(2, Token::Stress, 1);
    g.give(2, Token::Focus, 1);
    g.set(2, Counter::Charges, 0);
    g.set(2, Counter::UpgradeCharges(0), 0);
    g.ok(HOST, DOCK);
    g.ok(
        GUEST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    g.ok(GUEST, Action::Pass { ship: 3 });
    g.ok(HOST, Action::Pass { ship: 1 });
    let before = norm(&g.s);
    g.next();
    let s = g.s.reserve.ship(2).unwrap();
    assert_eq!(s.token_count(Token::Focus), 0);
    assert_eq!(s.token_count(Token::Stress), 1);
    assert_eq!(s.counter(Counter::Charges), 1);
    assert_eq!(s.counter(Counter::UpgradeCharges(0)), 1);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    verify(&g);
}

#[test]
fn xwa_emergency_roll_owner_restart_damage_and_undo() {
    use crate::rules::mission::lost_ships;
    let mut g = ghost();
    let name = g.s.ships[&1].name.clone();
    let points = g.s.ships[&1].card.as_ref().unwrap().points;
    g.ok(HOST, DOCK);
    assert_eq!(lost_ships(&g.s, HOST).count(), 0);
    system(&mut g);
    g.set(1, Counter::Hull, 0);
    assert_eq!(g.s.reserve.emergency(), Some(2));
    g.err(HOST, Action::NextPhase);
    g.err(GUEST, Action::Abandon { ship: 2 });
    g.ok(HOST, deploy(true, 1));
    verify(&g);
    let damage = RollSpec::Damage {
        ship: 2,
        hits: 0,
        crits: 1,
    };
    let wrong = g.sec[1].commit_roll(damage.clone(), secret(100));
    g.err(GUEST, wrong);
    g.fair_roll(HOST, damage);
    assert!(g.s.ship(1).is_none());
    assert_eq!(
        lost_ships(&g.s, HOST).collect::<Vec<_>>(),
        [(1, name.as_str(), points)]
    );
    assert_eq!(lost_ships(&g.s, GUEST).count(), 0);
    assert_eq!(g.s.ships[&2].counter(Counter::Shields), 0);
    assert!(g.s.activation.is_none());
    assert!(g.undo(HOST));
    assert_eq!(g.s.reserve.needs_damage(), Some(2));
    assert_eq!(lost_ships(&g.s, HOST).count(), 0);
    assert!(g.undo(HOST));
    g.ok(HOST, Action::Abandon { ship: 2 });
    assert!(g.s.ship(1).is_none() && g.s.squad_ship(2).is_none());
    assert_eq!(lost_ships(&g.s, HOST).count(), 2);
    verify(&g);
}

#[test]
fn xwa_blocked_deploy_stays_docked_then_emergency_destroys_shuttle() {
    let mut g = ghost();
    g.place(3, Pose::new(0, -90_000, 0));
    g.ok(HOST, DOCK);
    system(&mut g);
    g.ok(HOST, deploy(true, 1));
    assert_eq!(g.s.reserve.carrier(2), Some(1));
    g.err(HOST, deploy(true, 2));
    g.set(1, Counter::Hull, 0);
    g.ok(HOST, deploy(true, 1));
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 2,
            hits: 0,
            crits: 1,
        },
    );
    assert!(g.s.squad_ship(2).is_none());
    verify(&g);
}

#[test]
fn xwa_pup_inherits_destroyed_carrier_and_only_active_charges() {
    let mut g = setup("houndstooth", "z95af4headhunter", "nashtahpup");
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::MustDock);
    g.ok(HOST, DOCK);
    g.place(1, Pose::default());
    g.place(3, Pose::new(0, -250000, 0));
    system(&mut g);
    g.err(HOST, deploy(false, 2));
    g.set(1, Counter::Charges, 1);
    g.set(1, Counter::Hull, 0);
    g.ok(HOST, deploy(false, 2));
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 2,
            hits: 0,
            crits: 1,
        },
    );
    let s = &g.s.ships[&2];
    assert_eq!(s.initiative(), 4);
    assert_eq!(s.counter(Counter::Charges), 1);
    assert_eq!(s.card.as_ref().unwrap().charges, 2);
    verify(&g);
}

#[test]
fn xwa_partial_maneuver_dock_replaces_friendly_overlap_and_can_be_undone() {
    let mut g = ghost();
    g.place(2, Pose::new(0, -130_000, 0));
    g.next();
    for ship in 1..=3 {
        g.dial(ship, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.err(HOST, DOCK);
    g.next();
    g.activate(2);
    assert_eq!(g.s.pending.len(), 1);
    g.ok(HOST, DOCK);
    assert!(g.s.pending.is_empty());
    assert!(g.undo(HOST));
    assert_eq!(g.s.pending.len(), 1);
    g.ok(HOST, DOCK);
    verify(&g);
}

#[test]
fn xwa_phantom_extends_range_and_disallows_two_passengers() {
    let mut g = G::new();
    let mut host = card(1);
    host.upgrades.push(upgrade("ghost", 0, 0, false));
    let mut craft = card(2);
    craft.ship.xws = "sheathipedeclassshuttle".into();
    let plain = craft.clone();
    craft.upgrades.push(upgrade("phantom", 0, 0, false));
    g.squad_of(HOST, vec![host, craft, plain]);
    g.place(1, Pose::default());
    g.place(2, Pose::new(0, 139_000, 0));
    g.place(3, Pose::new(0, -40_000, 0));
    system(&mut g);
    g.ok(HOST, DOCK);
    g.err(
        HOST,
        Action::Dock {
            ship: 3,
            carrier: 1,
        },
    );
    let mut corrupt = g.s.clone();
    corrupt.ships.remove(&1);
    assert!(corrupt.validate().is_err());
    let mut corrupt = g.s.clone();
    corrupt
        .ships
        .insert(2, corrupt.reserve.ship(2).unwrap().clone());
    assert!(corrupt.validate().is_err());
    verify(&g);
}

#[test]
fn xwa_mission_skips_docked_ship_then_verifies_full_roster_on_deployment() {
    let mut g = ghost();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: rules::mission::Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200_000, 0, 0));
    g.ok(HOST, DOCK);
    g.place(1, Pose::new(0, -405_000, 0));
    g.place(3, Pose::new(0, 405_000, 180000));
    g.next();
    g.dial(1, Maneuver::straight(2));
    g.dial(3, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    g.ok(HOST, deploy(true, 1));
    assert!(g.s.squad_ship(2).is_none());
    assert_eq!(rules::mission::score(&g.s, GUEST).destroyed, 4);
    assert!(g.undo(HOST));
    assert_eq!(rules::mission::score(&g.s, GUEST).destroyed, 0);
    verify(&g);
}

#[test]
fn xwa_ga97_releases_only_at_full_charge_on_next_round() {
    use crate::action::AbilityInput;
    let mut g = G::new();
    let mut c = card(4);
    let mut crew = upgrade("ga97", 5, 1, false);
    crew.program=ron::from_str(r#"(abilities:[(label:"Reserve",when:Setup,limit:PerGame,
      targets:[(side:Friendly,other:true)],cost:[Charge(3)],steps:[Condition(Assign,"itstheresistance",Target(0))])])"#).unwrap();
    c.upgrades.push(crew);
    g.squad_of(HOST, vec![c, card(2)]);
    g.squad(GUEST, &[5]);
    g.place(1, Pose::default());
    g.place(3, Pose::new(0, 100000, 0));
    g.ok(
        HOST,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Upgrade(0),
            ability: 0,
        },
    );
    g.ok(
        HOST,
        Action::AbilityInput {
            input: AbilityInput::Ships(vec![2]),
        },
    );
    assert_eq!(g.s.ships[&1].counter(Counter::UpgradeCharges(0)), 2);
    assert!(g.s.ship(2).is_none());
    g.next();
    for round in 1..=3 {
        assert_eq!(g.s.round, round);
        assert!(rules::reserve::required(&g.s).is_none());
        for id in [1, 3] {
            g.dial(id, Maneuver::straight(1));
        }
        g.first_player(HOST);
        g.next();
        g.next();
        g.ok(HOST, Action::Pass { ship: 1 });
        g.ok(GUEST, Action::Pass { ship: 3 });
        g.next();
        g.ok(GUEST, Action::Pass { ship: 3 });
        g.ok(HOST, Action::Pass { ship: 1 });
        g.next();
        g.next();
    }
    assert_eq!(rules::reserve::required(&g.s), Some(2));
    let place = |x, y| Action::PlaceReserve {
        ship: 2,
        pose: Pose::new(x, y, 0),
    };
    g.err(HOST, place(0, 400000));
    g.err(HOST, place(0, -330000));
    g.err(HOST, place(0, -450000));
    g.ok(HOST, place(0, -400000));
    assert_eq!(g.tok(2, Token::Disarm), 0);
    assert!(g.s.ships[&2].conditions.is_empty());
    assert!(g.undo(HOST));
    assert_eq!(rules::reserve::required(&g.s), Some(2));
    verify(&g);
}

#[test]
fn xwa_falcon_shields_are_optional_and_belong_to_the_escape_craft() {
    let mut g = setup("landosmillenniumfalcon", "escapecraft", "outerrimpioneer");
    g.ok(HOST, DOCK);
    system(&mut g);
    g.set(1, Counter::Shields, 2);
    let damage = RollSpec::Damage {
        ship: 1,
        hits: 1,
        crits: 0,
    };
    g.fair_roll(HOST, damage.clone());
    assert_eq!(g.s.ships[&1].counter(Counter::Shields), 1);
    assert_eq!(g.s.reserve.ship(2).unwrap().counter(Counter::Shields), 1);
    g.ok(
        HOST,
        Action::ShareShields {
            carrier: 1,
            count: 1,
        },
    );
    g.fair_roll(HOST, damage);
    assert_eq!(g.s.ships[&1].counter(Counter::Shields), 1);
    assert_eq!(g.s.reserve.ship(2).unwrap().counter(Counter::Shields), 0);
    assert!(g.undo(HOST));
    assert_eq!(g.s.reserve.ship(2).unwrap().counter(Counter::Shields), 1);
    verify(&g);
}

#[test]
fn xwa_copilot_loans_the_program_until_separation() {
    let mut g = G::new();
    let mut host = card(1);
    host.upgrades
        .push(upgrade("landosmillenniumfalcon", 0, 0, false));
    let craft = dial_card(|c| {
        c.ship.xws = "escapecraft".into();
        c.ship_ability_name = Some("Co-Pilot".into());
        c.program = ron::from_str("(passives:[(hook:Initiative,value:6)])").unwrap();
    });
    g.squad_of(HOST, vec![host, craft]);
    g.place(1, Pose::default());
    g.place(2, Pose::new(0, -40_000, 0));
    assert_eq!(rules::initiative(&g.s, 1), 1);
    g.ok(HOST, DOCK);
    assert_eq!(rules::initiative(&g.s, 1), 6);
    system(&mut g);
    g.ok(HOST, deploy(false, 1));
    assert_eq!(rules::initiative(&g.s, 1), 1);
    assert_eq!(rules::initiative(&g.s, 2), 6);
    assert!(g.undo(HOST));
    assert_eq!(rules::initiative(&g.s, 1), 6);
    verify(&g);
}

#[test]
fn xwa_moralo_returns_only_to_the_edge_crossed_with_passenger_and_dial_undo() {
    let mut g = G::new();
    let mut pilot = card(2);
    pilot.size = BaseSize::Large;
    pilot.pilot.xws = "moraloeval".into();
    pilot.charges = 2;
    pilot.program=ron::from_str(r#"(abilities:[(label:"Flight", when:Event(ManeuverExecuted,This),cond:Fleeing,cost:[Charge(1)],steps:[WithdrawAtEdge])])"#).unwrap();
    pilot.upgrades.push(upgrade("houndstooth", 0, 0, false));
    let mut pup = card(0);
    pup.pilot.xws = "nashtahpup".into();
    pup.ship.xws = "z95af4headhunter".into();
    g.squad_of(HOST, vec![pilot, pup]);
    g.squad(GUEST, &[5]);
    g.ok(HOST, DOCK);
    g.place(1, Pose::new(0, 400000, 0));
    g.place(3, Pose::new(-200000, 100000, 180000));
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.dial(3, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    g.next();
    let withdraw = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability: 0,
    };
    g.err(HOST, withdraw.clone());
    g.activate(1);
    let before = norm(&g.s);
    g.ok(GUEST, Action::Pass { ship: 3 });
    assert!(g.s.squad_ship(1).is_none());
    assert!(g.s.squad_ship(2).is_none());
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), before);
    g.ok(HOST, withdraw.clone());
    assert!(g.s.ship(1).is_none());
    assert_eq!(g.s.reserve.carrier(2), Some(1));
    assert_eq!(rules::mission::score(&g.s, HOST).remaining, 2);
    g.sec[0].prune(&g.s);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    g.ok(HOST, withdraw);
    g.ok(GUEST, Action::Pass { ship: 3 });
    g.next();
    g.ok(GUEST, Action::Pass { ship: 3 });
    g.next();
    g.next();
    assert_eq!(rules::reserve::required(&g.s), Some(1));
    let place = |y| Action::PlaceReserve {
        ship: 1,
        pose: Pose::new(0, y, 180000),
    };
    g.err(HOST, place(-400000));
    g.err(GUEST, place(400000));
    g.ok(HOST, place(400000));
    assert_eq!(g.s.ships[&1].counter(Counter::Charges), 1);
    assert!(!g.s.ships[&1].activated);
    assert!(g.undo(HOST));
    g.ok(HOST, place(410000));
    verify(&g);
}

#[test]
fn xwa_ig2000_copy_expires_on_loss_of_the_donor_and_returns_with_undo() {
    let mut g = G::new();
    let mut receiver = card(2);
    let mut title = upgrade("ig2000", 0, 0, false);
    title.program = ron::from_str("(passives:[(hook:ShareIgPilot)])").unwrap();
    receiver.upgrades.push(title);
    let mut donor = receiver.clone();
    donor.program = ron::from_str("(passives:[(hook:Initiative,value:6)])").unwrap();
    g.squad_of(HOST, vec![receiver, donor]);
    g.squad(GUEST, &[3]);
    system(&mut g);
    assert_eq!(rules::initiative(&g.s, 1), 6);
    g.set(2, Counter::Hull, 0);
    assert_eq!(rules::initiative(&g.s, 1), 2);
    assert!(g.undo(HOST));
    assert_eq!(rules::initiative(&g.s, 1), 6);
    verify(&g);
}
