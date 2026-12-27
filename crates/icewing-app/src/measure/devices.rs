//! Na stole pojawiają się tylko zatwierdzone urządzenia. Obrys, siatka
//! i trafienie kursora korzystają z geometrii rdzenia również bez paczki.

use super::*;
use crate::media::{MediaLoads, PendingModel, TrackedTexture};
use crate::pack::Pack;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use icewing_core::geometry::device::{self, DeviceKind};
use icewing_core::geometry::{Shape, Vec2 as PointMm};
use icewing_core::rules::devices::Device;
use std::collections::BTreeMap;

const EDGE_Y: f32 = MAT_TOP_MM + 2.2;
const BUOY_MODEL: &str = "media/obstacles/models/Buoy.glb";
const TEAM_MODEL: &str = "media/tokens/objective_new.glb";

pub fn at_point(st: &GameState, p: PointMm) -> impl Iterator<Item = ObjectId> + '_ {
    st.devices.tokens.iter().rev().filter_map(move |d| {
        (device::shape(d.kind, d.pose).point_distance_um(p) == 0).then_some(d.id)
    })
}

fn texture(kind: DeviceKind) -> &'static str {
    use DeviceKind::*;
    match kind {
        // Opcjonalne obrazy dopasowane do UV lokalnego Buoy.obj.
        // SensorBuoys.png w dawnym zapisie należy do innej siatki.
        RedBuoy => "media/tokens/devices/SensorBuoyRed.png",
        BlueBuoy => "media/tokens/devices/SensorBuoyBlue.png",
        Commando(device::Team::Imperial) => "media/tokens/devices/imp-commandos.png",
        Commando(device::Team::DeathWatch) => "media/tokens/devices/sep-commandos.png",
        Commando(_) => "media/tokens/devices/Mandos.png",
        Drk1 => "media/tokens/devices/DRKProbe.png",
        BuzzSwarm => "media/tokens/devices/buzz.png",
        ProtonBomb => "media/tokens/devices/proton.png",
        IonBomb => "media/bombs/ionbomb.png",
        SeismicCharge => "media/tokens/devices/seismic.png",
        Bomblet => "media/tokens/devices/bomblet.png",
        ThermalDetonator => "media/bombs/thermalbomb.png",
        ElectroProtonBomb => "media/bombs/electroproton.png",
        ConcussionBomb => "media/tokens/devices/Concussion Bomb Token.png",
        ProximityMine => "media/tokens/devices/proximity.png",
        ConnerNet => "media/tokens/devices/conner.png",
        ClusterMine => "media/bombs/clustermine.png",
        ClusterMineSide => "media/bombs/clustermine-side.png",
        BlazerBomb => "media/tokens/devices/blazebomb.png",
        Blaze => "media/tokens/devices/blaze.png",
        ElectroChaff => "media/obstacles/models/chaff.jpg",
        LooseCargo => "media/tokens/devices/cargo.png",
        SpareParts => "media/tokens/devices/spare-parts-texture.png",
    }
}

/// Bomba, płomień i mina zbliżeniowa mają obie strony w atlasie 1024 × 1024.
/// Na pierwszej stronie prowadnice są u góry, w rdzeniu od strony −Y.
fn uv(kind: DeviceKind, p: Vec2) -> [f32; 2] {
    use DeviceKind::*;
    match kind {
        // Górna powierzchnia Buoy.obj, po obrocie do osi rdzenia.
        RedBuoy | BlueBuoy => [0.55891 - p.x * 0.49132, 0.96488 - p.y * 0.64681],
        // Strona A atlasu 1536 × 1024. Przód oddziału w Mandos jest po
        // prawej, w pozostałych po lewej. Prowadnice wyznaczają oś +Y.
        Commando(device::Team::Imperial | device::Team::DeathWatch) => {
            [(4. + p.y * 663.) / 1536., (1017. - p.x * 841.) / 1024.]
        }
        Commando(_) => [(670. - p.y * 665.) / 1536., (179. + p.x * 838.) / 1024.],
        // Górne ściany buzz.obj i DRKProbe.obj. Dla sondy zostawiamy
        // margines 1,25% z każdej strony, bo przy końcach prowadnic
        // atlas przechodzi w przezroczystą biel.
        BuzzSwarm => [0.0875 + 0.5485 * p.y, 0.4936 - 0.4189 * p.x],
        #[allow(clippy::approx_constant)] // Współrzędna UV sondy, niezależna od kąta.
        Drk1 => [0.7854 - 0.7563 * p.x, 0.7609 - 0.7250 * p.y],
        ConnerNet | ClusterMine | ClusterMineSide => [p.x, p.y],
        ProximityMine => [(536. - p.x * 438.) / 1024., (528. - p.y * 446.) / 1024.],
        BlazerBomb => [(504. - p.x * 334.) / 1024., (518. - p.y * 361.) / 1024.],
        Blaze => [(542. - p.x * 451.) / 1024., (536. - p.y * 466.) / 1024.],
        // Współrzędne górnej strony modelu pomijają jasny margines zdjęcia.
        ElectroChaff => [0.987 - p.x * 0.977, 0.021 + p.y * 0.960],
        LooseCargo => [(261. - p.x * 258.) / 264., (195. - p.y * 185.) / 203.],
        // W modelu części prowadnice są na osi Z, w przeciwieństwie do bomb.
        SpareParts => [0.153 + p.y * 0.678, 0.835 - p.x * 0.677],
        _ => [(503. - p.x * 399.) / 1024., (525. - p.y * 399.) / 1024.],
    }
}

/// Wierzch i boki zgodne z tym samym wklęsłym wielokątem, co pomiar.
/// Ściany tworzymy tylko na zewnętrznym obrysie, bez szwów między częściami.
fn mesh(kind: DeviceKind) -> Mesh {
    let shape = device::shape(kind, Pose::default());
    let vertices = shape.parts().iter().flat_map(|part| {
        part.points()
            .iter()
            .map(|p| Vec2::new(p.x as f32, -p.y as f32))
    });
    let min = vertices.clone().fold(Vec2::INFINITY, Vec2::min);
    let max = vertices.clone().fold(Vec2::NEG_INFINITY, Vec2::max);
    let map = |p: Vec2| uv(kind, (p - min) / (max - min));
    let mut pos = Vec::new();
    let mut coords = Vec::new();
    let mut normal = Vec::new();
    let mut indices = Vec::new();
    let at = |p: &PointMm| Vec2::new(p.x as f32, -p.y as f32);
    for part in shape.parts() {
        let start = pos.len() as u32;
        for p in part.points().iter().map(at) {
            pos.push([p.x, 0., p.y]);
            coords.push(map(p));
            normal.push([0., 1., 0.]);
        }
        for i in start + 2..pos.len() as u32 {
            indices.extend([start, i - 1, i]);
        }
    }
    let outline = device::outline(kind, Pose::default());
    for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        let (a, b) = (at(a), at(b));
        let n = (b - a).perp().normalize_or_zero();
        let i = pos.len() as u32;
        for (p, h) in [(a, 0.), (a, -0.65), (b, -0.65), (b, 0.)] {
            pos.push([p.x, h, p.y]);
            coords.push(map(p));
            normal.push([n.x, 0., n.y]);
        }
        indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, coords)
    .with_inserted_indices(Indices::U32(indices))
}

/// W Buoy.obj początek lokalny to środek mniejszego koła. Rdzeń ma
/// początek 14,32 mm dalej i szeroki koniec ku +Y, w Bevy ku −Z.
fn buoy_transform(mut tr: Transform) -> Transform {
    tr.translation += tr.rotation * Vec3::new(0., 0., 14.32);
    tr.rotate_local_y(std::f32::consts::PI);
    tr.scale = Vec3::new(27.85, 8., 27.85);
    tr
}

/// Ten sam model co cele misji, obrócony stroną A atlasu ku górze.
fn team_transform(mut tr: Transform, team: device::Team) -> Transform {
    let left = matches!(team, device::Team::Imperial | device::Team::DeathWatch);
    tr.rotate_local_y(if left {
        -std::f32::consts::FRAC_PI_2
    } else {
        std::f32::consts::FRAC_PI_2
    });
    tr.rotate_local_x(std::f32::consts::PI);
    tr.scale = Vec3::new(100., 25., 100.);
    tr
}

/// Skale poziome (mm/jednostkę OBJ) i orientacje z docs/device-geometry.md.
/// Dla bomb i min (Z, X) modelu to (X, Y) rdzenia. W pionie spłaszczamy
/// żetony do ok. 0,65 mm, aby nie wystawały przez podstawki statków.
fn model(kind: DeviceKind, mut tr: Transform) -> Option<(&'static str, Transform)> {
    use DeviceKind::*;
    let (path, scale, height) = match kind {
        RedBuoy | BlueBuoy => return Some((BUOY_MODEL, buoy_transform(tr))),
        Commando(team) => return Some((TEAM_MODEL, team_transform(tr, team))),
        // Bombinea2 ma UV pojedynczej bomby, AllBombs używa zbiorczego atlasu.
        ProtonBomb | IonBomb | SeismicCharge | Bomblet | ThermalDetonator | ElectroProtonBomb
        | ConcussionBomb => ("media/tokens/devices/Bombinea2.glb", 10.311, 3.25),
        BlazerBomb => ("media/tokens/devices/BlazeBomb.glb", 10.311, 3.),
        // Ten sam model, dwie różne skale i tekstury z zapisu TTS.
        ProximityMine => ("media/tokens/devices/proximity.glb", 10.311, 3.25),
        Blaze => ("media/tokens/devices/proximity.glb", 10.448, 3.25),
        ElectroChaff => ("media/obstacles/models/electrochaff.glb", 9.486, 3.3),
        SpareParts => ("media/tokens/devices/spare-parts-model.glb", 16.978, 7.2),
        // Kontury wyznaczone z alfa tekstur lub dokładniejsze od lokalnej
        // siatki wizualnej, zwłaszcza przy prowadnicach obiektów zdalnych.
        ConnerNet | ClusterMine | ClusterMineSide | LooseCargo | Drk1 | BuzzSwarm => return None,
    };
    if kind != SpareParts {
        tr.rotate_local_y(std::f32::consts::FRAC_PI_2);
    }
    tr.scale = Vec3::new(scale, height, scale);
    Some((path, tr))
}

/// Zewnętrzny atlas boi nie należy do paczki. Malujemy oba kolory
/// w układzie UV lokalnego Buoy.obj, również dla zastępczej siatki.
fn buoy_texture(red: bool) -> Image {
    const SIZE: u32 = 256;
    let tint = if red {
        [214., 48., 51.]
    } else {
        [36., 145., 238.]
    };
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for row in 0..SIZE {
        for col in 0..SIZE {
            let p = (Vec2::new(col as f32, row as f32) + Vec2::splat(0.5)) / SIZE as f32;
            let v = (p - Vec2::new(0.31325, 0.71922)) / 0.24566;
            let r = v.length();
            let foot = (v + Vec2::Y).length();
            let rim = (r - 0.91).abs() < 0.028 || (foot - 0.54).abs() < 0.025;
            let light = if rim {
                1.15
            } else if (r - 0.79).abs() < 0.022 || (foot - 0.45).abs() < 0.025 {
                0.25
            } else {
                0.42 + 0.36 * (1. - r).max(0.)
            };
            rgba.extend(tint.map(|c| (c * light + 8.) as u8));
            rgba.push(255);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    crate::media::add_mipmaps(&mut image);
    image
}

fn ink(kind: DeviceKind) -> Color {
    use DeviceKind::*;
    match kind {
        BuzzSwarm => Color::srgb(0.9, 0.44, 0.32),
        RedBuoy => Color::srgb(0.94, 0.18, 0.15),
        BlueBuoy => Color::srgb(0.08, 0.53, 1.0),
        Commando(_) => Color::srgb(0.95, 0.82, 0.48),
        Drk1 => Color::srgb(0.27, 0.82, 0.94),
        BlazerBomb => Color::srgb(1.0, 0.64, 0.11),
        Blaze => Color::srgb(1.0, 0.30, 0.08),
        ElectroChaff => Color::srgb(0.20, 0.90, 1.0),
        LooseCargo => Color::srgb(0.86, 0.73, 0.57),
        SpareParts => Color::srgb(0.58, 0.63, 1.0),
        _ if kind.is_mine() => Color::srgb(1.0, 0.41, 0.26),
        _ => Color::srgb(1.0, 0.82, 0.27),
    }
}

#[derive(Component)]
pub(crate) struct Placed {
    pub id: ObjectId,
    /// Półwymiary w lokalnym układzie urządzenia, niezależne od skali modelu.
    pub half: Vec2,
    kind: DeviceKind,
    pose: Pose,
    shape: Shape,
    outline: Vec<Vec3>,
}

impl Placed {
    fn new(d: &Device) -> Self {
        let edge = device::outline(d.kind, d.pose);
        let outline = edge
            .iter()
            .chain(edge.first())
            .map(|p| core_mm_to_bevy(p.x as f32, p.y as f32, EDGE_Y))
            .collect();
        let half = device::outline(d.kind, Pose::default())
            .iter()
            .map(|p| Vec2::new(p.x as f32, p.y as f32).abs())
            .fold(Vec2::ZERO, Vec2::max);
        Self {
            id: d.id,
            half,
            kind: d.kind,
            pose: d.pose,
            shape: device::shape(d.kind, d.pose),
            outline,
        }
    }
}

type Models = BTreeMap<DeviceKind, (Handle<Mesh>, Handle<StandardMaterial>)>;

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub(super) fn sync(
    mut commands: Commands,
    game: Res<Game>,
    mut placed: Query<(Entity, &Placed, &mut Transform)>,
    server: Res<AssetServer>,
    pack: Res<Pack>,
    mut loads: ResMut<MediaLoads>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut models: Local<Models>,
) {
    let tokens = game
        .state()
        .map_or(&[][..], |s| s.devices.tokens.as_slice());
    // Kolejność wystawienia rozstrzyga też, co widać przy nakładaniu żetonów.
    let height = |i: usize| MAT_TOP_MM + 0.8 + i as f32 * 0.01;
    let mut known = Vec::new();
    for (entity, t, mut tr) in &mut placed {
        let Some(i) = tokens
            .iter()
            .position(|d| d.id == t.id && d.kind == t.kind && d.pose == t.pose)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        if tr.translation.y != height(i) {
            tr.translation.y = height(i);
        }
        known.push(t.id);
    }
    for (i, d) in tokens
        .iter()
        .enumerate()
        .filter(|(_, d)| !known.contains(&d.id))
    {
        let (geometry, material) = models.entry(d.kind).or_insert_with(|| {
            let path = texture(d.kind);
            let fallback = match d.kind {
                DeviceKind::RedBuoy => Color::srgb(0.48, 0.075, 0.085),
                DeviceKind::BlueBuoy => Color::srgb(0.04, 0.23, 0.53),
                _ => ink(d.kind).darker(0.25),
            };
            let image = pack
                .file_exists(path)
                .then(|| server.load(path))
                .or_else(|| {
                    d.kind
                        .is_buoy()
                        .then(|| images.add(buoy_texture(d.kind == DeviceKind::RedBuoy)))
                });
            let material = materials.add(StandardMaterial {
                base_color: if image.is_some() {
                    Color::WHITE
                } else {
                    fallback
                },
                base_color_texture: image.clone(),
                unlit: true,
                cull_mode: None,
                ..default()
            });
            if let Some(image) = image
                && image.path().is_some()
            {
                loads.textures.push(TrackedTexture {
                    image,
                    material: material.clone(),
                    fallback_color: fallback,
                    done: false,
                });
            }
            (meshes.add(mesh(d.kind)), material)
        });
        let mut tr = pose_to_transform(d.pose.x, d.pose.y, d.pose.heading);
        tr.translation.y = height(i);
        let mut entity = commands.spawn((
            Placed::new(d),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
        ));
        if let Some((path, transform)) =
            model(d.kind, tr).filter(|(path, _)| pack.file_exists(path))
        {
            let mesh: Handle<Mesh> = server.load(
                GltfAssetLabel::Primitive {
                    mesh: 0,
                    primitive: 0,
                }
                .from_asset(path),
            );
            entity.insert((
                Mesh3d(mesh.clone()),
                transform,
                PendingModel {
                    mesh,
                    fallback_mesh: geometry.clone(),
                    fallback_material: material.clone(),
                    fallback_transform: tr,
                },
            ));
        } else {
            entity.insert((Mesh3d(geometry.clone()), tr));
        }
    }
}

pub(super) fn draw(
    tokens: Query<(&Placed, &MeshMaterial3d<StandardMaterial>)>,
    materials: Res<Assets<StandardMaterial>>,
    mut g: Gizmos<AutoGizmos>,
) {
    for (token, material) in &tokens {
        g.linestrip(token.outline.iter().copied(), ink(token.kind));
        if token.kind.is_buoy()
            && materials
                .get(&material.0)
                .and_then(|m| m.base_color_texture.as_ref())
                .and_then(Handle::path)
                .is_none()
        {
            buoy_mark(&mut g, token);
        } else if token.kind.is_team()
            && materials
                .get(&material.0)
                .is_none_or(|m| m.base_color_texture.is_none())
        {
            let pose = token.pose;
            let tr = pose_to_transform(pose.x, pose.y, pose.heading);
            let at =
                |x: f32, y: f32| tr.transform_point(Vec3::new(x, EDGE_Y - tr.translation.y, -y));
            let ink = Color::srgb(0.08, 0.11, 0.17);
            let dx = 15.1 * (device::COMMANDO_HALF_ARC as f32).to_radians().tan();
            g.linestrip([at(-dx, 15.1), at(0., 0.), at(dx, 15.1)], ink);
            for y in [-7., -12.] {
                g.linestrip([at(-8., y), at(0., y + 4.), at(8., y)], ink);
            }
        }
    }
}

/// Znak anteny obraca się wraz z asymetryczną boją. Nie wymaga tekstury z paczki.
fn buoy_mark(g: &mut Gizmos<AutoGizmos>, token: &Placed) {
    let pose = token.pose;
    let tr = pose_to_transform(pose.x, pose.y, pose.heading);
    let at = |x: f32, y: f32| tr.transform_point(Vec3::new(x, EDGE_Y - tr.translation.y, -y));
    let white = Color::srgb(0.94, 0.98, 1.);
    let accent = ink(token.kind);
    let arc = |r: f32, i: i32| {
        let angle = (i - 12) as f32 * 0.10;
        at(r * angle.sin(), 5. + r * angle.cos())
    };
    for r in [9., 15.] {
        g.linestrip((0..=24).map(|i| arc(r, i)), white);
    }
    g.linestrip(
        (0..=16).map(|i| {
            let p = Vec2::from_angle(std::f32::consts::TAU * i as f32 / 16.) * 3.;
            at(p.x, 5. + p.y)
        }),
        white,
    );
    g.line(at(0., 2.), at(0., -10.), white);
    g.line(at(-6., -10.), at(6., -10.), white);
    for y in [-16., -20.] {
        g.line(at(-6., y), at(6., y), accent);
    }
}

/// Zrzuty mogą pokryć się na stole. Kolejne etykiety układamy pod poprzednimi,
/// zachowując położenie w poziomie i identyfikatory przy najechaniu.
fn place_label(mut rect: egui::Rect, occupied: &mut Vec<egui::Rect>) -> egui::Rect {
    for _ in 0..occupied.len() {
        let Some(other) = occupied.iter().find(|r| r.intersects(rect)) else {
            break;
        };
        rect = rect.translate(egui::vec2(0., other.bottom() + 2. - rect.top()));
    }
    occupied.push(rect);
    rect
}

/// Licznik w punktach ekranu pozostaje czytelny po oddaleniu kamery.
pub(super) fn labels(
    mut contexts: EguiContexts,
    egui_input: Res<EguiWantsInput>,
    game: Res<Game>,
    tokens: Query<&Placed>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
) -> Result {
    let Some(st) = game.state() else {
        return Ok(());
    };
    if st.devices.tokens.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx) {
        return Ok(());
    }
    let th = theme::get();
    let (camera, cam_t) = *camera;
    let hover = cursor_core(&window, camera, cam_t)
        .filter(|_| !egui_input.wants_pointer_input())
        .map(|p| PointMm::new(f64::from(p.x), f64::from(p.y)));
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("device_labels"),
    ));
    let mut occupied = Vec::new();
    let pad = egui::vec2(th.sp.xs, 1.);
    for token in &tokens {
        let Some(d) = st.devices.token(token.id) else {
            continue;
        };
        let hovered = hover.is_some_and(|p| token.shape.point_distance_um(p) == 0);
        let identify = d.kind.is_remote() || hovered || st.devices.choice.is_some();
        if d.fuses == 0 && !identify {
            continue;
        }
        let center = core_mm_to_bevy(d.pose.x_mm() as f32, d.pose.y_mm() as f32, EDGE_Y);
        let Ok(at) = camera.world_to_viewport(cam_t, center) else {
            continue;
        };
        let at = crate::coords::viewport_to_egui(at, window.scale_factor(), ctx.pixels_per_point());
        let mut lines = Vec::new();
        if identify {
            lines.push(t::device_label(&game.names, d));
        }
        if d.fuses > 0 {
            lines.push(t::fuses(d.fuses));
        }
        let color = if d.fuses > 0 {
            th.col.warning
        } else {
            th.player(d.owner.index() + 1)
        };
        let galley = painter.layout_no_wrap(lines.join(" · "), th.small_strong(), color);
        let mut pos = at + egui::vec2(0., th.sp.md);
        // Stała etykieta nie powinna zakrywać grafiki zdalnego obiektu.
        if d.kind.is_remote() {
            for &point in &token.outline {
                if let Ok(p) = camera.world_to_viewport(cam_t, point) {
                    let p = crate::coords::viewport_to_egui(
                        p,
                        window.scale_factor(),
                        ctx.pixels_per_point(),
                    );
                    pos.y = pos.y.max(p.y + 2.);
                }
            }
        }
        let rect = egui::Align2::CENTER_TOP.anchor_size(pos, galley.size());
        let rect = place_label(rect.expand2(pad), &mut occupied);
        painter.rect_filled(rect, th.r.small, th.col.panel);
        painter.galley(rect.min + pad, galley, color);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn device_model_landmarks_follow_the_rotated_rule_outline() {
        use DeviceKind::*;
        // Pary skrajnych wierzchołków (X, Z) z OBJ modu. Pomiar sprawdza
        // także orientację prowadnic względem zrzutu, a nie sam rozmiar.
        let mine = [(-3.581338, -1.277189), (0.027692, -3.452481)];
        for (kind, landmarks) in [
            (ProtonBomb, [(-1.789145, -1.341564), (1.5, 1.4)]),
            (BlazerBomb, [(-1.8, -1.28), (1.666778, 1.048954)]),
            (ProximityMine, mine),
            (Blaze, mine),
            (ElectroChaff, [(-3.676407, -1.29997), (-1.60248, -6.170201)]),
            (SpareParts, [(-0.033493, -1.439869), (-0.525073, 1.300051)]),
        ] {
            for heading in [0, 83_000, 179_500] {
                let pose = Pose::new(115_000, 325_000, heading);
                let tr = pose_to_transform(pose.x, pose.y, heading);
                let (_, transform) = model(kind, tr).unwrap();
                let points = device::outline(kind, pose);
                for (x, z) in landmarks {
                    let p = transform.transform_point(Vec3::new(x, 0., z));
                    assert!(
                        points.iter().any(|q| {
                            (q.x - f64::from(p.x)).abs() < 0.005
                                && (q.y + f64::from(p.z)).abs() < 0.005
                        }),
                        "{kind:?} at {p:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn droid_art_uses_only_the_face_with_its_guide_on_the_correct_end() {
        let end = Vec2::new(0.5, 1.);
        let front = Vec2::new(0.5, 0.);
        let probe = |p| uv(DeviceKind::Drk1, p);
        let swarm = |p| uv(DeviceKind::BuzzSwarm, p);
        assert!(probe(end)[1] < 0.05 && probe(front)[1] < 0.765);
        assert!(swarm(end)[0] > 0.63 && swarm(front)[0] < 0.09);
        assert!(swarm(Vec2::ZERO)[1] < 0.5);
    }

    #[test]
    fn buoy_model_matches_the_rotated_rule_shape_and_has_distinct_markings() {
        assert_ne!(texture(DeviceKind::RedBuoy), texture(DeviceKind::BlueBuoy));
        for heading in [0, 37_000, 270_000] {
            let pose = Pose::new(72_000, -35_000, heading);
            let tr = buoy_transform(pose_to_transform(pose.x, pose.y, heading));
            let outline = device::outline(DeviceKind::BlueBuoy, pose);
            for (x, z) in [(0., 1.504109), (0., -0.474652), (0.751533, 0.752576)] {
                let p = tr.transform_point(Vec3::new(x, 0., z));
                assert!(outline.iter().any(|q| {
                    (q.x - f64::from(p.x)).abs() < 0.1 && (q.y + f64::from(p.z)).abs() < 0.1
                }));
            }
        }
        let red = buoy_texture(true);
        let blue = buoy_texture(false);
        assert!(red.texture_descriptor.mip_level_count > 1);
        assert_ne!(red.data, blue.data);
    }

    #[test]
    fn coincident_devices_keep_all_fuse_labels_readable() {
        let mut occupied = Vec::new();
        let rect = egui::Rect::from_min_size(egui::pos2(80., 30.), egui::vec2(48., 15.));
        let first = place_label(rect, &mut occupied);
        let second = place_label(rect, &mut occupied);
        let third = place_label(rect, &mut occupied);
        assert_eq!(first, rect);
        assert!(first.bottom() < second.top() && second.bottom() < third.top());
        let aside = rect.translate(egui::vec2(50., 0.));
        assert_eq!(place_label(aside, &mut occupied), aside);
    }

    #[test]
    fn token_mesh_and_outline_match_the_rule_geometry_for_every_device() {
        use DeviceKind::*;
        for kind in [
            ProtonBomb,
            IonBomb,
            SeismicCharge,
            Bomblet,
            ThermalDetonator,
            ElectroProtonBomb,
            ConcussionBomb,
            ProximityMine,
            ConnerNet,
            ClusterMine,
            ClusterMineSide,
            BlazerBomb,
            Blaze,
            ElectroChaff,
            LooseCargo,
            SpareParts,
            Drk1,
            BuzzSwarm,
            RedBuoy,
            BlueBuoy,
            Commando(device::Team::ClanWren),
            Commando(device::Team::Imperial),
            Commando(device::Team::DeathWatch),
            Commando(device::Team::Mandalorian),
            Commando(device::Team::NiteOwl),
        ] {
            let d = Device {
                id: 2,
                ship: 1,
                owner: PlayerId::Guest,
                kind,
                pose: Pose::new(-76_500, 35_200, 128_000),
                damage: 0,
                charges: 0,
                engaged: false,
                fuses: 0,
            };
            let placed = Placed::new(&d);
            assert_eq!(placed.outline.first(), placed.outline.last());
            assert!(placed.half.x > 10. && placed.half.y > 0.);
            let m = mesh(kind);
            let Some(VertexAttributeValues::Float32x2(uvs)) = m.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("{kind:?}");
            };
            assert!(uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
            let Some(VertexAttributeValues::Float32x3(vertices)) =
                m.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("{kind:?}");
            };
            assert!(vertices.len() >= 3);
            assert_eq!(vertices.len(), uvs.len());
            assert!(vertices.iter().any(|p| p[1] < 0.));
            let tr = pose_to_transform(d.pose.x, d.pose.y, d.pose.heading);
            for &[x, y, z] in vertices {
                let p = tr.transform_point(Vec3::new(x, y, z));
                let p = PointMm::new(f64::from(p.x), -f64::from(p.z));
                assert!(placed.shape.point_distance_um(p) <= 1, "{kind:?} at {p:?}");
            }
        }
    }
}
