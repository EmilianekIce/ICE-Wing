//! Ruchy statku bez egui (krok UI.4: przeniesione bez zmian z dawnego menu statku): tarcza
//! statku ([`dial_entries`]), nazwy ikon manewrów z modu ([`maneuver_icon_name`]) i ruchy
//! z akcji w grupach ([`move_groups`]). Etap 14 dopisuje tu swoje ruchy; konsola statku
//! (`ui2::console`) pokazuje je sama.

use std::collections::BTreeSet;

use icewing_core::geometry::{
    ActionMove, BaseSize, Bearing, Direction, Maneuver, ManeuverExtra, RollOffset, Slant,
    allows_partial,
};
use icewing_core::squad::{BarKind, Difficulty};
use icewing_core::state::Ship as StateShip;
use icewing_data::PackData;

use crate::pack::Pack;
use crate::testships;
use crate::text as t;

/// Nazwa pliku ikony manewru w `media\dials\maneuvers\` (bez rozszerzenia), albo `None`, gdy
/// dla manewru nie ma ikony (zostaje tekst). Reguła jest ta sama co w `ManeuverSetEditor.lua`
/// modu (tabela `ASSET_FILES`): `<kształt><litera koloru>.png`, litera koloru: `b` Blue,
/// `w` White, `r` Red, `p` Purple. Kształt (L = lewo, R = prawo):
///
/// | manewr | kształt | manewr | kształt |
/// |---|---|---|---|
/// | prosta `s1`-`s5` | `s` | prosta `s0` | `stop` |
/// | prosta wsteczna `s1r` | `rs` (biała: `wsr`) | koiogran `k` | `k` |
/// | łuk L/R | `be`/`br` | skręt L/R | `te`/`tr` |
/// | łuk wsteczny L/R | `re`/`rr` | pętla Segnora (łuk) L/R | `s-loope`/`s-loopr` |
/// | ślizg łuku L/R | `brz`/`bez` | skręt Segnora (`tl3s`) L/R | `tes`/`trs` |
/// | ślizg skrętu L/R | `trz`/`tez` | beczka Talona (`tl3t`) L/R | `tre`/`trr` |
///
/// Nazwy ślizgów i Talona w modzie nie pokrywają się z literami kodu ruchu, stąd tabela.
/// Inne odmiany (`ft`, `bt`, wsteczny skręt, łuk z Talonem) nie mają ikony.
///
/// Od UI.4 konsola, a od UI.7 także kolejka, rysują manewry glifami czcionki symboli (bramka
/// UI.1: ikony w interfejsie jednokolorowe jak na kartach); tabela zostaje dla ewentualnych
/// ikon na stole.
#[cfg_attr(not(test), allow(dead_code))]
pub fn maneuver_icon_name(m: &Maneuver, d: Difficulty) -> Option<String> {
    use Bearing::{Bank, Straight, Turn};
    use ManeuverExtra as X;
    let left = m.direction == Some(Direction::Left);
    let lr = |l: &'static str, r: &'static str| if left { l } else { r };
    let shape = match (m.bearing, m.extra) {
        (Straight, X::None) if m.speed == 0 => "stop",
        (Straight, X::None) => "s",
        (Straight, X::Koiogran) => "k",
        (Straight, X::Reverse) => "rs",
        _ if m.direction.is_none() => return None,
        (Bank, X::None) => lr("be", "br"),
        (Bank, X::Reverse) => lr("re", "rr"),
        (Bank, X::Segnor) => lr("s-loope", "s-loopr"),
        (Bank, X::Sideslip) => lr("brz", "bez"),
        (Turn, X::None) => lr("te", "tr"),
        (Turn, X::Segnor) => lr("tes", "trs"),
        (Turn, X::Sideslip) => lr("trz", "tez"),
        (Turn, X::Talon) => lr("tre", "trr"),
        _ => return None,
    };
    let c = match d {
        Difficulty::Blue => 'b',
        Difficulty::White => 'w',
        Difficulty::Red => 'r',
        Difficulty::Purple => 'p',
    };
    // Biała prosta wsteczna: w modzie plik nazywa się `wsr`, nie `rsw`.
    if shape == "rs" && d == Difficulty::White {
        return Some("wsr".to_string());
    }
    Some(format!("{shape}{c}"))
}

/// Tarcza statku: z karty z eskadry albo z katalogu statków testowych.
pub fn dial_entries(
    st: &icewing_core::state::GameState,
    id: icewing_core::geometry::ObjectId,
) -> Option<Vec<(Maneuver, Difficulty)>> {
    let ship = st.ship(id)?;
    match &ship.card {
        Some(c) => Some(
            c.dial
                .iter()
                .map(|d| {
                    (
                        d.maneuver,
                        icewing_core::rules::maneuver_difficulty(st, id, d.maneuver),
                    )
                })
                .collect(),
        ),
        None => testships::by_name(&ship.name).map(|cat| {
            cat.dial
                .iter()
                .filter_map(|(c, d)| testships::maneuver(c).map(|m| (m, test_difficulty(*d))))
                .collect()
        }),
    }
}

fn test_difficulty(d: testships::Difficulty) -> Difficulty {
    match d {
        testships::Difficulty::Blue => Difficulty::Blue,
        testships::Difficulty::White => Difficulty::White,
        testships::Difficulty::Red => Difficulty::Red,
    }
}

// --- Ruchy z akcji ---------------------------------------------------------------------------

/// Rodzaj grupy ruchów z akcji (wyłącznie warianty `ActionMove`, które liczy rdzeń).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveSet {
    BarrelRoll,
    Boost,
    Decloak,
    EchoDecloak,
    ViperRoll,
    TurnRoll,
    BarrelRoll2,
    Boost2,
    BoostTurn,
    Adjust,
    /// Sam dopalacz prosto (Nantex w modzie).
    BoostStraight,
    /// Dopalacz skrętem 2 (Daredevil razem z dopalaczem 2).
    BoostTurn2,
}

/// Kolejność grup w menu.
const MOVE_SETS: [MoveSet; 12] = [
    MoveSet::BarrelRoll,
    MoveSet::Boost,
    MoveSet::Decloak,
    MoveSet::EchoDecloak,
    MoveSet::ViperRoll,
    MoveSet::TurnRoll,
    MoveSet::BarrelRoll2,
    MoveSet::Boost2,
    MoveSet::BoostTurn,
    MoveSet::BoostTurn2,
    MoveSet::BoostStraight,
    MoveSet::Adjust,
];

/// Dodatkowe grupy ruchów z kodów menu modu.
/// `Adjust` nie ma źródła w danych: zostaje pod `All moves`. `Dare` razem z `2B` daje też
/// skręt 2 (`BoostLT2Btn`), to dopisuje [`allowed_sets`]. Kody `Ail` (lotki: w modzie manewry
/// `s1`/`bl1`/`br1`, nie dopalacz) i `Piv` (obrót w miejscu) nie mają wariantu `ActionMove`
/// w rdzeniu, więc w menu ich nie ma (etap 14).
const ACTION_SETS: &[(&str, MoveSet)] = &[
    ("mod:BR", MoveSet::BarrelRoll),
    ("mod:B", MoveSet::Boost),
    ("mod:CL", MoveSet::Decloak),
    ("mod:VR", MoveSet::ViperRoll),
    ("mod:TR", MoveSet::TurnRoll),
    ("mod:2BR", MoveSet::BarrelRoll2),
    ("mod:2B", MoveSet::Boost2),
    ("mod:Dare", MoveSet::BoostTurn),
    // `UnassignedDial.lua`: Nantex włącza beczkę i tylko przycisk dopalacza prosto.
    ("mod:Nantex", MoveSet::BarrelRoll),
    ("mod:Nantex", MoveSet::BoostStraight),
];

pub fn set_for_action(kind: BarKind) -> Option<MoveSet> {
    match kind {
        BarKind::BarrelRoll => Some(MoveSet::BarrelRoll),
        BarKind::Boost => Some(MoveSet::Boost),
        BarKind::Standard(icewing_core::state::ActionKind::Cloak) => Some(MoveSet::Decloak),
        _ => None,
    }
}

/// Piloci "Echo" (klucze `xws` w danych): w modzie (`Token/Cloak.lua`) mają odsłonięcie Echo,
/// a pilot `echo` nie ma zwykłego odsłonięcia bokiem.
const ECHO_PILOTS: [&str; 2] = ["echo", "echo-ssl"];

/// Grupa ruchów w menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveGroup {
    /// Rodzaj grupy (symbol na przycisku konsoli).
    pub set: MoveSet,
    pub label: &'static str,
    /// Etykieta przycisku i ruch (dla ruchów z wyrównaniem: wyrównanie środkowe; wybór
    /// wyrównania jest w podglądzie).
    pub moves: Vec<(String, ActionMove)>,
    /// Ruch daje statkowi pasek akcji albo karta; pozostałe są pod `All moves`.
    pub allowed: bool,
}

fn set_label(s: MoveSet) -> &'static str {
    match s {
        MoveSet::BarrelRoll => t::MOVE_BARREL_ROLL,
        MoveSet::Boost => t::MOVE_BOOST,
        MoveSet::Decloak => t::MOVE_DECLOAK,
        MoveSet::EchoDecloak => t::MOVE_ECHO_DECLOAK,
        MoveSet::ViperRoll => t::MOVE_VIPER_ROLL,
        MoveSet::TurnRoll => t::MOVE_TURN_ROLL,
        MoveSet::BarrelRoll2 => t::MOVE_BARREL_ROLL_2,
        MoveSet::BoostStraight => t::MOVE_BOOST_STRAIGHT,
        MoveSet::BoostTurn2 => t::MOVE_BOOST_TURN_2,
        MoveSet::Boost2 => t::MOVE_BOOST_2,
        MoveSet::BoostTurn => t::MOVE_BOOST_TURN,
        MoveSet::Adjust => t::MOVE_ADJUST,
    }
}

const SIDES: [Direction; 2] = [Direction::Left, Direction::Right];
const SLANTED: [(Direction, Slant); 4] = [
    (Direction::Left, Slant::Forward),
    (Direction::Left, Slant::Backward),
    (Direction::Right, Slant::Forward),
    (Direction::Right, Slant::Backward),
];

pub(crate) fn boosts(speed: u8) -> Vec<(String, ActionMove)> {
    [
        (Bearing::Bank, Some(Direction::Left)),
        (Bearing::Straight, None),
        (Bearing::Bank, Some(Direction::Right)),
    ]
    .into_iter()
    .map(|(bearing, direction)| {
        (
            t::boost_button(bearing, direction),
            ActionMove::Boost {
                bearing,
                direction,
                speed,
            },
        )
    })
    .collect()
}

/// Ruchy grupy (dla ruchów z wyrównaniem: wyrównanie środkowe).
pub(crate) fn set_moves(s: MoveSet) -> Vec<(String, ActionMove)> {
    let c = RollOffset::Center;
    match s {
        MoveSet::BarrelRoll | MoveSet::BarrelRoll2 => {
            let length = if s == MoveSet::BarrelRoll2 { 2 } else { 1 };
            SIDES
                .iter()
                .map(|&direction| {
                    (
                        t::side_button(direction).to_string(),
                        ActionMove::BarrelRoll {
                            direction,
                            length,
                            offset: c,
                        },
                    )
                })
                .collect()
        }
        MoveSet::Boost => boosts(1),
        MoveSet::Boost2 => boosts(2),
        MoveSet::BoostTurn | MoveSet::BoostTurn2 => {
            let speed = if s == MoveSet::BoostTurn2 { 2 } else { 1 };
            SIDES
                .iter()
                .map(|&d| {
                    (
                        t::boost_button(Bearing::Turn, Some(d)),
                        ActionMove::Boost {
                            bearing: Bearing::Turn,
                            direction: Some(d),
                            speed,
                        },
                    )
                })
                .collect()
        }
        MoveSet::BoostStraight => boosts(1)
            .into_iter()
            .filter(|(_, m)| {
                matches!(
                    m,
                    ActionMove::Boost {
                        bearing: Bearing::Straight,
                        ..
                    }
                )
            })
            .collect(),
        MoveSet::Decloak => {
            let mut v: Vec<(String, ActionMove)> = SIDES
                .iter()
                .map(|&direction| {
                    (
                        t::side_button(direction).to_string(),
                        ActionMove::Decloak {
                            direction,
                            offset: c,
                        },
                    )
                })
                .collect();
            v.push((t::FORWARD_BUTTON.to_string(), ActionMove::DecloakForward));
            v
        }
        MoveSet::EchoDecloak => {
            let mut v: Vec<(String, ActionMove)> = SLANTED
                .iter()
                .map(|&(direction, slant)| {
                    (
                        t::slant_button(direction, slant),
                        ActionMove::EchoDecloak {
                            direction,
                            slant,
                            offset: c,
                        },
                    )
                })
                .collect();
            v.extend(SIDES.iter().map(|&direction| {
                (
                    t::echo_forward_button(direction),
                    ActionMove::EchoDecloakForward { direction },
                )
            }));
            v
        }
        MoveSet::ViperRoll => SLANTED
            .iter()
            .map(|&(direction, slant)| {
                (
                    t::slant_button(direction, slant),
                    ActionMove::ViperRoll {
                        direction,
                        slant,
                        length: 1,
                        offset: c,
                    },
                )
            })
            .collect(),
        MoveSet::TurnRoll => SLANTED
            .iter()
            .map(|&(direction, slant)| {
                (
                    t::slant_button(direction, slant),
                    ActionMove::ViperTurnRoll {
                        direction,
                        slant,
                        offset: c,
                    },
                )
            })
            .collect(),
        MoveSet::Adjust => [true, false]
            .into_iter()
            .map(|forward| {
                (
                    t::adjust_button(forward).to_string(),
                    ActionMove::Adjust { forward },
                )
            })
            .collect(),
    }
}

/// Nazwy akcji z jednej akcji danych (z akcją powiązaną).
/// Bez paska (statek testowy) pokazujemy wszystkie grupy.
fn allowed_sets(data: Option<&PackData>, ship: &StateShip) -> Option<BTreeSet<MoveSet>> {
    let card = ship.card.as_ref()?;
    card.bar.as_ref()?;
    let mut sets: BTreeSet<_> = icewing_core::rules::printed_bar(ship)
        .filter_map(|e| set_for_action(e.kind))
        .collect();
    if let Some(data) = data {
        let codes = data
            .pilot(&card.pilot.xws)
            .into_iter()
            .flat_map(|p| &p.mod_data.action_menu)
            .chain(
                card.upgrades
                    .iter()
                    .filter_map(|u| data.upgrade(&u.card.xws))
                    .flat_map(|u| &u.mod_data.add_actions),
            );
        for code in codes {
            sets.extend(
                ACTION_SETS
                    .iter()
                    .filter(|(k, _)| k.strip_prefix("mod:") == Some(code.as_str()))
                    .map(|(_, set)| *set),
            );
        }
    }
    // Odsłonięcie Echo: po kluczu pilota z danych (nie po nazwie).
    if ECHO_PILOTS.contains(&card.pilot.xws.as_str()) {
        sets.insert(MoveSet::EchoDecloak);
        if card.pilot.xws == "echo" {
            sets.remove(&MoveSet::Decloak);
        }
    }
    if card
        .program
        .passives
        .iter()
        .any(|p| p.hook == icewing_core::ability::Hook::TurnBoost)
    {
        sets.insert(MoveSet::BoostTurn);
    }
    if sets.contains(&MoveSet::BoostTurn) && sets.contains(&MoveSet::Boost2) {
        sets.insert(MoveSet::BoostTurn2);
    }
    Some(sets)
}

/// Ruchy z akcji dostępne dla statku, w grupach. Źródło wariantów: wyłącznie `ActionMove`
/// rdzenia, które istnieją dla tej bazy. `allowed` z danych w użyciu (pasek akcji pilota,
/// akcje i dary ulepszeń, menu akcji modu). Etap 14 dopisuje tu swoje ruchy.
pub fn move_groups(pack: &Pack, ship: &StateShip) -> Vec<MoveGroup> {
    groups_for(pack.data(), ship)
}

fn groups_for(data: Option<&PackData>, ship: &StateShip) -> Vec<MoveGroup> {
    let allowed = allowed_sets(data, ship);
    MOVE_SETS
        .iter()
        .filter_map(|&s| {
            let moves: Vec<(String, ActionMove)> = set_moves(s)
                .into_iter()
                .filter(|(_, m)| exists_for(*m, ship.size))
                .collect();
            (!moves.is_empty()).then(|| MoveGroup {
                set: s,
                label: set_label(s),
                moves,
                allowed: allowed.as_ref().is_none_or(|a| a.contains(&s)),
            })
        })
        .collect()
}

/// Ruch istnieje dla tej bazy (np. beczki StarVipera tylko mała baza). Sprawdza tylko
/// parametry, bez liczenia pozycji.
fn exists_for(m: ActionMove, size: BaseSize) -> bool {
    allows_partial(m, size).is_ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use icewing_core::action::Action;
    use icewing_core::geometry::Pose;
    use icewing_core::reducer::apply;
    use icewing_core::state::{GameId, GameState, PlayerId};

    use super::*;

    #[test]
    fn icon_names_follow_mod_table() {
        use icewing_core::geometry::{Move, parse_code};
        let name = |code: &str, d| {
            let Ok(Move::Maneuver(m)) = parse_code(code) else {
                panic!("kod {code}")
            };
            maneuver_icon_name(&m, d)
        };
        let (b, w, r, p) = (
            Difficulty::Blue,
            Difficulty::White,
            Difficulty::Red,
            Difficulty::Purple,
        );
        assert_eq!(name("s3", b).as_deref(), Some("sb"));
        assert_eq!(name("s0", r).as_deref(), Some("stopr"));
        assert_eq!(name("k4", r).as_deref(), Some("kr"));
        assert_eq!(name("bl2", w).as_deref(), Some("bew"));
        assert_eq!(name("br1", b).as_deref(), Some("brb"));
        assert_eq!(name("tl3", r).as_deref(), Some("ter"));
        assert_eq!(name("tr2", p).as_deref(), Some("trp"));
        assert_eq!(name("s1r", r).as_deref(), Some("rsr"));
        assert_eq!(name("s1r", w).as_deref(), Some("wsr"));
        assert_eq!(name("bl1r", r).as_deref(), Some("rer"));
        assert_eq!(name("br3s", r).as_deref(), Some("s-looprr"));
        assert_eq!(name("bl3s", w).as_deref(), Some("s-loopew"));
        assert_eq!(name("tl3t", r).as_deref(), Some("trer"));
        assert_eq!(name("tr3t", b).as_deref(), Some("trrb"));
        assert_eq!(name("tl3s", w).as_deref(), Some("tesw"));
        assert_eq!(name("bl1z", w).as_deref(), Some("brzw"));
        assert_eq!(name("tr1z", w).as_deref(), Some("tezw"));
        assert_eq!(name("tl3ft", w), None);
    }

    #[test]
    fn icon_files_exist_in_built_pack() {
        use icewing_core::geometry::{Move, parse_code};
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../pack/media");
        if !dir.is_dir() {
            return; // paczka jest poza repo
        }
        let codes = [
            "s0", "s3", "k3", "bl2", "br2", "tl3", "tr3", "s1r", "bl1r", "br1r", "bl3s", "br3s",
            "tl3t", "tr3t", "tl3s", "tr3s", "bl1z", "br1z", "tl1z", "tr1z",
        ];
        for code in codes {
            let Ok(Move::Maneuver(m)) = parse_code(code) else {
                panic!("kod {code}")
            };
            for d in [
                Difficulty::Blue,
                Difficulty::White,
                Difficulty::Red,
                Difficulty::Purple,
            ] {
                if let Some(n) = maneuver_icon_name(&m, d) {
                    let f = dir.join(format!("dials/maneuvers/{n}.png"));
                    // `wsr` jest tylko dla białej; inne kolory prostej wstecznej mają `rs?`.
                    assert!(f.is_file(), "brak {} dla {code}", f.display());
                }
            }
        }
    }

    fn fixture() -> PackData {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        PackData::load(&dir).expect("fikstura paczki")
    }

    fn squad_state(data: &PackData, upgrades: &str) -> GameState {
        let list = format!(
            r#"{{"faction": "rebelalliance", "name": "T", "points": 10,
                "pilots": [{{"id": "aceone", "ship": "testwing", "upgrades": {upgrades}}}]}}"#
        );
        let (_, r) = icewing_data::squad::import(&list, data, None).expect("import");
        let mut st = GameState::new(GameId([5; 16]));
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnSquad {
                player: PlayerId::Host,
                squad: r.squad,
            },
        )
        .unwrap();
        st
    }

    fn group<'a>(gs: &'a [MoveGroup], label: &str) -> &'a MoveGroup {
        gs.iter().find(|g| g.label == label).unwrap()
    }

    #[test]
    fn move_groups_follow_card_actions() {
        let data = fixture();
        // Pilot z beczką na pasku akcji, bez dopalacza.
        let st = squad_state(&data, "{}");
        let ship = st.ships.values().next().unwrap();
        let gs = groups_for(Some(&data), ship);
        assert!(group(&gs, t::MOVE_BARREL_ROLL).allowed);
        assert!(!group(&gs, t::MOVE_BOOST).allowed);
        assert!(!group(&gs, t::MOVE_DECLOAK).allowed);
        // Ulepszenie z darem akcji Boost dodaje dopalacz.
        let st = squad_state(&data, r#"{"talent": ["boostcoil"]}"#);
        let ship = st.ships.values().next().unwrap();
        let gs = groups_for(Some(&data), ship);
        assert!(group(&gs, t::MOVE_BOOST).allowed);
        assert!(group(&gs, t::MOVE_BARREL_ROLL).allowed);
    }

    /// Kody menu akcji modu: Nantex = beczka i sam dopalacz prosto; Dare z 2B = też skręt 2.
    #[test]
    fn mod_action_codes_map_to_groups() {
        let base = fixture();

        let with_codes = |codes: &[&str]| {
            let mut data = base.clone();
            for p in &mut data.pilots {
                p.actions.clear();
                p.mod_data.action_menu = codes.iter().map(|c| c.to_string()).collect();
            }
            data.reindex().unwrap();
            let st = squad_state(&data, "{}");
            groups_for(Some(&data), st.ships.values().next().unwrap())
        };
        let gs = with_codes(&["Nantex"]);
        assert!(group(&gs, t::MOVE_BARREL_ROLL).allowed);
        assert!(!group(&gs, t::MOVE_BOOST).allowed);
        let straight = group(&gs, t::MOVE_BOOST_STRAIGHT);
        assert!(straight.allowed);
        assert_eq!(straight.moves.len(), 1);
        let gs = with_codes(&["Dare", "2B"]);
        assert!(group(&gs, t::MOVE_BOOST_TURN).allowed);
        assert!(group(&gs, t::MOVE_BOOST_TURN_2).allowed);
        assert!(!group(&gs, t::MOVE_BOOST).allowed);
        let gs = with_codes(&["Dare"]);
        assert!(!group(&gs, t::MOVE_BOOST_TURN_2).allowed);
    }

    #[test]
    fn ship_without_card_data_has_all_groups() {
        let mut st = GameState::new(GameId([6; 16]));
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "Kestrel".into(),
            },
        )
        .unwrap();
        let ship = &st.ships[&1];
        let gs = groups_for(None, ship);
        assert_eq!(gs.len(), MOVE_SETS.len());
        assert!(gs.iter().all(|g| g.allowed));
        // Duża baza: bez beczek StarVipera, Echo i beczki [2].
        let mut big = ship.clone();
        big.size = BaseSize::Large;
        let labels: Vec<&str> = groups_for(None, &big).iter().map(|g| g.label).collect();
        assert!(!labels.contains(&t::MOVE_VIPER_ROLL), "{labels:?}");
        assert!(labels.contains(&t::MOVE_BARREL_ROLL), "{labels:?}");
    }
}
