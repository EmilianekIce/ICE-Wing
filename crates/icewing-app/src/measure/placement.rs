//! Lokalny odcień maty wskazuje, gdzie może znaleźć się środek wybranego
//! żetonu. Uwzględnia obrót i wcięcia. O kliknięciu nadal decyduje rdzeń.
use super::*;
use icewing_core::geometry::{Convex, Shape, objective_shape, ship_shape};
use icewing_core::rules::{deployment, obstacle};
use icewing_core::state::GameId;
use std::ops::Range;

// Na pełnej macie w 1080p wiersz zajmuje mniej niż jeden piksel.
// Okrąg o R3 przy 128 bokach odbiega od łuku o mniej niż 0,1 mm.
const STEP: f32 = 0.5;
const SIDES: usize = 128;
const HALF: f32 = MAT_SIZE_MM * 0.5;

pub(super) fn satellite_side(st: &GameState, me: PlayerId) -> f32 {
    let own = matches!(st.mission.scenario, Scenario::Assault | Scenario::Salvage)
        && st.mission.satellites().len() <= 2;
    if (me == PlayerId::Host) == own {
        -1.
    } else {
        1.
    }
}

/// Suma Minkowskiego A + (-B) + koło. Dla każdej pary wypukłych części
/// wyznacza pozycje środka B odległego od A o najwyżej zadany zasięg.
/// Obrysy z rdzenia biegną przeciwnie do ruchu wskazówek zegara.
fn sweep(a: &Convex, b: &Convex, radius: f32, mut visit: impl FnMut(Vec2, Vec2)) {
    let mut origin = Vec2::new(0., -radius);
    let mut edges = Vec::with_capacity(SIDES + a.points().len() + b.points().len());
    let mut add_edge = |v: Vec2| {
        edges.push((v.to_angle().rem_euclid(std::f32::consts::TAU), v));
    };
    for (part, sign) in [(a, 1.), (b, -1.)] {
        let points = part
            .points()
            .iter()
            .map(|p| Vec2::new(p.x as f32, p.y as f32) * sign);
        origin += points
            .clone()
            .min_by(|p, q| p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x)))
            .unwrap();
        for (p, q) in points.clone().zip(points.cycle().skip(1)) {
            add_edge(q - p);
        }
    }
    if radius > 0. {
        let step = std::f32::consts::TAU / SIDES as f32;
        let chord = 2. * radius * (step * 0.5).sin();
        for i in 0..SIDES {
            add_edge(Vec2::from_angle((i as f32 + 0.5) * step) * chord);
        }
    }
    edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut p = origin;
    // Ostatni bok domykamy bez błędu sumowania wektorów.
    edges.pop();
    for (_, edge) in edges {
        let next = p + edge;
        visit(p, next);
        p = next;
    }
    visit(p, origin);
}

struct Area {
    bottom: f32,
    rows: Vec<Vec<Range<f32>>>,
}

impl Area {
    fn new(y: Range<f32>, x: Option<Range<f32>>) -> Self {
        let count = ((y.end - y.start) / STEP).round() as usize;
        Self {
            bottom: y.start,
            rows: vec![x.into_iter().collect(); count],
        }
    }

    /// Dodajemy obszar w R3 od środka albo odejmujemy strefy wykluczenia.
    /// Złączenie dotyczy tylko części faktycznie zachodzących na siebie.
    fn apply(&mut self, fixed: &[Convex], moving: &Shape, radius: f32, add: bool) {
        let mut left = vec![0.; self.rows.len()];
        let mut right = vec![0.; self.rows.len()];
        let count = self.rows.len();
        let index = |y: f32| (((y - self.bottom) / STEP).round() as usize).min(count);
        for a in fixed {
            for b in moving.parts() {
                let mut first = self.rows.len();
                let mut last = 0;
                sweep(a, b, radius, |p, q| {
                    let (p, q, side) = if p.y < q.y {
                        (p, q, &mut right)
                    } else {
                        (q, p, &mut left)
                    };
                    let from = index(p.y);
                    let to = index(q.y);
                    if from >= to {
                        return;
                    }
                    first = first.min(from);
                    last = last.max(to);
                    let slope = (q.x - p.x) / (q.y - p.y);
                    for (i, x) in side[from..to].iter_mut().enumerate() {
                        let y = self.bottom + (from + i) as f32 * STEP + STEP * 0.5;
                        *x = p.x + (y - p.y) * slope;
                    }
                });
                for i in first..last {
                    let (mut lo, mut hi) = (left[i], right[i]);
                    let row = &mut self.rows[i];
                    if add {
                        row.retain(|span| {
                            if span.end < lo || span.start > hi {
                                return true;
                            }
                            lo = lo.min(span.start);
                            hi = hi.max(span.end);
                            false
                        });
                        row.push(lo..hi);
                    } else {
                        let mut tail = None;
                        row.retain_mut(|span| {
                            if span.start < lo && span.end > hi {
                                tail = Some(hi..span.end);
                            }
                            if span.start < lo {
                                span.end = span.end.min(lo);
                            } else {
                                span.start = span.start.max(hi);
                            }
                            span.start < span.end
                        });
                        row.extend(tail);
                    }
                }
            }
        }
    }

    fn mesh(&self) -> Option<Mesh> {
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            let y = self.bottom + i as f32 * STEP;
            for x in row {
                let n = positions.len() as u32;
                positions.extend([
                    [x.start, 0., -y],
                    [x.end, 0., -y],
                    [x.end, 0., -y - STEP],
                    [x.start, 0., -y - STEP],
                ]);
                indices.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
            }
        }
        if positions.is_empty() {
            return None;
        }
        let normals = vec![[0., 1., 0.]; positions.len()];
        Some(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_indices(Indices::U32(indices)),
        )
    }
}

fn satellite(st: &GameState, me: PlayerId, heading: i32) -> Area {
    let moving = objective_shape(Pose::new(0, 0, heading));
    let side = satellite_side(st, me);
    let extent = moving.bounds().1.y as f32;
    let edge = |r| side * (HALF - extent - band_mm(r) as f32);
    let mut area = Area::new(edge(1).min(edge(4))..edge(1).max(edge(4)), None);
    for i in 0..st.mission.satellites().len() {
        let Some(pose) = st.mission.objective_pose(i) else {
            continue;
        };
        let fixed = objective_shape(pose);
        if i == 0 {
            area.apply(fixed.parts(), &moving, band_mm(3) as f32, true);
        }
        area.apply(fixed.parts(), &moving, band_mm(2) as f32, false);
    }
    area
}

/// Zrzut w R1 liczy się do płytki statku bez bolców. Płytka może już
/// zniknąć ze stołu, więc mierzymy od pozy zapisanej przy utracie ładunku.
fn drop_area(from: Pose, size: BaseSize, heading: i32) -> Area {
    let moving = objective_shape(Pose::new(0, 0, heading));
    let (min, max) = moving.bounds();
    let ship = ship_shape(from, size);
    let plate = &ship.parts()[..1];
    let mut area = Area::new(-HALF - min.y as f32..HALF - max.y as f32, None);
    area.apply(plate, &moving, band_mm(1) as f32, true);
    area.apply(plate, &moving, 0., false);
    for row in &mut area.rows {
        row.retain_mut(|span| {
            span.start = span.start.max(-HALF - min.x as f32);
            span.end = span.end.min(HALF - max.x as f32);
            span.start < span.end
        });
    }
    area
}

/// Pole zrzutu widać od razu. Dopiero przycisk Place przekazuje kliknięcia
/// na macie narzędziu, tak jak przy początkowym rozstawianiu celów.
pub(super) fn tint_tool(st: &GameState, me: PlayerId, tool: Tool) -> Option<Tool> {
    if let Some((player, index, from, _)) = st.mission.dropping() {
        return (player == me).then_some(Tool::DropCache { index, from });
    }
    match tool {
        Tool::Satellite { .. } if placing_satellite(tool, st, me) => Some(tool),
        Tool::Obstacle(grab) if grab.active(st, me) => Some(tool),
        _ => None,
    }
}

fn obstacle_area(st: &GameState, me: PlayerId, grab: obstacles::Grab) -> Area {
    let (id, moving) = grab.footprint();
    let (min, max) = moving.bounds();
    let edge = HALF - band_mm(2) as f32;
    let mut area = Area::new(
        -edge - min.y as f32..edge - max.y as f32,
        Some(-edge - min.x as f32..edge - max.x as f32),
    );
    for fixed in st
        .obstacles
        .tokens
        .iter()
        .filter(|t| t.id != id)
        .filter_map(obstacle::Token::shape)
    {
        area.apply(fixed.parts(), &moving, band_mm(1) as f32, false);
    }
    for i in 0..st.mission.satellites().len() {
        if let Some(pose) = st.mission.objective_pose(i) {
            area.apply(objective_shape(pose).parts(), &moving, 0., false);
        }
    }
    let relocate = obstacle::can_relocate(st, me);
    for (&ship_id, ship) in &st.ships {
        if relocate {
            let fixed = ship_shape(ship.pose, ship.size);
            area.apply(&fixed.parts()[..1], &moving, band_mm(2) as f32, false);
        } else if !deployment::active(st) || ship.card.is_none() || deployment::placed(st, ship_id)
        {
            area.apply(ship_shape(ship.pose, ship.size).parts(), &moving, 0., false);
        }
    }
    area
}

#[derive(Component)]
pub(super) struct Tint;

/// Sam ruch kursora nie wymaga ponownego obliczania pola ani wysyłania siatki.
pub(super) fn sync(
    mut commands: Commands,
    game: Res<Game>,
    measure: Res<Measure>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut previous: Local<Option<(GameId, u64, PlayerId, Tool)>>,
    current: Query<Entity, With<Tint>>,
) {
    let active = game
        .session
        .as_ref()
        .and_then(|s| Some((s, tint_tool(s.state(), s.me(), measure.tool)?)));
    let key = active.map(|(s, tool)| (s.state().game_id, s.state().seq, s.me(), tool));
    if *previous == key {
        return;
    }
    *previous = key;
    for entity in &current {
        commands.entity(entity).despawn();
    }
    let Some((s, tool)) = active else { return };
    let area = match tool {
        Tool::Satellite { heading, .. } => satellite(s.state(), s.me(), heading),
        Tool::DropCache { index, from } => {
            let m = &s.state().mission;
            let Some((_, _, _, size)) = m.dropping() else {
                return;
            };
            drop_area(from, size, m.heading(index.into()))
        }
        Tool::Obstacle(grab) => obstacle_area(s.state(), s.me(), grab),
        _ => return,
    };
    let Some(mesh) = area.mesh() else { return };
    commands.spawn((
        Tint,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.13, 0.87, 0.82, 0.21),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(0., MAT_TOP_MM + FILL_LIFT_MM, 0.),
        NotShadowCaster,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::reducer::apply;

    // Sprawdź również miejsca tuż przy granicy. Tylko tam dopuszczamy
    // różnicę rzędu pojedynczego wiersza między siatką a walidacją w µm.
    fn compare(area: &Area, legal: impl Fn(Point) -> bool) {
        assert!(area.mesh().is_some());
        for y in (-450..=450).step_by(18) {
            for x in (-450..=450).step_by(18) {
                let p = Vec2::new(x as f32, y as f32);
                let row = ((p.y - area.bottom) / STEP).floor();
                let tinted = row >= 0.
                    && area
                        .rows
                        .get(row as usize)
                        .is_some_and(|spans| spans.iter().any(|r| r.contains(&p.x)));
                if tinted != legal(um(p)) {
                    assert!(
                        [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
                            .into_iter()
                            .any(|d| legal(um(p + d * STEP)) == tinted),
                        "position {p:?}, tinted {tinted}"
                    );
                }
            }
        }
    }

    #[test]
    fn drop_tint_excludes_range_zero_and_clips_rotated_cache_at_all_edges() {
        for (from, size, heading) in [
            (Pose::default(), BaseSize::Small, 0),
            (Pose::from_mm(-371., -373., 23.), BaseSize::Medium, 17_000),
            (Pose::from_mm(364., 391., 73.), BaseSize::Large, 45_000),
        ] {
            compare(&drop_area(from, size, heading), |center| {
                let cache = objective_shape(Pose::new(center.x, center.y, heading));
                cache.on_mat() && (1..=RANGE_BAND_UM).contains(&cache.ship_distance_um(from, size))
            });
        }
    }

    #[test]
    fn objective_tint_tracks_player_side_range_heading_and_prior_objectives() {
        let host = PlayerId::Host;
        for scenario in [
            Scenario::Assault,
            Scenario::Scramble,
            Scenario::Salvage,
            Scenario::AncientKnowledge,
        ] {
            let mut st = GameState::new(GameId([7; 16]));
            apply(&mut st, host, &Action::SetScenario { scenario }).unwrap();
            st.first_player = Some(host);
            for (i, (x, y)) in [(-200., -200.), (200., 200.), (-200., 200.), (200., -200.)]
                .into_iter()
                .enumerate()
            {
                let Some(me) = mission::placing(&st) else {
                    break;
                };
                let heading = i as i32 * 17_000;
                let area = satellite(&st, me, heading);
                compare(&area, |center| {
                    rules::validate(&st, me, &Action::PlaceSatellite { center, heading }).is_ok()
                });
                let y = if matches!(scenario, Scenario::Scramble | Scenario::AncientKnowledge) {
                    -y
                } else {
                    y
                };
                apply(
                    &mut st,
                    me,
                    &Action::PlaceSatellite {
                        center: um(Vec2::new(x, y)),
                        heading,
                    },
                )
                .unwrap();
            }
            assert!(st.mission.ready());
        }
    }

    #[test]
    fn obstacle_tint_respects_edges_gaps_objectives_ships_and_readjustments() {
        let [host, guest] = PlayerId::ALL;
        let mut st = GameState::new(GameId([8; 16]));
        apply(
            &mut st,
            host,
            &Action::SetScenario {
                scenario: Scenario::ChanceEngagement,
            },
        )
        .unwrap();
        for player in PlayerId::ALL {
            let xws = ["coreasteroid5", "yt2400debris2", "gascloud5"]
                .map(String::from)
                .to_vec();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        apply(
            &mut st,
            host,
            &Action::SpawnTestShip {
                owner: host,
                size: BaseSize::Small,
                pose: Pose::from_mm(164., 87., 42.),
                name: "test".into(),
            },
        )
        .unwrap();
        st.first_player = Some(host);
        let id = st.obstacles.tokens[0].id;
        let pose = Pose::from_mm(-125., -145., 36.);
        apply(&mut st, host, &Action::PlaceObstacle { id, pose }).unwrap();
        let grab = obstacles::Grab::new(&st, st.obstacles.token(id).unwrap()).unwrap();
        compare(&obstacle_area(&st, host, grab), |p| {
            grab.finish(&st, host, p).is_ok()
        });
        let mut grab = obstacles::Grab::new(&st, &st.obstacles.tokens[1]).unwrap();
        for degrees in [0, 77, 0, -77] {
            grab.rotate(degrees);
            compare(&obstacle_area(&st, guest, grab), |p| {
                grab.finish(&st, guest, p).is_ok()
            });
            grab.flip();
        }
    }
}
