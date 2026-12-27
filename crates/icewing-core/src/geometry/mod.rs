//! Geometria ruchu: tablice trajektorii (LUT) przeniesione z modu TTS, manewry i ruchy z akcji,
//! kody ruchów modu, kształty baz i szablonów (SAT) oraz wykonanie ruchu z kolizjami.
//!
//! Obliczenia w `f64` z `libm`, wynik zawsze kwantowany do [`Pose`] (µm, milistopnie).
//! Lokalny układ LUT modu: `x` w prawo, `z` do przodu, `rotY` zgodnie z zegarem; odpowiada
//! wprost układowi rdzenia (kąt 0 = +Y, dodatni zgodnie z zegarem).

mod code;
mod collision;
pub mod device;
mod moves;
pub mod obstacle;
#[rustfmt::skip]
pub mod movelut_data;
mod pose;
mod shape;
pub mod special_obstacle;
mod viper_lut;

#[cfg(test)]
mod tests;

pub use code::{CodeError, parse_code};
pub(crate) use collision::resolve_move_with;
pub use collision::{Blocker, BlockerKind, MoveKind, MoveResult, resolve_move};
pub use device::{objective_outline, objective_shape};
pub use moves::{
    ActionMove, BaseSize, Bearing, Direction, Maneuver, ManeuverExtra, Move, MoveError, PART_MAX,
    RollOffset, Slant, allows_partial, final_pose, pose_along, template_shape, trajectory,
};
pub use pose::{FULL_TURN, Pose};
pub(crate) use shape::ships_touch;
pub use shape::{Convex, Shape, Vec2, ship_shape};

/// Identyfikator obiektu na macie (nadawany przez reducer w etapie 4).
pub type ObjectId = u32;

/// Jedna trajektoria z tablicy LUT (współrzędne w mm, układ TTS: x, z; kąty w stopniach).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lut {
    /// Indeks wpisu jak w modzie (zwykle od 1; `turn[0]` to wpis specjalny).
    pub index: u8,
    /// Liczba punktów wg `dataNum` (używana do interpolacji); w kilku wpisach źródło ma
    /// o 1-2 punkty więcej (długości `pos_xz` i `rot_y` mogą się różnić), zachowane bez zmian.
    pub data_num: u16,
    /// Długość trajektorii w mm.
    pub length: f32,
    /// Punkty `[x, z]` co ok. 1 mm długości.
    pub pos_xz: &'static [[f32; 2]],
    /// Obrót wokół osi Y w każdym punkcie.
    pub rot_y: &'static [f32],
}

/// Wszystkie trajektorie jednego typu ruchu jednej bazy (posortowane rosnąco po `index`).
#[derive(Debug, Clone, Copy)]
pub struct LutGroup {
    /// Nazwa bazy jak w modzie, np. `smallBase`.
    pub base: &'static str,
    /// Nazwa typu ruchu jak w modzie, np. `turn`.
    pub kind: &'static str,
    pub entries: &'static [Lut],
}

/// Zwraca trajektorie dla bazy i typu ruchu (nazwy jak w modzie).
pub fn lut_entries(base: &str, kind: &str) -> Option<&'static [Lut]> {
    movelut_data::TABLE
        .iter()
        .find(|g| g.base == base && g.kind == kind)
        .map(|g| g.entries)
}

#[cfg(test)]
mod lut_tests {
    use super::*;

    #[test]
    fn small_turn_1_entry() {
        let turn = lut_entries("smallBase", "turn").expect("smallBase.turn");
        assert_eq!(turn.iter().filter(|l| l.index >= 1).count(), 4);
        let t1 = turn.iter().find(|l| l.index == 1).unwrap();
        assert_eq!(t1.data_num, 97);
        assert!(t1.pos_xz.len() >= 97);
        assert!((t1.length - 94.978).abs() < 1e-3);
    }

    #[test]
    fn all_entries_consistent() {
        assert!(!movelut_data::TABLE.is_empty());
        for g in movelut_data::TABLE {
            assert_ne!(g.base, "hugeBase");
            for e in g.entries {
                assert!(e.pos_xz.len() >= usize::from(e.data_num));
                assert!(e.rot_y.len() >= usize::from(e.data_num));
                assert!(e.data_num >= 3);
            }
        }
    }
}
