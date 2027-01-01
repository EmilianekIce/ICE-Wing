//! Stół: mata, światło, statki (modele z paczki albo zastępcze bryły), wybór
//! kliknięciem i przeciąganie statku myszą.
//!
//! Statki gry odpowiadają statkom w `GameState` (pole [`Ship::game`]); ich poza pochodzi
//! ze stanu sesji, z animacji ruchu albo (chwilowo) z przeciągania. Statki ze skryptu
//! (kroki `Ship`) są lokalne i nie trafiają do rdzenia.

use std::collections::{BTreeSet, VecDeque};

use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings};
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use icewing_core::action::{Action, POSE_LIMIT};
use icewing_core::geometry::{FULL_TURN, ObjectId, Pose};

use crate::bases;
use crate::camera::{FOV_Y, OrbitCamera};
use crate::coords::{
    MAT_SIZE_MM, SMALL_BASE_MM, bevy_to_core_mm, heading_deg_to_rotation, point_in_base,
    pose_to_transform,
};
use crate::game::{AnimRequest, Game, GameCmd, GameInbox, GameSet};
use crate::media::{MediaLoads, PendingModel, TrackedTexture};
use crate::pack::Pack;
use crate::pointer::{Gesture, PointerGesture, gesture_signal};
use crate::scene::{self, SceneGlow};
use crate::testships;
use crate::ui2::anim::UiClock;
use crate::ui2::console::ConsoleState;
use crate::ui2::theme;

mod broadcast;
mod configuration;
mod effects;
mod formation;
mod landing;
pub(crate) use effects::shot_audio;
pub(crate) mod models;
pub(crate) mod turrets;

/// Ruch kursora (px), po którym wciśnięty przycisk zaczyna przeciąganie.
pub(crate) const DRAG_THRESHOLD_PX: f32 = 5.0;
/// Obrót statku klawiszem Q/E w czasie przeciągania (stopnie).
const DRAG_ROTATE_DEG: f32 = 15.0;
/// Po tylu sekundach poza z przeciągania ustępuje stanowi, jeśli nic już nie czeka na `Commit`.
const HELD_TIMEOUT_S: f32 = 0.5;

/// Grubość zastępczej bazy i płaszczyzna obrysów w mm.
const BASE_HEIGHT: f32 = 3.0;
/// Statek na bazie (model z paczki albo zastępcza bryła).
#[derive(Component, Debug)]
pub struct Ship {
    pub name: String,
    pub base_mm: f32,
    /// `xws` statku z paczki.
    pub ship: Option<String>,
    /// `xws` pilota z paczki.
    pub pilot: Option<String>,
    /// Identyfikator statku w stanie gry (`None`: statek lokalny ze skryptu).
    pub game: Option<ObjectId>,
}

impl Ship {
    fn strut_chassis(&self) -> bool {
        matches!(
            self.ship.as_deref(),
            Some("hyenaclassdroidbomber" | "vultureclassdroidfighter")
        )
    }
}

/// Animacja ruchu statku gry (czysto wizualna: stan zmienił się od razu).
#[derive(Component, Debug)]
pub struct ShipAnim {
    current: AnimRequest,
    queue: VecDeque<AnimRequest>,
    elapsed: f32,
    sounded: bool,
}

impl ShipAnim {
    fn new(current: AnimRequest) -> Self {
        Self {
            current,
            queue: VecDeque::new(),
            sounded: false,
            elapsed: 0.,
        }
    }

    fn progress(&self) -> f32 {
        (self.elapsed / self.current.seconds.max(0.01)).clamp(0., 1.)
    }

    fn pose(&self) -> Pose {
        sample_pose(&self.current.samples, self.distance(self.progress()))
    }

    fn distance(&self, t: f32) -> f32 {
        self.current.distance(t)
    }

    /// Podstawka osiąga pozycję docelową w zwykłym czasie. Tylko
    /// odbicie kadłuba i okruchy mogą jeszcze wybrzmieć po ruchu.
    fn duration(&self) -> f32 {
        self.current
            .contacts
            .iter()
            .map(|hit| hit.at + crate::game::Contact::SECONDS)
            .fold(self.current.seconds, f32::max)
    }

    /// Akcja wykonana od razu po ruchu zachowuje końcówkę poprzedniej
    /// trajektorii. Cofnięcie w locie wraca z rzeczywiście widocznej pozy.
    fn append(&mut self, mut next: AnimRequest) {
        let last = self.queue.back().unwrap_or(&self.current);
        if next.undo
            && self.queue.back().is_some_and(|tail| {
                tail.samples.first() == next.samples.last()
                    && tail.samples.last() == next.samples.first()
            })
        {
            self.queue.pop_back();
        } else if next.undo || last.samples.last() != next.samples.first() {
            if let Some(first) = next.samples.first_mut() {
                *first = self.pose();
            }
            *self = Self::new(next);
        } else {
            self.queue.push_back(next);
        }
    }

    fn speed(&self) -> f32 {
        1. + 0.55 * self.queue.len().min(3) as f32
    }

    fn advance(&mut self, dt: f32) {
        // Po serii szybkich potwierdzeń nadrabiamy kolejkę bez gubienia
        // ułamka klatki między odcinkami.
        let mut left = dt;
        loop {
            let speed = self.speed();
            let end = self.duration().max(0.01);
            let remaining = (end - self.elapsed).max(0.) / speed;
            if left < remaining || self.queue.is_empty() {
                self.elapsed = (self.elapsed + left * speed).min(end);
                break;
            }
            left -= remaining;
            self.current = self.queue.pop_front().unwrap();
            self.sounded = false;
            self.elapsed = 0.;
        }
    }
}

/// Klatka diagnostyczna tylko dla skryptowego zrzutu. Domyślne skrypty
/// i wyłączone animacje nadal przechodzą prosto do pozy końcowej.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum Still {
    #[default]
    None,
    Move(f32),
    Shot(f32),
    Destroy(f32),
    Config(f32),
    Drop(f32),
    Blast(f32),
    Idle(f32),
    Turret(f32),
}

impl Still {
    /// Próbkowanie tego samego efektu po ukończeniu kroków skryptu.
    pub(crate) fn seek(&mut self, time: f32) {
        match self {
            Self::Move(t)
            | Self::Shot(t)
            | Self::Destroy(t)
            | Self::Config(t)
            | Self::Drop(t)
            | Self::Blast(t)
            | Self::Idle(t)
            | Self::Turret(t) => *t = time,
            Self::None => {}
        }
    }

    fn parse(value: &str) -> Option<Self> {
        let (kind, fraction) = value.split_once(':')?;
        let t: f32 = fraction.parse().ok()?;
        if !(0. ..=1.).contains(&t) {
            return None;
        }
        match kind {
            "move" => Some(Self::Move(t)),
            "shot" => Some(Self::Shot(t)),
            "destroy" => Some(Self::Destroy(t)),
            "config" => Some(Self::Config(t)),
            "drop" => Some(Self::Drop(t)),
            "blast" => Some(Self::Blast(t)),
            "idle" => Some(Self::Idle(t)),
            "turret" => Some(Self::Turret(t)),
            _ => None,
        }
    }
}

#[derive(Component)]
pub(crate) struct FrozenFlight;

fn setup_still(
    mut commands: Commands,
    clock: Res<UiClock>,
    capture: Option<Res<crate::capture::CaptureConfig>>,
) {
    let mut still = Still::None;
    if clock.frozen
        && capture.is_some()
        && let Ok(value) = std::env::var("ICEWING_TABLE_FRAME")
    {
        if let Some(frame) = Still::parse(&value) {
            still = frame;
            info!("ICEWING_TABLE_FRAME: {frame:?}");
        } else {
            warn!(
                "ICEWING_TABLE_FRAME: oczekiwano move:0..1 lub shot/destroy/config/drop/blast/idle/turret:0..1"
            );
        }
    }
    commands.insert_resource(still);
}

/// Poza z przeciągania wysłana jako `SetPose`, trzymana do potwierdzenia.
#[derive(Component, Debug)]
struct HeldPose {
    pose: Pose,
    age: f32,
}

/// Przeciąganie statku myszą.
#[derive(Resource, Default, Debug)]
struct Drag(Option<DragState>);

#[derive(Debug)]
struct DragState {
    /// Never finish a gesture as an ordinary SetPose after losing a shared draft.
    manual: bool,
    /// Statek pod kursorem przy wciśnięciu (`None`: puste miejsce stołu).
    entity: Option<Entity>,
    /// Statek gry pod kursorem przy wciśnięciu.
    game: Option<ObjectId>,
    /// Trafione obiekty w trybie wskazywania celu.
    hits: Vec<ObjectId>,
    start_cursor: Vec2,
    shift: bool,
    /// Środek statku minus punkt chwycenia (Bevy).
    offset: Vec3,
    heading_deg: f32,
    /// Statek wolno przeciągać (rozstawienie albo statek lokalny).
    draggable: bool,
    /// Przeciąganie trwa.
    active: bool,
    /// Kursor przeszedł próg bez przeciągania: puszczenie nie jest kliknięciem.
    moved: bool,
}

/// Prośba o wybór statku gry (skrypt); spełniana, gdy encja już istnieje.
#[derive(Resource, Default, Debug)]
pub struct SelectGameShip(pub Option<ObjectId>);

/// Statki gry, dla których zlecono już postawienie encji.
#[derive(Resource, Default)]
struct SpawnedGameShips(BTreeSet<ObjectId>);

/// Listwy ColorId lub zastępcza baza statku, podświetlane po wyborze.
#[derive(Component)]
struct BaseMesh;

/// Aktualnie wybrany obiekt.
#[derive(Resource, Default, Debug)]
pub struct Selection(pub Option<Entity>);

/// Wspólny wynik dla kliknięcia, podglądu karty i obrysu pod kursorem.
#[derive(Resource, Default)]
pub(crate) struct ShipHit {
    pub(crate) entity: Option<Entity>,
    nearby: Option<Entity>,
    point: Option<(Vec2, Vec3)>,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct HitTest;

#[derive(Resource)]
struct SelectionMaterials {
    normal: Vec<(Entity, Handle<StandardMaterial>)>,
    highlight: Handle<StandardMaterial>,
}

/// Trzpień zastępczy i wczytany z GLB to ta sama encja. Zmiana
/// ustawienia nie przebudowuje modelu ani nadruku podstawki.
#[derive(Component)]
struct Peg;

fn show_pegs(clock: Res<UiClock>, mut pegs: Query<&mut Visibility, With<Peg>>) {
    let visible = if clock.enabled {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut peg in &mut pegs {
        peg.set_if_neq(visible);
    }
}

pub struct TablePlugin;

/// Tylko wizualizacja publicznego stanu gry w procesie widza. Nie instaluje
/// obsługi myszy, klawiatury, miarki, narzędzi rozstawienia ani sesji.
pub struct ObserverTablePlugin;

/// Odtworzenie stanu widza musi zakończyć się przed tą grupą.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObserverTableSet;

/// Jednorazowe przejście do innej klatki powtórki. Kasuje również trwające
/// efekty, których nie ma już w kolejkach Game.anims i Game.shots.
#[derive(Resource, Default)]
pub struct ObserverCut(pub bool);

#[derive(bevy::ecs::system::SystemParam)]
struct TableClock<'w> {
    ui: Res<'w, UiClock>,
    cut: Option<Res<'w, ObserverCut>>,
}

impl TableClock<'_> {
    fn instant(&self) -> bool {
        self.ui.instant() || self.cut.as_ref().is_some_and(|c| c.0)
    }
}

impl Plugin for ObserverTablePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(scene::ScenePlugin { headless: false });
        init_visuals(app);
        crate::measure::observer_pieces(app);
        app.init_resource::<Still>()
            .init_resource::<ObserverCut>()
            .insert_resource(ClearColor(Color::srgb_u8(9, 15, 25)))
            .add_systems(Startup, broadcast::setup)
            .add_systems(
                Update,
                (
                    effects::salvos,
                    (sync_game_ships, effects::destruction::animate).chain(),
                    spawn_pending,
                    bases::finish_stands,
                    configuration::sync,
                    effects::measure_hulls,
                    start_anims,
                    drive_game_poses,
                    (landing::sync, effects::bank_hulls).chain(),
                    (turrets::sync, effects::gunnery::track).chain(),
                    models::objectives,
                    models::scenery,
                    broadcast::frame,
                    broadcast::end_frame,
                )
                    .chain()
                    .in_set(ObserverTableSet),
            )
            // Etykieta i model muszą mieć tę samą klatkę lotu i zbliżenia.
            .configure_sets(
                PostUpdate,
                bevy_egui::EguiPostUpdateSet::EndPass
                    .after(bevy::camera::CameraUpdateSystems)
                    .after(TransformSystems::Propagate),
            );
    }
}

fn init_visuals(app: &mut App) {
    app.init_resource::<PendingSpawns>()
        .init_resource::<SpawnedGameShips>()
        .init_resource::<effects::Recoil>()
        .init_resource::<effects::Volleys>()
        .init_resource::<landing::Landings>()
        .add_systems(
            PostUpdate,
            show_pegs.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        )
        .insert_resource(GlobalAmbientLight {
            brightness: 300.0,
            ..default()
        })
        .init_gizmo_group::<SelectRing>()
        .init_gizmo_group::<effects::Glow>()
        .add_systems(
            Startup,
            (
                setup_contact_shadow,
                configure_select_ring,
                models::setup,
                turrets::setup,
            ),
        );
}

impl Plugin for TablePlugin {
    fn build(&self, app: &mut App) {
        init_visuals(app);
        #[cfg(target_arch = "wasm32")]
        app.init_resource::<PreloadedHulls>()
            .add_systems(Update, preload_hulls.after(spawn_pending));
        app.init_resource::<ShipHit>()
            .init_resource::<Selection>()
            .init_resource::<models::ObjectiveGhost>()
            .init_resource::<Drag>()
            .init_resource::<SelectGameShip>()
            .insert_resource(ClearColor(Color::srgb(0.08, 0.08, 0.1)))
            .add_systems(Startup, (setup_table, setup_still))
            .add_systems(
                Update,
                (
                    effects::salvos,
                    (sync_game_ships, effects::destruction::animate).chain(),
                    spawn_pending,
                    bases::finish_stands,
                    configuration::sync,
                    effects::measure_hulls,
                    start_anims,
                    drive_game_poses,
                    (landing::sync, effects::bank_hulls).chain(),
                    select_requested,
                    find_ship.in_set(HitTest).after(crate::measure::ToolInput),
                    (pick_and_drag, share_cursor)
                        .chain()
                        .run_if(crate::ui2::game_menu::table_input),
                    (turrets::sync, effects::gunnery::track).chain(),
                    (
                        models::objectives.after(crate::measure::draw_satellites),
                        models::scenery,
                    )
                        .chain(),
                    deployment_guide,
                    highlight_selection,
                    highlight_glow,
                    selection_ping,
                    effects::hover,
                )
                    .chain()
                    .after(GameSet),
            );
    }
}

/// Pierścień wyboru (UI.7, D7): przy wyborze statku od krawędzi bazy rozchodzi się obrys
/// w kolorze akcentu motywu (P.10) i gaśnie. Stały znak wyboru to podświetlona baza ([`highlight_selection`]).
#[derive(Default, Reflect, GizmoConfigGroup)]
struct SelectRing;

/// Grubość linii pierścienia wyboru (px), odległość, na którą się rozchodzi (mm), wysokość nad
/// matą (mm) i zaokrąglenie narożnika (mm).
const PING_PX: f32 = 3.0;
const PING_SPREAD_MM: f32 = 18.0;
const PING_Y_MM: f32 = 1.0;
const PING_CORNER_MM: f32 = 6.0;

fn configure_select_ring(mut store: ResMut<GizmoConfigStore>) {
    let cfg = store.config_mut::<SelectRing>().0;
    cfg.line.width = PING_PX;
    cfg.line.joints = GizmoLineJoint::Round(4);
    store.config_mut::<effects::Glow>().0.line.width = 7.;
}

/// Kolor podświetlenia bazy wybranego statku (pierścień wyboru: akcent motywu).
pub const SELECT_COLOR: Color = Color::srgb(1.0, 0.85, 0.2);

/// Postęp pierścienia 0..1: rozmiar obrysu (bok, mm) i krycie.
fn ping_ring(base_mm: f32, p: f32, ease: fn(f32) -> f32) -> (f32, f32) {
    let p = p.clamp(0.0, 1.0);
    let side = base_mm + 2.0 * (1.5 + PING_SPREAD_MM * ease(p));
    (side, 1.0 - p)
}

/// Rysuje pierścień po zmianie wyboru (przy zamrożonym zegarze: tryb zrzutu, `Animations`
/// off, go nie ma).
fn selection_ping(
    selection: Res<Selection>,
    time: Res<Time>,
    clock: Res<UiClock>,
    ships: Query<(&Ship, &GlobalTransform)>,
    mut ping: Local<Option<(Entity, f32)>>,
    mut gizmos: Gizmos<SelectRing>,
) {
    if selection.is_changed() {
        *ping = selection.0.filter(|_| !clock.instant()).map(|e| (e, 0.0));
    }
    let Some((e, elapsed)) = ping.as_mut() else {
        return;
    };
    *elapsed += time.delta_secs();
    let th = theme::get();
    let p = *elapsed / th.dur.slow;
    let found = ships.get(*e).ok().filter(|_| p < 1.0);
    let Some((ship, gt)) = found else {
        *ping = None;
        return;
    };
    let (side, alpha) = ping_ring(ship.base_mm, p, th.dur.easing);
    let (_, rot, pos) = gt.to_scale_rotation_translation();
    let iso = Isometry3d::new(
        Vec3::new(pos.x, PING_Y_MM, pos.z),
        rot * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
    );
    // Akcent motywu bez mnożenia przez poświatę (P.10): składowe <= 1,0, bez przepalenia.
    let a = th.col.accent;
    let color = Color::srgba_u8(a.r(), a.g(), a.b(), 255).with_alpha(alpha);
    gizmos
        .rounded_rect(iso, Vec2::splat(side), color)
        .corner_radius(PING_CORNER_MM)
        .arc_resolution(4);
}

/// Krzywa czasu ruchu statku: łagodny start i koniec (bez skoku prędkości z miejsca), ten sam
/// czas całkowity, przejście przez połowę drogi w połowie czasu.
fn move_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn setup_table(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    // Mata, blat, światła i tło: `scene.rs` (UI.7b).
    // Kamera orbitalna.
    let cam = OrbitCamera::default();
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: FOV_Y,
            near: 5.0,
            far: 20_000.0,
            ..default()
        }),
        cam.transform(),
        cam,
    ));
    let highlight = materials.add(StandardMaterial {
        base_color: SELECT_COLOR,
        emissive: HIGHLIGHT_EMISSIVE,
        ..default()
    });
    commands.insert_resource(SelectionMaterials {
        normal: Vec::new(),
        highlight,
    });
}

fn setup_contact_shadow(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let contact = images.add(scene::contact_image());
    commands.insert_resource(ContactShadow(
        materials.add(scene::contact_material(contact)),
    ));
}

/// Materiał miękkiego cienia styku pod bazą (UI.7b).
#[derive(Resource)]
struct ContactShadow(Handle<StandardMaterial>);

/// Podświetlenie wyboru: przy poświacie świeci mocniej (aureola bloomu), bez niej jak dawniej.
fn highlight_glow(
    glow: Res<SceneGlow>,
    mats: Res<SelectionMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !glow.is_changed() {
        return;
    }
    if let Some(mut m) = materials.get_mut(&mats.highlight) {
        m.emissive = HIGHLIGHT_EMISSIVE * glow.0;
    }
}

/// Świecenie podświetlonej bazy wybranego statku (bez poświaty).
const HIGHLIGHT_EMISSIVE: LinearRgba = LinearRgba::rgb(0.6, 0.45, 0.05);

/// Statek do postawienia na stole: statek gry albo lokalny ze skryptu.
#[derive(Debug, Clone, PartialEq)]
pub struct ShipSpec {
    pub name: String,
    /// Statek gry o tym identyfikatorze (`None`: lokalny).
    pub game: Option<ObjectId>,
    /// Bok bazy (statki gry: z rdzenia); `None`: z paczki albo mała baza.
    pub base_mm: Option<f32>,
    /// `xws` statku z paczki; `None` albo nieznany = zastępcza bryła na małej bazie.
    pub ship: Option<String>,
    /// `xws` pilota (tekstura, własny model, karta w panelu).
    pub pilot: Option<String>,
    /// 1 albo 2 (kolor zamiennika i bazy).
    pub player: u8,
    /// Poza rdzenia: mikrometry, milistopnie.
    pub pose: (i32, i32, i32),
    /// Nadruk podstawki (UI.7c); `None`: z danych kart po `ship`/`pilot` (statki skryptu).
    pub plate: Option<bases::PlateSpec>,
}

/// Statki czekające na postawienie i wybór po postawieniu (indeks w kolejności dodania).
#[derive(Resource, Default)]
pub struct PendingSpawns {
    pub ships: Vec<ShipSpec>,
    pub select: Option<usize>,
}

pub fn player_color(player: u8) -> Color {
    if player == 2 {
        Color::srgb(0.2, 0.45, 0.9)
    } else {
        Color::srgb(0.85, 0.2, 0.15)
    }
}

/// Te cztery identyfikatory YASB nie mają wpisów w lokalnym ShipDb.
/// Dodatkowy model jest opcjonalny. Nie zastępuje modelu z indeksu ani
/// nie dziedziczy modelu czy malowania innego statku o podobnej nazwie.
const SUPPLEMENTAL_SHIPS: &[&str] = &[
    "firstordertierbheavy",
    "sheathipedeiclassshuttle",
    "omicronclassattackshuttle",
    "resistanceracer",
];

/// Pięć różnych konstrukcji pod wspólnym identyfikatorem w danych kart.
/// Ścieżki są stałe, także dla identyfikatorów otrzymanych z sieci.
pub(crate) fn racer_folder(ship: &str, pilot: Option<&str>) -> Option<&'static str> {
    if ship != "resistanceracer" {
        return None;
    }
    match pilot {
        Some("griffhalloran-specialoperatives") => Some("resistanceracer/black"),
        Some("torradoza-specialoperatives") | None => Some("resistanceracer/blue"),
        Some("hypefazon-specialoperatives") => Some("resistanceracer/green"),
        Some("freyafenris-specialoperatives") => Some("resistanceracer/red"),
        Some("bokeevil-specialoperatives") => Some("resistanceracer/yellow"),
        _ => None,
    }
}

fn supplemental_model(
    ship: &str,
    pilot: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> (Option<String>, Option<String>) {
    if !SUPPLEMENTAL_SHIPS.contains(&ship) {
        return (None, None);
    }
    let folder = racer_folder(ship, pilot)
        .filter(|f| exists(&format!("media/ships/{f}/model.glb")))
        .unwrap_or(ship);
    let dir = format!("media/ships/{folder}");
    let model = format!("{dir}/model.glb");
    if !exists(&model) {
        return (None, None);
    }
    let texture = ["png", "jpg"]
        .map(|ext| format!("{dir}/texture.{ext}"))
        .into_iter()
        .find(|path| exists(path));
    (Some(model), texture)
}

fn hull_mesh(server: &AssetServer, path: String) -> Handle<Mesh> {
    server.load(
        GltfAssetLabel::Primitive {
            mesh: 0,
            primitive: 0,
        }
        .from_asset(path),
    )
}

/// Keep strong handles until spawn_pending takes its own copies at reveal.
/// The two systems request exactly the same asset paths, including GLB labels.
#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
pub(crate) struct PreloadedHulls {
    owner: Option<(icewing_core::GameId, icewing_core::PlayerId)>,
    next: usize,
    pub meshes: Vec<Handle<Mesh>>,
    pub textures: Vec<Handle<Image>>,
}

#[cfg(target_arch = "wasm32")]
fn preload_hulls(
    game: Res<Game>,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    mut hulls: ResMut<PreloadedHulls>,
) {
    // Only a locally submitted list. In Solo the bot submits its chosen
    // squad on entry while the player is still preparing their own list.
    let pending = game.bot.iter().chain(&game.session).find_map(|s| {
        s.pending_squad()
            .map(|squad| ((s.state().game_id, s.me()), squad))
    });
    let owner = pending.map(|(owner, _)| owner);
    if hulls.owner != owner {
        *hulls = PreloadedHulls { owner, ..default() };
    }
    let Some((_, squad)) = pending else { return };
    let Some(card) = squad.ships.get(hulls.next) else {
        return;
    };
    // One hull at a time bounds simultaneous decoding on the browser thread.
    // Once revealed, normal spawning takes over immediately, even after errors.
    if hulls
        .meshes
        .last()
        .is_some_and(|h| server.load_state(h).is_loading())
        || hulls
            .textures
            .last()
            .is_some_and(|h| server.load_state(h).is_loading())
    {
        return;
    }
    hulls.next += 1;
    let (model, texture) = pack.ship_visual(&card.ship.xws, Some(&card.pilot.xws));
    if let Some(path) = model {
        hulls.meshes.push(hull_mesh(&server, path));
        if let Some(path) = texture {
            hulls.textures.push(server.load(path));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_pending(
    mut commands: Commands,
    game: Res<Game>,
    mut spawns: ResMut<PendingSpawns>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sel_mats: Option<ResMut<SelectionMaterials>>,
    selection: Option<ResMut<Selection>>,
    mut loads: ResMut<MediaLoads>,
    server: Res<AssetServer>,
    pack: Res<Pack>,
    contact: Res<ContactShadow>,
    mut images: ResMut<Assets<Image>>,
    mut plates: Local<Option<bases::Plates>>,
) {
    if spawns.ships.is_empty() {
        return;
    }
    let plates = plates.get_or_insert_with(|| bases::Plates::new(&pack));
    let mut spawned = Vec::new();
    for spec in std::mem::take(&mut spawns.ships) {
        let color = player_color(spec.player);
        let ship_xws = spec.ship.as_deref();
        let known = ship_xws.and_then(|s| pack.base_mm(s));
        if let Some(s) = ship_xws
            && known.is_none()
            && spec.game.is_none()
        {
            warn!("statek '{s}' nieznany w paczce: zastępcza bryła");
        }
        let base_mm = spec.base_mm.or(known).unwrap_or(SMALL_BASE_MM);
        // Statek gry z kluczem spoza danych w użyciu (inna wersja) dostaje model z indeksu
        // grafik po samym kluczu, jeśli jest.
        let mut rig = None;
        let (model, texture) = match ship_xws {
            Some(s) if known.is_some() || spec.game.is_some() => {
                let indexed = pack.ship_visual(s, spec.pilot.as_deref());
                if indexed.0.is_some() {
                    indexed
                } else {
                    let pilot = spec.pilot.as_deref().map(|p| pack.pilot_key(p));
                    let pair =
                        supplemental_model(pack.ship_key(s), pilot, |path| pack.file_exists(path));
                    if let Some(model) = &pair.0 {
                        rig = effects::Rig::load(&pack, model);
                    }
                    pair
                }
            }
            _ => (None, None),
        };
        // Podstawka: plastik z lekkim połyskiem (odbija mapę otoczenia przy `High`).
        let base_mat = materials.add(StandardMaterial {
            base_color: color.darker(0.15),
            perceptual_roughness: 0.45,
            reflectance: 0.5,
            ..default()
        });
        let white = materials.add(Color::srgb(0.95, 0.95, 0.95));
        let base = commands
            .spawn((
                BaseMesh,
                bases::StandPart,
                Mesh3d(meshes.add(Cuboid::new(base_mm, BASE_HEIGHT, base_mm))),
                MeshMaterial3d(base_mat.clone()),
                Transform::from_xyz(0.0, BASE_HEIGHT / 2.0, 0.0),
            ))
            .id();
        if let Some(materials) = &mut sel_mats {
            materials.normal.push((base, base_mat));
        }
        let model_y = pack.ship_height_mm;
        let peg_h = model_y - BASE_HEIGHT;
        // Zastępcza bryła: stożek z czubkiem w stronę kursu (lokalne -Z).
        let cone = meshes.add(Cone::new(11.0, 34.0));
        let body_mat = materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.4,
            // Lakier (clearcoat) ustawia `scene::apply_gloss` wg przełącznika odbić.
            ..default()
        });
        let cone_transform =
            Transform::IDENTITY.with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
        let body = match model {
            Some(path) => {
                // Osie OBJ modu odpowiadają lokalnym osiom Bevy (Y w górę, przód -Z,
                // +X prawa burta), więc wystarczy skala i wysokość trzpienia.
                let mesh = hull_mesh(&server, path);
                let material = match texture {
                    Some(tex) => {
                        let image: Handle<Image> = server.load(tex);
                        // Kadłub jak malowana figurka: farba półmatowa; cienki lakier
                        // (clearcoat, połysk z mapy otoczenia i od świateł) dokłada
                        // `scene::apply_gloss` przy włączonych odbiciach (UI.7b). Słaby
                        // odblask farby (UI.7e: przy 0,5 szara mgiełka odbić zjadała kontrast
                        // tekstury, zmierzone na zbliżeniu; jak przed UI.7b).
                        let m = materials.add(StandardMaterial {
                            base_color_texture: Some(image.clone()),
                            perceptual_roughness: 0.55,
                            reflectance: 0.3,
                            ..default()
                        });
                        loads.textures.push(TrackedTexture {
                            image,
                            material: m.clone(),
                            fallback_color: color,
                        });
                        m
                    }
                    None => body_mat.clone(),
                };
                let variant = spec.game.and_then(|id| {
                    configuration::load(id, game.state()?.ship(id)?, &pack, &server, &mesh)
                });
                let mut entity = commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    scene::HullGloss,
                    Transform::from_scale(Vec3::splat(pack.model_scale)),
                    PendingModel {
                        mesh,
                        fallback_mesh: cone,
                        fallback_material: body_mat,
                        fallback_transform: cone_transform,
                    },
                ));
                if let Some(variant) = variant {
                    loads.variants.push(variant.alternate.clone());
                    entity.insert(variant);
                }
                if let Some(rig) = rig {
                    entity.insert(rig);
                }
                entity.id()
            }
            None => commands
                .spawn((
                    Mesh3d(cone),
                    MeshMaterial3d(body_mat),
                    scene::HullGloss,
                    cone_transform,
                ))
                .id(),
        };
        // Przechył działa wokół środka modelu. Kolizje, trzpień, nadruk
        // i wieżyczka zostają we wspólnej płaszczyźnie podstawki.
        let pivot = commands
            .spawn((
                effects::HullPivot,
                Transform::from_xyz(0., model_y, 0.),
                Visibility::default(),
            ))
            .add_child(body)
            .id();
        let (x, y, h) = spec.pose;
        let peg = commands
            .spawn((
                Name::new("Trzpień"),
                Peg,
                bases::StandPart,
                Mesh3d(meshes.add(Cylinder::new(1.5, peg_h))),
                MeshMaterial3d(white),
                Transform::from_xyz(0.0, BASE_HEIGHT + peg_h / 2.0, 0.0),
            ))
            .id();
        let ship = commands
            .spawn((
                Name::new(spec.name.clone()),
                Ship {
                    name: spec.name.clone(),
                    base_mm,
                    ship: spec.ship.clone(),
                    pilot: spec.pilot.clone(),
                    game: spec.game,
                },
                pose_to_transform(x, y, h),
                Visibility::default(),
            ))
            .add_children(&[base, pivot, peg])
            .with_children(|p| {
                // Miękki cień styku podstawki z matą (UI.7b).
                let side = base_mm * scene::CONTACT_SCALE;
                p.spawn((
                    Name::new("Cień styku"),
                    Mesh3d(meshes.add(Plane3d::default().mesh().size(side, side))),
                    MeshMaterial3d(contact.0.clone()),
                    Transform::from_xyz(0.0, 0.25, 0.0),
                    scene::contact_bundle(),
                ));
            })
            .id();
        // Nadruk podstawki: grafika frakcji z łukami, inicjatywa, sylwetka, nazwa (UI.7c).
        let plate = spec.plate.clone().unwrap_or_else(|| match ship_xws {
            Some(s) => bases::PlateSpec::from_data(&pack, s, spec.pilot.as_deref(), &spec.name),
            None => bases::PlateSpec::plain(&spec.name, None),
        });
        let mut ctx = bases::PlateCtx {
            plates,
            meshes: &mut meshes,
            materials: &mut materials,
            images: &mut images,
            loads: &mut loads,
            server: &server,
            pack: &pack,
        };
        let stand = bases::Stand {
            ship,
            marker: base,
            peg,
        };
        bases::spawn_plate(&mut commands, &mut ctx, stand, &plate, base_mm, BASE_HEIGHT);
        spawned.push(ship);
    }
    if let (Some(i), Some(mut selection)) = (spawns.select.take(), selection) {
        selection.0 = spawned.get(i).copied();
    }
}

/// Statki stanu gry bez encji dostają encję; encje statków, których w stanie nie ma
/// (inna partia po migawce, koniec gry), znikają.
fn sync_game_ships(
    mut commands: Commands,
    mut game: ResMut<Game>,
    volleys: Res<effects::Volleys>,
    mut spawned: ResMut<SpawnedGameShips>,
    mut spawns: ResMut<PendingSpawns>,
    mut selection: Option<ResMut<Selection>>,
    ships: Query<(Entity, &Ship)>,
) {
    let destroyed = std::mem::take(&mut game.destroyed);
    let state = game.state();
    for (e, ship) in &ships {
        let Some(id) = ship.game else { continue };
        if state.is_none_or(|st| !st.ships.contains_key(&id)) {
            if let Some(st) = state.filter(|_| destroyed.contains(&id)) {
                // Model na czas wybuchu nie podlega już zaznaczaniu ani pomiarom.
                let wreck = effects::destruction::Wreck::new(
                    id,
                    st.game_id,
                    ship.base_mm,
                    ship.ship.as_deref().unwrap_or_default(),
                    volleys.delay(e),
                );
                commands
                    .entity(e)
                    .remove::<(Ship, ShipAnim)>()
                    .insert(wreck);
            } else {
                commands.entity(e).despawn();
            }
            spawned.0.remove(&id);
            if let Some(selection) = &mut selection
                && selection.0 == Some(e)
            {
                selection.0 = None;
            }
        }
    }
    let Some(state) = state else {
        spawned.0.clear();
        return;
    };
    for (&id, ship) in &state.ships {
        if !spawned.0.insert(id) {
            continue;
        }
        // Eskadra: model i tekstura po kluczach z karty; statek testowy: model z katalogu.
        let plate = Some(match &ship.card {
            Some(c) => bases::PlateSpec::from_card(c),
            None => bases::PlateSpec::plain(&ship.name, Some(ship.initiative())),
        });
        let (visual, pilot) = match &ship.card {
            Some(c) => (Some(c.ship.xws.clone()), Some(c.pilot.xws.clone())),
            None => (
                testships::by_name(&ship.name)
                    .and_then(|t| t.visual)
                    .map(str::to_string),
                None,
            ),
        };
        spawns.ships.push(ShipSpec {
            name: format!("#{id} {}", ship.name),
            game: Some(id),
            base_mm: Some(ship.size.mm() as f32),
            ship: visual,
            pilot,
            player: ship.owner.index() + 1,
            pose: (ship.pose.x, ship.pose.y, ship.pose.heading),
            plate,
        });
    }
}

fn select_requested(
    mut req: ResMut<SelectGameShip>,
    mut selection: ResMut<Selection>,
    ships: Query<(Entity, &Ship)>,
) {
    let Some(id) = req.0 else { return };
    if let Some((e, _)) = ships.iter().find(|(_, s)| s.game == Some(id)) {
        selection.0 = Some(e);
        req.0 = None;
    }
}

fn start_anims(
    mut commands: Commands,
    mut game: ResMut<Game>,
    still: Res<Still>,
    mut ships: Query<(Entity, &Ship, Option<&mut ShipAnim>)>,
) {
    if game.anims.is_empty() {
        return;
    }
    let mut batches = std::collections::BTreeMap::<ObjectId, Vec<AnimRequest>>::new();
    for req in std::mem::take(&mut game.anims) {
        batches.entry(req.ship).or_default().push(req);
    }
    for (e, ship, current) in &mut ships {
        let Some(mut batch) = ship.game.and_then(|id| batches.remove(&id)) else {
            continue;
        };
        let mut entity = commands.entity(e);
        entity.remove::<HeldPose>();
        if let Still::Move(t) = *still {
            let mut last = ShipAnim::new(batch.pop().unwrap());
            last.elapsed = t * last.duration();
            entity.insert((last, FrozenFlight));
        } else if let Some(mut anim) = current {
            for req in batch {
                anim.append(req);
            }
        } else {
            let mut requests = batch.into_iter();
            let mut anim = ShipAnim::new(requests.next().unwrap());
            for req in requests {
                anim.append(req);
            }
            entity.insert(anim);
        }
    }
}

fn pose_transform(p: Pose) -> Transform {
    pose_to_transform(p.x, p.y, p.heading)
}

/// Poza w chwili `t` (0..=1) animacji: liniowo między próbkami, kurs najkrótszą drogą.
fn sample_pose(samples: &[Pose], t: f32) -> Pose {
    let Some(last) = samples.last() else {
        return Pose::default();
    };
    if samples.len() == 1 || t >= 1.0 {
        return *last;
    }
    let pos = t.max(0.0) * (samples.len() - 1) as f32;
    let i = (pos.floor() as usize).min(samples.len() - 2);
    let f = pos - i as f32;
    let (a, b) = (samples[i], samples[i + 1]);
    let lerp = |x: i32, y: i32| x + ((y - x) as f32 * f).round() as i32;
    let mut dh = (b.heading - a.heading).rem_euclid(FULL_TURN);
    if dh > FULL_TURN / 2 {
        dh -= FULL_TURN;
    }
    Pose::new(
        lerp(a.x, b.x),
        lerp(a.y, b.y),
        a.heading + (dh as f32 * f).round() as i32,
    )
}

/// Poza statków gry: animacja, poza z przeciągania albo stan sesji.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // zapytanie systemu Bevy
fn drive_game_poses(
    mut passes: Local<std::collections::BTreeMap<ObjectId, usize>>,
    mut commands: Commands,
    time: Res<Time>,
    clock: TableClock,
    still: Res<Still>,
    mut game: ResMut<Game>,
    console: Option<Res<ConsoleState>>,
    drag: Option<Res<Drag>>,
    pointers: Option<Res<crate::pointer::Pointers>>,
    mut ships: Query<(
        Entity,
        &Ship,
        &mut Transform,
        Option<&mut ShipAnim>,
        Option<&mut HeldPose>,
    )>,
) {
    let dt = time.delta_secs();
    let rejected = std::mem::take(&mut game.rejected_poses);
    let mut cues = Vec::new();
    let pending = game.session.as_ref().map_or(0, |s| s.pending_proposals());
    let manual = game.session.as_ref().and_then(|s| s.manual());
    let shared_drag = manual.and_then(|d| d.drag);
    let console = console
        .as_deref()
        .filter(|_| manual.is_none() && game.observer.is_none());
    let Some(state) = game.state() else {
        return;
    };
    let dragged = drag
        .as_ref()
        .and_then(|d| d.0.as_ref())
        .filter(|d| d.active)
        .and_then(|d| d.entity);
    for (e, ship, mut transform, anim, held) in &mut ships {
        let Some(id) = ship.game else { continue };
        let Some(current) = state.ship(id).map(|s| s.pose) else {
            continue;
        };
        if dragged == Some(e) {
            continue;
        }
        if manual.is_none()
            && let Some(pose) = pointers.as_ref().and_then(|markers| {
                markers.live.iter().find_map(|p| {
                    if let icewing_core::signal::Signal::Cursor {
                        deployment: Some((object, pose)),
                        ..
                    } = p.signal
                        && object == id
                        && icewing_core::rules::setup_window(state, p.from, id)
                        && !icewing_core::rules::deployment::placed(state, id)
                    {
                        Some(pose)
                    } else {
                        None
                    }
                })
            })
        {
            *transform = pose_transform(pose);
            continue;
        }
        if let Some(&(gid, pose)) = game.setup_drafts.get(&id)
            && gid == state.game_id
            && !icewing_core::rules::deployment::placed(state, id)
        {
            *transform = pose_transform(pose);
            continue;
        }
        if let Some((_, pose)) = shared_drag.filter(|(object, _)| *object == id) {
            *transform = pose_transform(pose);
            continue;
        }

        if let Some(mut a) = anim {
            if let Still::Move(t) = *still {
                a.elapsed = t * a.duration();
                *transform = pose_transform(a.pose());
                continue;
            }
            if !a.sounded && !a.current.undo && !clock.ui.frozen && game.observer.is_none() {
                let count = passes.entry(id).or_default();
                cues.extend(crate::sound::flight(ship, &a.current, *count));
                *count = count.wrapping_add(1);
                a.sounded = true;
            }
            let previous = a.elapsed;
            if !clock.ui.frozen && game.observer.is_none() && !a.current.undo {
                let until = if clock.instant() {
                    a.duration()
                } else {
                    previous + dt * a.speed()
                };
                for hit in &a.current.contacts {
                    if previous < hit.at && hit.at <= until {
                        cues.push(crate::sound::contact(
                            hit.other.is_none(),
                            ship.strut_chassis() && hit.at > a.current.seconds * 0.78,
                        ));
                    }
                }
            }
            if clock.instant() {
                commands.entity(e).remove::<ShipAnim>();
                *transform = pose_transform(current);
                continue;
            }
            a.advance(dt);
            *transform = pose_transform(a.pose());
            if a.elapsed >= a.duration() {
                commands.entity(e).remove::<ShipAnim>();
            }
            continue;
        }
        if let Some(mut h) = held {
            h.age += dt;
            let release = current == h.pose
                || rejected.contains(&id)
                || (h.age > HELD_TIMEOUT_S && pending == 0);
            if release {
                commands.entity(e).remove::<HeldPose>();
                *transform = pose_transform(current);
            } else {
                *transform = pose_transform(h.pose);
            }
            continue;
        }
        // Facing obraca także nieruchomą podstawkę. Gest i potwierdzona
        // pozycja mają pierwszeństwo, a sam wybór kąta nie rozstawia statku.
        let visible = console
            .and_then(|cs| cs.setup_pose(state, id))
            .unwrap_or(current);
        let want = pose_transform(visible);
        if *transform != want {
            *transform = want;
        }
    }
    game.sounds.extend(cues);
}

/// Kursor i punkt stołu (Bevy, wierzch maty `scene::MAT_SURFACE_Y`) pod nim.
pub(crate) fn cursor_on_table(
    window: &Window,
    camera: &Camera,
    cam: &GlobalTransform,
) -> Option<(Vec2, Vec3)> {
    let cursor = window.cursor_position()?;
    let ray = camera.viewport_to_world(cam, cursor).ok()?;
    let point = ray.plane_intersection_point(
        Vec3::Y * scene::MAT_SURFACE_Y,
        InfinitePlane3d::new(Vec3::Y),
    )?;
    Some((cursor, point))
}

/// Kurs w stopniach (0 = +Y rdzenia, zgodnie z zegarem) z obrotu Bevy.
fn heading_of(t: &Transform) -> f32 {
    let f = t.forward().as_vec3();
    // Przód -Z to +Y rdzenia, +X to kurs 90.
    f.x.atan2(-f.z).to_degrees().rem_euclid(360.0)
}

/// Pod kątem model na słupku może znaleźć się w całości poza obrysem płytki.
/// Podstawka ma pierwszeństwo, poza nią sprawdzamy powierzchnię widocznego
/// kadłuba. Punkt maty jest nadal jedynym punktem pomiarów i przeciągania.
#[allow(clippy::too_many_arguments)]
fn find_ship(
    window: Single<&Window>,
    controls: Option<Res<crate::mobile::Controls>>,
    buttons: Res<ButtonInput<MouseButton>>,
    camera: Single<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    input: Res<EguiWantsInput>,
    ships: Query<(Entity, &Transform, &Ship)>,
    hulls: Query<&ChildOf, With<scene::HullGloss>>,
    guns: Query<&ChildOf, With<effects::gunnery::Joint>>,
    stands: Query<&ChildOf, With<bases::StandPart>>,
    pivots: Query<&ChildOf, With<effects::HullPivot>>,
    mut rays: MeshRayCast,
    mut hit: ResMut<ShipHit>,
) {
    hit.point = cursor_on_table(&window, camera.0, camera.1);
    hit.nearby = None;
    if crate::mobile::touch_ui() && !buttons.just_pressed(MouseButton::Left) {
        hit.entity = None;
        return;
    }
    hit.entity = hit.point.and_then(|(cursor, point)| {
        if !window.focused || input.wants_pointer_input() {
            return None;
        }
        if let Some((entity, ..)) = ships
            .iter()
            .find(|(_, t, s)| point_in_base(t, s.base_mm, point))
        {
            return Some(entity);
        }
        let ray = camera.0.viewport_to_world(camera.1, cursor).ok()?;
        let filter =
            |entity| hulls.contains(entity) || stands.contains(entity) || guns.contains(entity);
        let (body, _) = rays
            .cast_ray(ray, &MeshRayCastSettings::default().with_filter(&filter))
            .first()?;
        if let Ok(stand) = stands.get(*body) {
            return Some(stand.parent());
        }
        let hull = guns.get(*body).map_or(*body, ChildOf::parent);
        let pivot = hulls.get(hull).ok()?.parent();
        let root = pivots.get(pivot).ok()?.parent();
        ships.contains(root).then_some(root)
    });
    // Keep an enlarged target for selection only. Measurements, pointing,
    // dragging and declaring targets always use the precise hit above.
    if hit.entity.is_none()
        && let Some(c) = controls.as_deref().filter(|c| c.tap && c.place.is_none())
        && let Some((cursor, _)) = hit.point
    {
        let radius = 22. * c.zoom_factor;
        hit.nearby = ships
            .iter()
            .filter_map(|(id, t, _)| {
                let center = camera.0.world_to_viewport(camera.1, t.translation).ok()?;
                let d = center.distance_squared(cursor);
                (d <= radius * radius).then_some((id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id);
    }
}

/// Lewy przycisk: wybór statku przez podstawę albo kadłub (konsola statku pokazuje
/// wybrany statek; klik w pusty stół bez przeciągania i `Esc` zdejmują wybór, P.2/UI.7e).
/// W trybie wyboru celu (atak, akcja z celem) puszczenie bez przekroczenia progu na statku
/// trafia do konsoli ([`ConsoleState::target_clicks`]), a wybór się nie zmienia. Przytrzymanie
/// i ruch przeciąga statek; Q/E obracają go o 15 stopni. Po
/// puszczeniu statek gry dostaje `SetPose`. Statki gry przeciąga się tylko w rozstawieniu
/// (decyzja użytkownika 2026-11-29: "nie przeciągamy statków"; rdzeń i tak odrzuca `SetPose`
/// poza nim).
///
/// Z wciśniętym `Alt` lewy przycisk tylko wskazuje (krok 10b.5, [`alt_gesture`]): bez wyboru,
/// przeciągania i celowania. Utrata fokusu okna (np. `Alt` + `Tab`) przerywa
/// przeciąganie i gest.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn pick_and_drag(
    mut touch: Option<ResMut<crate::mobile::Controls>>,
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    egui_input: Res<EguiWantsInput>,
    window: Single<&Window>,
    hover: Res<ShipHit>,
    mut ships: Query<(Entity, &mut Transform, &Ship)>,
    mut selection: ResMut<Selection>,
    mut drag: ResMut<Drag>,
    mut inbox: ResMut<GameInbox>,
    mut console: ResMut<ConsoleState>,
    mut game: Option<ResMut<crate::game::Game>>,
    mut gesture: ResMut<PointerGesture>,
    mut was_focused: Local<bool>,
    measure: Res<crate::measure::Measure>,
) {
    let touch = touch.as_deref_mut();
    if game
        .as_deref()
        .and_then(|g| g.session.as_ref())
        .is_some_and(crate::game::deploying_campaign)
    {
        drag.0 = None;
        gesture.0 = None;
        return;
    }
    let manual = game.as_deref().is_some_and(crate::manual::active);
    let editing = game.as_deref().is_some_and(crate::manual::editing);
    if drag
        .0
        .as_ref()
        .is_some_and(|d| d.manual != manual || (manual && d.active && !editing))
    {
        drag.0 = None;
    }
    if let Some(draft) = game
        .as_ref()
        .and_then(|g| g.session.as_ref())
        .and_then(|s| s.manual())
        && draft.review
    {
        drag.0 = None;
        gesture.0 = None;
        return;
    }
    if manual && keys.just_pressed(KeyCode::Escape) {
        drag.0 = None;
        if let Some(g) = game.as_deref_mut() {
            crate::manual::cancel(g);
        }
        return;
    }
    if touch.as_deref().is_some_and(|c| c.cancel_drag) || (*was_focused && !window.focused) {
        if manual && let Some(g) = game.as_deref_mut() {
            crate::manual::cancel(g);
        }
        drag.0 = None;
        gesture.0 = None;
    }
    *was_focused = window.focused;
    let hit = hover.point;
    let alt = touch.as_deref().is_some_and(|c| c.point)
        || keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let pressed = mouse.just_pressed(MouseButton::Left) && !egui_input.wants_pointer_input();
    if gesture.0.is_some() || (pressed && alt && drag.0.is_none()) {
        let ship_at = |_: Vec3| {
            hover
                .entity
                .and_then(|e| ships.get(e).ok())
                .and_then(|(_, _, s)| s.game)
        };
        alt_gesture(
            &mut gesture,
            &mut inbox,
            hit,
            &window,
            pressed,
            mouse.pressed(MouseButton::Left),
            ship_at,
        );
        return;
    }
    // Miarka czeka na kliknięcia (etap 11): stół nie wybiera ani nie przeciąga.
    if (measure.captures_clicks() || measure.consumed) && drag.0.is_none() {
        return;
    }
    let locked = game
        .as_ref()
        .and_then(|g| g.state())
        .is_some_and(|s| s.phase != icewing_core::state::Phase::Setup);
    if pressed {
        let Some((cursor, point)) = hit else {
            return;
        };
        if editing && let Some(g) = game.as_deref_mut() {
            if let Some(item) = g.manual_place.take() {
                if let Some(previous) = item.pose(crate::manual::state(g)) {
                    let mut pose = dragged_pose(point, 0.);
                    pose.heading = previous.heading;
                    crate::manual::add(g, item.operation(pose));
                }
                return;
            }
            if crate::ui2::console::manual::targeting(g) {
                let p = icewing_core::geometry::Vec2::new(f64::from(point.x), -f64::from(point.z));
                let st = crate::manual::state(g);
                let id = hover
                    .entity
                    .and_then(|e| ships.get(e).ok())
                    .and_then(|(_, _, ship)| ship.game)
                    .or_else(|| crate::measure::devices::at_point(st, p).next())
                    .or_else(|| crate::measure::obstacles::at_point(st, p).map(|o| o.id));
                if let Some(target) = id {
                    crate::ui2::console::manual::target(g, target);
                }
                return;
            }
        }
        let targeting = !manual && console.picking();
        let mut touch = touch;
        if !manual
            && let Some(c) = touch.as_deref_mut()
            && let Some(id) = c.place
        {
            if c.tap && !targeting {
                c.place = None;
                if let Some(s) = game.as_ref().and_then(|g| g.session.as_ref())
                    && s.state().phase == icewing_core::state::Phase::Setup
                    && let Some(ship) = s.state().ship(id)
                    && ship.owner == s.me()
                    && selection.0.is_some_and(|e| {
                        ships.get(e).is_ok_and(|(_, _, ship)| ship.game == Some(id))
                    })
                {
                    // The same SetPose validation and error reporting as rotation in Tools.
                    let mut pose = dragged_pose(point, 0.);
                    pose.heading = console
                        .setup_heading(s.state(), id)
                        .or_else(|| game.as_ref()?.setup_drafts.get(&id).map(|(_, p)| p.heading))
                        .unwrap_or(ship.pose.heading);
                    if !c.shift {
                        pose = formation::snap(s.state(), s.me(), id, pose, &keys);
                    }
                    inbox
                        .0
                        .push(GameCmd::Propose(Action::SetPose { object: id, pose }));
                }
            }
            return;
        }
        let found = hover
            .entity
            .or(if targeting { None } else { hover.nearby })
            .and_then(|e| ships.get(e).ok())
            .map(|(e, t, s)| (e, t.translation - point, heading_of(t), s.game));
        if !targeting && let Some(f) = found {
            selection.0 = Some(f.0);
            if let Some(c) = touch.as_deref_mut().filter(|c| c.tap && !c.combat) {
                c.page = crate::mobile::Page::Pilot;
            }
        }
        let ship = found.and_then(|f| f.3);
        let preset = ship.filter(|_| !manual).and_then(|id| {
            let st = game.as_ref()?.state()?;
            console.setup_heading(st, id)
        });
        let hits = if targeting && let Some(st) = game.as_ref().and_then(|g| g.state()) {
            let p = icewing_core::geometry::Vec2::new(f64::from(point.x), -f64::from(point.z));
            console.point_targets(st, p, ship)
        } else {
            Vec::new()
        };
        drag.0 = Some(DragState {
            manual,
            entity: found.map(|f| f.0),
            game: ship,
            hits,
            start_cursor: cursor,
            shift: touch.is_some_and(|c| c.shift)
                || keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
            offset: found.map_or(Vec3::ZERO, |f| f.1),
            heading_deg: preset.map_or_else(|| found.map_or(0.0, |f| f.2), |a| a as f32 / 1000.),
            draggable: !targeting
                && found.is_some_and(|f| {
                    f.3.is_none_or(|id| {
                        editing
                            || !manual
                                && !locked
                                && game
                                    .as_ref()
                                    .and_then(|g| g.session.as_ref())
                                    .is_none_or(|s| {
                                        !s.is_live_game()
                                            || !icewing_core::rules::deployment::placed(
                                                s.state(),
                                                id,
                                            ) && icewing_core::rules::setup_window(
                                                s.state(),
                                                s.me(),
                                                id,
                                            )
                                    })
                    })
                }),
            active: false,
            moved: false,
        });
        return;
    }
    let Some(d) = drag.0.as_mut() else {
        return;
    };
    if mouse.pressed(MouseButton::Left) {
        // Próg w pikselach ekranu od wciśnięcia, także gdy kursor zszedł ze stołu; kursor poza
        // oknem liczy się jak przekroczenie progu (takie puszczenie nie jest kliknięciem).
        let past = window
            .cursor_position()
            .is_none_or(|c| c.distance(d.start_cursor) > DRAG_THRESHOLD_PX);
        if past && !d.active && !d.moved {
            if d.draggable && hit.is_some() {
                d.active = true;
            } else {
                d.moved = true;
            }
        }
    } else {
        // Puszczone bez przeciągania: przy wyborze celu klik w obiekt idzie do konsoli.
        if !d.active {
            if !manual
                && !d.moved
                && console.picking()
                && let Some(st) = game.as_ref().and_then(|g| g.state())
                && !hit.is_some_and(|(_, p)| {
                    console
                        .ability
                        .device_click(f64::from(p.x), -f64::from(p.z))
                })
            {
                console.point_click(st, std::mem::take(&mut d.hits), d.shift);
            }
            // Klik w pusty stół (bez przeciągania, poza wyborem celu) zdejmuje wybór, więc
            // konsola statku się chowa (P.2). Klik w panel egui tu nie dochodzi (sprawdzane
            // przy wciśnięciu), przeciąganie kamery przekracza próg (`moved`).
            if !d.moved && d.entity.is_none() && !console.picking() {
                selection.0 = None;
            }
            drag.0 = None;
            return;
        }
    }
    let Some(entity) = d.entity else {
        return;
    };
    let Ok((_, mut transform, ship)) = ships.get_mut(entity) else {
        drag.0 = None;
        return;
    };
    if mouse.pressed(MouseButton::Left) {
        if let Some((_, point)) = hit
            && d.active
        {
            if !egui_input.wants_keyboard_input() {
                if keys.just_pressed(KeyCode::KeyQ) {
                    d.heading_deg -= DRAG_ROTATE_DEG;
                }
                if keys.just_pressed(KeyCode::KeyE) {
                    d.heading_deg += DRAG_ROTATE_DEG;
                }
            }
            let limit = POSE_LIMIT as f32 / 1000.0;
            let mut at = point + d.offset;
            at.x = at.x.clamp(-limit, limit);
            at.z = at.z.clamp(-limit, limit);
            at.y = 0.0;
            // Za każdym razem wychodzimy od kursora i miejsca chwytu. Puszczenie
            // wyśle tę samą pozę, którą widział gracz i sprawdził obrys strefy.
            if manual
                && let Some(id) = d.game
                && let Some(g) = game.as_deref_mut()
            {
                let pose = dragged_pose(at, d.heading_deg);
                crate::manual::send(g, icewing_net::ManualCommand::Drag(Some((id, pose))));
                return;
            }
            if let Some(id) = d.game
                && let Some(s) = game.as_ref().and_then(|g| g.session.as_ref())
            {
                let raw = dragged_pose(at, d.heading_deg);
                let pose = if touch.is_some_and(|c| c.shift) {
                    raw
                } else {
                    formation::snap(s.state(), s.me(), id, raw, &keys)
                };
                at = pose_transform(pose).translation;
            }
            *transform = Transform::from_translation(at)
                .with_rotation(heading_deg_to_rotation(d.heading_deg));
        }
        return;
    }
    // Przycisk puszczony.
    let game_id = ship.game;
    let translation = transform.translation;
    let Some(d) = drag.0.take().filter(|d| d.active) else {
        return;
    };
    let Some(id) = game_id else {
        return;
    };
    if d.manual {
        if let Some(g) = game.as_deref_mut()
            && let Some((_, pose)) = g
                .session
                .as_ref()
                .and_then(|s| s.manual())
                .and_then(|d| d.drag)
                .filter(|(ship, _)| *ship == id)
        {
            crate::manual::add(
                g,
                icewing_core::manual::ManualOp::SetPose { ship: id, pose },
            );
        }
        return;
    }
    let pose = dragged_pose(translation, d.heading_deg);
    console.clear_heading();
    inbox
        .0
        .push(GameCmd::Propose(Action::SetPose { object: id, pose }));
    commands.entity(entity).insert(HeldPose { pose, age: 0.0 });
}

#[allow(clippy::too_many_arguments)]
fn share_cursor(
    mut game: ResMut<Game>,
    time: Res<Time>,
    mut cooldown: Local<f32>,
    mut next_draft: Local<usize>,
    hover: Res<ShipHit>,
    drag: Res<Drag>,
    ships: Query<&Transform, With<Ship>>,
    input: Res<EguiWantsInput>,
    window: Single<&Window>,
) {
    *cooldown -= time.delta_secs();
    if *cooldown > 0. {
        return;
    }
    *cooldown = 0.065;
    let game = &mut *game;
    let drafts = &game.setup_drafts;
    let Some(s) = game.session.as_mut() else {
        return;
    };
    if !s.is_live() || !s.support_required() {
        return;
    }
    let point = hover
        .ping()
        .filter(|_| window.focused && !input.wants_pointer_input());
    let mut deployment = None;
    if s.state().phase == icewing_core::state::Phase::Setup && s.manual().is_none() {
        deployment = drag.0.as_ref().filter(|d| d.active).and_then(|d| {
            let id = d.game?;
            let tr = ships.get(d.entity?).ok()?;
            icewing_core::rules::setup_window(s.state(), s.me(), id)
                .then(|| (id, dragged_pose(tr.translation, d.heading_deg)))
        });
        // Refresh each parked base separately, keeping the cursor on the same signal budget.
        let count = drafts.len() + usize::from(deployment.is_some());
        if count > 0 {
            *next_draft = (*next_draft + 1) % count;
            if let Some((&id, &(gid, pose))) = drafts.iter().nth(*next_draft)
                && gid == s.state().game_id
                && deployment.is_none_or(|(moving, _)| moving != id)
            {
                deployment = Some((id, pose));
            }
        }
    }
    if point.is_some() || deployment.is_some() {
        s.signal(icewing_core::signal::Signal::Cursor { point, deployment });
    }
}

impl ShipHit {
    pub(crate) fn ping(&self) -> Option<(i32, i32)> {
        let p = dragged_pose(self.point?.1, 0.);
        (p.x.abs() <= 457200 && p.y.abs() <= 457200).then_some((p.x, p.y))
    }
}

fn dragged_pose(translation: Vec3, heading: f32) -> Pose {
    let p = bevy_to_core_mm(translation);
    Pose::from_mm(
        f64::from(p.x),
        f64::from(p.y),
        f64::from(heading.rem_euclid(360.0)),
    )
}

/// W rozstawieniu wolno pokazać strefę i legalność faktycznie przeciąganej bazy.
/// Koniec przeciągania oddaje kontrolę sesji, która sprawdza tę samą pozę.
fn deployment_guide(
    game: Res<Game>,
    drag: Res<Drag>,
    ships: Query<(&Transform, Option<&bases::MountedBase>), With<Ship>>,
    mut gizmos: Gizmos<crate::measure::MeasureGizmos>,
) {
    use icewing_core::rules::{RANGE_BAND_UM, deployment};
    use icewing_core::state::PlayerId;
    let Some(s) = &game.session else { return };
    if s.manual().is_some() {
        return;
    }
    let Some(d) = drag.0.as_ref().filter(|d| d.active) else {
        return;
    };
    let (Some(entity), Some(id)) = (d.entity, d.game) else {
        return;
    };
    let st = s.state();
    let Some(ship) = st.ship(id) else { return };
    if ship.card.is_none() || !deployment::active(st) {
        return;
    }
    let Ok((tr, base)) = ships.get(entity) else {
        return;
    };
    let pose = dragged_pose(tr.translation, d.heading_deg);
    let color = if deployment::check(st, s.me(), id, pose).is_ok() {
        Color::srgb(0.35, 1., 0.72)
    } else {
        Color::srgb(1., 0.35, 0.28)
    };
    if !deployment::reserve(ship) {
        let half = MAT_SIZE_MM * 0.5;
        let side = if s.me() == PlayerId::Host { 1. } else { -1. };
        let z = side * (half - RANGE_BAND_UM as f32 / 1000.);
        gizmos.line(Vec3::new(-half, 0.5, z), Vec3::new(half, 0.5, z), color);
    }
    let h = ship.size.mm() as f32 * 0.5;
    let y = base.map_or(BASE_HEIGHT, bases::MountedBase::outline_y);
    gizmos.linestrip(
        [(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)]
            .map(|(x, z)| tr.transform_point(Vec3::new(x, y, z))),
        color,
    );
}

/// Gest `Alt` + lewy przycisk: wciśnięcie zapamiętuje punkt i statek, puszczenie wysyła
/// jeden sygnał (`GameCmd::Signal`; klik = `Spot` albo `Ship`, przeciągnięcie ze statku na
/// statek = `Arrow`). Próg przeciągnięcia jak przy statkach, w pikselach ekranu.
fn alt_gesture(
    gesture: &mut PointerGesture,
    inbox: &mut GameInbox,
    hit: Option<(Vec2, Vec3)>,
    window: &Window,
    pressed: bool,
    held: bool,
    ship_at: impl Fn(Vec3) -> Option<ObjectId>,
) {
    if pressed {
        gesture.0 = hit.map(|(cursor, point)| Gesture {
            start_cursor: cursor,
            start: point,
            from: ship_at(point),
            moved: false,
            current: Some(point),
        });
        return;
    }
    let Some(g) = gesture.0.as_mut() else {
        return;
    };
    if held {
        if window
            .cursor_position()
            .is_none_or(|c| c.distance(g.start_cursor) > DRAG_THRESHOLD_PX)
        {
            g.moved = true;
        }
        g.current = hit.map(|(_, p)| p);
        return;
    }
    let Some(g) = gesture.0.take() else {
        return;
    };
    let to = hit.and_then(|(_, p)| ship_at(p));
    let mm = bevy_to_core_mm(g.start);
    let start_um = (
        (mm.x * 1000.0).round() as i32,
        (mm.y * 1000.0).round() as i32,
    );
    if let Some(signal) = gesture_signal(start_um, g.from, to, g.moved) {
        inbox.0.push(GameCmd::Signal(signal));
    }
}

fn highlight_selection(
    selection: Res<Selection>,
    mats: Res<SelectionMaterials>,
    ships: Query<&Children, With<Ship>>,
    mut bases: Query<&mut MeshMaterial3d<StandardMaterial>, With<BaseMesh>>,
) {
    if !selection.is_changed() {
        return;
    }
    for (base, normal) in &mats.normal {
        if let Ok(mut m) = bases.get_mut(*base) {
            m.0 = normal.clone();
        }
    }
    let Some(children) = selection.0.and_then(|e| ships.get(e).ok()) else {
        return;
    };
    for child in children.iter() {
        if let Ok(mut m) = bases.get_mut(child) {
            m.0 = mats.highlight.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_models_require_the_exact_chassis_and_a_mesh() {
        for &ship in SUPPLEMENTAL_SHIPS {
            let (model, texture) = supplemental_model(ship, None, |p| {
                !p.ends_with(".png") && !p.contains("/blue/")
            });
            assert_eq!(model.unwrap(), format!("media/ships/{ship}/model.glb"));
            assert_eq!(texture.unwrap(), format!("media/ships/{ship}/texture.jpg"));
            assert_eq!(
                supplemental_model(ship, None, |p| p.ends_with(".png")),
                (None, None)
            );
        }
        for key in [
            "tierbheavy",
            "sheathipedeclassshuttle",
            "../resistanceracer",
        ] {
            assert_eq!(supplemental_model(key, None, |_| true), (None, None));
        }
    }

    #[test]
    fn racers_match_each_pilots_airframe_and_paint() {
        for (pilot, color) in [
            ("griffhalloran", "black"),
            ("torradoza", "blue"),
            ("hypefazon", "green"),
            ("freyafenris", "red"),
            ("bokeevil", "yellow"),
        ] {
            let key = format!("{pilot}-specialoperatives");
            let pair = supplemental_model("resistanceracer", Some(&key), |_| true);
            let base = format!("media/ships/resistanceracer/{color}");
            assert_eq!(pair.0.unwrap(), format!("{base}/model.glb"));
            assert_eq!(pair.1.unwrap(), format!("{base}/texture.png"));
        }
        assert!(racer_folder("resistanceracer", Some("../red")).is_none());
        assert!(racer_folder("tierbheavy", Some("bokeevil-specialoperatives")).is_none());
    }

    fn flight(start: i32, end: i32, undo: bool) -> AnimRequest {
        AnimRequest {
            ship: 1,
            samples: vec![Pose::new(0, start, 0), Pose::new(0, end, 0)],
            seconds: 1.,
            contacts: vec![],
            flight: crate::game::Flight::Cruise,
            undo,
        }
    }

    #[test]
    fn every_profile_advances_without_overshooting_the_last_sample() {
        use crate::game::Flight;
        for style in [
            Flight::Cruise,
            Flight::Roll(icewing_core::geometry::Direction::Left),
            Flight::Flip,
            Flight::Boost,
            Flight::Slam,
            Flight::Decloak,
        ] {
            let mut a = ShipAnim::new(flight(0, 100_000, false));
            a.current.flight = style;
            assert_eq!(a.distance(0.), 0.);
            assert_eq!(a.distance(1.), 1.);
            let mut previous = 0.;
            for i in 1..=100 {
                let p = a.distance(i as f32 / 100.);
                assert!(p > previous && p <= 1.);
                previous = p;
            }
            if style == Flight::Boost {
                assert!(a.distance(0.5) > 0.7);
            }
        }
    }

    #[test]
    fn queued_movement_keeps_subframe_time_at_different_refresh_rates() {
        let run = |hz: u32| {
            let mut anim = ShipAnim::new(flight(0, 100_000, false));
            anim.append(flight(100_000, 180_000, false));
            for _ in 0..hz {
                anim.advance(1. / hz as f32);
            }
            assert!(anim.queue.is_empty());
            assert!(anim.pose().y > 100_000 && anim.pose().y < 180_000);
            anim.pose().y
        };
        let once = run(1);
        for hz in [24, 30, 60, 120, 144] {
            assert!((once - run(hz)).abs() <= 2);
        }
    }

    #[test]
    fn undo_cancels_the_queued_action_then_reverses_the_current_position() {
        let mut anim = ShipAnim::new(flight(0, 100_000, false));
        anim.advance(0.35);
        let visible = anim.pose();
        anim.append(flight(100_000, 180_000, false));
        anim.append(flight(180_000, 100_000, true));
        assert!(anim.queue.is_empty());
        assert_eq!(anim.pose(), visible);
        anim.append(flight(100_000, 0, true));
        assert_eq!(anim.pose(), visible);
        anim.advance(1.);
        assert_eq!(anim.pose(), Pose::default());
    }

    #[test]
    fn screenshot_frame_is_a_bounded_fraction() {
        assert_eq!(Still::parse("idle:0.5"), Some(Still::Idle(0.5)));
        assert_eq!(Still::parse("move:0.5"), Some(Still::Move(0.5)));
        assert_eq!(Still::parse("shot:1"), Some(Still::Shot(1.)));
        assert_eq!(Still::parse("destroy:0.3"), Some(Still::Destroy(0.3)));
        for invalid in ["move:1.1", "shot:-1", "move:NaN", "shot:inf", "other:0.3"] {
            assert_eq!(Still::parse(invalid), None);
        }
    }

    #[test]
    fn animation_interpolates_and_wraps_heading() {
        let s = [Pose::new(0, 0, 350_000), Pose::new(10_000, 20_000, 10_000)];
        assert_eq!(sample_pose(&s, 0.0), s[0]);
        assert_eq!(sample_pose(&s, 1.0), s[1]);
        // Kurs idzie najkrótszą drogą przez 0 (350 -> 0 -> 10), nie przez 180.
        assert_eq!(sample_pose(&s, 0.5), Pose::new(5_000, 10_000, 0));
        assert_eq!(sample_pose(&[], 0.5), Pose::default());
    }

    #[test]
    fn alt_gesture_sends_one_signal_on_release() {
        use icewing_core::signal::Signal;
        // Okno bez kursora: przytrzymanie liczy się jak przekroczenie progu.
        let window = Window::default();
        let ship_at = |p: Vec3| match p.x {
            x if x < -50.0 => None,
            x if x < 50.0 => Some(1),
            _ => Some(2),
        };
        let (on_1, on_2, empty) = (
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(-100.0, 0.0, -20.0),
        );
        let mut g = PointerGesture::default();
        let mut inbox = GameInbox::default();
        // Przeciągnięcie ze statku 1 na statek 2: jeden sygnał dopiero po puszczeniu.
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::ZERO, on_1)),
            &window,
            true,
            true,
            ship_at,
        );
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::X, on_2)),
            &window,
            false,
            true,
            ship_at,
        );
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::X, on_2)),
            &window,
            false,
            true,
            ship_at,
        );
        assert!(inbox.0.is_empty());
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::X, on_2)),
            &window,
            false,
            false,
            ship_at,
        );
        assert!(matches!(
            inbox.0.as_slice(),
            [GameCmd::Signal(Signal::Arrow { from: 1, to: 2 })]
        ));
        assert!(g.0.is_none());
        // Klik w pusty stół: punkt w mikrometrach rdzenia (Bevy -Z to +Y rdzenia).
        inbox.0.clear();
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::ZERO, empty)),
            &window,
            true,
            true,
            ship_at,
        );
        alt_gesture(
            &mut g,
            &mut inbox,
            Some((Vec2::ZERO, empty)),
            &window,
            false,
            false,
            ship_at,
        );
        assert!(matches!(
            inbox.0.as_slice(),
            [GameCmd::Signal(Signal::Spot {
                x: -100_000,
                y: 20_000
            })]
        ));
        // Puszczenie bez trwającego gestu nic nie wysyła.
        inbox.0.clear();
        alt_gesture(&mut g, &mut inbox, None, &window, false, false, ship_at);
        assert!(inbox.0.is_empty());
    }

    #[test]
    fn move_ease_keeps_ends_and_midpoint() {
        assert_eq!(move_ease(0.0), 0.0);
        assert_eq!(move_ease(1.0), 1.0);
        assert_eq!(move_ease(0.5), 0.5);
        assert_eq!(move_ease(2.0), 1.0);
        // Łagodny start: na początku wolniej niż ruch jednostajny.
        assert!(move_ease(0.1) < 0.1);
        assert!(move_ease(0.9) > 0.9);
    }

    #[test]
    fn ping_ring_grows_and_fades() {
        let ease = theme::get().dur.easing;
        let (s0, a0) = ping_ring(40.0, 0.0, ease);
        let (s1, a1) = ping_ring(40.0, 1.0, ease);
        assert!(s0 > 40.0 && s1 > s0);
        assert_eq!((a0, a1), (1.0, 0.0));
    }

    #[test]
    fn heading_roundtrip_through_transform() {
        for h in [0, 45_000, 90_000, 180_000, 270_000] {
            let t = pose_to_transform(0, 0, h);
            assert!((heading_of(&t) - h as f32 / 1000.0).abs() < 0.01, "{h}");
        }
    }
}
