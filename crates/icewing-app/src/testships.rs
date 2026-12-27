//! Wbudowane statki testowe (etap 7): wymyślone nazwy, mała baza, ręcznie wpisana tarcza.
//!
//! Rdzeń zna tylko nazwę i rozmiar bazy (`Action::SpawnTestShip`); reszta (tarcza, startowe
//! liczniki, wygląd) jest tutaj i jest dopasowywana po nazwie statku. Paczka nie jest
//! potrzebna; jeśli jest, statek dostaje model wskazany w `visual`.

use icewing_core::geometry::{BaseSize, Maneuver, Move, parse_code};

/// Trudność manewru (kolor na tarczy; tylko do wyświetlania).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    Blue,
    White,
    Red,
}

/// Statek testowy.
#[derive(Debug)]
pub struct TestShip {
    pub name: &'static str,
    pub size: BaseSize,
    pub hull: u16,
    pub shields: u16,
    /// Tarcza: kody manewrów modu (`s2`, `bl1`, `k4` ...) i trudność.
    pub dial: &'static [(&'static str, Difficulty)],
    /// `xws` statku z paczki do pokazania modelu (gdy paczka z grafiką jest dostępna).
    pub visual: Option<&'static str>,
}

use Difficulty::{Blue as B, Red as R, White as W};

/// Zestaw testowy: indeks 0 domyślnie dla hosta, 1 dla gościa.
pub const CATALOG: [TestShip; 2] = [
    TestShip {
        name: "Kestrel",
        size: BaseSize::Small,
        hull: 4,
        shields: 2,
        dial: &[
            ("bl1", B),
            ("s1", B),
            ("br1", B),
            ("tl2", W),
            ("bl2", B),
            ("s2", B),
            ("br2", B),
            ("tr2", W),
            ("tl3", W),
            ("bl3", W),
            ("s3", B),
            ("br3", W),
            ("tr3", W),
            ("s4", W),
            ("k4", R),
        ],
        visual: Some("t65xwing"),
    },
    TestShip {
        name: "Wasp",
        size: BaseSize::Small,
        hull: 3,
        shields: 1,
        dial: &[
            ("tl1", W),
            ("tr1", W),
            ("tl2", B),
            ("bl2", W),
            ("s2", B),
            ("br2", W),
            ("tr2", B),
            ("tl3", W),
            ("bl3", W),
            ("s3", B),
            ("br3", W),
            ("tr3", W),
            ("k3", R),
            ("s4", B),
            ("k4", R),
            ("s5", W),
        ],
        visual: Some("tielnfighter"),
    },
];

/// Statek testowy o tej nazwie (nazwa w stanie gry = nazwa z katalogu).
pub fn by_name(name: &str) -> Option<&'static TestShip> {
    CATALOG.iter().find(|s| s.name == name)
}

/// Manewr z kodu tarczy (kody w katalogu są sprawdzane testem).
pub fn maneuver(code: &str) -> Option<Maneuver> {
    match parse_code(code) {
        Ok(Move::Maneuver(m)) => Some(m),
        _ => None,
    }
}

/// Karta pilota do testów: inicjatywa i łuki broni głównej (nazwy z danych, `Front Arc` ...).
#[cfg(test)]
pub fn test_card(pilot: &str, initiative: u8, arcs: &[&str]) -> icewing_core::squad::ShipCard {
    use icewing_core::squad::{ArcAttack, CardRef};
    let r = |name: &str| CardRef {
        xws: name.to_lowercase(),
        name: name.into(),
    };
    icewing_core::squad::ShipCard {
        pilot: r(pilot),
        ship: r("t65xwing"),
        faction: "rebelalliance".into(),
        size: BaseSize::Small,
        initiative,
        points: 4,
        loadout: 0,
        limited: 0,
        attacks: arcs
            .iter()
            .map(|a| ArcAttack {
                arc: (*a).into(),
                value: 2,
            })
            .collect(),
        agility: 2,
        hull: 3,
        shields: 0,
        charges: 0,
        force: 0,
        dial: Vec::new(),
        upgrades: Vec::new(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::allows_partial;

    #[test]
    fn every_dial_code_is_an_executable_maneuver() {
        for ship in &CATALOG {
            assert!(ship.hull > 0);
            for (code, _) in ship.dial {
                let m = maneuver(code).unwrap_or_else(|| panic!("{}: {code}", ship.name));
                // Sama kontrola parametrów ruchu dla bazy (bez liczenia pozycji).
                allows_partial(m, ship.size)
                    .unwrap_or_else(|e| panic!("{}: {code}: {e:?}", ship.name));
            }
        }
    }

    #[test]
    fn lookup_by_name() {
        assert_eq!(by_name("Wasp").map(|s| s.hull), Some(3));
        assert!(by_name("wasp").is_none());
    }
}
