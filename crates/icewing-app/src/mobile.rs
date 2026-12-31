//! Touch controls are local to the browser. UI choice must not affect pairing.
use bevy::prelude::*;
use bevy_egui::egui;

pub fn is_phone() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::phone()
    }
    #[cfg(not(target_arch = "wasm32"))]
    false
}

pub fn touch_ui() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        static TOUCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *TOUCH.get_or_init(crate::web::touch)
    }
    #[cfg(not(target_arch = "wasm32"))]
    false
}

#[cfg(target_arch = "wasm32")]
pub fn lightweight() -> bool {
    touch_ui() || crate::web::software_renderer()
}

/// Open the English keyboard only for an intentional field tap. Field ids prevent a
/// result from being inserted into another control when a panel changes.
pub fn edit(response: &egui::Response, text: &mut String) -> bool {
    #[cfg(target_arch = "wasm32")]
    if touch_ui() {
        let open = response.clicked();
        if open {
            response.surrender_focus();
        }
        if let Some(value) =
            crate::web::edit(response.id.value() as u32, open.then_some(text.as_str()))
        {
            *text = value;
            return true;
        }
    }
    let _ = (response, text);
    false
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Page {
    #[default]
    Table,
    Ships,
    Pilot,
    Cards,
    Log,
    Tools,
}

#[derive(Resource, Default)]
pub struct Controls {
    pub page: Page,
    pub expanded: bool,
    pub targeting: bool,
    pub place: Option<u32>,
    pub tap: bool,
    pub zoom_factor: f32,
    pub selected: Option<u32>,
    pub combat: bool,
    pub point: bool,
    pub shift: bool,
    pub reset: bool,
    pub orbit: Vec2,
    pub pan: Vec2,
    pub pinch: bool,
    pub log_zoom: f32,
    pub turn: i32,
    pub cancel_drag: bool,
}

/// A swipe must reach the table for deployment and live Manual drags.
/// A player choosing a target or a location still needs to pan to it.
pub(crate) fn drag_ships(
    phase: icewing_core::state::Phase,
    editing: bool,
    targeting: bool,
) -> bool {
    phase == icewing_core::state::Phase::Setup || (editing && !targeting)
}

#[cfg(target_arch = "wasm32")]
#[derive(Default)]
pub struct Fingers {
    // At most two table contacts contribute to a camera gesture.
    active: Vec<(u64, Vec2)>,
    start: Vec2,
    camera: bool,
    panning: bool,
    held: bool,
    release: bool,
    clear: bool,
}

/// Let bevy_egui handle every control normally. Only contacts starting on the
/// board also feed the existing picking and placement code. Delay single taps
/// until lift so a pinch never commits a target or drops a token.
#[cfg(target_arch = "wasm32")]
#[allow(clippy::too_many_arguments)] // Bevy system parameters
pub fn touch_input(
    mut touches: MessageReader<bevy::input::touch::TouchInput>,
    mut window: Single<&mut Window>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut contexts: bevy_egui::EguiContexts,
    mut controls: ResMut<Controls>,
    measure: Option<Res<crate::measure::Measure>>,
    game: Res<crate::game::Game>,
    mut fingers: Local<Fingers>,
) {
    use bevy::input::touch::TouchPhase::*;
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let f = &mut *fingers;
    controls.cancel_drag = false;
    controls.tap = false;
    if f.clear {
        window.set_cursor_position(None);
        f.clear = false;
    }
    if f.release {
        buttons.release(MouseButton::Left);
        f.release = false;
        f.clear = true;
    }
    if !window.focused {
        controls.place = None;
        if f.held {
            buttons.release(MouseButton::Left);
            controls.cancel_drag = true;
        }
        *f = Fingers::default();
        touches.clear();
        return;
    }
    let zoom = ctx.zoom_factor();
    controls.zoom_factor = zoom;
    // Keep two-finger camera gestures available while moving a ship.
    let can_pan = game
        .state()
        .is_some_and(|s| !drag_ships(s.phase, crate::manual::editing(&game), controls.targeting))
        && !controls.point
        && measure.as_ref().is_none_or(|m| !m.captures_clicks());
    let tool = measure.is_some_and(|m| {
        m.captures_clicks()
            && !matches!(m.tool,crate::measure::Tool::Obstacle(grab) if grab.dragging())
    });
    for touch in touches.read() {
        let p = touch.position;
        let pos = egui::pos2(p.x / zoom, p.y / zoom);
        let ui = ctx
            .layer_id_at(pos)
            .is_some_and(|l| l.order != egui::Order::Background)
            || ctx.memory(|m| m.top_modal_layer().is_some());
        if touch.phase == Started {
            if ui || f.active.len() >= 2 {
                continue;
            }
            if f.active.is_empty() {
                f.start = p;
                f.camera = false;
                f.panning = false;
                window.set_cursor_position(Some(p));
            } else {
                if f.held {
                    buttons.release(MouseButton::Left);
                    buttons.clear_just_pressed(MouseButton::Left);
                    controls.cancel_drag = true;
                    f.held = false;
                }
                f.camera = true;
                f.panning = false;
            }
            f.active.push((touch.id, p));
            continue;
        }
        let Some(i) = f.active.iter().position(|&(id, _)| id == touch.id) else {
            continue;
        };
        let old = f.active[i].1;
        f.active[i].1 = p;
        if touch.phase == Moved {
            if f.active.len() == 2 {
                let other = f.active[1 - i].1;
                let before = old.distance(other);
                let after = p.distance(other);
                if f.camera && before > 10. * zoom && after > 10. * zoom {
                    controls.pan += (p - old) * 0.5;
                    controls.pinch = true;
                    controls.log_zoom += (after / before).ln();
                    window.set_cursor_position(Some((p + other) * 0.5));
                }
            } else if f.panning {
                controls.pan += p - old;
            } else if !f.camera {
                if !tool && !f.held && f.start.distance(p) > 7. * zoom {
                    if can_pan || controls.place.is_some() {
                        controls.pan += p - f.start;
                        f.panning = true;
                        f.camera = true;
                        continue;
                    }
                    window.set_cursor_position(Some(f.start));
                    buttons.press(MouseButton::Left);
                    f.held = true;
                } else if !buttons.just_pressed(MouseButton::Left) {
                    window.set_cursor_position(Some(p));
                }
            }
            continue;
        }
        f.active.remove(i);
        if f.held {
            if touch.phase == Canceled || ui || buttons.just_pressed(MouseButton::Left) {
                controls.cancel_drag = true;
                buttons.release(MouseButton::Left);
                buttons.clear_just_pressed(MouseButton::Left);
            } else {
                // Picking needs a pressed frame at the final position, followed by lift.
                window.set_cursor_position(Some(p));
                f.release = true;
            }
            f.held = false;
            f.camera = true;
        } else if !f.camera && f.active.is_empty() && touch.phase == Ended && !ui {
            window.set_cursor_position(Some(p));
            buttons.press(MouseButton::Left);
            controls.tap = true;
            f.release = true;
        }
        if f.active.is_empty() && !f.release {
            f.clear = true;
        }
    }
    if f.held
        && !buttons.just_pressed(MouseButton::Left)
        && let Some(&(_, pos)) = f.active.first()
    {
        window.set_cursor_position(Some(pos));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::state::Phase;

    #[test]
    fn one_finger_swipe_moves_ships_only_in_setup_or_during_manual_editing() {
        assert!(drag_ships(Phase::Setup, false, false));
        for phase in [
            Phase::Planning,
            Phase::System,
            Phase::Activation,
            Phase::Engagement,
            Phase::End,
        ] {
            assert!(!drag_ships(phase, false, false));
            assert!(drag_ships(phase, true, false));
            assert!(!drag_ships(phase, true, true));
        }
    }
}
