//! Przejście z układu rdzenia do układu Bevy.
//!
//! Rdzeń: pozycja w mikrometrach (`i32`), kąt w milistopniach 0..360000, środek maty (0,0),
//! +Y w stronę przeciwnika gracza 1, kąt 0 = +Y, dodatni zgodnie z ruchem wskazówek zegara
//! (patrząc z góry). Render: (x, y) -> Bevy (x, 0, -y), 1 jednostka = 1 mm.

use bevy::prelude::*;
use bevy_egui::egui;

/// Bok maty w milimetrach (3 stopy).
pub const MAT_SIZE_MM: f32 = 914.4;
/// Bok małej bazy w milimetrach.
pub const SMALL_BASE_MM: f32 = 40.0;

/// Punkt rdzenia w milimetrach -> punkt Bevy na wysokości `height` nad matą.
pub fn core_mm_to_bevy(x_mm: f32, y_mm: f32, height: f32) -> Vec3 {
    Vec3::new(x_mm, height, -y_mm)
}

/// Punkt Bevy -> punkt rdzenia w milimetrach (wysokość pomijana).
pub fn bevy_to_core_mm(p: Vec3) -> Vec2 {
    // `+ 0.0` zamienia -0.0 na 0.0 (inaczej panel pokazuje "-0").
    Vec2::new(p.x + 0.0, -p.z + 0.0)
}

/// Punkt z pikseli logicznych okna (`Camera::world_to_viewport`, `Window::cursor_position`)
/// w punkty egui: `p * window_scale / pixels_per_point`. `window_scale` = `Window::scale_factor()`,
/// `pixels_per_point` = `ctx.pixels_per_point()`. Każde miejsce, które kładzie egui na pozycji
/// z kamery albo kursora, przechodzi przez tę funkcję (skala interfejsu różni się od skali okna).
pub fn viewport_to_egui(p: Vec2, window_scale: f32, pixels_per_point: f32) -> egui::Pos2 {
    let k = window_scale / pixels_per_point.max(f32::EPSILON);
    egui::pos2(p.x * k, p.y * k)
}

/// Kurs rdzenia w stopniach (zgodnie z zegarem od +Y) -> obrót Bevy wokół osi Y.
///
/// Lokalne -Z obiektu to jego "przód", więc po obrocie wskazuje kierunek kursu.
pub fn heading_deg_to_rotation(heading_deg: f32) -> Quat {
    Quat::from_rotation_y(-heading_deg.to_radians())
}

/// Poza rdzenia (mikrometry, milistopnie) -> `Transform` Bevy na powierzchni maty.
pub fn pose_to_transform(x_um: i32, y_um: i32, heading_mdeg: i32) -> Transform {
    let x_mm = x_um as f32 / 1000.0;
    let y_mm = y_um as f32 / 1000.0;
    let heading_deg = heading_mdeg as f32 / 1000.0;
    Transform::from_translation(core_mm_to_bevy(x_mm, y_mm, 0.0))
        .with_rotation(heading_deg_to_rotation(heading_deg))
}

/// Czy punkt maty (Bevy, płaszczyzna Y=0) leży w kwadratowej bazie o boku `side_mm`
/// ustawionej transformacją `base`.
pub fn point_in_base(base: &Transform, side_mm: f32, point: Vec3) -> bool {
    let local = base.rotation.inverse() * (point - base.translation);
    let half = side_mm / 2.0;
    local.x.abs() <= half && local.z.abs() <= half
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn position_maps_y_to_minus_z() {
        let t = pose_to_transform(100_000, 250_000, 0);
        assert!(close(t.translation, Vec3::new(100.0, 0.0, -250.0)));
        assert_eq!(bevy_to_core_mm(t.translation), Vec2::new(100.0, 250.0));
    }

    #[test]
    fn heading_zero_faces_plus_y() {
        let t = pose_to_transform(0, 0, 0);
        // +Y rdzenia to -Z w Bevy.
        assert!(close(t.forward().as_vec3(), Vec3::NEG_Z));
    }

    #[test]
    fn heading_90_faces_plus_x_clockwise() {
        let t = pose_to_transform(0, 0, 90_000);
        // Zgodnie z zegarem z góry: z +Y na +X.
        assert!(close(t.forward().as_vec3(), Vec3::X));
        let t = pose_to_transform(0, 0, 270_000);
        assert!(close(t.forward().as_vec3(), Vec3::NEG_X));
    }

    #[test]
    fn viewport_to_egui_scales() {
        let p = Vec2::new(300.0, 150.0);
        assert_eq!(viewport_to_egui(p, 1.0, 1.5), egui::pos2(200.0, 100.0));
        assert_eq!(viewport_to_egui(p, 1.0, 1.0), egui::pos2(300.0, 150.0));
        assert_eq!(viewport_to_egui(p, 1.5, 1.5), egui::pos2(300.0, 150.0));
    }

    #[test]
    fn base_hit_test_respects_rotation() {
        let base = pose_to_transform(0, 0, 45_000);
        // Środek i punkt tuż przy środku.
        assert!(point_in_base(&base, SMALL_BASE_MM, Vec3::ZERO));
        // Narożnik nieobróconego kwadratu (19,19) wypada poza bazę obróconą o 45 stopni.
        assert!(!point_in_base(
            &base,
            SMALL_BASE_MM,
            Vec3::new(19.0, 0.0, 19.0)
        ));
        // Za to 27 mm wzdłuż osi X leży w obróconej bazie (przekątna połówki to 28,28 mm).
        assert!(point_in_base(
            &base,
            SMALL_BASE_MM,
            Vec3::new(27.0, 0.0, 0.0)
        ));
        // Nieobrócona baza: 21 mm na X jest poza.
        let base = pose_to_transform(0, 0, 0);
        assert!(!point_in_base(
            &base,
            SMALL_BASE_MM,
            Vec3::new(21.0, 0.0, 0.0)
        ));
    }
}
