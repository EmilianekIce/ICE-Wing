//! Import pilotów z ich wyposażeniem oraz negatywne próby całego katalogu
//! w sześciu fazach. Izolowane ulepszenia korzystają z syntetycznego nośnika.
use std::path::PathBuf;

use icewing_core::ability::{Mode, When, Window};
use icewing_core::action::{AbilityInput, Action};
use icewing_core::log::{execute, replay};
use icewing_core::rules;
use icewing_core::signal::CardSlot;
use icewing_core::squad::{ShipCard, Squad};
use icewing_core::state::{Counter, GameId, GameState, Phase, PlayerId, state_hash};
use icewing_core::xws::Catalog;
use icewing_data::{PackData, squad::PackCatalog};
mod common;

/// Jeden statek na wolnym stole. Uwzględniamy limity i wymagania wyposażenia
/// zaimportowanego z XWS. Pomijamy tylko koszt i liczebność całej eskadry.
#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn activation_with_single_upgrades_and_standard_loadouts() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let points = data.points_set(None).unwrap();
    let mut builds = 0;
    let mut actions = 0;
    let mut fixed = 0;
    let mut pairs = 0;
    for p in &data.pilots {
        let Some(cost) = points.pilots.get(&p.xws) else {
            continue;
        };
        let standard = p.standard_loadout.is_some() || cost.standard_loadout.is_some();
        let input = serde_json::json!({
            "faction": p.faction,
            "obstacles": ["coreasteroid0","coreasteroid1","coreasteroid2"],
            "pilots": [{"id": p.xws, "ship": p.ship}]
        });
        let (_, base) = icewing_data::squad::import(&input.to_string(), &data, None).unwrap();
        actions += activation(base.squad, &p.xws);
        builds += 1;
        fixed += usize::from(standard);
        for squad in common::with_one_more(&data, p, serde_json::json!({})) {
            let key = format!("{} + {}", p.xws, squad.ships[0].upgrades[0].card.xws);
            actions += activation(squad, &key);
            builds += 1;
            pairs += 1;
        }
    }
    assert!(builds > data.pilots.len() && actions > builds && fixed > 0);
    eprintln!(
        "Activation: {builds} builds including {pairs} pairs and {fixed} fixed, {actions} actions"
    );
}

fn activation(squad: Squad, key: &str) -> usize {
    use icewing_core::action::ShipAction;
    use icewing_core::fair::Secrets;
    use icewing_core::geometry::{Bearing, ManeuverExtra, Pose};
    use icewing_core::squad::Difficulty;
    let game = GameId([17; 16]);
    let mut st = GameState::new(game);
    let owner = PlayerId::Host;
    let play = |s: &mut GameState, action: Action| {
        rules::validate_live(s, owner, &action)
            .and_then(|_| icewing_core::apply(s, owner, &action))
            .unwrap_or_else(|e| panic!("{key}: {action:?} {e:?}"));
    };
    let maneuver = squad.ships[0]
        .dial
        .iter()
        .find(|d| {
            d.maneuver.bearing == Bearing::Straight
                && d.maneuver.speed > 0
                && d.maneuver.extra == ManeuverExtra::None
                && matches!(d.difficulty, Difficulty::Blue | Difficulty::White)
        })
        .unwrap_or_else(|| panic!("{key}: no straight"))
        .maneuver;
    play(
        &mut st,
        Action::SpawnSquad {
            player: owner,
            squad,
        },
    );
    st.ships.get_mut(&1).unwrap().pose = Pose::new(0, -180_000, 0);
    let mut secrets = Secrets::new(game);
    st.phase = Phase::Planning;
    play(&mut st, secrets.commit_dial(1, maneuver, [42; 32]));
    st.phase = Phase::Activation;
    let reveal = secrets.reveal_dial(&st, 1).unwrap();
    play(&mut st, reveal);
    play(&mut st, Action::ExecuteManeuver { ship: 1, maneuver });
    st.validate().unwrap_or_else(|e| panic!("{key}: {e:?}"));
    let mut n = 0;
    let bar = rules::available_actions(&st, 1);
    for action in [
        ShipAction::Focus,
        ShipAction::Calculate,
        ShipAction::Evade,
        ShipAction::Cloak,
        ShipAction::Reinforce { aft: false },
        ShipAction::Reinforce { aft: true },
        ShipAction::CoordinateNoTarget,
    ] {
        for entry in bar
            .iter()
            .filter(|e| e.kind.action_kind() == Some(action.kind()))
        {
            let mut trial = st.clone();
            play(
                &mut trial,
                Action::PerformAction {
                    ship: 1,
                    action,
                    difficulty: entry.color,
                },
            );
            trial
                .validate()
                .unwrap_or_else(|e| panic!("{key}: {action:?} {e:?}"));
            n += 1;
        }
    }
    n
}

/// Celowo także pary niedozwolone przy budowie listy. Sprawdzamy adresowanie
/// kart po indeksie po dodaniu do istniejącego wyposażenia i po obrocie.
#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn every_pilot_upgrade_pair_keeps_its_active_program_and_action_bar() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let catalog = PackCatalog::new(&data, None);
    let mut pairs = 0;
    let mut sides = 0;
    let empty = Default::default();
    for p in &data.pilots {
        let carrier = catalog.pilot(&p.xws).unwrap().unwrap();
        let template = fixture(carrier.clone());
        let index = u8::try_from(carrier.upgrades.len()).unwrap();
        let slot = CardSlot::Upgrade(index);
        for u in &data.upgrades {
            let mut card = carrier.clone();
            let upgrade = catalog.upgrade(&u.xws, &u.slot, &card).unwrap();
            assert_eq!(upgrade.card.xws, u.xws);
            let dual = upgrade.dual;
            catalog.upgrade_stats(&u.xws, &mut card);
            card.upgrades.push(upgrade);
            let mut state = template.clone();
            state.ships.get_mut(&1).unwrap().card = Some(card);
            pairs += 1;
            for b in [false, true].into_iter().take(1 + usize::from(dual)) {
                if b {
                    state.ships.get_mut(&1).unwrap().flipped.insert(index);
                }
                let ship = &state.ships[&1];
                let card = ship.card.as_ref().unwrap();
                let expected = data.upgrade_program(&u.xws, b).unwrap_or(&empty);
                assert!(
                    rules::ability::slots(ship).contains(&slot),
                    "{} + {}",
                    p.xws,
                    u.xws
                );
                assert_eq!(
                    rules::ability::program(&state, ship, slot),
                    Some(expected),
                    "{} + {}",
                    p.xws,
                    u.xws
                );
                let printed = card.bar.iter().flatten().chain(
                    card.upgrades
                        .iter()
                        .enumerate()
                        .flat_map(|(i, v)| &v.bar[usize::from(ship.flipped.contains(&(i as u8)))]),
                );
                assert!(
                    rules::printed_bar(ship).eq(printed.copied()),
                    "{} + {}",
                    p.xws,
                    u.xws
                );
                sides += 1;
            }
        }
    }
    assert_eq!(pairs, data.pilots.len() * data.upgrades.len());
    eprintln!("Bindings: {pairs} pilot/upgrade pairs, {sides} sides");
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn every_pilot_imports_spawns_and_replays_with_printed_loadout() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let points = data.points_set(None).unwrap();
    let mut equipped = 0;
    let mut cards = 0;
    for p in &data.pilots {
        let key = &p.xws;
        let input = serde_json::json!({
            "faction": p.faction,
            "pilots": [{"id": key, "ship": p.ship}]
        });
        let (_, imported) = icewing_data::squad::import(&input.to_string(), &data, None)
            .unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let squad = imported.squad;
        assert!(icewing_data::squad::matches_pack(&squad, &data), "{key}");
        let pilot = &squad.ships[0];
        assert_eq!(&pilot.pilot.xws, key);
        let expected = p
            .standard_loadout
            .as_deref()
            .or_else(|| points.pilots.get(key)?.standard_loadout.as_deref())
            .unwrap_or_default();
        assert_eq!(pilot.upgrades.len(), expected.len(), "{key}");
        let initial = GameState::new(GameId([42; 16]));
        let mut state = initial.clone();
        let (entry, _) = execute(
            &mut state,
            PlayerId::Host,
            Action::SpawnSquad {
                player: PlayerId::Host,
                squad: squad.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{key}: {e:?}"));
        state.validate().unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let ship = &state.ships[&1];
        assert_eq!(ship.card.as_ref(), Some(pilot), "{key}");
        for (counter, value) in [
            (Counter::Hull, pilot.hull),
            (Counter::Shields, pilot.shields),
            (Counter::Charges, pilot.charges),
            (Counter::Force, pilot.force),
        ] {
            assert_eq!(ship.counter(counter), value, "{key}: {counter:?}");
        }
        for (i, (u, id)) in pilot.upgrades.iter().zip(expected).enumerate() {
            let source = data.upgrade(id).unwrap();
            assert_eq!(u.card.xws, source.xws, "{key}: {id}");
            assert_eq!(
                ship.counter(Counter::UpgradeCharges(i as u8)),
                u.charges,
                "{key}: {id}"
            );
            assert_eq!(
                rules::ability::program(&state, ship, CardSlot::Upgrade(i as u8)),
                Some(&u.program),
                "{key}: {id}"
            );
        }
        let restored = replay(initial, &[entry]).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        assert_eq!(state_hash(&restored), state_hash(&state), "{key}");
        equipped += usize::from(!expected.is_empty());
        cards += expected.len();
    }
    assert!(equipped > 0);
    eprintln!(
        "XWS: {} pilots, {equipped} with {cards} fixed upgrades",
        data.pilots.len()
    );
}

#[derive(Debug, Default)]
struct Counts {
    pilots: usize,
    upgrades: usize,
    reverse_sides: usize,
    abilities: usize,
    wrong_actor: usize,
    wrong_window: usize,
    invalid_index: usize,
}

fn fixture(card: ShipCard) -> GameState {
    let mut s = GameState::new(GameId([42; 16]));
    let squad = Squad {
        name: String::new(),
        faction: card.faction.clone(),
        points_set: "XWA".into(),
        points: card.points,
        ships: vec![card],
        extras: vec![],
    };
    execute(
        &mut s,
        PlayerId::Host,
        Action::SpawnSquad {
            player: PlayerId::Host,
            squad,
        },
    )
    .unwrap();
    assert!(s.abilities.moments.is_empty());
    s
}

fn wrong_window(when: &When, phase: Phase) -> bool {
    match when {
        When::Setup => phase != Phase::Setup,
        When::Phase(p, _) => phase != *p,
        When::Window(Window::BeforeActivate) => phase != Phase::Activation,
        When::Window(Window::BeforeEngage | Window::AtInitiative(_) | Window::DeclareAttack) => {
            phase != Phase::Engagement
        }
        When::Window(Window::BeforeDrop) => phase != Phase::System,
        // Brak zdarzeń, walki, decyzji, kroku akcji i przyznanych akcji.
        When::Window(_) | When::Action(_) | When::Event(..) => true,
    }
}

fn probe(s: &mut GameState, key: &str, slot: CardSlot, counts: &mut Counts) {
    for phase in [
        Phase::Setup,
        Phase::Planning,
        Phase::System,
        Phase::Activation,
        Phase::Engagement,
        Phase::End,
    ] {
        s.phase = phase;
        let before = state_hash(s);
        let deny = |who, action: Action| {
            let result =
                rules::validate_live(s, who, &action).and_then(|_| rules::check(s, who, &action));
            assert!(result.is_err(), "{key} {phase:?}: {who:?} {action:?}");
        };
        let invoke = |ability| Action::UseCardAbility {
            ship: 1,
            card: slot,
            ability,
        };
        deny(PlayerId::Host, invoke(u8::MAX));
        counts.invalid_index += 1;
        let program = rules::ability::program(s, &s.ships[&1], slot);
        let abilities = program.map(|p| p.abilities.as_slice()).unwrap_or_default();
        if phase == Phase::Setup {
            counts.abilities += abilities.len();
        }
        for (i, spec) in abilities.iter().enumerate() {
            let action = invoke(i as u8);
            deny(PlayerId::Guest, action.clone());
            counts.wrong_actor += 1;
            if spec.mode == Mode::Must || wrong_window(&spec.when, phase) {
                deny(PlayerId::Host, action);
                counts.wrong_window += 1;
            }
        }
        deny(
            PlayerId::Host,
            Action::AbilityInput {
                input: AbilityInput::Done,
            },
        );
        assert_eq!(before, state_hash(s));
    }
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn all_cards_reject_forbidden_inputs() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let catalog = PackCatalog::new(&data, None);
    let carrier = catalog.pilot("lukeskywalker").unwrap().unwrap();
    let template = fixture(carrier.clone());
    let mut counts = Counts::default();
    for p in &data.pilots {
        let card = catalog.pilot(&p.xws).unwrap().unwrap();
        card.check().unwrap();
        let mut s = template.clone();
        s.ships.get_mut(&1).unwrap().card = Some(card);
        counts.pilots += 1;
        probe(&mut s, &p.xws, CardSlot::Pilot, &mut counts);
        probe(&mut s, &p.xws, CardSlot::ShipAbility, &mut counts);
    }
    for u in &data.upgrades {
        let mut card = carrier.clone();
        let upgrade = catalog.upgrade(&u.xws, "", &card).unwrap();
        let dual = upgrade.dual;
        card.upgrades = vec![upgrade];
        let mut s = template.clone();
        s.ships.get_mut(&1).unwrap().card = Some(card);
        counts.upgrades += 1;
        for side in 0..=usize::from(dual) {
            if side == 1 {
                s.ships.get_mut(&1).unwrap().flipped.insert(0);
                counts.reverse_sides += 1;
            }
            let ship = &s.ships[&1];
            let card = ship.card.as_ref().unwrap();
            let upgrade = &card.upgrades[0];
            let expected = if side == 0 {
                &upgrade.program
            } else {
                &upgrade.program_b
            };
            let slot = CardSlot::Upgrade(0);
            assert_eq!(
                rules::ability::program(&s, ship, slot),
                Some(expected),
                "{}",
                u.xws
            );
            let bar = card.bar.iter().flatten().chain(&upgrade.bar[side]).copied();
            assert!(rules::printed_bar(ship).eq(bar), "{}", u.xws);
            probe(&mut s, &u.xws, slot, &mut counts);
        }
    }
    assert!(counts.abilities > 0 && counts.reverse_sides > 0);
    eprintln!("{counts:?}");
}
