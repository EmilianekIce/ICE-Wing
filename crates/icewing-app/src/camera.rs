//! Własna kamera orbitalna: obrót prawym przyciskiem, przesuw środkowym, zoom kółkiem,
//! klawisz `T` - widok z góry na całą matę, klawisz `F` (`UiCmd::FocusCamera`) - płynny dojazd
//! środka obrotu do wybranego statku bez zmiany kąta i odległości (UI.7).

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

use crate::coords::{MAT_SIZE_MM, core_mm_to_bevy};
use crate::table::Ship;
use crate::ui2::anim::UiClock;
use crate::ui2::theme;
use icewing_core::geometry::ObjectId;

/// Pionowe pole widzenia kamery w radianach.
pub const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;
const MIN_PITCH: f32 = 5.0_f32.to_radians();
const MAX_PITCH: f32 = 90.0_f32.to_radians();
const MIN_DISTANCE: f32 = 60.0;
const MAX_DISTANCE: f32 = 4000.0;
const ROTATE_SPEED: f32 = 0.005;
const ZOOM_STEP: f32 = 0.12;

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

pub struct OrbitCameraPlugin;

impl Plugin for OrbitCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FocusRequest>()
            .add_systems(Update, (orbit_input, focus_ship, apply_orbit).chain());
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
    mut zoom: Local<Zoom>,
    mut cams: Query<(Entity, &mut OrbitCamera)>,
) {
    let Ok((entity, mut cam)) = cams.single_mut() else {
        return;
    };
    let pointer_free = !egui_input.wants_pointer_input();
    // Przesunięcie kursora w układzie płótna uwzględnia DPI i skalowanie CSS.
    // Surowy ruch myszy pozostaje właściwy dla obrotu niezależnego od rozmiaru okna.
    #[cfg(target_arch = "wasm32")]
    let pan: Vec2 = cursor.read().filter_map(|e| e.delta).sum();
    #[cfg(not(target_arch = "wasm32"))]
    let pan = motion.delta;

    if keys.just_pressed(KeyCode::KeyT) && !egui_input.wants_keyboard_input() {
        zoom.goal = None;
        commands.entity(entity).remove::<FocusFly>();
        *cam = OrbitCamera::top_view();
        return;
    }
    if zoom.goal.is_none()
        && (!pointer_free
            || (motion.delta == Vec2::ZERO && pan == Vec2::ZERO && scroll.delta.y == 0.))
    {
        return;
    }
    let delta = if pointer_free {
        motion.delta
    } else {
        Vec2::ZERO
    };
    if mouse.pressed(MouseButton::Right) && delta != Vec2::ZERO {
        cam.heading += delta.x * ROTATE_SPEED;
        cam.pitch += delta.y * ROTATE_SPEED;
    }
    if pointer_free && mouse.pressed(MouseButton::Middle) && pan != Vec2::ZERO {
        // Przesuw "chwytający": punkt pod kursorem jedzie razem z myszą.
        let mm_per_px = 2.0 * cam.distance * (FOV_Y / 2.0).tan() / window.height().max(1.0);
        let right = Vec3::new(cam.heading.cos(), 0.0, cam.heading.sin());
        let forward = Vec3::new(cam.heading.sin(), 0.0, -cam.heading.cos());
        cam.focus += (-right * pan.x + forward * pan.y) * mm_per_px;
        let half = MAT_SIZE_MM;
        cam.focus.x = cam.focus.x.clamp(-half, half);
        cam.focus.z = cam.focus.z.clamp(-half, half);
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if pointer_free && lines != 0. || zoom.goal.is_some() {
        cam.distance = zoom.step(
            cam.distance,
            if pointer_free { lines } else { 0. },
            time.delta_secs(),
            clock.instant(),
        );
    }
    cam.clamp();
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
    fn script_values_are_clamped() {
        let cam = OrbitCamera::from_script((0.0, 0.0), 0.0, 120.0, 10.0);
        assert!((cam.pitch - MAX_PITCH).abs() < 1e-6);
        assert_eq!(cam.distance, MIN_DISTANCE);
    }
}
