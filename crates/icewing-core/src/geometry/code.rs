//! Kody ruchów modu TTS (`s2`, `bl1`, `tr3t`, `rr1`, `vrf2`...): parser i zapis.
//!
//! Gramatyka jak wzorce `XW_cmd.AddCommand` w `Global.lua` i dekoder `MoveData.DecodeInfo`;
//! `e` jako kierunek znaczy lewo. Kody, które mod przyjmuje, ale nie umie wykonać (brak cyfry
//! przesunięcia w `c`/`e`/`vt`, stare `x...`), są odrzucane. Zapis (`Display`) daje postać
//! kanoniczną, którą parser czyta z powrotem na ten sam ruch.

use core::fmt;

use super::moves::{
    ActionMove, Bearing, Direction, Maneuver, ManeuverExtra, Move, RollOffset, Slant,
};

/// Błąd parsowania kodu ruchu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeError {
    /// Kod nie pasuje do gramatyki.
    Syntax,
    /// Kod istnieje w modzie, ale nie jest obsługiwany (stare beczki `x[rle][fb]?`, które w modzie
    /// nie mają ustawionej cechy pełnego ruchu i zawsze kończą się nakładaniem).
    Unsupported,
}

/// Parsuje kod ruchu modu. Wielkość liter i spacje na brzegach są ignorowane.
pub fn parse_code(code: &str) -> Result<Move, CodeError> {
    let lower = code.trim().to_ascii_lowercase();
    let b = lower.as_bytes();
    let (&first, rest) = b.split_first().ok_or(CodeError::Syntax)?;
    match first {
        b's' | b'k' => straight(first == b'k', rest),
        b'b' => arc(Bearing::Bank, rest),
        b't' => arc(Bearing::Turn, rest),
        b'r' => roll(rest),
        b'v' => match rest.split_first() {
            Some((b't', r)) => viper_turn(r),
            _ => viper(rest),
        },
        b'c' => decloak(rest),
        b'e' => echo(rest),
        b'a' => match rest {
            b"1" => Ok(ActionMove::Adjust { forward: true }.into()),
            b"2" => Ok(ActionMove::Adjust { forward: false }.into()),
            _ => Err(CodeError::Syntax),
        },
        b'x' => Err(CodeError::Unsupported),
        _ => Err(CodeError::Syntax),
    }
}

fn digit(c: u8, range: core::ops::RangeInclusive<u8>) -> Result<u8, CodeError> {
    let d = c.wrapping_sub(b'0');
    if c.is_ascii_digit() && range.contains(&d) {
        Ok(d)
    } else {
        Err(CodeError::Syntax)
    }
}

fn direction(c: u8) -> Result<Direction, CodeError> {
    match c {
        b'r' => Ok(Direction::Right),
        b'l' | b'e' => Ok(Direction::Left),
        _ => Err(CodeError::Syntax),
    }
}

fn slant(c: u8) -> Result<Slant, CodeError> {
    match c {
        b'f' => Ok(Slant::Forward),
        b'b' => Ok(Slant::Backward),
        _ => Err(CodeError::Syntax),
    }
}

fn offset(c: Option<&u8>) -> Result<RollOffset, CodeError> {
    match c {
        None | Some(b'2') => Ok(RollOffset::Center),
        Some(b'1') => Ok(RollOffset::Forward),
        Some(b'3') => Ok(RollOffset::Backward),
        Some(_) => Err(CodeError::Syntax),
    }
}

fn required_offset(c: Option<&u8>) -> Result<RollOffset, CodeError> {
    c.ok_or(CodeError::Syntax).and_then(|c| offset(Some(c)))
}

/// `[sk][0-5]r?`, `s[1-5]b`. Jak w modzie `k` ma pierwszeństwo przed sufiksem `r`.
fn straight(koiogran: bool, rest: &[u8]) -> Result<Move, CodeError> {
    let (&d, suffix) = rest.split_first().ok_or(CodeError::Syntax)?;
    let speed = digit(d, 0..=5)?;
    let m = Maneuver::straight(speed);
    match (koiogran, suffix) {
        (true, b"" | b"r") => Ok(m.with_extra(ManeuverExtra::Koiogran).into()),
        (false, b"") => Ok(m.into()),
        (false, b"r") => Ok(m.with_extra(ManeuverExtra::Reverse).into()),
        (false, b"b") if speed >= 1 => Ok(ActionMove::Boost {
            bearing: Bearing::Straight,
            direction: None,
            speed,
        }
        .into()),
        _ => Err(CodeError::Syntax),
    }
}

/// `b[rle][0-3][strz]?`, `b[rle][1-3]b`, `t[rle][0-4](s|t|ft|bt|r|z)?`, `t[rle][1-3]b`.
fn arc(bearing: Bearing, rest: &[u8]) -> Result<Move, CodeError> {
    let [dc, sc, suffix @ ..] = rest else {
        return Err(CodeError::Syntax);
    };
    let dir = direction(*dc)?;
    let turn = bearing == Bearing::Turn;
    let speed = digit(*sc, 0..=if turn { 4 } else { 3 })?;
    let base = Maneuver {
        bearing,
        speed,
        direction: Some(dir),
        extra: ManeuverExtra::None,
    };
    let extra = match (suffix, turn) {
        (b"", _) => ManeuverExtra::None,
        (b"s", _) => ManeuverExtra::Segnor,
        (b"t", _) => ManeuverExtra::Talon,
        (b"ft", true) => ManeuverExtra::TalonForward,
        (b"bt", true) => ManeuverExtra::TalonBackward,
        (b"r", _) => ManeuverExtra::Reverse,
        (b"z", _) => ManeuverExtra::Sideslip,
        (b"b", _) if (1..=3).contains(&speed) => {
            return Ok(ActionMove::Boost {
                bearing,
                direction: Some(dir),
                speed,
            }
            .into());
        }
        _ => return Err(CodeError::Syntax),
    };
    if turn && (speed == 0 || speed == 4) && extra != ManeuverExtra::None {
        return Err(CodeError::Syntax);
    }
    Ok(base.with_extra(extra).into())
}

/// `r[123]?[rle][123]?`.
fn roll(rest: &[u8]) -> Result<Move, CodeError> {
    let (length, rest) = match rest.split_first() {
        Some((&c, r)) if c.is_ascii_digit() => (digit(c, 1..=3)?, r),
        _ => (1, rest),
    };
    let (&dc, rest) = rest.split_first().ok_or(CodeError::Syntax)?;
    if rest.len() > 1 {
        return Err(CodeError::Syntax);
    }
    Ok(ActionMove::BarrelRoll {
        direction: direction(dc)?,
        length,
        offset: offset(rest.first())?,
    }
    .into())
}

/// `v[123]?[rle][fb][123]?`.
fn viper(rest: &[u8]) -> Result<Move, CodeError> {
    let (length, rest) = match rest.split_first() {
        Some((&c, r)) if c.is_ascii_digit() => (digit(c, 1..=3)?, r),
        _ => (1, rest),
    };
    let [dc, fc, off @ ..] = rest else {
        return Err(CodeError::Syntax);
    };
    if off.len() > 1 {
        return Err(CodeError::Syntax);
    }
    Ok(ActionMove::ViperRoll {
        direction: direction(*dc)?,
        slant: slant(*fc)?,
        length,
        offset: offset(off.first())?,
    }
    .into())
}

/// `vt[rle][fb][123]`.
fn viper_turn(rest: &[u8]) -> Result<Move, CodeError> {
    let [dc, fc, oc] = rest else {
        return Err(CodeError::Syntax);
    };
    Ok(ActionMove::ViperTurnRoll {
        direction: direction(*dc)?,
        slant: slant(*fc)?,
        offset: required_offset(Some(oc))?,
    }
    .into())
}

/// `cs`, `c[rle][123]`.
fn decloak(rest: &[u8]) -> Result<Move, CodeError> {
    match rest {
        b"s" => Ok(ActionMove::DecloakForward.into()),
        [dc, oc] => Ok(ActionMove::Decloak {
            direction: direction(*dc)?,
            offset: required_offset(Some(oc))?,
        }
        .into()),
        _ => Err(CodeError::Syntax),
    }
}

/// `es[rle]`, `e[rle][fb][123]`.
fn echo(rest: &[u8]) -> Result<Move, CodeError> {
    match rest {
        [b's', dc] => Ok(ActionMove::EchoDecloakForward {
            direction: direction(*dc)?,
        }
        .into()),
        [dc, fc, oc] => Ok(ActionMove::EchoDecloak {
            direction: direction(*dc)?,
            slant: slant(*fc)?,
            offset: required_offset(Some(oc))?,
        }
        .into()),
        _ => Err(CodeError::Syntax),
    }
}

// ---------------------------------------------------------------------------------------------
// Zapis kanoniczny

fn dir_char(d: Direction) -> char {
    match d {
        Direction::Left => 'l',
        Direction::Right => 'r',
    }
}

fn slant_char(s: Slant) -> char {
    match s {
        Slant::Forward => 'f',
        Slant::Backward => 'b',
    }
}

fn bearing_head(f: &mut fmt::Formatter<'_>, b: Bearing, d: Option<Direction>) -> fmt::Result {
    match (b, d) {
        (Bearing::Straight, _) => write!(f, "s"),
        (Bearing::Bank, Some(d)) => write!(f, "b{}", dir_char(d)),
        (Bearing::Turn, Some(d)) => write!(f, "t{}", dir_char(d)),
        // Niepoprawna kombinacja: zapis jak prawy, parser i tak ją odrzuci przy `spec`.
        (Bearing::Bank, None) => write!(f, "b?"),
        (Bearing::Turn, None) => write!(f, "t?"),
    }
}

impl fmt::Display for Maneuver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.extra == ManeuverExtra::Koiogran {
            return write!(f, "k{}", self.speed);
        }
        bearing_head(f, self.bearing, self.direction)?;
        write!(f, "{}", self.speed)?;
        let suffix = match self.extra {
            ManeuverExtra::None | ManeuverExtra::Koiogran => "",
            ManeuverExtra::Segnor => "s",
            ManeuverExtra::Talon => "t",
            ManeuverExtra::TalonForward => "ft",
            ManeuverExtra::TalonBackward => "bt",
            ManeuverExtra::Reverse => "r",
            ManeuverExtra::Sideslip => "z",
        };
        f.write_str(suffix)
    }
}

impl fmt::Display for ActionMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ActionMove as A;
        match *self {
            A::BarrelRoll {
                direction,
                length,
                offset,
            } => {
                f.write_str("r")?;
                if length != 1 {
                    write!(f, "{length}")?;
                }
                write!(f, "{}{}", dir_char(direction), offset.index())
            }
            A::Boost {
                bearing,
                direction,
                speed,
            } => {
                bearing_head(f, bearing, direction)?;
                write!(f, "{speed}b")
            }
            A::Adjust { forward } => f.write_str(if forward { "a1" } else { "a2" }),
            A::Decloak { direction, offset } => {
                write!(f, "c{}{}", dir_char(direction), offset.index())
            }
            A::DecloakForward => f.write_str("cs"),
            A::ViperRoll {
                direction,
                slant,
                length,
                offset,
            } => {
                f.write_str("v")?;
                if length != 1 {
                    write!(f, "{length}")?;
                }
                write!(
                    f,
                    "{}{}{}",
                    dir_char(direction),
                    slant_char(slant),
                    offset.index()
                )
            }
            A::ViperTurnRoll {
                direction,
                slant,
                offset,
            } => write!(
                f,
                "vt{}{}{}",
                dir_char(direction),
                slant_char(slant),
                offset.index()
            ),
            A::EchoDecloak {
                direction,
                slant,
                offset,
            } => write!(
                f,
                "e{}{}{}",
                dir_char(direction),
                slant_char(slant),
                offset.index()
            ),
            A::EchoDecloakForward { direction } => write!(f, "es{}", dir_char(direction)),
        }
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Move::Maneuver(m) => m.fmt(f),
            Move::Action(a) => a.fmt(f),
        }
    }
}
