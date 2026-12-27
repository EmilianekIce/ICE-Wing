//! Trajektorie beczek StarVipera szablonem łuku 2 i 3 (`viperF2`, `viperF3`, `viperB2`,
//! `viperB3`), których nie ma w `MoveLUT.lua`: mod wylicza je przy wczytaniu
//! (`augmentSidewaysLUT` w `MoveData.lua`) z końca łuku 2 i 3 małej bazy. Tu są stałymi;
//! test sprawdza zgodność z LUT łuku.
//!
//! Licencja: GPL-3.0-only (dane pochodne z modu TTS X-Wing).

use super::{Lut, LutGroup};

/// Przesunięcie wariantów do przodu/do tyłu: `10 * sqrt(0.5)` mm.
const D: f32 = 7.071_068;

/// Koniec łuku 2 i 3 małej bazy: `(x, z, rotY)` z `smallBase.bank[n]` w punkcie `dataNum`.
pub(crate) const BANK2_END: (f32, f32, f32) = (52.218, 126.066, 45.0);
pub(crate) const BANK3_END: (f32, f32, f32) = (66.863, 161.421, 45.0);

macro_rules! side_entry {
    ($i:literal, $len:expr, $x:expr, $z:expr, $rot:expr) => {
        Lut {
            index: $i,
            data_num: 3,
            length: $len,
            pos_xz: &[[0.0, 0.0], [$x, $z], [$x, $z]],
            rot_y: &[0.0, 0.0, $rot],
        }
    };
}

/// Grupa trzech wpisów (przesunięcie 1/2/3) wokół punktu `(x, z)`: wpis 1 to
/// `(x + dx, z + dz)`, wpis 3 to `(x - dx, z - dz)`.
macro_rules! side_group {
    ($kind:literal, $len:expr, $x:expr, $z:expr, $rot:expr, $dx:expr, $dz:expr) => {
        LutGroup {
            base: "smallBase",
            kind: $kind,
            entries: &[
                side_entry!(1, $len, $x + $dx, $z + $dz, $rot),
                side_entry!(2, $len, $x, $z, $rot),
                side_entry!(3, $len, $x - $dx, $z - $dz, $rot),
            ],
        }
    };
}

// Przód (`viperF`): punkt `(bz, bx)`, obrót `-br`, wpis 1 przesunięty o `(-D, +D)`.
// Tył (`viperB`): punkt `(bz, -bx)`, obrót `br`, wpis 1 przesunięty o `(+D, +D)`.
#[rustfmt::skip]
pub static DERIVED: &[LutGroup] = &[
    side_group!("viperF2", 142.102, BANK2_END.1, BANK2_END.0, -BANK2_END.2, -D, D),
    side_group!("viperF3", 181.372, BANK3_END.1, BANK3_END.0, -BANK3_END.2, -D, D),
    side_group!("viperB2", 142.102, BANK2_END.1, -BANK2_END.0, BANK2_END.2, D, D),
    side_group!("viperB3", 181.372, BANK3_END.1, -BANK3_END.0, BANK3_END.2, D, D),
];

/// Wpisy pochodne dla bazy i typu ruchu.
pub(crate) fn entries(base: &str, kind: &str) -> Option<&'static [Lut]> {
    DERIVED
        .iter()
        .find(|g| g.base == base && g.kind == kind)
        .map(|g| g.entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::lut_entries;

    fn bank_end(speed: u8) -> (f32, f32, f32, f32) {
        let l = lut_entries("smallBase", "bank")
            .unwrap()
            .iter()
            .find(|l| l.index == speed)
            .unwrap();
        let i = usize::from(l.data_num) - 1;
        (l.pos_xz[i][0], l.pos_xz[i][1], l.rot_y[i], l.length)
    }

    #[test]
    fn geometry_viper_derived_matches_bank_lut() {
        for (speed, end) in [(2, BANK2_END), (3, BANK3_END)] {
            let (x, z, r, len) = bank_end(speed);
            assert_eq!((x, z, r), end);
            let f = entries("smallBase", if speed == 2 { "viperF2" } else { "viperF3" }).unwrap();
            let b = entries("smallBase", if speed == 2 { "viperB2" } else { "viperB3" }).unwrap();
            assert_eq!(f[1].pos_xz[2], [z, x]);
            assert_eq!(f[1].rot_y[2], -r);
            assert_eq!(b[1].pos_xz[2], [z, -x]);
            assert_eq!(b[1].rot_y[2], r);
            assert_eq!(f[0].length, len);
            // Wpis 1 (do przodu) przesunięty o (-D, +D) w modzie dla `viperF`, (+D, +D) dla `viperB`.
            assert!((f[0].pos_xz[2][0] - (z - D)).abs() < 1e-4);
            assert!((f[0].pos_xz[2][1] - (x + D)).abs() < 1e-4);
            assert!((b[0].pos_xz[2][0] - (z + D)).abs() < 1e-4);
            assert!((b[0].pos_xz[2][1] - (-x + D)).abs() < 1e-4);
        }
    }

    #[test]
    fn geometry_viper2_equals_echo() {
        // W LUT modu `echoF`/`echoB` to te same punkty co beczka łukiem 2.
        let echo_f = lut_entries("smallBase", "echoF").unwrap();
        let viper_f2 = entries("smallBase", "viperF2").unwrap();
        for (e, v) in echo_f.iter().zip(viper_f2) {
            assert!((e.pos_xz[2][0] - v.pos_xz[2][0]).abs() < 2e-3);
            assert!((e.pos_xz[2][1] - v.pos_xz[2][1]).abs() < 2e-3);
            assert_eq!(e.rot_y[2], v.rot_y[2]);
        }
    }
}
