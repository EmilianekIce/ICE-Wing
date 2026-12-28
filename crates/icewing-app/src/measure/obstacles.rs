//! Rozstawianie przeszkód. Kursor i linie są lokalne. Do logu trafia tylko
//! ostateczna poza i strona żetonu, sprawdzane przez rdzeń u obu graczy.

use super::*;
use crate::media::{MediaLoads, PendingModel, TrackedTexture};
use crate::pack::Pack;
use icewing_core::geometry::obstacle::{ObstacleDef, ObstacleKind, lookup};
use icewing_core::geometry::{FULL_TURN, Vec2 as PointMm};
use icewing_core::rules::obstacle::{self, Token};
use icewing_core::state::{GameId, Phase};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grab {
    game: GameId,
    id: ObjectId,
    xws: &'static str,
    from: Option<Pose>,
    from_flipped: bool,
    flipped: bool,
    offset: Option<Point>,
    heading: i32,
}

impl Grab {
    pub(super) fn footprint(self) -> (ObjectId, icewing_core::geometry::Shape) {
        let def = lookup(self.xws).expect("Grab wymaga znanej przeszkody");
        (
            self.id,
            def.shape_on(Pose::new(0, 0, self.heading), self.flipped),
        )
    }

    pub fn new(st: &GameState, token: &Token) -> Option<Self> {
        Some(Self {
            game: st.game_id,
            id: token.id,
            xws: lookup(&token.xws)?.xws,
            from: token.pose,
            from_flipped: token.flipped(),
            flipped: token.flipped(),
            offset: None,
            heading: token.pose.unwrap_or_default().heading,
        })
    }

    pub fn active(self, st: &GameState, me: PlayerId) -> bool {
        st.game_id == self.game
            && st.phase == Phase::Setup
            && st.obstacles.tokens.iter().any(|t| {
                t.id == self.id
                    && t.pose == self.from
                    && t.flipped() == self.from_flipped
                    && lookup(&t.xws).is_some_and(|d| d.xws == self.xws)
                    && if self.from.is_some() {
                        obstacle::can_pick_up(st, me, t.id)
                    } else {
                        obstacle::placing(st) == Some(me)
                    }
            })
    }

    pub fn dragging(self) -> bool {
        self.offset.is_some()
    }

    pub fn rotate(&mut self, degrees: i32) {
        self.heading = (self.heading + degrees * 1000).rem_euclid(FULL_TURN);
    }

    pub fn flip(&mut self) {
        self.flipped = !self.flipped;
    }

    pub fn flipped(self) -> bool {
        self.flipped
    }

    fn pose(self, cursor: Point) -> Pose {
        let off = self.offset.unwrap_or(Point { x: 0, y: 0 });
        Pose::new(
            cursor.x.saturating_add(off.x),
            cursor.y.saturating_add(off.y),
            self.heading,
        )
    }

    pub fn finish(
        self,
        st: &GameState,
        me: PlayerId,
        cursor: Point,
    ) -> Result<Option<Action>, rules::RuleError> {
        let pose = self.pose(cursor);
        if self.from == Some(pose) && self.flipped == self.from_flipped {
            return Ok(None);
        }
        obstacle::check(st, me, self.id, pose, self.flipped)?;
        Ok(Some(Action::place_obstacle(self.id, pose, self.flipped)))
    }
}

/// Ten sam obrys, również dla wklęsłych chmur, przy namierzaniu i rozstawianiu.
pub fn at_point(st: &GameState, p: PointMm) -> Option<&Token> {
    st.obstacles.tokens.iter().find(|t| {
        t.shape()
            .is_some_and(|shape| shape.point_distance_um(p) == 0)
    })
}

/// Chwyt za rzeczywisty obrys. Zachowujemy
/// odległość środka żetonu od kursora, tak samo jak przy przeciąganiu statku.
pub fn pickup(st: &GameState, me: PlayerId, cursor: Point) -> Option<Grab> {
    if st.phase != Phase::Setup {
        return None;
    }
    let p = PointMm::new(f64::from(cursor.x) / 1000., f64::from(cursor.y) / 1000.);
    let t = at_point(st, p).filter(|t| obstacle::can_pick_up(st, me, t.id))?;
    let pose = t.pose?;
    let mut grab = Grab::new(st, t)?;
    grab.offset = Some(Point {
        x: pose.x - cursor.x,
        y: pose.y - cursor.y,
    });
    Some(grab)
}

/// Obrys w odległości R1 od żetonu, obliczany raz dla danej pozy. Każdy punkt
/// obrysu leży bliżej środka niż R1. Zatem na każdym promieniu można szukać
/// granicy przez bisekcję (suma kół R1 wzdłuż krawędzi zawiera środek).
fn exclusion(poly: &[PointMm], pose: Pose) -> Vec<Vec2> {
    let center = Vec2::new(pose.x_mm() as f32, pose.y_mm() as f32);
    let r = band_mm(1) as f32;
    let local: Vec<_> = poly
        .iter()
        .map(|p| Vec2::new(p.x as f32, p.y as f32) - center)
        .collect();
    let edges: Vec<_> = local
        .iter()
        .zip(local.iter().cycle().skip(1))
        .map(|(&a, &b)| (a, b - a, (b - a).length_squared().max(f32::EPSILON).recip()))
        .collect();
    (0..=128)
        .map(|i| {
            let dir = Vec2::from_angle(std::f32::consts::TAU * i as f32 / 128.);
            let (mut lo, mut hi) = (0., 2. * r);
            for _ in 0..15 {
                let d = (lo + hi) / 2.;
                let p = dir * d;
                let inside = edges.iter().any(|&(a, v, inv)| {
                    let t = ((p - a).dot(v) * inv).clamp(0., 1.);
                    p.distance_squared(a + v * t) <= r * r
                });
                if inside { lo = d } else { hi = d }
            }
            center + dir * hi
        })
        .collect()
}

#[derive(Component)]
pub(crate) struct Placed {
    pub id: ObjectId,
    xws: &'static str,
    kind: ObstacleKind,
    pose: Pose,
    flipped: bool,
    outline: Vec<PointMm>,
    limit: Vec<Vec2>,
}

impl Placed {
    fn new(id: ObjectId, def: &ObstacleDef, pose: Pose, flipped: bool) -> Self {
        let outline = def.outline_on(pose, flipped);
        let limit = exclusion(&outline, pose);
        Self {
            id,
            xws: def.xws,
            kind: def.kind,
            pose,
            flipped,
            outline,
            limit,
        }
    }

    fn transform(&self) -> Transform {
        let mut tr = pose_to_transform(self.pose.x, self.pose.y, self.pose.heading);
        if self.flipped {
            tr.scale.x = -1.;
        }
        tr
    }
}

fn ink(kind: ObstacleKind) -> Color {
    match kind {
        ObstacleKind::Asteroid => Color::srgb(0.98, 0.79, 0.56),
        ObstacleKind::Debris => Color::srgb(1.0, 0.48, 0.34),
        ObstacleKind::Gas | ObstacleKind::ElectroChaff => Color::srgb(0.28, 0.91, 0.91),
        ObstacleKind::Blaze | ObstacleKind::LooseCargo | ObstacleKind::SpareParts => {
            Color::srgb(1.0, 0.48, 0.34)
        }
    }
}

fn files(def: &ObstacleDef) -> Option<(String, String)> {
    let model = def.model;
    let root = "media/obstacles";
    if model.starts_with("Pom") {
        return Some((
            format!("{root}/models/{model}.glb"),
            format!("{root}/models/{model}.png"),
        ));
    }
    let atlas = if model.starts_with("Core") {
        "Core Astroids All.png"
    } else if model.starts_with("TFA") {
        "TFA Astroids All.png"
    } else if model.starts_with("GasCloud") {
        "GasCloudAll.jpg"
    } else if model.starts_with("Debris") {
        "Debrisfield All.png"
    } else {
        return None;
    };
    Some((
        format!("{root}/models/{model}-model.glb"),
        format!("{root}/textures/{atlas}"),
    ))
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub(super) fn sync(
    mut commands: Commands,
    game: Res<Game>,
    mut tokens: Query<(Entity, &mut Placed, &mut Transform)>,
    server: Res<AssetServer>,
    pack: Res<Pack>,
    mut loads: ResMut<MediaLoads>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let state = game
        .state()
        .map_or(&[][..], |s| s.obstacles.tokens.as_slice());
    let mut known = Vec::new();
    for (entity, mut token, mut tr) in &mut tokens {
        let Some((def, pose, flipped)) = state
            .iter()
            .find(|t| t.id == token.id)
            .and_then(|t| Some((lookup(&t.xws)?, t.pose?, t.flipped())))
            .filter(|(def, _, _)| def.xws == token.xws)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        if pose != token.pose || flipped != token.flipped {
            *token = Placed::new(token.id, def, pose, flipped);
            *tr = token.transform();
        }
        known.push(token.id);
    }
    for t in state.iter().filter(|t| !known.contains(&t.id)) {
        let (Some(pose), Some(def)) = (t.pose, lookup(&t.xws)) else {
            continue;
        };
        let fallback_mesh = meshes.add(token_mesh(&def.shape(Pose::default())));
        let fallback_material = materials.add(StandardMaterial {
            base_color: ink(def.kind).darker(0.22),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        let fallback_transform = Transform::from_xyz(0., MAT_TOP_MM + 0.30, 0.);
        // Model jest spłaszczony w pionie, żeby łuki i podstawki go przykrywały.
        // Skala pozioma pochodzi z tego samego wzorca, co obrys w rdzeniu.
        let visual = if let Some((path, texture)) =
            files(def).filter(|(m, t)| pack.file_exists(m) && pack.file_exists(t))
        {
            let mesh: Handle<Mesh> = server.load(
                GltfAssetLabel::Primitive {
                    mesh: 0,
                    primitive: 0,
                }
                .from_asset(path),
            );
            let image = server.load(texture);
            let material = materials.add(StandardMaterial {
                base_color_texture: Some(image.clone()),
                unlit: true,
                // Ujemna skala rodzica zmienia kolejność obiegu trójkątów.
                cull_mode: None,
                ..default()
            });
            loads.textures.push(TrackedTexture {
                image,
                material: material.clone(),
                fallback_color: ink(def.kind),
            });
            let scale = def.mm_per_unit() as f32;
            commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    fallback_transform.with_scale(Vec3::new(scale, 2., scale)),
                    NotShadowCaster,
                    PendingModel {
                        mesh,
                        fallback_mesh,
                        fallback_material,
                        fallback_transform,
                    },
                ))
                .id()
        } else {
            commands
                .spawn((
                    Mesh3d(fallback_mesh),
                    MeshMaterial3d(fallback_material),
                    fallback_transform,
                    NotShadowCaster,
                ))
                .id()
        };
        let placed = Placed::new(t.id, def, pose, t.flipped());
        commands
            .spawn((placed.transform(), placed, Visibility::default()))
            .add_child(visual);
    }
}

fn closed(poly: &[PointMm]) -> impl Iterator<Item = Vec3> + '_ {
    poly.iter()
        .chain(poly.first())
        .map(|p| core_mm_to_bevy(p.x as f32, p.y as f32, MAT_TOP_MM + 0.46))
}

pub(super) fn outlines(tokens: Query<&Placed>, mut g: Gizmos<AutoGizmos>) {
    for token in &tokens {
        g.linestrip(closed(&token.outline), ink(token.kind).with_alpha(0.77));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    game: Res<Game>,
    m: Res<Measure>,
    tokens: Query<&Placed>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    egui_input: Res<EguiWantsInput>,
    mut g: Gizmos<AutoGizmos>,
    mut cursor_g: Gizmos<MeasureGizmos>,
) {
    let Some(s) = &game.session else { return };
    let Tool::Obstacle(grab) = m.tool else { return };
    let guide = Color::srgba(0.60, 0.88, 1., 0.78);
    let edge = MAT_SIZE_MM * 0.5 - band_mm(2) as f32;
    let corners = [
        Vec2::new(-edge, -edge),
        Vec2::new(edge, -edge),
        Vec2::new(edge, edge),
        Vec2::new(-edge, edge),
    ];
    g.linestrip(corners.into_iter().chain([corners[0]]).map(at), guide);
    for token in tokens.iter().filter(|t| t.id != grab.id) {
        for &[a, b] in token.limit.as_chunks::<2>().0 {
            g.line(at(a), at(b), guide);
        }
    }
    if !egui_input.wants_pointer_input()
        && let Some(p) = cursor_core(&window, camera.0, camera.1)
        && let Some(def) = lookup(grab.xws)
    {
        let pose = grab.pose(um(p));
        let color = if obstacle::check(s.state(), s.me(), grab.id, pose, grab.flipped).is_ok() {
            Color::srgb(0.35, 1.0, 0.72)
        } else {
            Color::srgb(1.0, 0.35, 0.28)
        };
        cursor_g.linestrip(closed(&def.outline_on(pose, grab.flipped)), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::obstacle::CATALOG;
    use icewing_core::reducer::apply;

    #[test]
    fn setup_grab_respects_placer_rotation_and_undo() {
        let mut st = GameState::new(GameId([7; 16]));
        let [host, guest] = PlayerId::ALL;
        for player in [guest, host] {
            let xws = ["coreasteroid5", "yt2400debris0", "gascloud5"]
                .map(String::from)
                .to_vec();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        let token = st
            .obstacles
            .tokens
            .iter()
            .find(|t| t.owner == guest)
            .unwrap();
        let mut placing = Grab::new(&st, token).unwrap();
        assert!(!placing.active(&st, host));
        st.first_player = Some(host);
        assert!(placing.active(&st, host));
        assert!(!placing.active(&st, guest));
        placing.rotate(-15);
        placing.rotate(1);
        let point = Point {
            x: 125_000,
            y: -130_000,
        };
        let action = placing.finish(&st, host, point).unwrap().unwrap();
        apply(&mut st, host, &action).unwrap();
        assert!(!placing.active(&st, host));
        let cursor = Point {
            x: point.x + 2_000,
            ..point
        };
        let mut drag = pickup(&st, host, cursor).unwrap();
        assert!(drag.dragging());
        assert_eq!(drag.finish(&st, host, cursor), Ok(None));
        assert!(pickup(&st, guest, cursor).is_none());
        assert!(pickup(&st, host, Point { x: 0, y: 0 }).is_none());
        drag.flip();
        let flipped = drag.finish(&st, host, cursor).unwrap().unwrap();
        assert!(matches!(flipped, Action::PlaceObstacleFlipped { .. }));
        apply(&mut st, host, &flipped).unwrap();
        assert!(!drag.active(&st, host));
        let reverse = pickup(&st, host, cursor).unwrap();
        assert!(reverse.flipped());
        assert_eq!(reverse.finish(&st, host, cursor), Ok(None));
        apply(&mut st, host, &Action::Undo).unwrap();
        drag.flip();
        assert_eq!(drag.finish(&st, host, cursor), Ok(None));
        drag.rotate(15);
        let pos = Point {
            x: cursor.x + 8_000,
            ..cursor
        };
        let moved = drag.finish(&st, host, pos).unwrap().unwrap();
        assert_eq!(
            moved,
            Action::PlaceObstacle {
                id: placing.id,
                pose: Pose::new(133_000, -130_000, 1_000)
            }
        );
        assert_eq!(
            drag.finish(
                &st,
                host,
                Point {
                    x: 300_000,
                    ..cursor
                }
            ),
            Err(rules::RuleError::ObstacleEdge)
        );
        // Rywal potwierdził ruch w trakcie przeciągania.
        let reply = Action::PlaceObstacle {
            id: st.obstacles.tokens[0].id,
            pose: Pose::new(-180_000, 140_000, 0),
        };
        apply(&mut st, guest, &reply).unwrap();
        assert!(pickup(&st, host, cursor).is_none());
        assert!(!drag.active(&st, host));
        assert_eq!(
            drag.finish(&st, host, pos),
            Err(rules::RuleError::ObstacleTurn)
        );
        apply(&mut st, guest, &Action::Undo).unwrap();
        assert!(drag.active(&st, host));
        apply(&mut st, host, &Action::Undo).unwrap();
        assert!(!drag.active(&st, host));
    }

    #[test]
    fn all_guides_are_one_band_from_the_rotated_token_edges() {
        for def in CATALOG {
            let pose = Pose::from_mm(-100., 172., 56.0);
            for flipped in [false, true] {
                let shape = def.shape_on(pose, flipped);
                for p in exclusion(&def.outline_on(pose, flipped), pose) {
                    let gap = shape.point_distance_um(PointMm::new(f64::from(p.x), f64::from(p.y)));
                    assert!((gap - RANGE_BAND_UM).abs() <= 10, "{}: {gap}", def.xws);
                }
                assert!(files(def).is_some());
                assert!(token_mesh(&shape).count_vertices() >= 3);
            }
        }
    }
}
