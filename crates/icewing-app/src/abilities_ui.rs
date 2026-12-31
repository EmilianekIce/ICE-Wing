//! Zdolności kart (krok 10c.4, od P.5 klikane wprost wg P-D7): dane zdolności karty
//! ([`card_buttons`]), akcje kliknięć w kartę, kratkę ładunku i glif Mocy oraz manewry zamienne
//! dla sekcji `Other maneuver` menu statku.
//!
//! Trzy poziomy (PLAN.md 10c.4):
//! 1. z samych danych: wydanie ładunku karty i Mocy statku (klik w kratkę ładunku, glif Mocy;
//!    w skryptach także `UseAbility(label: "Spend charge" | "Spend Force")`);
//! 2. zdolności opisane w `data\abilities.json` (koszt -> żeton, licznik albo obrót karty);
//!    klik w kartę wykonuje jedyną albo otwiera menu przy karcie;
//! 3. karta z tekstem zdolności bez wpisu: klik w kartę = samo ogłoszenie (pusta lista `ops`),
//!    skutki gracz robi sam.
//!
//! Program niczego nie proponuje ani nie wyszarza: zasady sprawdza rdzeń, odmowa to toast.
//! Dane zdolności bierze z danych w użyciu w tej sesji (`Pack::data`), więc gość z wersją
//! hosta widzi to samo co host.

use bevy_egui::egui;
use icewing_core::action::{AbilityOp, Action};
use icewing_core::geometry::{Maneuver, ObjectId};
use icewing_core::signal::CardSlot;
use icewing_core::squad::{DialManeuver, Difficulty};
use icewing_core::state::{Counter, GameState, Ship as StateShip};
use icewing_data::abilities::CardSet;

use crate::pack::Pack;
use crate::squad_ui::difficulty_color;
use crate::text as t;

/// Jeden przycisk zdolności.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityButton {
    pub label: String,
    pub program: Option<(CardSlot, u8)>,
    pub ops: Vec<AbilityOp>,
    /// Tekst po najechaniu (moment, uwaga, skutki).
    pub hint: String,
    /// Poziom (1: z samych danych, 2: z `abilities.json`, 3: samo ogłoszenie); po nim klik
    /// w kartę wybiera zdolność (`ui2::card_view::card_click`).
    pub level: u8,
}

/// Zdolności i manewry zamienne karty z danych w użyciu (strona aktywna).
fn card_set<'a>(pack: &'a Pack, ship: &StateShip, slot: CardSlot) -> Option<&'a CardSet> {
    let data = pack.data()?;
    let card = ship.card.as_ref()?;
    match slot {
        CardSlot::Pilot => data.pilot_abilities(&card.pilot.xws),
        CardSlot::Upgrade(i) => {
            let u = card.upgrades.get(usize::from(i))?;
            data.upgrade_abilities(&u.card.xws, ship.flipped.contains(&i))
        }
        // Krok P.13.2: zdolność statku i karty stanu (interfejs P.13.6); P.13.5: karty uszkodzeń.
        CardSlot::ShipAbility
        | CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => None,
    }
}

/// Tekst zdolności karty (strona aktywna) z danych w użyciu; `None`: karta bez zdolności.
fn ability_text(pack: &Pack, ship: &StateShip, slot: CardSlot) -> Option<String> {
    let card = ship.card.as_ref()?;
    match slot {
        CardSlot::Pilot => {
            let p = pack.pilot(&card.pilot.xws)?;
            let mut parts: Vec<String> = p
                .ability
                .iter()
                .filter(|a| !a.trim().is_empty())
                .cloned()
                .collect();
            if let Some(sa) = &p.ship_ability {
                parts.push(format!("{}: {}", sa.name, sa.text));
            }
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        CardSlot::Upgrade(i) => {
            let u = card.upgrades.get(usize::from(i))?;
            let data = pack.data()?.upgrade(&u.card.xws)?;
            let side = usize::from(ship.flipped.contains(&i));
            data.sides
                .get(side)?
                .ability
                .clone()
                .filter(|a| !a.trim().is_empty())
        }
        // Krok P.13.2: interfejs P.13.6.
        CardSlot::ShipAbility
        | CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => None,
    }
}

/// Klik karty pilota obejmuje też zdolność statku. Silnik rozstrzyga legalność po kliknięciu.
pub fn dock_buttons(
    st: &GameState,
    pack: &Pack,
    ship: &StateShip,
    slot: CardSlot,
) -> Vec<AbilityButton> {
    use icewing_core::ability::{DeviceChange, Step};
    use icewing_core::geometry::device::DeviceKind;

    let mut programmed = false;
    let mut buttons = Vec::new();
    let replacement = match (slot, &ship.card) {
        (CardSlot::Upgrade(i), Some(card)) => card
            .upgrades
            .get(usize::from(i))
            .and_then(|u| pack.data()?.upgrade(&u.card.xws))
            .and_then(|u| u.sides.first()?.ship_ability.as_ref())
            .is_some_and(|sa| card.ship_ability_name.as_ref() == Some(&sa.name)),
        _ => false,
    };
    for card in std::iter::once(slot)
        .chain((slot == CardSlot::Pilot || replacement).then_some(CardSlot::ShipAbility))
    {
        let Some(p) = icewing_core::rules::ability::program(st, ship, card) else {
            continue;
        };
        programmed |= !p.abilities.is_empty() || !p.passives.is_empty();
        for (i, a) in p.abilities.iter().enumerate() {
            // Modyfikatory drugiego szablonu występują tylko przy parze
            // detonatorów. Nie filtrujemy faz ani liczby ładunków.
            if matches!(
                a.steps.as_slice(),
                [Step::AdjustDevice {
                    change: DeviceChange::LaunchFive,
                    ..
                } | Step::AdjustDevice { second: true, .. }]
            ) && !ship
                .card
                .iter()
                .flat_map(|c| &c.upgrades)
                .any(|u| u.card.xws == DeviceKind::ThermalDetonator.upgrade())
            {
                continue;
            }
            if a.mode == icewing_core::ability::Mode::May {
                buttons.push(AbilityButton {
                    program: Some((card, i as u8)),
                    label: a.label.clone(),
                    ops: vec![],
                    hint: a.label.clone(),
                    level: 2,
                });
            }
        }
    }
    if programmed {
        buttons
    } else {
        card_buttons(pack, ship, slot)
    }
}

pub fn card_buttons(pack: &Pack, ship: &StateShip, slot: CardSlot) -> Vec<AbilityButton> {
    let Some(card) = &ship.card else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let charges = match slot {
        CardSlot::Pilot => card.charges,
        CardSlot::Upgrade(i) => card
            .upgrades
            .get(usize::from(i))
            .map_or(0, |u| u.charges_on(ship.flipped.contains(&i))),
        CardSlot::ShipAbility
        | CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => 0,
    };
    if charges > 0 {
        out.push(AbilityButton {
            program: None,
            label: t::SPEND_CHARGE.into(),
            ops: vec![AbilityOp::CardCharge(-1)],
            hint: t::SPEND_CHARGE_HINT.into(),
            level: 1,
        });
    }
    if slot == CardSlot::Pilot && card.force > 0 {
        out.push(AbilityButton {
            program: None,
            label: t::SPEND_FORCE.into(),
            ops: vec![AbilityOp::Force(-1)],
            hint: t::SPEND_FORCE_HINT.into(),
            level: 1,
        });
    }
    if let Some(set) = card_set(pack, ship, slot) {
        for a in &set.abilities {
            out.push(AbilityButton {
                program: None,
                label: a.label.clone(),
                ops: a.ops.clone(),
                hint: t::ability_hint(&a.ops, a.when.as_deref(), a.note.as_deref()),
                level: 2,
            });
        }
    }
    if let Some(text) = ability_text(pack, ship, slot) {
        out.push(AbilityButton {
            program: None,
            label: t::USE_ABILITY.into(),
            ops: Vec::new(),
            hint: format!("{}\n\n{text}", t::USE_ABILITY_HINT),
            level: 3,
        });
    }
    out
}

// --- Klikanie kart i zasobów wprost (P-D7, krok P.5) ---------------------------------------------
//
// Rzędu przycisków pod kartą już nie ma: klik w kartę wybiera zdolność
// (`ui2::card_view::card_click`), klik w kratkę ładunku wydaje ładunek tej karty, klik w glif Mocy
// wydaje Moc. Zasady sprawdza rdzeń; odmowa = toast z powodem (nic nie jest wyszarzane).

/// Użycie zdolności `b` karty `slot` (klik w kartę albo pozycję menu).
pub fn use_action(ship: ObjectId, slot: CardSlot, b: &AbilityButton) -> Action {
    if let Some((card, ability)) = b.program {
        return Action::UseCardAbility {
            ship,
            card,
            ability,
        };
    }
    Action::UseAbility {
        ship,
        card: slot,
        ops: b.ops.clone(),
    }
}

/// Klik w kratkę ładunku karty `slot`: wydanie 1 ładunku tej karty.
pub fn charge_action(ship: ObjectId, slot: CardSlot) -> Action {
    Action::UseAbility {
        ship,
        card: slot,
        ops: vec![AbilityOp::CardCharge(-1)],
    }
}

/// Klik w glif Mocy statku: wydanie 1 Mocy (zapis w logu przy karcie pilota). Jedno miejsce dla
/// doku, konsoli i skryptu (`ClickForce`): w czasie walki zwraca `ModifyDice { Force }` w trakcie
/// ataku w kroku kości tego gracza.
pub fn force_action(state: &GameState, ship: ObjectId, dice: &[u8]) -> Action {
    if let Some(a) = &state.attack
        && a.step.is_modify()
        && ship
            == (if a.step.defender_acts() {
                a.defender
            } else {
                a.attacker
            })
    {
        return Action::ModifyDice {
            source: icewing_core::state::ModSource::Force,
            dice: dice.to_vec(),
        };
    }
    Action::UseAbility {
        ship,
        card: CardSlot::Pilot,
        ops: vec![AbilityOp::Force(-1)],
    }
}

/// Karta `slot` ma kratkę ładunków (ładunki na aktywnej stronie albo licznik niezerowy).
pub fn has_charges(ship: &StateShip, slot: CardSlot) -> bool {
    let Some(card) = &ship.card else {
        return false;
    };
    let (max, counter) = match slot {
        CardSlot::ShipAbility
        | CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => return false,
        CardSlot::Pilot => (card.charges, Counter::Charges),
        CardSlot::Upgrade(i) => (
            card.upgrades
                .get(usize::from(i))
                .map_or(0, |u| u.charges_on(ship.flipped.contains(&i))),
            Counter::UpgradeCharges(i),
        ),
    };
    max > 0 || ship.counter(counter) > 0
}

/// Statek ma glif Mocy (Moc na karcie albo licznik niezerowy).
pub fn has_force(ship: &StateShip) -> bool {
    ship.card.as_ref().is_some_and(|c| c.force > 0) || ship.counter(Counter::Force) > 0
}

/// Manewr zamienny z karty: manewr z kolorem i nazwa karty, która go daje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManeuverChoice {
    pub maneuver: DialManeuver,
    pub card: String,
    /// Uwaga karty do manewrów zamiennych (`options_note`).
    pub note: Option<String>,
    /// Czerwony także przy stresie (`red_while_stressed`; `ExecuteManeuverAs::keep_red`).
    pub keep_red: bool,
}

/// Manewry zamienne dla odsłoniętego manewru `revealed` (kolor `dial_color` z tarczy): z karty
/// pilota i aktywnych stron ulepszeń, bez powtórzeń i bez samego manewru odsłoniętego.
pub fn maneuver_choices(
    pack: &Pack,
    ship: &StateShip,
    revealed: &Maneuver,
    dial_color: Difficulty,
) -> Vec<ManeuverChoice> {
    let Some(card) = &ship.card else {
        return Vec::new();
    };
    let mut slots = vec![(CardSlot::Pilot, card.pilot.name.clone())];
    for (i, u) in card.upgrades.iter().enumerate() {
        if let Ok(i) = u8::try_from(i) {
            slots.push((CardSlot::Upgrade(i), u.card.name.clone()));
        }
    }
    let mut out: Vec<ManeuverChoice> = Vec::new();
    for (slot, name) in slots {
        let Some(set) = card_set(pack, ship, slot) else {
            continue;
        };
        for m in set.options_for(revealed) {
            let same = m.maneuver == *revealed && m.difficulty == dial_color;
            if same || out.iter().any(|c| c.maneuver == *m) {
                continue;
            }
            out.push(ManeuverChoice {
                maneuver: *m,
                card: name.clone(),
                note: set.options_note.clone(),
                keep_red: set.red_while_stressed,
            });
        }
    }
    out
}

/// Przycisk manewru zamiennego: kod w kolorze trudności.
pub fn choice_button(ui: &mut egui::Ui, c: &ManeuverChoice, block: Option<&str>) -> bool {
    let d = c.maneuver.difficulty;
    let text = egui::RichText::new(t::maneuver(&c.maneuver.maneuver))
        .monospace()
        .size(12.5)
        .color(difficulty_color(d));
    let resp = ui.add_enabled(block.is_none(), egui::Button::new(text));
    let mut hint = t::maneuver_choice_hint(&c.card, d);
    if let Some(n) = &c.note {
        hint = format!("{hint}\n{n}");
    }
    match block {
        Some(why) => {
            resp.on_disabled_hover_text(format!("{why}\n{hint}"));
            false
        }
        None => resp.on_hover_text(hint).clicked(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Script, Step};
    use icewing_core::{GameId, apply, state::PlayerId};

    #[test]
    #[ignore = "wymaga ICEWING_TEST_PACK z kartami XWA"]
    fn nym_trajectory_click_uses_equipped_bombs_only() {
        use crate::ui2::card_dock::card_click_for;
        use crate::ui2::card_view::{CardClick, CardKey};
        use icewing_core::fair::Secrets;
        use icewing_core::geometry::{Maneuver, Pose, device::DeviceKind};
        use icewing_core::state::Phase;
        let dir = std::path::PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap());
        let pack = Pack::new(None, icewing_update::Store::from_bundle(&dir).unwrap());
        let host = PlayerId::Host;
        for kind in [DeviceKind::ProtonBomb, DeviceKind::ThermalDetonator] {
            let list = format!(
                r#"{{"faction":"scumandvillainy","pilots":[{{"id":"captainnym","ship":"scurrgh6bomber",
                "upgrades":{{"device":["{}"],"sensor":["trajectorysimulator"],
                    "title":["havoc"],"gunner":["skilledbombardier"],"astromech":["genius"]}}}}]}}"#,
                kind.upgrade()
            );
            let (_, resolved) =
                icewing_data::squad::import(&list, pack.data().unwrap(), None).unwrap();
            let upgrades = &resolved.squad.ships[0].upgrades;
            let slot = |key| upgrades.iter().position(|u| u.card.xws == key).unwrap() as u8;
            let bomb = Counter::UpgradeCharges(slot(kind.upgrade()));
            let sensor = slot("trajectorysimulator");
            let gunner = slot("skilledbombardier");
            let genius = slot("genius");
            let game = GameId([7; 16]);
            let mut st = GameState::new(game);
            for action in [
                Action::SpawnSquad {
                    player: host,
                    squad: resolved.squad,
                },
                Action::SetPose {
                    object: 1,
                    pose: Pose::default(),
                },
                Action::SetPhase {
                    phase: Phase::System,
                    round: 1,
                },
            ] {
                apply(&mut st, host, &action).unwrap();
            }
            let click = card_click_for(&st, &pack, host, CardKey::upgrade(1, sensor));
            let CardClick::Menu(speeds) =
                card_click_for(&st, &pack, host, CardKey::upgrade(1, gunner))
            else {
                panic!("expected speed selection")
            };
            if kind == DeviceKind::ThermalDetonator {
                assert!(matches!(click, CardClick::Menu(items) if items.len() == 3));
                assert_eq!(speeds.len(), 4);
                continue;
            }
            assert_eq!(speeds.len(), 2);
            let CardClick::Use(button) = click else {
                panic!("expected direct launch")
            };
            let before = st.ships[&1].counter(bomb);
            let action = use_action(1, CardSlot::Upgrade(sensor), &button);
            let change = |i: usize| use_action(1, CardSlot::Upgrade(gunner), &speeds[i]);
            for slower in [false, true] {
                let mut launch = st.clone();
                if slower {
                    apply(&mut launch, host, &change(1)).unwrap();
                    let CardClick::Menu(choices) =
                        card_click_for(&launch, &pack, host, CardKey::upgrade(1, gunner))
                    else {
                        panic!("expected active modifier")
                    };
                    assert!(!choices[0].label.starts_with("Clear"));
                    assert!(choices[1].label.starts_with("Clear"));
                }
                apply(&mut launch, host, &action).unwrap();
                assert_eq!(launch.devices.tokens.len(), 1);
                assert_eq!(launch.devices.tokens[0].kind, kind);
                assert_eq!(
                    launch.devices.tokens[0].pose.y,
                    if slower { 205_500 } else { 245_500 }
                );
                assert_eq!(launch.ships[&1].counter(bomb), before - 1);
                assert_eq!(launch.ships[&1].counter(Counter::Charges), 1);
            }

            apply(&mut st, host, &Action::NextPhase).unwrap();
            assert_eq!(st.phase, Phase::Activation);
            let maneuver = Maneuver::straight(1);
            let mut secrets = Secrets::new(game);
            apply(&mut st, host, &secrets.commit_dial(1, maneuver, [9; 32])).unwrap();
            let reveal = secrets.reveal_dial(&st, 1).unwrap();
            apply(&mut st, host, &reveal).unwrap();
            apply(
                &mut st,
                host,
                &Action::ExecuteManeuver { ship: 1, maneuver },
            )
            .unwrap();
            assert!(apply(&mut st, host, &action).is_err());
            apply(&mut st, host, &change(0)).unwrap();
            let CardClick::Use(button) =
                card_click_for(&st, &pack, host, CardKey::upgrade(1, genius))
            else {
                panic!("expected Genius drop")
            };
            apply(
                &mut st,
                host,
                &use_action(1, CardSlot::Upgrade(genius), &button),
            )
            .unwrap();
            assert_eq!(st.devices.tokens.len(), 1);
            assert_eq!(st.devices.tokens[0].kind, kind);
            assert_eq!(st.devices.tokens[0].pose.y, st.ships[&1].pose.y - 125_500);
            assert_eq!(st.ships[&1].counter(bomb), before - 1);
            assert_eq!(st.ships[&1].counter(Counter::Charges), 1);
        }
    }

    #[test]
    fn dock_keeps_program_indices_even_outside_timing_window() {
        let script =
            Script::parse(include_str!("../../../docs/scripts/uip-ability-bonus.ron")).unwrap();
        let Step::Act(spawn) = &script.steps[0] else {
            panic!()
        };
        let mut st = GameState::new(GameId([7; 16]));
        apply(&mut st, PlayerId::Host, spawn).unwrap();
        let buttons = dock_buttons(&st, &Pack::default(), st.ship(1).unwrap(), CardSlot::Pilot);
        assert_eq!(buttons.len(), 3);
        assert_eq!(
            use_action(1, CardSlot::Pilot, &buttons[2]),
            Action::UseCardAbility {
                ship: 1,
                card: CardSlot::Pilot,
                ability: 2
            }
        );
    }
}
