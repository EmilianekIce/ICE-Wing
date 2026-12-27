//! Negatywne próby całego katalogu w sześciu fazach bez otwartego okna.
//! Każde ulepszenie badamy w izolacji. Syntetyczny nośnik nie jest listą turniejową.
use std::path::PathBuf;

use icewing_core::ability::{Mode, When, Window};
use icewing_core::action::{AbilityInput, Action};
use icewing_core::log::execute;
use icewing_core::rules;
use icewing_core::signal::CardSlot;
use icewing_core::squad::{ShipCard, Squad};
use icewing_core::state::{GameId, GameState, Phase, PlayerId, state_hash};
use icewing_core::xws::Catalog;
use icewing_data::{PackData, squad::PackCatalog};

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
