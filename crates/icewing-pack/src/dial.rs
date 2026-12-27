//! Konwersja tarcz: kody xwing-data2 (`"3TW"`) i kody modu (`"wtl3"`) na `DialEntry`.

use icewing_data::{Bearing, DialEntry, Difficulty};

/// Kod xwing-data2: prędkość, litera kierunku, kolor (`^[0-5][ABDEFKLNOPRSTY][RWBP]$`).
pub fn from_xwd2(code: &str) -> Result<DialEntry, String> {
    let b = code.as_bytes();
    if b.len() != 3 || !b[0].is_ascii_digit() {
        return Err(format!("zły kod tarczy xwing-data2: {code}"));
    }
    let speed = b[0] - b'0';
    let bearing = match b[1] {
        b'O' => Bearing::Stationary,
        b'F' => Bearing::Straight,
        b'B' => Bearing::BankLeft,
        b'N' => Bearing::BankRight,
        b'T' => Bearing::TurnLeft,
        b'Y' => Bearing::TurnRight,
        b'K' => Bearing::Koiogran,
        b'L' => Bearing::SegnorLeft,
        b'P' => Bearing::SegnorRight,
        b'E' => Bearing::TallonLeft,
        b'R' => Bearing::TallonRight,
        b'S' => Bearing::ReverseStraight,
        b'A' => Bearing::ReverseBankLeft,
        b'D' => Bearing::ReverseBankRight,
        _ => return Err(format!("nieznany kierunek w kodzie tarczy: {code}")),
    };
    let difficulty = match b[2] {
        b'B' => Difficulty::Blue,
        b'W' => Difficulty::White,
        b'R' => Difficulty::Red,
        b'P' => Difficulty::Purple,
        _ => return Err(format!("nieznany kolor w kodzie tarczy: {code}")),
    };
    Ok(normalize(DialEntry {
        speed,
        bearing,
        difficulty,
    }))
}

/// Prędkość 0 na wprost to postój (oba źródła zapisują go różnie).
fn normalize(mut e: DialEntry) -> DialEntry {
    if e.speed == 0 && e.bearing == Bearing::Straight {
        e.bearing = Bearing::Stationary;
    }
    e
}

/// Kod modu z `move_set`: kolor (w/b/r/p), typ (`s`, `k`, `b<l|r|e>`, `t<l|r|e>`), prędkość,
/// sufiks (`s` segnor, `t` tallon, `r` wstecz). `e` znaczy lewo (Movement\README.md).
pub fn from_mod(code: &str) -> Result<DialEntry, String> {
    let err = || format!("nieobsługiwany kod manewru modu: {code}");
    let mut chars = code.chars().peekable();
    let difficulty = match chars.next().ok_or_else(err)? {
        'w' => Difficulty::White,
        'b' => Difficulty::Blue,
        'r' => Difficulty::Red,
        'p' => Difficulty::Purple,
        _ => return Err(err()),
    };
    let kind = chars.next().ok_or_else(err)?;
    let dir = match kind {
        'b' | 't' => match chars.next().ok_or_else(err)? {
            'l' | 'e' => Some(false),
            'r' => Some(true),
            _ => return Err(err()),
        },
        's' | 'k' => None,
        _ => return Err(err()),
    };
    let speed_c = chars.next().ok_or_else(err)?;
    let speed = speed_c.to_digit(10).ok_or_else(err)? as u8;
    let suffix: String = chars.collect();
    let right = dir == Some(true);
    let bearing = match (kind, suffix.as_str()) {
        ('s', "") => Bearing::Straight,
        ('s', "r") => Bearing::ReverseStraight,
        ('k', "") => Bearing::Koiogran,
        ('b', "") if right => Bearing::BankRight,
        ('b', "") => Bearing::BankLeft,
        ('b', "s") if right => Bearing::SegnorRight,
        ('b', "s") => Bearing::SegnorLeft,
        ('b', "r") if right => Bearing::ReverseBankRight,
        ('b', "r") => Bearing::ReverseBankLeft,
        ('t', "") if right => Bearing::TurnRight,
        ('t', "") => Bearing::TurnLeft,
        ('t', "t") if right => Bearing::TallonRight,
        ('t', "t") => Bearing::TallonLeft,
        _ => return Err(err()),
    };
    Ok(normalize(DialEntry {
        speed,
        bearing,
        difficulty,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xwd2_codes() {
        let e = from_xwd2("3TW").unwrap();
        assert_eq!(
            (e.speed, e.bearing, e.difficulty),
            (3, Bearing::TurnLeft, Difficulty::White)
        );
        assert_eq!(from_xwd2("4KR").unwrap().bearing, Bearing::Koiogran);
        assert_eq!(from_xwd2("0OR").unwrap().bearing, Bearing::Stationary);
        assert_eq!(from_xwd2("2LR").unwrap().bearing, Bearing::SegnorLeft);
        assert!(from_xwd2("3XW").is_err());
    }

    #[test]
    fn mod_codes_match_xwd2() {
        for (m, x) in [
            ("wtl3", "3TW"),
            ("bbr1", "1NB"),
            ("rk4", "4KR"),
            ("bs2", "2FB"),
            ("rbl3s", "3LR"),
            ("rtr3t", "3RR"),
            ("rs1r", "1SR"),
            ("rbl1r", "1AR"),
            ("rbr1r", "1DR"),
            ("rs0", "0OR"),
            ("ptl2t", "2EP"),
        ] {
            assert_eq!(from_mod(m).unwrap(), from_xwd2(x).unwrap(), "{m} vs {x}");
        }
        assert!(from_mod("xs1").is_err());
    }
}
