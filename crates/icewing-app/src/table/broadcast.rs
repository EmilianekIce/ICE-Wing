//! Kamera widza nie czyta żadnych zdarzeń wejścia. Kadr podaje reżyser
//! transmisji, a punkt śledzenia pochodzi z bieżącej klatki lotu statku.

use super::{MAT_SIZE_MM, ObserverCut, OrbitCamera, Ship, TableClock};
use crate::observer::{Lens, ObserverCamera};
use bevy::{prelude::*, window::PrimaryWindow};
use std::f32::consts::FRAC_PI_2;

// Obiektyw o wąskim kącie widzenia. Dla podstawki na macie skala jest
// dokładna, a przesunięcie modelu na trzpieniu przy krawędzi pozostaje małe.
const HEIGHT: f32 = 3600.;

fn orbit(focus: Vec3, flipped: bool) -> OrbitCamera {
    OrbitCamera {
        focus,
        // Host zaczyna przy +Z Bevy, po stronie lewego panelu eskadry.
        heading: if flipped { FRAC_PI_2 } else { -FRAC_PI_2 },
        pitch: FRAC_PI_2,
        distance: HEIGHT,
    }
}

fn fov(side: f32) -> f32 {
    2. * (side * 0.5 / HEIGHT).atan()
}

pub(super) fn setup(mut commands: Commands) {
    let cam = orbit(Vec3::ZERO, false);
    commands.spawn((
        ObserverCamera,
        bevy_egui::PrimaryEguiContext,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: fov(MAT_SIZE_MM),
            near: 100.,
            far: HEIGHT + 2000.,
            ..default()
        }),
        cam.transform(),
        cam,
    ));
}

/// Ten sam prostokąt fizycznych pikseli, którego używa overlay::draw.
/// Pozycje ułamkowe zachowują wyrównanie również przy zmianie rozmiaru okna.
fn viewport(rect: Rect, window: UVec2) -> Option<Rect> {
    if !rect.min.is_finite() || !rect.max.is_finite() {
        return None;
    }
    let min = rect.min.max(Vec2::ZERO);
    let max = rect.max.min(window.as_vec2());
    if !min.cmplt(max).all() {
        return None;
    }
    let side = (max - min).min_element();
    (side >= 1.).then(|| Rect::from_center_size((max + min) * 0.5, Vec2::splat(side)))
}

/// Interpolujemy bok widocznego kwadratu w milimetrach i jego środek.
/// Dopuszczalny zakres przesunięcia środka zależy liniowo od boku, więc
/// także każda pośrednia klatka mieści się na macie.
#[derive(Clone, Copy)]
pub(super) struct Framing {
    center: Vec3,
    side: f32,
}

impl Default for Framing {
    fn default() -> Self {
        Self {
            center: Vec3::ZERO,
            side: MAT_SIZE_MM,
        }
    }
}

impl Framing {
    /// Jedna kamera 3D i jeden bufor obrazu dla stołu i egui. Panele zakrywają
    /// marginesy, a różnicę między środkiem maty i okna kompensujemy w mm.
    fn camera(&self, area: Rect, window: UVec2, flipped: bool) -> (OrbitCamera, f32) {
        let mm_per_px = self.side / area.height();
        let offset = (window.as_vec2() * 0.5 - area.center()) * mm_per_px;
        // W kadrze widza prawo to -Z, dół to +X. Przy F odwracamy obie osie.
        let shift = Vec3::new(offset.y, 0., -offset.x);
        let focus = self.center + if flipped { -shift } else { shift };
        (orbit(focus, flipped), fov(window.y as f32 * mm_per_px))
    }

    fn aim(zoom: f32, target: Vec3) -> Self {
        let zoom = if zoom.is_finite() {
            zoom.clamp(1., 4.)
        } else {
            1.
        };
        let side = MAT_SIZE_MM / zoom;
        let edge = Vec3::splat(0.5 * (MAT_SIZE_MM - side));
        Self {
            center: target.with_y(0.).clamp(-edge, edge),
            side,
        }
    }

    fn follow(&mut self, aim: Self, dt: f32, instant: bool) {
        if instant {
            *self = aim;
            return;
        }
        let t = 1. - (-14. * dt).exp();
        self.center = self.center.lerp(aim.center, t);
        self.side += (aim.side - self.side) * t;
        // Domknij ostatnie mikrometry, żeby zatrzymać aktualizacje projekcji.
        if self.center.distance(aim.center) < 0.01 && (self.side - aim.side).abs() < 0.01 {
            *self = aim;
        }
    }
}

pub(super) fn frame(
    lens: Res<Lens>,
    clock: TableClock,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&mut OrbitCamera, &mut Projection, &mut Transform), With<ObserverCamera>>,
    ships: Query<(&Ship, &Transform), Without<ObserverCamera>>,
    mut view: Local<Framing>,
) {
    let (mut cam, mut projection, mut transform) = camera.into_inner();
    let Some(area) = viewport(lens.rect, window.physical_size()) else {
        return;
    };
    let target = lens
        .focus
        .and_then(|id| {
            ships
                .iter()
                .find(|(ship, _)| ship.game == Some(id))
                .map(|(_, t)| t.translation)
        })
        .unwrap_or(Vec3::ZERO);
    view.follow(
        Framing::aim(lens.zoom, target),
        time.delta_secs(),
        clock.instant(),
    );
    let (aim, angle) = view.camera(area, window.physical_size(), lens.flipped);
    cam.set_if_neq(aim);
    transform.set_if_neq(cam.transform());
    if matches!(&*projection, Projection::Perspective(p) if p.fov != angle)
        && let Projection::Perspective(p) = &mut *projection
    {
        p.fov = angle;
    }
}

pub(super) fn end_frame(mut cut: ResMut<ObserverCut>) {
    if cut.0 {
        cut.0 = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    #[test]
    fn viewer_registers_visuals_without_any_player_tools() {
        let mut app = App::new();
        app.add_plugins(crate::table::ObserverTablePlugin);
        let world = app.world();
        assert!(world.contains_resource::<crate::table::PendingSpawns>());
        assert!(!world.contains_resource::<crate::table::Drag>());
        assert!(!world.contains_resource::<crate::table::Selection>());
        assert!(!world.contains_resource::<crate::table::models::ObjectiveGhost>());
        assert!(!world.contains_resource::<crate::measure::Measure>());
        assert!(!world.contains_resource::<crate::game::GameInbox>());
    }

    #[test]
    fn seeking_snaps_to_the_rendered_ship_once_then_following_resumes() {
        let mut app = App::new();
        app.insert_resource(Lens {
            rect: Rect::new(0., 0., 640., 640.),
            focus: Some(5),
            flipped: true,
            zoom: 2.,
        })
        .insert_resource(ObserverCut(true))
        .init_resource::<crate::ui2::anim::UiClock>()
        .init_resource::<Time>()
        .add_systems(Startup, setup)
        .add_systems(Update, (frame, end_frame).chain());
        app.world_mut().spawn((
            Window {
                resolution: bevy::window::WindowResolution::new(640, 640),
                ..default()
            },
            PrimaryWindow,
        ));
        let pos = Vec3::new(117., 0., -30.);
        let ship = app
            .world_mut()
            .spawn((
                Ship {
                    name: String::new(),
                    base_mm: 40.,
                    ship: None,
                    pilot: None,
                    game: Some(5),
                },
                Transform::from_translation(pos),
            ))
            .id();
        app.update();
        let mut query = app.world_mut().query::<&OrbitCamera>();
        assert_eq!(*query.single(app.world()).unwrap(), orbit(pos, true));
        assert!(!app.world().resource::<ObserverCut>().0);
        app.world_mut().entity_mut(ship).insert(Transform::IDENTITY);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
        app.update();
        let new = query.single(app.world()).unwrap();
        assert!(new.focus.x > 0. && new.focus.x < pos.x);
    }

    #[test]
    fn viewport_letterboxes_in_physical_pixels_and_survives_resize() {
        let slot = Rect::new(220., 80., 1060., 660.);
        let v = viewport(slot, UVec2::new(1280, 720)).unwrap();
        assert_eq!(v.min, Vec2::new(350., 80.));
        assert_eq!(v.size(), Vec2::splat(580.));
        let cut = viewport(slot, UVec2::new(600, 700)).unwrap();
        assert_eq!(cut.min, Vec2::new(220., 180.));
        assert_eq!(cut.size(), Vec2::splat(380.));
        assert!(viewport(slot, UVec2::ZERO).is_none());
        assert!(viewport(Rect::EMPTY, UVec2::splat(800)).is_none());
    }

    #[test]
    fn projection_aligns_deployment_edges_with_squad_panels_at_every_zoom() {
        let window = UVec2::new(1920, 1080);
        let pixels = window.as_vec2();
        let area = Rect::from_center_size(Vec2::new(954.5, 509.76), Vec2::splat(857.52));
        for flipped in [false, true] {
            for zoom in [1., 2.35, 4.] {
                let view = Framing::aim(zoom, Vec3::new(205., 0., -335.));
                let (cam, fov) = view.camera(area, window, flipped);
                let projection = PerspectiveProjection {
                    fov,
                    aspect_ratio: pixels.x / pixels.y,
                    ..default()
                };
                let matrix =
                    projection.get_clip_from_view() * cam.transform().to_matrix().inverse();
                for x in [-1., 1.] {
                    for y in [-1., 1.] {
                        let corner = view.center + Vec3::new(x, 0., -y) * (view.side * 0.5);
                        let ndc = matrix.project_point3(corner);
                        let sign = if flipped { -1. } else { 1. };
                        let at = (Vec2::new(ndc.x, -ndc.y) + Vec2::ONE) * pixels * 0.5;
                        // Współrzędna y w grze rośnie od krawędzi hosta do gościa.
                        let expected = area.center() + area.size() * Vec2::new(y, x) * sign * 0.5;
                        assert!(at.distance(expected) < 0.01);
                    }
                }
            }
        }
    }

    #[test]
    fn follow_stays_on_the_mat_at_every_frame_and_returns_to_center() {
        let mut view = Framing::default();
        for aim in [
            Framing::aim(8., Vec3::splat(450.)),
            Framing::aim(2., Vec3::splat(-400.)),
            Framing::aim(0., Vec3::splat(250.)),
        ] {
            for _ in 0..60 {
                view.follow(aim, 1. / 60., false);
                assert!(
                    view.center.abs().max_element() + view.side * 0.5 <= MAT_SIZE_MM * 0.5 + 0.001
                );
            }
            assert_eq!(view.center, aim.center);
            assert_eq!(view.side, aim.side);
        }
        assert_eq!(view.center, Vec3::ZERO);
        assert_eq!(view.side, MAT_SIZE_MM);
        view.follow(Framing::aim(8., Vec3::splat(450.)), 0., true);
        assert_eq!(view.side, MAT_SIZE_MM * 0.25);
        assert_eq!(view.center.y, 0.);
    }
}
