//! Wybór przeszkód jest lokalny do naciśnięcia Confirm. Po potwierdzeniu
//! przez obu graczy wykładamy na zmianę dowolny z sześciu żetonów.
use bevy_egui::egui::{self, RichText, Sense, Stroke, Ui, vec2};
use icewing_core::action::Action;
use icewing_core::geometry::Pose;
use icewing_core::geometry::obstacle::{CATALOG, ObstacleDef, ObstacleKind, lookup};
use icewing_core::rules::obstacle;
use icewing_core::state::{GameId, GameState, PlayerId};

use super::theme;
use super::widgets::{self as w, Kind, button};
use crate::game::GameCmd;
use crate::measure::{Tool, obstacles::Grab};
use crate::squad_ui::ImportState;
use crate::text as t;

#[derive(Default)]
pub(super) struct Choices {
    game: Option<(GameId, PlayerId)>,
    committed: Vec<String>,
    draft: Vec<String>,
    imported: Vec<String>,
    edit: bool,
}

impl Choices {
    pub fn sync(&mut self, st: &GameState, me: PlayerId, import: &ImportState) {
        let current = st
            .obstacles
            .tokens
            .iter()
            .filter(|t| t.owner == me)
            .map(|t| t.xws.clone())
            .collect::<Vec<_>>();
        let list = import
            .obstacles
            .as_ref()
            .filter(|(id, _)| *id == st.game_id && st.player(me).squad.is_some())
            .map_or(&[][..], |(_, xws)| xws.as_slice());
        if self.game != Some((st.game_id, me)) || current != self.committed || list != self.imported
        {
            self.game = Some((st.game_id, me));
            self.committed = current;
            self.imported = list.to_vec();
            self.draft = if self.committed.is_empty() && obstacle::valid_selection(list) {
                self.imported.clone()
            } else {
                self.committed.clone()
            };
            self.edit = self.committed.is_empty();
        }
        if st.obstacles.started() {
            self.edit = false;
        }
    }

    fn toggle(&mut self, xws: &str) {
        if let Some(i) = self.draft.iter().position(|k| k == xws) {
            self.draft.remove(i);
        } else if self.draft.len() < 3 {
            self.draft.push(xws.to_owned());
        }
    }

    fn gallery(&mut self, ui: &mut Ui, out: &mut Vec<GameCmd>) {
        let th = theme::of(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t::OBSTACLE_CHOOSE).font(th.body_strong()));
            w::muted(ui, &format!("{} / 3", self.draft.len()));
        });
        if self.imported == self.draft && !self.draft.is_empty() {
            w::muted(ui, t::OBSTACLE_XWS);
        } else {
            w::muted(ui, t::OBSTACLE_TRAINING);
        }
        ui.add_space(th.sp.xs);
        for row in CATALOG.chunks(6) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.xs;
                for def in row {
                    let chosen = self.draft.iter().any(|s| s == def.xws);
                    if tile(ui, def, chosen, chosen || self.draft.len() < 3) {
                        self.toggle(def.xws);
                    }
                }
            });
        }
        ui.add_space(th.sp.xs);
        ui.horizontal_wrapped(|ui| {
            let invalid = !obstacle::valid_selection(&self.draft);
            if ui
                .add(
                    button(Kind::Primary, t::OBSTACLE_CONFIRM)
                        .disabled(invalid.then_some(t::OBSTACLE_CHOOSE)),
                )
                .clicked()
            {
                if self.draft != self.committed {
                    out.push(GameCmd::Propose(Action::SelectObstacles {
                        xws: self.draft.clone(),
                    }));
                }
                self.edit = false;
            }
            if obstacle::valid_selection(&self.imported)
                && self.imported != self.draft
                && ui
                    .add(button(Kind::Secondary, t::OBSTACLE_USE_XWS))
                    .clicked()
            {
                self.draft = self.imported.clone();
            }
            if !self.committed.is_empty() && ui.add(button(Kind::Ghost, t::CANCEL)).clicked() {
                self.draft = self.committed.clone();
                self.edit = false;
            }
        });
    }

    pub fn panel(
        &mut self,
        ui: &mut Ui,
        st: &GameState,
        me: PlayerId,
        out: &mut Vec<GameCmd>,
    ) -> Option<Tool> {
        let th = theme::of(ui);
        ui.set_width(6. * TILE_W + 5. * th.sp.xs);
        if self.edit {
            self.gallery(ui, out);
            return None;
        }
        let tokens = &st.obstacles.tokens;
        let placing = obstacle::placing(st);
        let progress = tokens.iter().filter(|t| t.pose.is_some()).count();
        let status = if tokens.len() != 6 {
            t::OBSTACLE_WAIT
        } else if !st.mission.ready() {
            t::OBSTACLE_OBJECTIVES
        } else if st.first_player.is_none() {
            t::OBSTACLE_ROLL
        } else if placing == Some(me) {
            t::OBSTACLE_YOUR_TURN
        } else if st.obstacles.ready() {
            t::OBSTACLE_DONE
        } else {
            t::OBSTACLE_THEIR_TURN
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(status).font(th.body_strong()));
            w::muted(ui, &format!("{progress} / 6"));
        });
        let mut tool = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.xs;
            for player in PlayerId::ALL {
                if !tokens.iter().any(|t| t.owner == player) {
                    continue;
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(t::player(player))
                            .font(th.small_strong())
                            .color(th.player(player.index() + 1)),
                    );
                    ui.horizontal(|ui| {
                        for token in tokens.iter().filter(|t| t.owner == player) {
                            let Some(def) = lookup(&token.xws) else {
                                continue;
                            };
                            let placed = token.pose.is_some();
                            if tile(ui, def, false, !placed && placing == Some(me)) {
                                tool = Grab::new(st, token).map(Tool::Obstacle);
                            }
                        }
                    });
                });
            }
        });
        ui.add_space(th.sp.xs);
        if !st.obstacles.ready() {
            ui.label(t::OBSTACLE_DISTANCE);
        }
        w::muted(ui, t::OBSTACLE_DRAG);
        if progress == 0 {
            ui.horizontal(|ui| {
                if ui.add(button(Kind::Secondary, t::OBSTACLE_EDIT)).clicked() {
                    self.edit = true;
                }
                if ui.add(button(Kind::Ghost, t::OBSTACLE_CLEAR)).clicked() {
                    out.push(GameCmd::Propose(Action::SelectObstacles {
                        xws: Vec::new(),
                    }));
                }
            });
        }
        tool
    }
}

const TILE_W: f32 = 72.;

/// Miniatury mają ten sam przelicznik mm na piksele. Wypełnienie składamy
/// z części wypukłych, bo cała przeszkoda może mieć głębokie wcięcia.
fn tile(ui: &mut Ui, def: &ObstacleDef, selected: bool, enabled: bool) -> bool {
    let th = theme::of(ui);
    let (r, resp) = ui.allocate_exact_size(
        vec2(TILE_W, 64.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let hover = enabled && resp.hovered();
    let (bg, border) = if selected {
        (th.col.accent_soft, th.col.accent)
    } else if hover {
        (th.col.hover, th.col.border_strong)
    } else {
        (th.col.sunken, th.col.border)
    };
    p.rect(
        r,
        th.control_radius(),
        bg,
        Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    let icon = match def.kind {
        ObstacleKind::Asteroid => th.col.warning,
        ObstacleKind::Debris => th.col.danger_hover,
        ObstacleKind::Gas | ObstacleKind::ElectroChaff => th.col.info,
        ObstacleKind::Blaze | ObstacleKind::LooseCargo | ObstacleKind::SpareParts => {
            th.col.danger_hover
        }
    };
    let center = r.center() - vec2(0., 9.);
    let map = |p: &icewing_core::geometry::Vec2| center + vec2(p.x as f32, -p.y as f32) * 0.45;
    let ink = if enabled { icon } else { th.col.text_faint };
    let mut mesh = egui::Mesh::default();
    for part in def.shape(Pose::default()).parts() {
        let start = mesh.vertices.len() as u32;
        for point in part.points() {
            mesh.colored_vertex(map(point), ink.gamma_multiply(0.65));
        }
        for i in start + 2..mesh.vertices.len() as u32 {
            mesh.add_triangle(start, i - 1, i);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    let poly = def.outline(Pose::default());
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        p.line_segment([map(a), map(b)], Stroke::new(1., ink));
    }
    p.text(
        r.center_bottom() - vec2(0., 3.),
        egui::Align2::CENTER_BOTTOM,
        t::obstacle_key(def.xws),
        th.small_strong(),
        if selected {
            th.col.accent
        } else if enabled {
            th.col.text
        } else {
            th.col.text_faint
        },
    );
    resp.on_hover_text(format!("{} · {}", t::obstacle_kind(def.kind), def.xws))
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::reducer::apply;

    #[test]
    fn xws_is_only_a_local_draft_for_the_imported_squad() {
        let mut st = GameState::new(GameId([5; 16]));
        let me = PlayerId::Host;
        let mut import = ImportState::default();
        let xws = ["coreasteroid0", "gascloud5", "pomdebris3"]
            .map(String::from)
            .to_vec();
        import.obstacles = Some((st.game_id, xws.clone()));
        let mut choices = Choices::default();
        choices.sync(&st, me, &import);
        assert!(choices.draft.is_empty());
        st.players[0].squad = Some(icewing_core::squad::SquadInfo {
            name: "Test".into(),
            faction: "rebelalliance".into(),
            points_set: "xwa".into(),
            points: 50,
        });
        choices.sync(&st, me, &import);
        assert_eq!(choices.draft, xws);
        assert!(st.obstacles.tokens.is_empty());
        choices.toggle("gascloud2");
        assert_eq!(choices.draft, xws);
        choices.toggle("gascloud5");
        choices.toggle("gascloud2");
        choices.sync(&st, me, &import);
        assert_eq!(choices.draft[2], "gascloud2");
        apply(
            &mut st,
            me,
            &Action::SelectObstacles {
                xws: choices.draft.clone(),
            },
        )
        .unwrap();
        choices.sync(&st, me, &import);
        assert!(!choices.edit);
        apply(&mut st, me, &Action::Undo).unwrap();
        choices.sync(&st, me, &import);
        assert!(choices.edit);
        assert_eq!(choices.draft, xws);
        st.game_id = GameId([9; 16]);
        choices.sync(&st, me, &import);
        assert!(choices.draft.is_empty());
    }
}
