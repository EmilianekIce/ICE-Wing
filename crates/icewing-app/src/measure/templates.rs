//! Physical copies of the engine templates, kept off the mat outside Setup.
//! Like the other free rulers these are local, never part of a game action.
use super::{Game, MAT_SIZE_MM, Measure, Tool, egui, free_measure};
use bevy::prelude::*;
use icewing_core::GameId;
use icewing_core::geometry::{BaseSize, Direction, Maneuver, Pose, Shape, template_shape};

mod render;

const KINDS: usize = 12;
const COPIES: usize = 2 * KINDS;
const RANGE: usize = KINDS - 1;
const TOLERANCE_UM: i64 = 2200;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Location {
    origin: Vec2,
    degrees: i32,
}

impl Location {
    fn world(self, point: Vec2) -> Vec2 {
        self.origin + Vec2::from_angle(-(self.degrees as f32).to_radians()).rotate(point)
    }

    fn local(self, point: Vec2) -> Vec2 {
        Vec2::from_angle((self.degrees as f32).to_radians()).rotate(point - self.origin)
    }
}

/// Straight 1–5, turns 1–3, banks 1–3, range 1–3. One set per edge.
/// Nest the arcs about a common centre so nothing on the rack touches.
fn home(slot: usize) -> Location {
    let n = slot % KINDS;
    let origin = match n {
        0..=4 => Vec2::new(-590. + n as f32 * 28., -240.),
        5..=7 => Vec2::new(-525. - (n - 5) as f32 * 27.5, -20.),
        8..=10 => Vec2::new(-492. - (n - 8) as f32 * 50., 103.),
        _ => Vec2::new(-624., -150.),
    };
    if slot < KINDS {
        Location { origin, degrees: 0 }
    } else {
        Location {
            origin: -origin,
            degrees: 180,
        }
    }
}

fn shape(index: usize) -> Shape {
    use icewing_core::geometry::Vec2 as Point;
    let movement = match index {
        0..=4 => Maneuver::straight(index as u8 + 1),
        5..=7 => Maneuver::turn(Direction::Right, index as u8 - 4),
        8..=10 => Maneuver::bank(Direction::Right, index as u8 - 7),
        _ => {
            let length = 3. * super::RANGE_BAND_UM as f64 / 1000.;
            return Shape::convex(vec![
                Point::new(-10., 0.),
                Point::new(10., 0.),
                Point::new(10., length),
                Point::new(-10., length),
            ]);
        }
    };
    // Place the front edge of the reference base at (0, 0).
    template_shape(Pose::new(0, -20_000, 0), movement, BaseSize::Small)
        .expect("standard template")
        .expect("moving maneuver")
}

#[derive(Resource)]
pub(super) struct Kit([Shape; KINDS]);

impl Default for Kit {
    fn default() -> Self {
        Self(std::array::from_fn(shape))
    }
}

#[derive(Debug)]
struct Hand {
    slot: usize,
    at: Location,
    grip: Vec2,
    start: Option<Vec2>,
    dragged: bool,
}

impl Hand {
    fn aim(&mut self, p: Vec2) {
        self.dragged |= self.start.is_some_and(|s| s.distance(p) > 4.);
        self.at.origin += p - self.at.world(self.grip);
    }

    fn rotate(&mut self, degrees: i32) {
        let anchor = self.at.world(self.grip);
        self.at.degrees = (self.at.degrees + degrees).rem_euclid(360);
        self.aim(anchor);
    }
}

#[derive(Debug, Default)]
pub(crate) struct Layout {
    game: Option<GameId>,
    placed: Vec<(usize, Location)>,
    hand: Option<Hand>,
}

impl Layout {
    /// Drive the same pick, rotate and drop path in screenshot scripts.
    pub(crate) fn script_place(
        &mut self,
        game: &Game,
        kind: &str,
        point: Vec2,
        degrees: i32,
    ) -> Result<(), String> {
        let state = game
            .state()
            .filter(|s| free_measure(s))
            .filter(|_| !crate::manual::active(game))
            .ok_or("Templates require Setup")?;
        if !point.is_finite() || point.abs().max_element() > MAT_SIZE_MM * 0.5 {
            return Err("Template anchor outside mat".into());
        }
        let slot = [
            "s1", "s2", "s3", "s4", "s5", "t1", "t2", "t3", "b1", "b2", "b3", "range",
        ]
        .iter()
        .position(|name| *name == kind)
        .ok_or("Unknown template")?;
        self.reset_if_changed(Some(state.game_id));
        self.cancel();
        self.take(slot, self.location(slot).0.origin);
        let h = self.hand.as_mut().unwrap();
        h.at.degrees = degrees.rem_euclid(360);
        h.aim(point);
        self.finish(true);
        Ok(())
    }

    pub(super) fn game_active(&self) -> bool {
        self.game.is_some()
    }

    pub(crate) fn held(&self) -> bool {
        self.hand.is_some()
    }

    pub(crate) fn cancel(&mut self) -> bool {
        self.hand.take().is_some()
    }

    pub(super) fn empty(&self) -> bool {
        !self.held() && self.placed.is_empty()
    }

    fn reset_if_changed(&mut self, id: Option<GameId>) {
        if self.game != id {
            self.game = id;
            self.placed.clear();
            self.cancel();
        }
    }

    fn location(&self, slot: usize) -> (Location, f32) {
        if let Some(h) = &self.hand
            && h.slot == slot
        {
            return (h.at, 3.4);
        }
        if let Some((i, (_, at))) = self
            .placed
            .iter()
            .enumerate()
            .find(|(_, (k, _))| *k == slot)
        {
            return (*at, 0.08 + i as f32 * 0.07);
        }
        (home(slot), -crate::scene::MAT_THICK_MM)
    }

    fn hit(&self, kit: &Kit, p: Vec2) -> Option<usize> {
        // The last piece placed is on top. Never hit the old rack position.
        self.placed
            .iter()
            .rev()
            .map(|(slot, _)| *slot)
            .chain((0..COPIES).filter(|k| !self.placed.iter().any(|(s, _)| s == k)))
            .find(|&slot| {
                let v = self.location(slot).0.local(p).as_dvec2();
                kit.0[slot % KINDS].point_distance_um(icewing_core::geometry::Vec2::new(v.x, v.y))
                    <= TOLERANCE_UM
            })
    }

    fn take(&mut self, slot: usize, p: Vec2) {
        let at = self.location(slot).0;
        self.hand = Some(Hand {
            slot,
            at,
            grip: at.local(p),
            start: Some(p),
            dragged: false,
        });
    }

    fn finish(&mut self, on_mat: bool) {
        if let Some(h) = self.hand.take() {
            self.placed.retain(|(slot, _)| *slot != h.slot);
            if on_mat {
                self.placed.push((h.slot, h.at));
            }
        }
    }

    pub(super) fn rotate(&mut self, degrees: i32) {
        if let Some(h) = self.hand.as_mut() {
            h.rotate(degrees);
        }
    }

    /// The original piece remains in the list until a drop. Cancellation
    /// therefore restores exactly its old position, angle and stacking order.
    fn interact(&mut self, kit: &Kit, p: Option<Vec2>, press: bool, down: bool) -> bool {
        if let Some(h) = self.hand.as_mut() {
            if let Some(p) = p {
                h.aim(p);
            }
            let drop = press || (!down && h.dragged);
            if drop {
                if let Some(p) = p {
                    self.finish(p.abs().max_element() <= MAT_SIZE_MM * 0.5);
                } else {
                    self.cancel();
                }
            } else if !down {
                h.start = None;
            }
            return true;
        }
        if press
            && let Some(p) = p
            && let Some(slot) = self.hit(kit, p)
        {
            self.take(slot, p);
            return true;
        }
        false
    }

    pub(super) fn menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Templates", |ui| {
            for (name, slots) in [
                ("Straight", 0..5),
                ("Turn", 5..8),
                ("Bank", 8..11),
                ("Range", RANGE..KINDS),
            ] {
                ui.horizontal(|ui| {
                    ui.label(name);
                    for (n, kind) in slots.enumerate() {
                        let label = if kind == RANGE {
                            "1–3".to_owned()
                        } else {
                            (n + 1).to_string()
                        };
                        if ui.button(label).clicked() {
                            let slot = if self.placed.iter().any(|(s, _)| *s == kind) {
                                kind + KINDS
                            } else {
                                kind
                            };
                            self.cancel();
                            self.take(slot, self.location(slot).0.origin);
                            self.hand.as_mut().unwrap().start = None;
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            if ui.button("Return all to rack").clicked() {
                self.cancel();
                self.placed.clear();
                ui.close();
            }
        })
        .response
        .on_hover_text("Pick a template here or beside the mat. Drag it off the mat to return it.");
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Kit>()
        .add_systems(Startup, render::spawn)
        .add_systems(
            Update,
            render::sync
                .after(super::ToolInput)
                .after(crate::game::GameSet),
        );
}

pub(super) fn prepare(m: &mut Measure, game: &Game) -> bool {
    let setup = game
        .state()
        .filter(|s| free_measure(s))
        .filter(|_| !crate::manual::active(game))
        .map(|s| s.game_id);
    m.templates.reset_if_changed(setup);
    if m.tool != Tool::None || setup.is_none() {
        m.templates.cancel();
    }
    setup.is_some() && m.tool == Tool::None
}

pub(super) fn input(
    layout: &mut Layout,
    kit: &Kit,
    p: Option<Vec2>,
    press: bool,
    down: bool,
    keys: Option<&ButtonInput<KeyCode>>,
    cancel: bool,
) -> bool {
    if layout.held() {
        if cancel || keys.is_some_and(|k| k.just_pressed(KeyCode::Escape)) {
            layout.cancel();
            return true;
        }
        if let Some(k) = keys {
            if k.just_pressed(KeyCode::Delete) {
                layout.finish(false);
                return true;
            }
            let delta = super::rotation_delta(k);
            if delta != 0 {
                layout.rotate(delta);
            }
        }
    }
    layout.interact(kit, p, press, down)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grip(slot: usize) -> Vec2 {
        home(slot).world(Vec2::new(0., 5.))
    }

    #[test]
    fn both_racks_fit_outside_the_mat_and_every_piece_can_be_picked() {
        let kit = Kit::default();
        let layout = Layout::default();
        for slot in 0..COPIES {
            assert_eq!(layout.hit(&kit, grip(slot)), Some(slot));
            let shape = &kit.0[slot % KINDS];
            for v in shape.parts().iter().flat_map(|q| q.points()) {
                let p = home(slot).world(Vec2::new(v.x as f32, v.y as f32));
                assert!(p.x.abs() > MAT_SIZE_MM * 0.5);
                assert_eq!(layout.hit(&kit, p), Some(slot), "slot {slot} at {p}");
            }
        }
    }

    #[test]
    fn setup_drag_preserves_grip_then_returns_everything_on_phase_or_game_change() {
        let kit = Kit::default();
        let mut layout = Layout::default();
        let a = Some(GameId([7; 16]));
        layout.reset_if_changed(a);
        for slot in [2, KINDS + 7, 9] {
            let p = grip(slot);
            assert!(layout.interact(&kit, Some(p), true, true));
            let to = Vec2::new(slot as f32 * 15. - 150., 50.);
            assert!(layout.interact(&kit, Some(to), false, true));
            layout.rotate(45);
            assert!(layout.interact(&kit, Some(to), false, false));
            assert!(!layout.held());
            assert!(
                layout
                    .location(slot)
                    .0
                    .world(Vec2::new(0., 5.))
                    .distance(to)
                    < 0.001
            );
            assert_eq!(layout.hit(&kit, p), None);
            assert_eq!(layout.hit(&kit, to), Some(slot));
        }
        layout.reset_if_changed(a);
        assert_eq!(layout.placed.len(), 3);
        layout.reset_if_changed(None);
        assert!(layout.empty());
        layout.reset_if_changed(a);
        layout.interact(&kit, Some(grip(9)), true, true);
        layout.reset_if_changed(Some(GameId([4; 16])));
        assert!(layout.empty());
    }

    #[test]
    fn touch_tap_can_rotate_in_tools_then_place_and_cancel_a_drag_with_pinch() {
        let kit = Kit::default();
        let mut layout = Layout::default();
        let start = Some(grip(9));
        let to = Vec2::new(54., 90.);
        // A tap is delivered on lift. Opening Tools removes the table cursor.
        assert!(input(&mut layout, &kit, start, true, true, None, false));
        assert!(input(&mut layout, &kit, start, false, false, None, false));
        assert!(input(&mut layout, &kit, None, false, false, None, false));
        layout.rotate(15);
        assert!(input(&mut layout, &kit, Some(to), true, true, None, false));
        let placed = layout.location(9);
        assert_eq!(placed.0.degrees, 15);
        assert_eq!(layout.hit(&kit, to), Some(9));
        assert!(!layout.held());
        // A second finger cancels the drag without moving the original piece.
        assert!(input(&mut layout, &kit, Some(to), true, true, None, false));
        assert!(input(
            &mut layout,
            &kit,
            Some(Vec2::ZERO),
            false,
            true,
            None,
            false
        ));
        assert!(input(&mut layout, &kit, None, false, false, None, true));
        assert_eq!(layout.location(9), placed);
        assert!(!layout.held());
    }

    #[test]
    fn click_to_place_can_be_canceled_repositioned_or_returned_to_rack() {
        let kit = Kit::default();
        let mut layout = Layout::default();
        let p = grip(5);
        layout.interact(&kit, Some(p), true, true);
        layout.interact(&kit, Some(p), false, false);
        assert!(layout.held());
        layout.interact(&kit, Some(Vec2::ZERO), false, false);
        layout.interact(&kit, Some(Vec2::ZERO), true, true);
        let placed = layout.location(5);
        assert!(!layout.held());
        layout.interact(&kit, Some(Vec2::ZERO), true, true);
        layout.rotate(1);
        layout.interact(&kit, Some(Vec2::splat(35.)), false, true);
        assert!(layout.cancel());
        assert_eq!(layout.location(5), placed);
        layout.interact(&kit, Some(Vec2::ZERO), true, true);
        layout.interact(&kit, Some(p), false, false);
        assert!(layout.empty());
        assert_eq!(layout.location(5).0, home(5));
    }
}
