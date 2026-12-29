//! Wykonanie ruchu z kolizjami jak `MoveModule.GetFinalPosData` i `MoveProbe.GetFreePart` modu.
//!
//! Statki blokują ruch: przy kolizji pozycji końcowej ruch częściowy cofa się po trajektorii
//! (zgrubnie co 10/1000 ruchu od końca, potem dokładnie co 1/1000 do przodu), a ruch bez
//! wariantu częściowego (akcje) jest zablokowany. Przeszkody blokują ruchy z akcji, a przy
//! manewrze trafiają do raportu (nakładanie w pozycji końcowej albo szablon nad przeszkodą).

use super::ObjectId;
use super::moves::{ActionMove, BaseSize, Move, MoveError, PART_MAX, TemplateSpec, spec};
use super::pose::{Pose, apply};
use super::shape::{Shape, ship_shape, template_world, trim_template};

/// Krok zgrubny (`MoveModule.partResolutionRough * partMax`).
const ROUGH_STEP: u16 = 10;

/// Czy obiekt blokuje ruch (statek), czy jest tylko raportowany (przeszkoda, mina).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BlockerKind {
    Ship,
    Obstacle,
}

/// Obiekt na macie, z którym ruch może kolidować. Poruszający się statek nie może być na liście.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocker {
    pub id: ObjectId,
    pub kind: BlockerKind,
    pub shape: Shape,
}

impl Blocker {
    /// Inny statek (baza z bolcami w podanej pozie).
    pub fn ship(id: ObjectId, pose: Pose, size: BaseSize) -> Self {
        Self {
            id,
            kind: BlockerKind::Ship,
            shape: ship_shape(pose, size),
        }
    }

    pub fn obstacle(id: ObjectId, shape: Shape) -> Self {
        Self {
            id,
            kind: BlockerKind::Obstacle,
            shape,
        }
    }
}

/// Sposób wykonania ruchu.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum MoveKind {
    /// Pełny ruch (z modyfikatorami końcowymi).
    Full,
    /// Ruch częściowy: `part` z 0..=1000 trajektorii, bez modyfikatorów końcowych.
    Partial { part: u16 },
    /// Ruch niewykonalny, statek zostaje w pozie startowej.
    Blocked,
}

/// Wynik ruchu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveResult {
    pub pose: Pose,
    pub kind: MoveKind,
    /// Statki, na które statek najechał (`Partial`, `Blocked`); kolejność jak w `blockers`.
    pub bumped: Vec<ObjectId>,
    /// Statki pod użytym fragmentem szablonu, niezależnie od najechania.
    pub crossed: Vec<ObjectId>,
    /// Przeszkody pod bazą w pozycji końcowej albo pod szablonem (tu pomijamy te, na których
    /// statek już stał). Kolejność od najbliższej bazy startowej. Pusta dla `Blocked`.
    pub touched: Vec<ObjectId>,
}

/// Wykonuje ruch statku o bazie `size` z pozy `start` z uwzględnieniem kolizji.
pub fn resolve_move(
    start: Pose,
    m: impl Into<Move>,
    size: BaseSize,
    blockers: &[Blocker],
) -> Result<MoveResult, MoveError> {
    resolve_move_with(start, m.into(), size, blockers, |_, _, _| false)
}

/// Karty mogą pozwolić na wykonanie akcji na przeszkodzie. Sam kontakt
/// pozostaje w raporcie ruchu dla reguł i zdolności po wykonaniu ruchu.
pub(crate) fn resolve_move_with(
    start: Pose,
    m: Move,
    size: BaseSize,
    blockers: &[Blocker],
    may_cross: impl Fn(ActionMove, ObjectId, bool) -> bool,
) -> Result<MoveResult, MoveError> {
    let spec = spec(m, size)?;
    let ships: Vec<&Blocker> = blockers
        .iter()
        .filter(|b| b.kind == BlockerKind::Ship)
        .collect();
    let hits = |pose: Pose| -> Vec<ObjectId> {
        let me = ship_shape(pose, size);
        ships
            .iter()
            .filter(|b| b.shape.overlaps(&me))
            .map(|b| b.id)
            .collect()
    };
    let collides = |pose: Pose| -> bool {
        let me = ship_shape(pose, size);
        ships.iter().any(|b| b.shape.overlaps(&me))
    };
    let part_pose = |part: u16| apply(start, spec.part_offset(part));

    let full = apply(start, spec.full_offset());
    let (pose, kind, bumped) = if spec.ignore_collisions {
        (full, MoveKind::Full, Vec::new())
    } else {
        let full_hits = hits(full);
        if full_hits.is_empty() {
            (full, MoveKind::Full, full_hits)
        } else if spec.part_allowed {
            match free_part(&part_pose, &collides) {
                Some(part) => {
                    // RR OVERLAP rozlicza statki pod pełną pozycją, a nie te,
                    // przy których zatrzymaliśmy się po cofnięciu po szablonie.
                    // Siatka promili zostawiała nawet kilkaset µm przerwy.
                    // Zawężamy ostatni krok poniżej rozdzielczości pozycji.
                    let mut lo = f64::from(part);
                    let mut hi = f64::from((part + 1).min(PART_MAX));
                    let mut stop = part_pose(part);
                    for _ in 0..12 {
                        let mid = (lo + hi) / 2.;
                        let pose = apply(start, spec.fractional_offset(mid));
                        if collides(pose) {
                            hi = mid;
                        } else {
                            lo = mid;
                            stop = pose;
                        }
                    }
                    (stop, MoveKind::Partial { part }, full_hits)
                }
                None => (start, MoveKind::Blocked, full_hits),
            }
        } else {
            (start, MoveKind::Blocked, full_hits)
        }
    };

    let template = spec
        .template
        .and_then(|t| used_template(start, size, t, pose, kind));
    let touched =
        if kind == MoveKind::Blocked || !blockers.iter().any(|b| b.kind == BlockerKind::Obstacle) {
            Vec::new()
        } else {
            let end_shape = ship_shape(pose, size);
            let start_shape = ship_shape(start, size);
            // Prowadnice liczą się przy nałożeniu, lecz nie przy pomiarze odległości.
            let plate = Shape::new(vec![start_shape.parts()[0].clone()]);
            let mut touched = Vec::new();
            for b in blockers.iter().filter(|b| b.kind == BlockerKind::Obstacle) {
                let landed = b.shape.overlaps(&end_shape);
                if !landed && !template.as_ref().is_some_and(|t| b.shape.overlaps(t)) {
                    continue;
                }
                // RR BOOST, BARREL ROLL, DECLOAK. SLAM jest manewrem.
                if let Move::Action(a) = m
                    && !may_cross(a, b.id, landed)
                {
                    return Ok(MoveResult {
                        pose: start,
                        kind: MoveKind::Blocked,
                        bumped,
                        crossed: Vec::new(),
                        touched: Vec::new(),
                    });
                }
                // RR OBSTACLES. Sam szablon nie ponawia skutku przeszkody
                // w zasięgu 0 na starcie, także przy styku krawędzi.
                if landed || (!b.shape.overlaps(&start_shape) && plate.distance_um(&b.shape) > 0) {
                    touched.push(b);
                }
            }
            if touched.len() > 1 {
                touched.sort_by_cached_key(|b| (plate.distance_um(&b.shape), b.id));
            }
            touched.into_iter().map(|b| b.id).collect()
        };

    let crossed = ships
        .iter()
        .filter(|s| template.as_ref().is_some_and(|t| s.shape.overlaps(t)))
        .map(|s| s.id)
        .collect();
    Ok(MoveResult {
        pose,
        kind,
        bumped,
        crossed,
        touched,
    })
}

/// RR DEVICE i OBSTACLES. Tylko fragment między pozycją początkową a faktyczną
/// pozycją końcową może wywołać skutek przelotu przez żeton.
pub(super) fn used_template(
    start: Pose,
    size: BaseSize,
    template: TemplateSpec,
    end: Pose,
    kind: MoveKind,
) -> Option<Shape> {
    match kind {
        MoveKind::Blocked => None,
        MoveKind::Full => Some(template_world(start, size, &template)),
        MoveKind::Partial { .. } => trim_template(
            template_world(start, size, &template),
            end,
            size,
            template.at,
        ),
    }
}

/// Największa wolna część ruchu jak `MoveProbe.GetFreePart` (zakres od 1000 do 0):
/// zgrubnie od końca co 10, aż pozycja będzie wolna, potem co 1 do przodu do pierwszej kolizji.
/// `None`, gdy nawet część 0 koliduje.
fn free_part(part_pose: &impl Fn(u16) -> Pose, collides: &impl Fn(Pose) -> bool) -> Option<u16> {
    let mut part = PART_MAX;
    while collides(part_pose(part)) {
        part = part.checked_sub(ROUGH_STEP)?;
    }
    while part < PART_MAX && !collides(part_pose(part + 1)) {
        part += 1;
    }
    Some(part)
}
