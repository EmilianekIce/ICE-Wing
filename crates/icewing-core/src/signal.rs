//! Wskazanie przeciwnikowi (znacznik, strzałka, podświetlenie). Ulotne: idzie ramką
//! `Frame::Signal` poza logiem, nie zmienia `GameState`, `seq` ani `state_hash` i nie trafia
//! do zapisu. Kodowanie (postcard, indeksy wariantów) jest częścią protokołu sieci:
//! nowe warianty tylko na końcu.

use serde::{Deserialize, Serialize};

use crate::action::POSE_LIMIT;
use crate::geometry::ObjectId;
use crate::rules::{ArcKind, Weapon};

/// Karta statku w nakładce kart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CardSlot {
    Pilot,
    /// Ulepszenie o indeksie jak w `Action::FlipCard` (kolejność ulepszeń w `ShipCard`).
    Upgrade(u8),
    /// Zdolność statku (`ship_ability` z danych; krok P.13.2).
    ShipAbility,
    /// Karta stanu przypisana statkowi: stały identyfikator przypisania (`ShipCondition::id`,
    /// krok P.13.2; indeks w liście przesuwałby limity i żetony na kartach).
    Condition(u32),
    /// Karta uszkodzeń statku: indeks w `Ship::damage` (krok P.13.5; program karty odkrytej
    /// z `rules\damage.rs`, stały zestaw 14 rodzajów).
    Damage(u8),
    /// Źródło obowiązkowego przebiegu po manewrze. Nie jest kartą do kliknięcia.
    Obstacle(crate::geometry::obstacle::ObstacleKind),
    Device(crate::geometry::device::DeviceKind),
    /// Ruch za żeton. Źródłem wyboru jest reguła gry, a nie karta przesuwanego statku.
    Tractor,
}

/// Odbiorca liczy geometrię sam, z publicznego stanu gry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArcPreview {
    /// Brak wyboru broni oznacza automatyczny wybór podstawowej.
    Attack {
        ship: ObjectId,
        weapon: Option<Weapon>,
    },
    /// Ręczny podgląd łuku w zakładce Measure podczas rozstawienia.
    Setup { ship: ObjectId, arc: ArcKind },
}

/// Co wskazujemy. Współrzędne w mikrometrach, jak `Pose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Signal {
    /// Punkt na stole.
    Spot { x: i32, y: i32 },
    /// Statek (podświetlenie bazy).
    Ship { ship: ObjectId },
    /// Strzałka od statku do statku.
    Arrow { from: ObjectId, to: ObjectId },
    /// Karta statku w nakładce.
    Card { ship: ObjectId, card: CardSlot },
    /// Odcinek na stole (miarki).
    Segment { ax: i32, ay: i32, bx: i32, by: i32 },
    /// Bieżący podgląd łuku albo jego zamknięcie. Nie zawiera wybranego celu.
    AttackArc {
        seq: u64,
        preview: Option<ArcPreview>,
    },
    Cursor {
        point: Option<(i32, i32)>,
        deployment: Option<(ObjectId, crate::geometry::Pose)>,
    },
}

impl Signal {
    /// Ten sam sygnał ze współrzędnymi przyciętymi do `-POSE_LIMIT..=POSE_LIMIT`
    /// (odbiorca nie ufa liczbom od peera). Identyfikatorów nie sprawdza.
    pub fn clamped(self) -> Signal {
        let c = |v: i32| v.clamp(-POSE_LIMIT, POSE_LIMIT);
        match self {
            Signal::Spot { x, y } => Signal::Spot { x: c(x), y: c(y) },
            Signal::Segment { ax, ay, bx, by } => Signal::Segment {
                ax: c(ax),
                ay: c(ay),
                bx: c(bx),
                by: c(by),
            },
            Signal::Cursor { point, deployment } => Signal::Cursor {
                point: point.map(|(x, y)| (c(x), c(y))),
                deployment: deployment
                    .map(|(id, p)| (id, crate::geometry::Pose::new(c(p.x), c(p.y), p.heading))),
            },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamped_limits_coordinates_only() {
        assert_eq!(
            Signal::Spot {
                x: i32::MAX,
                y: i32::MIN
            }
            .clamped(),
            Signal::Spot {
                x: POSE_LIMIT,
                y: -POSE_LIMIT
            }
        );
        assert_eq!(
            Signal::Segment {
                ax: -POSE_LIMIT - 1,
                ay: 5,
                bx: POSE_LIMIT + 1,
                by: -7
            }
            .clamped(),
            Signal::Segment {
                ax: -POSE_LIMIT,
                ay: 5,
                bx: POSE_LIMIT,
                by: -7
            }
        );
        let a = Signal::Arrow {
            from: u32::MAX,
            to: 0,
        };
        assert_eq!(a.clamped(), a);
    }

    #[test]
    fn postcard_layout_is_stable() {
        // Indeks wariantu jako varint, i32 jako zigzag varint.
        let spot = postcard::to_stdvec(&Signal::Spot { x: 1, y: -1 }).unwrap();
        assert_eq!(spot, vec![0, 2, 1]);
        let card = postcard::to_stdvec(&Signal::Card {
            ship: 3,
            card: CardSlot::Upgrade(2),
        })
        .unwrap();
        assert_eq!(card, vec![3, 3, 1, 2]);
        let seg = postcard::to_stdvec(&Signal::Segment {
            ax: 0,
            ay: 0,
            bx: 0,
            by: 0,
        })
        .unwrap();
        assert_eq!(seg, vec![4, 0, 0, 0, 0]);
        let close = postcard::to_stdvec(&Signal::AttackArc {
            seq: 9,
            preview: None,
        })
        .unwrap();
        assert_eq!(close, vec![5, 9, 0]);
    }
}
