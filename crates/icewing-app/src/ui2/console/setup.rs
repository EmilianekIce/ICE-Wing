//! Dokładny kierunek przy rozstawianiu. Przed pierwszym położeniem statku
//! model obraca się lokalnie, a przeciąganie lub Place zatwierdza ustawienie.

use super::{ConsoleState, Ctx, SectionCx, w, with_ctx};
use crate::game::Game;
use bevy::prelude::World;
use bevy_egui::egui::{Ui, vec2};
use icewing_core::geometry::{FULL_TURN, ObjectId, Pose};
use icewing_core::rules::{self, deployment};
use icewing_core::state::Phase;
use icewing_core::{Action, GameId, GameState, PlayerId};

#[derive(Debug, Clone, Copy)]
pub(super) struct Heading {
    game: GameId,
    ship: ObjectId,
    from: Pose,
    placed: bool,
    angle: i32,
}

fn absolute(owner: PlayerId, offset: i32) -> i32 {
    let ahead = if owner == PlayerId::Host {
        0
    } else {
        FULL_TURN / 2
    };
    (ahead + offset).rem_euclid(FULL_TURN)
}

impl ConsoleState {
    pub(crate) fn setup_pose(&self, st: &GameState, id: ObjectId) -> Option<Pose> {
        let p = self.setup_heading?;
        if st.phase != Phase::Setup || p.game != st.game_id || p.ship != id {
            return None;
        }
        let ship = st.ship(id)?;
        (p.from == ship.pose
            && p.placed == deployment::placed(st, id)
            && (!p.placed || rules::setup_window(st, ship.owner, id)))
        .then_some(Pose {
            heading: p.angle,
            ..p.from
        })
    }

    pub(crate) fn clear_heading(&mut self) {
        self.setup_heading = None;
    }

    pub(crate) fn setup_heading(&self, st: &GameState, id: ObjectId) -> Option<i32> {
        self.setup_pose(st, id).map(|p| p.heading)
    }

    pub(crate) fn turn_in_setup(
        &mut self,
        st: &GameState,
        id: ObjectId,
        angle: i32,
    ) -> Option<Action> {
        let ship = st.ship(id)?;
        let from = ship.pose;
        self.setup_heading = None;
        if from.heading == angle && (!deployment::active(st) || deployment::placed(st, id)) {
            return None;
        }
        let pose = Pose {
            heading: angle,
            ..from
        };
        let placed = deployment::placed(st, id);
        // Po obrocie narożnik płytki może wystawać poza strefę. Nie przesuwaj
        // środka za gracza. Użyj wybranego kąta przy następnym ustawieniu.
        if ship.card.is_some()
            && deployment::active(st)
            && (!placed || deployment::check(st, ship.owner, id, pose).is_err())
        {
            self.setup_heading = Some(Heading {
                game: st.game_id,
                ship: id,
                from,
                placed,
                angle,
            });
            return None;
        }
        Some(Action::SetPose { object: id, pose })
    }
}

pub(super) fn visible(world: &World, sc: &SectionCx) -> bool {
    sc.own
        && world.resource::<Game>().session.as_ref().is_some_and(|s| {
            s.state().phase == Phase::Setup
                && !deployment::placed(s.state(), sc.ship)
                && (!s.is_live_game() || rules::setup_window(s.state(), s.me(), sc.ship))
        })
}

pub(in crate::ui2) fn select(cx: &mut Ctx, id: ObjectId, angle: i32) {
    let st = cx.s.state();
    if cx.s.is_live_game() && !rules::setup_window(st, cx.s.me(), id) {
        cx.toast("Wait for this ship’s deployment turn.");
        return;
    }
    if let Some(action) = cx.cs.turn_in_setup(st, id, angle) {
        cx.propose(action);
    } else if cx.cs.setup_heading(st, id).is_some() && deployment::placed(st, id) {
        cx.toast("Preview only. Move the ship to make room for this angle.");
    }
}

fn buttons(ui: &mut Ui, current: i32, owner: PlayerId) -> Option<i32> {
    let mut choice = None;
    let side = if crate::mobile::touch_ui() { 76. } else { 60. };
    let mut button = |ui: &mut Ui, offset: i32, label: &str| {
        let angle = absolute(owner, offset);
        let b = w::button(w::Kind::Secondary, label)
            .small()
            .min_width(side)
            .selected(current == angle);
        if ui.add(b).clicked() {
            choice = Some(angle);
        }
    };
    ui.spacing_mut().item_spacing = vec2(4., 3.);
    ui.spacing_mut().interact_size.y = 24.;
    ui.horizontal(|ui| {
        ui.add_sized(
            [side, 24.],
            bevy_egui::egui::Label::new(w::caption_text(ui, "Facing")),
        );
        button(ui, 0, "0°");
    });
    for (angle, left, right) in [
        (22_500, "−22.5°", "+22.5°"),
        (45_000, "−45°", "+45°"),
        (90_000, "−90°", "+90°"),
    ] {
        ui.horizontal(|ui| {
            button(ui, -angle, left);
            button(ui, angle, right);
        });
    }
    choice
}

pub(super) fn section(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    let draft = world.resource::<Game>().setup_drafts.get(&sc.ship).copied();
    with_ctx(world, |cx| {
        let st = cx.s.state();
        let Some(ship) = st.ship(sc.ship) else { return };
        let pending = cx.cs.setup_heading(st, sc.ship);
        let current = pending
            .or_else(|| {
                draft
                    .filter(|(gid, _)| *gid == st.game_id)
                    .map(|(_, p)| p.heading)
            })
            .unwrap_or(ship.pose.heading);
        let response = ui.add_enabled_ui(cx.s.pending_proposals() == 0, |ui| {
            let choice = buttons(ui, current, ship.owner);
            if pending.is_some() && deployment::placed(st, sc.ship) {
                w::muted(ui, "Move to apply");
            } else if !deployment::placed(st, sc.ship) {
                w::muted(
                    ui,
                    if crate::mobile::touch_ui() {
                        "Tap Place or drag"
                    } else {
                        "Drag to place"
                    },
                );
            }
            choice
        });
        if let Some(angle) = response.inner {
            select(cx, sc.ship, angle);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui2::theme;
    use bevy_egui::egui;

    #[test]
    fn setup_heading_buttons_are_exact_and_relative_to_the_owners_edge() {
        for (owner, headings) in [
            (
                PlayerId::Host,
                [0, 337_500, 22_500, 315_000, 45_000, 270_000, 90_000],
            ),
            (
                PlayerId::Guest,
                [180_000, 157_500, 202_500, 135_000, 225_000, 90_000, 270_000],
            ),
        ] {
            let ctx = egui::Context::default();
            theme::apply(&ctx, true, None);
            let frame = |events| {
                let mut selected = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        selected = buttons(ui, headings[0], owner);
                    },
                );
                out.textures_delta.clear();
                (selected, out.shapes)
            };
            let (_, shapes) = frame(vec![]);
            let centers: Vec<_> = shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().ends_with('°') => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(centers.len(), headings.len());
            for (pos, heading) in centers.into_iter().zip(headings) {
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(vec![egui::Event::PointerMoved(pos), click(true)]);
                assert_eq!(frame(vec![click(false)]).0, Some(heading));
            }
        }
    }
}
