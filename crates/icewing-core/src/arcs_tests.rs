//! Testy etapu 11: łuki, zasięg, przesłonięcie i deklaracja ataku (`rules\targeting.rs`).
//! Uruchamianie: `cargo test -p icewing-core arcs`. Przypadki graniczne z PLAN.md (etap 11):
//! cel dokładnie na 100,0 mm to zasięg 1, cel częściowo w łuku jest w łuku, cel za przeszkodą
//! jest przesłonięty; gałęzie FlyCasual `fc_*` (LEG, RNG, OBS, STN, DEP z
//! docs/flycasual-port.md) i odstępstwa `xwa_*` (docs/rules-notes.md p. 9, 15).

use crate::action::{Action, ActionError, Event};
use crate::geometry::{BaseSize, Blocker, ObjectId, Pose, Shape, Vec2};
use crate::reducer::apply;
use crate::rules::{
    self, ArcKind, AttackDice, DiceNote, RuleError, Sector, TurretFacing, Weapon, measure,
    range_band, targets_in_arc,
};
use crate::squad::{ArcAttack, CardAttack, CardRef, ShipCard, Squad, UpgradeCard};
use crate::state::{GameId, GameState, Phase, PlayerId, Token, UndoOp};

const HOST: PlayerId = PlayerId::Host;
const GUEST: PlayerId = PlayerId::Guest;
const SMALL: BaseSize = BaseSize::Small;

/// Poza z milimetrów i stopni.
fn at(x: f64, y: f64, deg: f64) -> Pose {
    Pose::from_mm(x, y, deg)
}

fn shot(from: Pose, to: Pose, sectors: &[Sector]) -> rules::Shot {
    measure((from, SMALL), (to, SMALL), sectors, &[])
}

/// Kwadratowa przeszkoda (mm).
fn rock(id: ObjectId, cx: f64, cy: f64, h: f64) -> Blocker {
    Blocker::obstacle(
        id,
        Shape::convex(vec![
            Vec2::new(cx - h, cy - h),
            Vec2::new(cx + h, cy - h),
            Vec2::new(cx + h, cy + h),
            Vec2::new(cx - h, cy + h),
        ]),
    )
}

#[test]
fn arcs_range_bands_are_closed_above() {
    assert_eq!(range_band(0), Some(0));
    assert_eq!(range_band(1), Some(1));
    assert_eq!(range_band(100_000), Some(1));
    assert_eq!(range_band(100_001), Some(2));
    assert_eq!(range_band(300_000), Some(3));
    assert_eq!(range_band(300_001), Some(4));
    assert_eq!(range_band(500_000), Some(5));
    assert_eq!(range_band(500_001), None);
}

#[test]
fn arcs_target_at_exactly_100_mm_is_range_1() {
    // Mała baza: przód na y = 20 mm; cel obrócony przodem, tył bazy na y = 120 mm.
    let me = at(0.0, 0.0, 0.0);
    let s = shot(me, at(0.0, 140.0, 180.0), &[Sector::Front]);
    assert!(s.in_arc);
    assert_eq!(s.distance_um, Some(100_000));
    assert_eq!(s.range, Some(1));
    assert_eq!(s.base_range, Some(1));
    let p = s.closest_points.unwrap();
    assert_eq!((p.0.y, p.1.y), (20_000, 120_000));
    // 1 µm dalej to już zasięg 2.
    let s = shot(me, Pose::new(0, 140_001, 180_000), &[Sector::Front]);
    assert_eq!((s.distance_um, s.range), (Some(100_001), Some(2)));
    // Po obrocie mierzącego wynik ten sam (kąt 90: przód to +X).
    let s = shot(at(0.0, 0.0, 90.0), at(140.0, 0.0, 33.0), &[Sector::Front]);
    assert!(s.in_arc);
    assert_eq!(s.range, Some(1));
}

#[test]
fn arcs_target_partly_in_arc_is_in_arc() {
    // Linia łuku przedniego małej bazy: 40,62 stopnia od osi; na y = 200 mm to x = 171,5 mm.
    let me = at(0.0, 0.0, 0.0);
    let line_x = 200.0 * libm::tan(40.62_f64.to_radians());
    // Lewa krawędź celu 5 mm za linią: tylko róg bazy jest w łuku.
    let partly = at(line_x + 15.0, 200.0, 0.0);
    let s = shot(me, partly, &[Sector::Front]);
    assert!(s.in_arc, "{s:?}");
    assert!(matches!(s.range, Some(2..=3)));
    // Punkt celu w linii pomiaru leży w łuku (nie dalej niż linia łuku).
    let b = s.closest_points.unwrap().1;
    let (bx, by) = (f64::from(b.x) / 1000.0, f64::from(b.y) / 1000.0);
    assert!(bx <= by * libm::tan(40.62_f64.to_radians()) + 1e-3);
    // Cała baza za linią: poza łukiem przednim, ale w prawym.
    // Lewa krawędź (y 180..220) za linią łuku także na y = 220 mm (x = 188,7 mm).
    let out = at(line_x + 45.0, 200.0, 0.0);
    let s = shot(me, out, &[Sector::Front]);
    assert!(!s.in_arc);
    assert_eq!(s.range, None);
    assert!(s.base_range.is_some());
    assert!(shot(me, out, &[Sector::Right]).in_arc);
    assert!(!shot(me, out, &[Sector::Left]).in_arc);
}

#[test]
fn arcs_target_behind_obstacle_is_obstructed() {
    let me = at(0.0, 0.0, 0.0);
    let target = at(0.0, 200.0, 180.0);
    // Bazy równoległe: najbliższych linii jest wiele (od x = -17,1 do 17,1 mm); przeszkoda
    // szersza niż pas łuku przesłania każdą z nich.
    let between = rock(7, 0.0, 100.0, 30.0);
    let aside = rock(8, 80.0, 100.0, 10.0);
    let s = measure(
        (me, SMALL),
        (target, SMALL),
        &[Sector::Front],
        &[between.clone(), aside.clone()],
    );
    assert_eq!(s.obstructed_by, vec![7]);
    assert_eq!(s.range, Some(2));
    let s = measure((me, SMALL), (target, SMALL), &[Sector::Front], &[aside]);
    assert!(s.obstructed_by.is_empty());
    // Wąska przeszkoda na osi: atakujący wybiera równie bliską linię obok niej (RR OBSTRUCTED,
    // przy równych odległościach linię wybiera atakujący), więc strzał nie jest przesłonięty.
    let narrow = rock(10, 0.0, 100.0, 5.0);
    let s = measure(
        (me, SMALL),
        (target, SMALL),
        &[Sector::Front],
        std::slice::from_ref(&narrow),
    );
    assert!(s.obstructed_by.is_empty());
    // Cel przesunięty w bok: jedna najbliższa linia, przez przeszkodę na jej drodze.
    let side = at(60.0, 200.0, 180.0);
    let s = measure((me, SMALL), (side, SMALL), &[Sector::Front], &[]);
    let (a, b) = s.closest_points.unwrap();
    let mid = rock(
        11,
        f64::from(a.x + b.x) / 2000.0,
        f64::from(a.y + b.y) / 2000.0,
        3.0,
    );
    let s = measure((me, SMALL), (side, SMALL), &[Sector::Front], &[mid, narrow]);
    assert_eq!(s.obstructed_by, vec![11]);
    // Statek pomiędzy nie przesłania (OBS-2): lista przeszkód bierze tylko przeszkody.
    let ship = Blocker::ship(9, at(0.0, 100.0, 0.0), SMALL);
    let s = measure((me, SMALL), (target, SMALL), &[Sector::Front], &[ship]);
    assert!(s.obstructed_by.is_empty());
}

#[test]
fn xwa_arcs_finds_clear_line_between_two_obstructed_extremes() {
    let shot = measure(
        (at(0.0, 0.0, 0.0), SMALL),
        (at(0.0, 200.0, 180.0), SMALL),
        &[Sector::Front],
        &[rock(4, -10., 100., 12.), rock(5, 15., 100., 8.)],
    );
    assert_eq!(shot.range, Some(2));
    assert!(shot.obstructed_by.is_empty());
    let (a, b) = shot.closest_points.unwrap();
    assert!(a.x > 2_000 && a.x < 7_000 && a.x == b.x);
}

#[test]
fn arcs_rear_side_full_and_bullseye() {
    let me = at(0.0, 0.0, 0.0);
    let behind = at(0.0, -150.0, 0.0);
    assert!(!shot(me, behind, &[Sector::Front]).in_arc);
    assert!(shot(me, behind, &[Sector::Rear]).in_arc);
    assert!(shot(me, behind, &[Sector::FullRear]).in_arc);
    assert!(!shot(me, behind, &[Sector::FullFront]).in_arc);
    assert!(shot(me, behind, &[Sector::Full]).in_arc);
    // Cel na lewym boku, lekko z przodu: tylko łuk lewy i pełny przedni.
    let left = at(-150.0, 10.0, 0.0);
    assert!(shot(me, left, &[Sector::Left]).in_arc);
    assert!(shot(me, left, &[Sector::FullFront]).in_arc);
    assert!(!shot(me, left, &[Sector::Front]).in_arc);
    assert!(!shot(me, left, &[Sector::Right]).in_arc);
    // Bullseye: pas 14 mm na wprost; baza 40 mm przesunięta o 26 mm jeszcze go dotyka, o 28 nie.
    assert!(shot(me, at(0.0, 200.0, 0.0), &[Sector::Bullseye]).in_arc);
    assert!(shot(me, at(26.0, 200.0, 0.0), &[Sector::Bullseye]).in_arc);
    assert!(!shot(me, at(28.0, 200.0, 0.0), &[Sector::Bullseye]).in_arc);
    assert!(shot(me, at(28.0, 200.0, 0.0), &[Sector::Front]).in_arc);
    // Łuki tylne i boczne mierzą od swojej części bazy.
    let s = shot(me, behind, &[Sector::Rear]);
    assert_eq!(s.closest_points.unwrap().0.y, -20_000);
}

#[test]
fn arcs_turret_follows_facing_and_double_turret_covers_opposite() {
    let behind = [Sector::Rear];
    assert_eq!(ArcKind::SingleTurret.sectors(TurretFacing::Rear), behind);
    assert_eq!(
        ArcKind::DoubleTurret.sectors(TurretFacing::Front),
        [Sector::Front, Sector::Rear]
    );
    assert_eq!(
        ArcKind::DoubleTurret.sectors(TurretFacing::Left),
        [Sector::Left, Sector::Right]
    );
    assert_eq!(
        ArcKind::parse("Double Turret Arc"),
        Some(ArcKind::DoubleTurret)
    );
    assert_eq!(ArcKind::parse("Bullseye Arc"), Some(ArcKind::Bullseye));
    assert_eq!(ArcKind::parse("Nope"), None);
}

#[test]
fn xwa_touching_ships_are_at_range_0_and_medium_large_arcs() {
    // Bazy stykające się przodami: zasięg 0 (RR ATTACK, RANGE).
    let s = shot(at(0.0, 0.0, 0.0), at(0.0, 40.0, 180.0), &[Sector::Front]);
    assert!(s.in_arc);
    assert_eq!((s.range, s.base_range), (Some(0), Some(0)));
    // Duża baza (80 mm): przód na y = 40 mm, kąt łuku 83,52 stopnia.
    let s = measure(
        (at(0.0, 0.0, 0.0), BaseSize::Large),
        (at(0.0, 160.0, 180.0), BaseSize::Medium),
        &[Sector::Front],
        &[],
    );
    assert_eq!(s.distance_um, Some(90_000));
    assert_eq!(rules::arc_degrees(BaseSize::Medium), 82.8);
}

// --- Deklaracja ataku w grze ------------------------------------------------------------------

fn pilot(attacks: &[(&str, u8)], upgrades: Vec<UpgradeCard>) -> ShipCard {
    let r = |x: &str| CardRef {
        xws: x.into(),
        name: format!("Card {x}"),
    };
    ShipCard {
        pilot: r("pilot"),
        ship: r("ship"),
        faction: "rebelalliance".into(),
        size: SMALL,
        initiative: 3,
        points: 4,
        loadout: 0,
        limited: 0,
        attacks: attacks
            .iter()
            .map(|(a, v)| ArcAttack {
                arc: (*a).into(),
                value: *v,
            })
            .collect(),
        agility: 2,
        hull: 4,
        shields: 0,
        charges: 0,
        force: 0,
        dial: Vec::new(),
        upgrades,
        charge_recover: 0,
        force_recover: 0,
        turret_front_rear: false,
        turret_slots: Vec::new(),
        program: Default::default(),
        bar: Default::default(),
        ship_program: Default::default(),
        ship_ability_name: None,
        droid: false,
    }
}

fn turret_upgrade() -> UpgradeCard {
    UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
            xws: "ioncannonturret".into(),
            name: "Ion Cannon Turret".into(),
        },
        slot: "Turret".into(),
        points: 0,
        charges: 0,
        dual: false,
        charge_recover: 0,
        charges_b: 0,
        charge_recover_b: 0,
        program: Default::default(),
        bar: Default::default(),
        program_b: Default::default(),
        attack: Some(CardAttack {
            arc: "Single Turret Arc".into(),
            value: 3,
            min_range: 1,
            max_range: 2,
            ordnance: false,
            requires: Default::default(),
            charge_cost: 0,
            on_hit: Default::default(),
        }),
    }
}

fn torpedo() -> UpgradeCard {
    UpgradeCard {
        illicit_options: Vec::new(),
        attack: Some(CardAttack {
            arc: "Front Arc".into(),
            value: 4,
            min_range: 2,
            max_range: 3,
            ordnance: true,
            requires: Default::default(),
            charge_cost: 0,
            on_hit: Default::default(),
        }),
        card: CardRef {
            xws: "protontorpedoes".into(),
            name: "Proton Torpedoes".into(),
        },
        slot: "Torpedo".into(),
        ..turret_upgrade()
    }
}

/// Dwie eskadry po jednym statku (host 1, gość 2) w pozach `a` i `b`, faza walki.
fn duel(a: ShipCard, pa: Pose, b: ShipCard, pb: Pose) -> GameState {
    let mut s = GameState::new(GameId([11; 16]));
    for (p, card) in [(HOST, a), (GUEST, b)] {
        let squad = Squad {
            extras: Vec::new(),
            name: String::new(),
            faction: "rebelalliance".into(),
            points_set: "XWA".into(),
            points: 4,
            ships: vec![card],
        };
        apply(&mut s, p, &Action::SpawnSquad { player: p, squad }).unwrap();
    }
    apply(
        &mut s,
        HOST,
        &Action::SetPose {
            object: 1,
            pose: pa,
        },
    )
    .unwrap();
    apply(
        &mut s,
        GUEST,
        &Action::SetPose {
            object: 2,
            pose: pb,
        },
    )
    .unwrap();
    let phase = Action::SetPhase {
        phase: Phase::Engagement,
        round: 1,
    };
    apply(&mut s, HOST, &phase).unwrap();
    s
}

fn engage(s: &mut GameState, weapon: Weapon) -> Result<Option<AttackDice>, ActionError> {
    let a = Action::Engage {
        ship: 1,
        target: 2,
        weapon,
    };
    let before = s.clone();
    let checked = rules::check(s, HOST, &a);
    let r = apply(s, HOST, &a);
    assert_eq!(checked, r.as_ref().map(|_| ()).map_err(|e| *e));
    match r {
        Ok(ev) => match &ev[..] {
            [Event::Engaged { dice, .. }] => Ok(dice.clone()),
            ev => panic!("{ev:?}"),
        },
        Err(e) => {
            assert_eq!(*s, before);
            Err(e)
        }
    }
}

const PRIMARY: Weapon = Weapon::Primary { arc: 0 };

#[test]
fn fc_attack_dice_range_bonus_at_range_1_and_3() {
    // RNG-1: zasięg 1 = +1 kość ataku; RNG-2: zasięg 3 = +1 kość obrony.
    let x = pilot(&[("Front Arc", 3)], Vec::new());
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        x.clone(),
        at(0.0, 120.0, 180.0),
    );
    let d = engage(&mut s, PRIMARY).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense), (1, 4, 2));
    assert_eq!(d.notes, vec![DiceNote::CloseRange]);
    assert!(d.bullseye);
    assert!(s.ship(1).unwrap().engaged);
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        x.clone(),
        at(0.0, 300.0, 180.0),
    );
    let d = engage(&mut s, PRIMARY).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense), (3, 3, 3));
    assert_eq!(d.notes, vec![DiceNote::LongRange]);
    let mut s = duel(x.clone(), at(0.0, 0.0, 0.0), x, at(0.0, 200.0, 180.0));
    let d = engage(&mut s, PRIMARY).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense), (2, 3, 2));
    assert!(d.notes.is_empty());
}

#[test]
fn fc_attack_legality_arc_range_disarm_cloak_and_weapon() {
    let x = pilot(&[("Front Arc", 3)], Vec::new());
    // LEG-2: poza łukiem i poza zasięgiem 3.
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        x.clone(),
        at(0.0, -120.0, 0.0),
    );
    assert_eq!(
        engage(&mut s, PRIMARY),
        Err(ActionError::Rule(RuleError::NotInArc {
            ship: 1,
            target: 2
        }))
    );
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        x.clone(),
        at(0.0, 345.0, 180.0),
    );
    assert_eq!(
        engage(&mut s, PRIMARY),
        Err(ActionError::Rule(RuleError::OutOfRange {
            ship: 1,
            target: 2
        }))
    );
    // Broni o tym indeksie nie ma.
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        x.clone(),
        at(0.0, 120.0, 180.0),
    );
    assert_eq!(
        engage(&mut s, Weapon::Primary { arc: 1 }),
        Err(ActionError::Rule(RuleError::NoWeapon { ship: 1 }))
    );
    assert_eq!(
        engage(&mut s, Weapon::Card { card: 0 }),
        Err(ActionError::Rule(RuleError::NoWeapon { ship: 1 }))
    );
    // LEG-1: rozbrojony i zamaskowany nie atakuje.
    for (token, err) in [
        (Token::Disarm, RuleError::Disarmed { ship: 1 }),
        (Token::Cloak, RuleError::Cloaked { ship: 1 }),
    ] {
        let mut s2 = s.clone();
        apply(&mut s2, HOST, &Action::AddToken { ship: 1, token }).unwrap();
        assert_eq!(engage(&mut s2, PRIMARY), Err(ActionError::Rule(err)));
    }
    // LEG-5: atak na stykający się statek dozwolony, zasięg 0 bez premii.
    let mut s = duel(x.clone(), at(0.0, 0.0, 0.0), x, at(0.0, 40.0, 180.0));
    let d = engage(&mut s, PRIMARY).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense), (0, 3, 2));
}

#[test]
fn fc_strain_and_deplete_take_one_die() {
    // STN-1, DEP-1 (docs/rules-notes.md p. 10): liczba kości; żetonów nie zdejmujemy (12b).
    let x = pilot(&[("Front Arc", 3)], Vec::new());
    let mut s = duel(x.clone(), at(0.0, 0.0, 0.0), x, at(0.0, 200.0, 180.0));
    apply(
        &mut s,
        HOST,
        &Action::AddToken {
            ship: 1,
            token: Token::Deplete,
        },
    )
    .unwrap();
    apply(
        &mut s,
        GUEST,
        &Action::AddToken {
            ship: 2,
            token: Token::Strain,
        },
    )
    .unwrap();
    let d = engage(&mut s, PRIMARY).unwrap().unwrap();
    assert_eq!((d.attack, d.defense), (2, 1));
    assert_eq!(d.notes, vec![DiceNote::Deplete, DiceNote::Strain]);
    assert_eq!(s.ship(1).unwrap().token_count(Token::Deplete), 1);
}

#[test]
fn fc_special_weapon_range_and_ordnance_without_bonus() {
    // LEG-3 (bez kosztów): torpeda 2-3, ordnance bez premii zasięgu (RR RANGE BONUS).
    let x = pilot(&[("Front Arc", 3)], vec![torpedo()]);
    let y = pilot(&[("Front Arc", 3)], Vec::new());
    let torp = Weapon::Card { card: 0 };
    let mut s = duel(
        x.clone(),
        at(0.0, 0.0, 0.0),
        y.clone(),
        at(0.0, 120.0, 180.0),
    );
    assert_eq!(
        engage(&mut s, torp),
        Err(ActionError::Rule(RuleError::OutOfRange {
            ship: 1,
            target: 2
        }))
    );
    let mut s = duel(x, at(0.0, 0.0, 0.0), y, at(0.0, 300.0, 180.0));
    let d = engage(&mut s, torp).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense, d.weapon), (3, 4, 2, torp));
}

#[test]
fn fc_turret_rotates_and_undo_restores() {
    let x = pilot(&[("Front Arc", 3)], vec![turret_upgrade()]);
    let y = pilot(&[("Front Arc", 2)], Vec::new());
    let turret = Weapon::Card { card: 0 };
    let mut s = duel(x, at(0.0, 0.0, 0.0), y.clone(), at(0.0, -150.0, 0.0));
    assert_eq!(
        engage(&mut s, turret),
        Err(ActionError::Rule(RuleError::NotInArc {
            ship: 1,
            target: 2
        }))
    );
    let rotate = Action::RotateTurret {
        ship: 1,
        facing: TurretFacing::Rear,
    };
    // Cudzy statek: błąd formalny; statek bez wieżyczki: zasady.
    assert_eq!(apply(&mut s, GUEST, &rotate), Err(ActionError::NotOwner(1)));
    let no_turret = Action::RotateTurret {
        ship: 2,
        facing: TurretFacing::Rear,
    };
    assert_eq!(
        apply(&mut s, GUEST, &no_turret),
        Err(ActionError::Rule(RuleError::NoTurret { ship: 2 }))
    );
    let ev = apply(&mut s, HOST, &rotate).unwrap();
    assert_eq!(
        ev,
        vec![Event::TurretRotated {
            ship: 1,
            from: TurretFacing::Front,
            to: TurretFacing::Rear
        }]
    );
    assert_eq!(
        s.players[0].undo.last().unwrap().ops,
        vec![UndoOp::Turret {
            ship: 1,
            from: TurretFacing::Front,
            to: TurretFacing::Rear
        }]
    );
    let mut later = s.clone();
    apply(&mut later, HOST, &Action::Undo).unwrap();
    assert_eq!(later.ship(1).unwrap().turret, TurretFacing::Front);
    // Tył: zasięg 2 w łuku wieżyczki (130 mm między bazami).
    let d = engage(&mut s, turret).unwrap().unwrap();
    assert_eq!((d.range, d.attack, d.defense), (2, 3, 2));
    s.validate().unwrap();
}

#[test]
fn xwa_test_ship_without_card_is_not_checked() {
    let mut s = GameState::new(GameId([12; 16]));
    for (p, y) in [(HOST, -400.0), (GUEST, 400.0)] {
        let spawn = Action::SpawnTestShip {
            owner: p,
            size: SMALL,
            pose: at(0.0, y, 0.0),
            name: "t".into(),
        };
        apply(&mut s, p, &spawn).unwrap();
    }
    let phase = Action::SetPhase {
        phase: Phase::Engagement,
        round: 1,
    };
    apply(&mut s, HOST, &phase).unwrap();
    assert_eq!(engage(&mut s, PRIMARY), Ok(None));
}

#[test]
fn arcs_targets_in_arc_lists_other_ships() {
    let x = pilot(&[("Front Arc", 3)], Vec::new());
    let s = duel(x.clone(), at(0.0, 0.0, 0.0), x, at(0.0, 250.0, 180.0));
    let t = targets_in_arc(&s, 1, ArcKind::Front);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].target, t[0].in_arc, t[0].range), (2, true, Some(3)));
    assert!(t[0].bullseye && t[0].obstructed_by.is_empty());
    let t = targets_in_arc(&s, 1, ArcKind::Rear);
    assert!(!t[0].in_arc && t[0].range.is_none());
    assert_eq!(t[0].base_range, Some(3));
    assert!(targets_in_arc(&s, 99, ArcKind::Front).is_empty());
}
