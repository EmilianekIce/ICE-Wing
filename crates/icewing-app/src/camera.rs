//! TTS i Orbit korzystają z jednej kamery. Obrót prawym przyciskiem, przesuw środkowym,
//! kółko, widok z góry (`T`) i dojazd do wybranego statku (`F`) działają w obu układach.
//! TTS dodaje przesuw WASD, reset spacją i powiększanie pod kursorem.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

use crate::coords::{MAT_SIZE_MM, core_mm_to_bevy};
use crate::data_update::{AppSettings, CameraControls};
use crate::game::Game;
use crate::table::{DRAG_THRESHOLD_PX, Ship, cursor_on_table};
use crate::ui2::anim::UiClock;
use crate::ui2::theme;
use icewing_core::geometry::ObjectId;
use icewing_core::state::PlayerId;

/// Pionowe pole widzenia kamery w radianach.
pub const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;
const MIN_PITCH: f32 = 5.0_f32.to_radians();
const MAX_PITCH: f32 = 90.0_f32.to_radians();
const MIN_DISTANCE: f32 = 60.0;
const MAX_DISTANCE: f32 = 4000.0;
const ROTATE_SPEED: f32 = 0.005;
const ZOOM_STEP: f32 = 0.12;
/// Przesunięcie w ciągu sekundy jako część bieżącej odległości kamery.
const PAN_SPEED: f32 = 0.7;

/// Tłumiony zoom w skali logarytmicznej. Kolejne impulsy dodają się
/// do odległości docelowej, nawet gdy poprzedni jeszcze nie wygasł.
#[derive(Default)]
struct Zoom {
    goal: Option<f32>,
}

impl Zoom {
    fn step(&mut self, distance: f32, wheel: f32, dt: f32, instant: bool) -> f32 {
        if wheel != 0. {
            let goal = self.goal.unwrap_or(distance) * (-wheel * ZOOM_STEP).exp();
            self.goal = Some(goal.clamp(MIN_DISTANCE, MAX_DISTANCE));
        }
        let Some(goal) = self.goal else {
            return distance;
        };
        let error = (distance / goal).ln() * (-24. * dt).exp();
        if instant || error.abs() < 0.0001 {
            self.goal = None;
            goal
        } else {
            goal * error.exp()
        }
    }
}

/// Stan kamery orbitalnej.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    /// Punkt, wokół którego obraca się kamera (Bevy, mm).
    pub focus: Vec3,
    /// Kierunek patrzenia jak kurs rdzenia: radiany, 0 = +Y rdzenia, dodatni zgodnie z zegarem.
    pub heading: f32,
    /// Wysokość kątowa nad matą w radianach (90 stopni = prosto z góry).
    pub pitch: f32,
    /// Odległość od `focus` w mm.
    pub distance: f32,
}

impl Default for OrbitCamera {
    /// Widok zza krawędzi gracza 1, lekko z góry.
    fn default() -> Self {
        Self {
            focus: Vec3::ZERO,
            heading: 0.0,
            pitch: 50.0_f32.to_radians(),
            distance: 1300.0,
        }
    }
}

impl OrbitCamera {
    /// Widok z góry: cała mata w kadrze, góra ekranu w stronę przeciwnika gracza 1.
    pub fn top_view() -> Self {
        Self {
            focus: Vec3::ZERO,
            heading: 0.0,
            pitch: MAX_PITCH,
            distance: top_view_distance(),
        }
    }

    fn seat_view(top: bool, guest: bool) -> Self {
        let mut view = if top {
            Self::top_view()
        } else {
            Self::default()
        };
        if guest {
            view.heading = std::f32::consts::PI;
        }
        view
    }

    /// Kierunki wzdłuż maty względem bieżącego obrotu, także z perspektywy gościa.
    fn pan(&mut self, offset: Vec2) {
        let (sin, cos) = self.heading.sin_cos();
        let right = Vec3::new(cos, 0.0, sin);
        let forward = Vec3::new(sin, 0.0, -cos);
        self.focus += right * offset.x + forward * offset.y;
    }

    /// Jednoczesna zmiana odległości i środka kadru zachowuje rzut punktu pod kursorem.
    fn zoom_to(&mut self, distance: f32, anchor: Option<Vec3>) {
        if let Some(point) = anchor {
            self.focus = self.focus.lerp(point, 1.0 - distance / self.distance);
        }
        self.distance = distance;
    }

    /// Ustawienie w jednostkach skryptu: ognisko w mm rdzenia, kąty w stopniach.
    pub fn from_script(focus: (f32, f32), heading_deg: f32, pitch_deg: f32, distance: f32) -> Self {
        let mut cam = Self {
            focus: core_mm_to_bevy(focus.0, focus.1, 0.0),
            heading: heading_deg.to_radians(),
            pitch: pitch_deg.to_radians(),
            distance,
        };
        cam.clamp();
        cam
    }

    fn clamp(&mut self) {
        self.pitch = self.pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.distance = self.distance.clamp(MIN_DISTANCE, MAX_DISTANCE);
        self.heading = self.heading.rem_euclid(std::f32::consts::TAU);
    }

    /// Transformacja kamery wynikająca ze stanu.
    pub fn transform(&self) -> Transform {
        // Obrót Bevy wokół Y o -kurs (jak dla obiektów), potem pochylenie w dół o `pitch`.
        let rotation = Quat::from_euler(EulerRot::YXZ, -self.heading, -self.pitch, 0.0);
        let translation = self.focus + rotation * Vec3::new(0.0, 0.0, self.distance);
        Transform {
            translation,
            rotation,
            scale: Vec3::ONE,
        }
    }
}

/// Odległość, z której mata (z zapasem 10%) mieści się w pionie kadru.
fn top_view_distance() -> f32 {
    MAT_SIZE_MM * 1.1 / 2.0 / (FOV_Y / 2.0).tan()
}

/// Fit in CSS pixels, including ships waiting just outside the mat. In
/// landscape the camera controls are beside the table instead of below it.
fn touch_table_fit(aspect: f32, css_height: f32) -> f32 {
    let height = css_height.max(250.);
    let available = if aspect > 1. && (aspect - 1.) * height > 32. {
        1. - 104. / height
    } else {
        (1. - 208. / height) * 0.84
    };
    aspect.min(available).max(0.30)
}

pub struct OrbitCameraPlugin;

impl Plugin for OrbitCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FocusRequest>().add_systems(
            Update,
            (
                orbit_input.run_if(crate::ui2::game_menu::table_input),
                focus_ship,
                apply_orbit,
            )
                .chain(),
        );
    }
}

/// Prośba o dojazd kamery do statku gry (klawisz `F`).
#[derive(Resource, Default, Debug)]
pub struct FocusRequest(pub Option<ObjectId>);

/// Trwający dojazd środka obrotu: skąd, dokąd, upływ i czas całkowity (s).
#[derive(Component, Debug, Clone, Copy)]
struct FocusFly {
    ship: ObjectId,
    from: Vec3,
    to: Vec3,
    elapsed: f32,
    seconds: f32,
}

/// Punkt dojazdu w chwili `t` 0..1 (wygładzanie z motywu: szybki start, miękki koniec).
fn fly_point(f: &FocusFly, ease: fn(f32) -> f32) -> Vec3 {
    let t = if f.seconds <= 0.0 {
        1.0
    } else {
        (f.elapsed / f.seconds).clamp(0.0, 1.0)
    };
    f.from.lerp(f.to, ease(t))
}

/// `F`: środek obrotu jedzie do statku (kąt i odległość bez zmian). Przy zamrożonym zegarze
/// (tryb zrzutu, `Animations` off) od razu. Przesuw myszą w trakcie przerywa dojazd.
fn focus_ship(
    mut commands: Commands,
    mut req: ResMut<FocusRequest>,
    time: Res<Time>,
    clock: Res<UiClock>,
    mouse: Res<ButtonInput<MouseButton>>,
    ships: Query<(&Ship, &GlobalTransform)>,
    mut cams: Query<(Entity, &mut OrbitCamera, Option<&mut FocusFly>)>,
) {
    let Ok((cam_e, mut cam, fly)) = cams.single_mut() else {
        return;
    };
    if let Some(id) = req.0.take()
        && let Some((_, gt)) = ships.iter().find(|(s, _)| s.game == Some(id))
    {
        let to = Vec3::new(gt.translation().x, 0.0, gt.translation().z);
        if clock.instant() {
            cam.focus = to;
            commands.entity(cam_e).remove::<FocusFly>();
        } else {
            commands.entity(cam_e).insert(FocusFly {
                ship: id,
                from: cam.focus,
                to,
                elapsed: 0.0,
                seconds: theme::get().dur.slow * 1.5,
            });
        }
        return;
    }
    let Some(mut f) = fly else {
        return;
    };
    if mouse.pressed(MouseButton::Middle) {
        commands.entity(cam_e).remove::<FocusFly>();
        return;
    }
    // Podczas dojazdu F statek może wciąż wykonywać manewr.
    if let Some((_, gt)) = ships.iter().find(|(s, _)| s.game == Some(f.ship)) {
        f.to = gt.translation().with_y(0.);
    }
    f.elapsed = if clock.instant() {
        f.seconds
    } else {
        f.elapsed + time.delta_secs()
    };
    cam.focus = fly_point(&f, theme::get().dur.easing);
    if f.elapsed >= f.seconds {
        commands.entity(cam_e).remove::<FocusFly>();
    }
}

#[derive(Default)]
struct CameraInput {
    wheel: Zoom,
    anchor: Option<Vec3>,
    before_zoom: Option<OrbitCamera>,
    middle_down: Option<Vec2>,
}

impl CameraInput {
    /// Po przekroczeniu progu gest pozostaje przeciągnięciem nawet po powrocie na start.
    fn middle_click(&mut self, mouse: &ButtonInput<MouseButton>, cursor: Option<Vec2>) -> bool {
        if mouse.just_pressed(MouseButton::Middle) {
            self.middle_down = cursor;
        }
        if let Some(start) = self.middle_down
            && cursor.is_none_or(|p| p.distance(start) > DRAG_THRESHOLD_PX)
        {
            self.middle_down = None;
        }
        mouse.just_released(MouseButton::Middle) && self.middle_down.take().is_some()
    }

    fn toggle_zoom(&mut self, view: OrbitCamera, point: Option<Vec3>) -> Option<OrbitCamera> {
        if let Some(previous) = self.before_zoom.take() {
            return Some(previous);
        }
        let focus = point?;
        self.before_zoom = Some(view);
        Some(OrbitCamera {
            focus,
            distance: (view.distance / 3.0).max(MIN_DISTANCE),
            ..view
        })
    }
}

fn wasd(keys: &ButtonInput<KeyCode>) -> Vec2 {
    let down = |k| f32::from(keys.pressed(k));
    Vec2::new(
        down(KeyCode::KeyD) - down(KeyCode::KeyA),
        down(KeyCode::KeyW) - down(KeyCode::KeyS),
    )
    .normalize_or_zero()
}

#[allow(clippy::too_many_arguments)]
fn orbit_input(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    #[cfg(target_arch = "wasm32")] mut cursor: MessageReader<CursorMoved>,
    scroll: Res<AccumulatedMouseScroll>,
    egui_input: Res<EguiWantsInput>,
    window: Single<&Window>,
    time: Res<Time>,
    clock: Res<UiClock>,
    settings: Res<AppSettings>,
    game: Res<Game>,
    mut input: Local<CameraInput>,
    touch: Option<ResMut<crate::mobile::Controls>>,
    mut seat: Local<Option<(bool, u32, u32)>>,
    mut cams: Query<(Entity, &mut OrbitCamera, &Camera, &GlobalTransform)>,
) {
    let Ok((entity, mut cam, camera, transform)) = cams.single_mut() else {
        return;
    };
    if crate::mobile::touch_ui()
        && let Some(mut c) = touch
    {
        let guest = game
            .session
            .as_ref()
            .is_some_and(|s| s.me() == PlayerId::Guest);
        let dims = (
            guest,
            window.width().round() as u32,
            window.height().round() as u32,
        );
        let rotate = seat.is_none_or(|old| old.0 != guest || (old.1 > old.2) != (dims.1 > dims.2));
        *seat = Some(dims);
        if std::mem::take(&mut c.reset) || rotate {
            let mut view = OrbitCamera::seat_view(true, guest);
            #[cfg(target_arch = "wasm32")]
            let height = crate::web::display_height() / window.scale_factor();
            #[cfg(not(target_arch = "wasm32"))]
            let height = window.height();
            let visible = touch_table_fit(window.width() / window.height().max(1.), height);
            view.distance = (top_view_distance() / visible).min(MAX_DISTANCE);
            *cam = view;
            *input = CameraInput::default();
            commands.entity(entity).remove::<FocusFly>();
        }
        let pan = std::mem::take(&mut c.pan);
        let pinch = std::mem::take(&mut c.pinch);
        let orbit = std::mem::take(&mut c.orbit);
        let zoom = std::mem::take(&mut c.log_zoom);
        if pan != Vec2::ZERO || orbit != Vec2::ZERO || zoom != 0. {
            commands.entity(entity).remove::<FocusFly>();
            let mut view = *cam;
            view.heading += orbit.x;
            view.pitch += orbit.y;
            let mm = 2. * view.distance * (FOV_Y / 2.).tan() / window.height().max(1.);
            view.pan(Vec2::new(-pan.x, pan.y) * mm);
            let anchor = if pinch {
                cursor_on_table(&window, camera, transform).map(|p| p.1)
            } else {
                None
            };
            view.zoom_to(
                (view.distance * (-zoom).exp()).clamp(MIN_DISTANCE, MAX_DISTANCE),
                anchor,
            );
            view.focus = view
                .focus
                .clamp(Vec3::splat(-MAT_SIZE_MM), Vec3::splat(MAT_SIZE_MM));
            view.clamp();
            *cam = view;
        }
    }
    let tts = settings.camera_controls == CameraControls::Tts;
    let pointer_free = window.focused && !egui_input.wants_pointer_input();
    let keyboard_free = window.focused
        && !egui_input.wants_keyboard_input()
        && !keys.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ]);
    // Przesunięcie kursora w układzie płótna uwzględnia DPI i skalowanie CSS.
    // Surowy ruch myszy pozostaje właściwy dla obrotu niezależnego od rozmiaru okna.
    #[cfg(target_arch = "wasm32")]
    let pan: Vec2 = cursor.read().filter_map(|e| e.delta).sum();
    #[cfg(not(target_arch = "wasm32"))]
    let pan = motion.delta;

    let top = keys.just_pressed(KeyCode::KeyT);
    if keyboard_free && (top || tts && keys.just_pressed(KeyCode::Space)) {
        *input = CameraInput::default();
        commands.entity(entity).remove::<FocusFly>();
        let guest = tts
            && game
                .session
                .as_ref()
                .is_some_and(|s| s.me() == PlayerId::Guest);
        *cam = OrbitCamera::seat_view(top, guest);
        return;
    }
    let point = || {
        cursor_on_table(&window, camera, transform)
            .map(|(_, p)| p)
            .filter(|p| p.x.abs().max(p.z.abs()) <= MAT_SIZE_MM)
    };
    if !tts {
        input.anchor = None;
        input.before_zoom = None;
        input.middle_down = None;
    }
    let cursor = if pointer_free {
        window.cursor_position()
    } else {
        None
    };
    let click = tts && input.middle_click(&mouse, cursor);
    if tts
        && pointer_free
        && (click || keyboard_free && keys.just_pressed(KeyCode::KeyZ))
        && let Some(view) = input.toggle_zoom(*cam, point())
    {
        input.wheel.goal = None;
        input.anchor = None;
        commands.entity(entity).remove::<FocusFly>();
        *cam = view;
        return;
    }
    let mut view = *cam;
    if pointer_free && mouse.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO {
        view.heading += motion.delta.x * ROTATE_SPEED;
        view.pitch += motion.delta.y * ROTATE_SPEED;
        input.anchor = None;
    }
    if pointer_free
        && mouse.pressed(MouseButton::Middle)
        && input.middle_down.is_none()
        && pan != Vec2::ZERO
    {
        // Przesuw "chwytający": punkt pod kursorem jedzie razem z myszą.
        let mm_per_px = 2.0 * view.distance * (FOV_Y / 2.0).tan() / window.height().max(1.0);
        view.pan(Vec2::new(-pan.x, pan.y) * mm_per_px);
        input.anchor = None;
    }
    if tts && keyboard_free {
        let dir = wasd(&keys);
        if dir != Vec2::ZERO {
            view.pan(dir * (PAN_SPEED * view.distance * time.delta_secs()));
            input.anchor = None;
            commands.entity(entity).remove::<FocusFly>();
        }
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    let lines = if pointer_free { lines } else { 0. };
    if lines != 0. && tts {
        input.anchor = point();
        commands.entity(entity).remove::<FocusFly>();
    }
    if lines != 0. || input.wheel.goal.is_some() {
        let distance = input
            .wheel
            .step(view.distance, lines, time.delta_secs(), clock.instant());
        view.zoom_to(distance, input.anchor);
    }
    if view != *cam {
        view.focus.x = view.focus.x.clamp(-MAT_SIZE_MM, MAT_SIZE_MM);
        view.focus.z = view.focus.z.clamp(-MAT_SIZE_MM, MAT_SIZE_MM);
        view.clamp();
        *cam = view;
    }
}

fn apply_orbit(mut cams: Query<(&OrbitCamera, &mut Transform), Changed<OrbitCamera>>) {
    for (cam, mut transform) in &mut cams {
        *transform = cam.transform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-2
    }

    #[test]
    fn default_view_is_behind_player_one() {
        let cam = OrbitCamera {
            pitch: 0.0,
            ..default()
        };
        let t = cam.transform();
        // Kamera za krawędzią gracza 1 (rdzeń -Y = Bevy +Z), patrzy na +Y rdzenia.
        assert!(close(t.translation, Vec3::new(0.0, 0.0, cam.distance)));
        assert!(close(t.forward().as_vec3(), Vec3::NEG_Z));
    }

    #[test]
    fn top_view_looks_down_with_opponent_up() {
        let t = OrbitCamera::top_view().transform();
        assert!(close(t.forward().as_vec3(), Vec3::NEG_Y));
        // Góra ekranu to +Y rdzenia, czyli -Z w Bevy.
        assert!(close(t.up().as_vec3(), Vec3::NEG_Z));
        assert!(t.translation.y > MAT_SIZE_MM / 2.0);
    }

    #[test]
    fn heading_rotates_view_clockwise() {
        let cam = OrbitCamera {
            heading: 90.0_f32.to_radians(),
            pitch: 0.0,
            ..default()
        };
        // Kurs 90 stopni: patrzymy w stronę +X rdzenia, kamera stoi po stronie -X.
        let t = cam.transform();
        assert!(close(t.forward().as_vec3(), Vec3::X));
        assert!(t.translation.x < 0.0);
    }

    #[test]
    fn focus_fly_eases_from_start_to_target() {
        let f = |elapsed| FocusFly {
            ship: 1,
            from: Vec3::ZERO,
            to: Vec3::new(100.0, 0.0, -50.0),
            elapsed,
            seconds: 0.5,
        };
        let ease = theme::get().dur.easing;
        assert!(close(fly_point(&f(0.0), ease), Vec3::ZERO));
        assert!(close(
            fly_point(&f(0.5), ease),
            Vec3::new(100.0, 0.0, -50.0)
        ));
        assert!(close(
            fly_point(&f(9.0), ease),
            Vec3::new(100.0, 0.0, -50.0)
        ));
        // Wygładzanie `cubic_out`: w połowie czasu dalej niż w połowie drogi.
        assert!(fly_point(&f(0.25), ease).x > 50.0);
    }

    #[test]
    fn touch_default_view_fits_table_and_allows_for_controls() {
        for (w, h) in [(360., 740.), (600., 876.), (600., 1005.), (760., 360.)] {
            let mat = h * touch_table_fit(w / h, h) / 1.1;
            assert!(mat <= w && mat <= h - 96.);
            if w < h {
                assert!(h * 0.5 + mat * 0.64 <= h - 96.);
            }
        }
    }

    #[test]
    fn zoom_accumulates_input_and_has_the_same_response_per_second() {
        let mut a = Zoom::default();
        let mut b = Zoom::default();
        let mut distance = a.step(900., 2., 0., false);
        distance = a.step(distance, 1., 0., false);
        for _ in 0..12 {
            distance = a.step(distance, 0., 1. / 120., false);
        }
        assert!((distance - b.step(900., 3., 0.1, false)).abs() < 0.001);
        let at_rest = a.step(distance, 0., 0., true);
        assert!((at_rest - 900. * (-3. * ZOOM_STEP).exp()).abs() < 0.001);
        assert_eq!(a.step(at_rest, 1000., 0., true), MIN_DISTANCE);
        assert_eq!(a.step(at_rest, -1000., 0., true), MAX_DISTANCE);
        assert!(a.goal.is_none());
    }

    #[test]
    fn tts_keys_pan_and_reset_while_orbit_keeps_the_original_commands() {
        use crate::ui2::hotkeys::{UiCmd, UiCmds, read_keys};

        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<EguiWantsInput>()
            .init_resource::<Time>()
            .init_resource::<UiClock>()
            .init_resource::<AppSettings>()
            .init_resource::<Game>()
            .init_resource::<UiCmds>()
            .add_systems(Update, (orbit_input, read_keys));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(100));
        app.world_mut()
            .spawn((Window::default(), bevy::window::PrimaryWindow));
        let camera = app
            .world_mut()
            .spawn((
                OrbitCamera::default(),
                Camera::default(),
                Transform::default(),
            ))
            .id();
        let mut frame = |mode: CameraControls, keys: &[KeyCode]| {
            app.world_mut()
                .resource_mut::<AppSettings>()
                .camera_controls = mode;
            let mut input = ButtonInput::default();
            for key in keys {
                input.press(*key);
            }
            app.insert_resource(input);
            app.update();
            let view = *app.world().get::<OrbitCamera>(camera).unwrap();
            let commands = std::mem::take(&mut app.world_mut().resource_mut::<UiCmds>().0);
            (view, commands)
        };
        use CameraControls::{Orbit, Tts};
        use KeyCode::{KeyA, KeyW, ShiftLeft, Space};
        let (panned, commands) = frame(Tts, &[KeyW, KeyA]);
        assert!(panned.focus.x < 0. && panned.focus.z < 0. && commands.is_empty());
        assert!((panned.focus.length() - PAN_SPEED * panned.distance * 0.1).abs() < 0.001);
        assert_eq!(
            frame(Tts, &[ShiftLeft, KeyA]),
            (panned, vec![UiCmd::ArmAttack])
        );
        assert_eq!(
            frame(Tts, &[ShiftLeft, Space]),
            (panned, vec![UiCmd::Primary])
        );
        assert_eq!(frame(Orbit, &[KeyA]), (panned, vec![UiCmd::ArmAttack]));
        assert_eq!(frame(Orbit, &[Space]), (panned, vec![UiCmd::Primary]));
        assert_eq!(frame(Tts, &[Space]), (OrbitCamera::default(), vec![]));
    }

    #[test]
    fn tts_guest_faces_the_correct_edge_and_pans_relative_to_the_screen() {
        for top in [true, false] {
            let mut guest = OrbitCamera::seat_view(top, true);
            assert!((guest.heading - std::f32::consts::PI).abs() < 0.001);
            guest.pan(Vec2::new(25., 50.));
            assert!(close(guest.focus, Vec3::new(-25., 0., 50.)));
        }
    }

    #[test]
    fn tts_wheel_keeps_the_point_on_the_same_ray_and_quick_zoom_restores_the_view() {
        let view = OrbitCamera::from_script((-40., 25.), 130., 45., 1100.);
        let point = Vec3::new(155., 0., -89.);
        let ray = |v: OrbitCamera| (point - v.transform().translation).normalize();
        let mut wheel = view;
        wheel.zoom_to(780., Some(point));
        wheel.zoom_to(510., Some(point));
        assert!(close(ray(view), ray(wheel)));
        let mut input = CameraInput::default();
        assert!(input.toggle_zoom(view, None).is_none());
        let quick = input.toggle_zoom(view, Some(point)).unwrap();
        assert_eq!(quick.focus, point);
        assert!(quick.distance < view.distance);
        assert_eq!(input.toggle_zoom(quick, None), Some(view));
        let center = wheel.focus;
        wheel.zoom_to(270., None);
        assert_eq!(wheel.focus, center);
    }

    #[test]
    fn tts_middle_drag_never_triggers_quick_zoom_on_release() {
        let mut input = CameraInput::default();
        let mut mouse = ButtonInput::default();
        let start = Some(Vec2::new(50., 70.));
        for drag in [true, false] {
            mouse.press(MouseButton::Middle);
            assert!(!input.middle_click(&mouse, start));
            mouse.clear();
            if drag {
                assert!(!input.middle_click(&mouse, Some(Vec2::splat(35.))));
            }
            mouse.release(MouseButton::Middle);
            assert_eq!(input.middle_click(&mouse, start), !drag);
            mouse.clear();
        }
    }

    #[test]
    fn script_values_are_clamped() {
        let cam = OrbitCamera::from_script((0.0, 0.0), 0.0, 120.0, 10.0);
        assert!((cam.pitch - MAX_PITCH).abs() < 1e-6);
        assert_eq!(cam.distance, MIN_DISTANCE);
    }
}
