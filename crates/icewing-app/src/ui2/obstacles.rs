//! Poprawna trójka XWS trafia do gry po przyjęciu eskadry. Ręczny wybór
//! pozostaje lokalny do potwierdzenia. Po rzucie gracze wykładają żetony
//! na zmianę ze wspólnej puli, po rozstawieniu celów misji.
use bevy_egui::egui::{self, RichText, Sense, Stroke, Ui, vec2};
use icewing_core::action::Action;
use icewing_core::geometry::Pose;
use icewing_core::geometry::obstacle::{CATALOG, ObstacleDef, ObstacleKind, lookup};
use icewing_core::rules::{mission::Scenario, obstacle};
use icewing_core::state::{GameId, GameState, Phase, PlayerId};

use super::widgets::{self as w, Kind, button};
use super::{anim, game_menu::Overlays, theme};
use crate::game::GameCmd;
use crate::measure::{Tool, obstacles::Grab};
use crate::squad_ui::ImportState;
use crate::text as t;

/// Na pasku widać zawsze obowiązkowy krok, również po zamknięciu jego okna.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Setup {
    #[default]
    Inactive,
    Import,
    WaitingForSquad,
    Mission,
    Select,
    Waiting,
    Roll,
    Objectives,
    Place,
    Opponent,
    Finished,
}

impl Setup {
    pub fn current(s: &icewing_net::Session) -> Self {
        if !s.is_live_game()
            || s.state().mission.finished()
            || s.state().phase != Phase::Setup
            || s.campaign().is_some()
        {
            return Self::Inactive;
        }
        let step = Self::step(s.state(), s.me(), s.pending_squad().is_some());
        if step == Self::Mission && s.blitzwing() {
            Self::Waiting
        } else {
            step
        }
    }

    fn step(st: &GameState, me: PlayerId, pending: bool) -> Self {
        if !pending && st.player(me).squad.is_none() {
            Self::Import
        } else if !st.squads_ready() {
            Self::WaitingForSquad
        } else if !st.obstacles.tokens.iter().any(|t| t.owner == me) {
            Self::Select
        } else if st.obstacles.tokens.len() != 6 {
            Self::Waiting
        } else if st.mission.scenario == Scenario::Manual {
            Self::Mission
        } else if st.first_player.is_none() {
            Self::Roll
        } else if !st.mission.ready() {
            Self::Objectives
        } else if st.obstacles.ready() {
            Self::Finished
        } else if obstacle::placing(st) == Some(me) {
            Self::Place
        } else {
            Self::Opponent
        }
    }

    pub fn label(self, me: PlayerId) -> Option<&'static str> {
        Some(match self {
            Self::Import => "Import squad",
            Self::WaitingForSquad => "Waiting for squad",
            Self::Mission if me == PlayerId::Host => "Choose mission",
            Self::Mission => "Waiting for mission",
            Self::Select => "Choose obstacles",
            Self::Waiting => "Waiting for opponent",
            Self::Place => "Place obstacle",
            Self::Opponent => "Opponent placing",
            _ => return None,
        })
    }

    /// Dopóki trwa rozstawianie, wyświetlaj bieżącą czynność zamiast
    /// powodu blokady następnej fazy (np. brak celów jeszcze przed rzutem).
    pub fn status(self, me: PlayerId, names: &t::PlayerNames) -> Option<String> {
        Some(match self {
            Self::Inactive | Self::Finished => return None,
            Self::Import => "Import your squad to begin setup".into(),
            Self::WaitingForSquad => format!("Waiting for {}’s squad", names.get(me.opponent())),
            Self::Mission => format!("{} chooses the mission", names.get(PlayerId::Host)),
            Self::Select => t::OBSTACLE_CHOOSE.into(),
            Self::Waiting => format!("Waiting for {}’s obstacles", names.get(me.opponent())),
            Self::Roll => "Both obstacle sets are ready".into(),
            Self::Objectives => "Take turns placing mission objectives".into(),
            Self::Place => t::OBSTACLE_YOUR_TURN.into(),
            Self::Opponent => format!("{} is placing an obstacle", names.get(me.opponent())),
        })
    }

    pub fn open(self, me: PlayerId, overlays: &mut Overlays) {
        overlays.mission = self == Self::Mission && me == PlayerId::Host;
        overlays.obstacles = matches!(self, Self::Select | Self::Place);
    }
}

#[derive(Default)]
pub(super) struct Choices {
    game: Option<(GameId, PlayerId)>,
    committed: Vec<String>,
    draft: Vec<String>,
    imported: Vec<String>,
    edit: bool,
    last_step: Setup,
    live: bool,
}

impl Choices {
    pub fn editing(&self) -> bool {
        self.edit
    }

    pub fn sync(
        &mut self,
        st: &GameState,
        me: PlayerId,
        import: &ImportState,
        live: bool,
    ) -> Option<Action> {
        let current = st
            .obstacles
            .tokens
            .iter()
            .filter(|t| t.owner == me)
            .map(|t| &t.xws);
        let list = import
            .obstacles
            .as_ref()
            .filter(|(id, _)| *id == st.game_id && st.player(me).squad.is_some())
            .map_or(&[][..], |(_, xws)| xws.as_slice());
        let changed = self.game != Some((st.game_id, me));
        if changed {
            self.last_step = Setup::Inactive;
        }
        self.live = live;
        let new_list = changed || list != self.imported;
        if new_list || current.clone().ne(&self.committed) {
            self.game = Some((st.game_id, me));
            self.committed = current.cloned().collect();
            self.imported = list.to_vec();
            self.draft = if self.committed.is_empty() && obstacle::valid_selection(list) {
                self.imported.clone()
            } else {
                self.committed.clone()
            };
            self.edit = self.committed.is_empty();
        }
        if st.obstacles.started()
            || (live && (st.first_player.is_some() || super::topbar::first_player_rolling(st)))
        {
            self.edit = false;
        }
        // Po Undo lub ręcznym wyczyszczeniu trójki nie wysyłamy jej ponownie.
        (live && new_list && self.edit && obstacle::valid_selection(list))
            .then(|| Action::SelectObstacles { xws: list.to_vec() })
    }

    /// Otwórz okno raz na początku właściwego kroku. Po Esc gracz może
    /// zobaczyć cały stół i wrócić przyciskiem na pasku.
    pub fn follow(&mut self, step: Setup, me: PlayerId, overlays: &mut Overlays) {
        if step != self.last_step && !covered(overlays) {
            self.last_step = step;
            if !matches!(step, Setup::Inactive | Setup::Import) {
                step.open(me, overlays);
            }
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
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t::OBSTACLE_CHOOSE).font(th.body_strong()));
            w::muted(ui, &format!("{} / 3", self.draft.len()));
        });
        if self.imported == self.draft && !self.draft.is_empty() {
            w::muted(ui, t::OBSTACLE_XWS);
        } else if self.live {
            w::muted(ui, "Select a tile again to remove it from your three.");
        } else {
            w::muted(ui, t::OBSTACLE_TRAINING);
        }
        ui.add_space(th.sp.xs);
        let columns = if crate::mobile::touch_ui() {
            tile_columns(ui.available_width(), th.sp.xs)
        } else {
            6
        };
        for row in CATALOG.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.xs;
                for def in row {
                    let chosen = self.draft.iter().any(|s| s == def.xws);
                    if tile(ui, def, chosen, chosen || self.draft.len() < 3, None) {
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
        names: &t::PlayerNames,
        out: &mut Vec<GameCmd>,
    ) -> Option<Tool> {
        let th = theme::of(ui);
        let touch = crate::mobile::touch_ui();
        let full = 6. * TILE_W + 5. * th.sp.xs;
        let width = if touch {
            ui.available_width().min(full)
        } else {
            full
        };
        ui.set_width(width);
        if st.mission_rolling() {
            ui.label(super::topbar::DRAWING_MISSION);
            return None;
        }
        if self.live && st.player(me).squad.is_none() {
            ui.label("Import your squad before selecting obstacles.");
            return None;
        }
        if self.edit {
            self.gallery(ui, out);
            return None;
        }
        let tokens = &st.obstacles.tokens;
        let placing = obstacle::placing(st);
        let progress = tokens.iter().filter(|t| t.pose.is_some()).count();
        let status = if tokens.len() != 6 {
            t::OBSTACLE_WAIT
        } else if self.live && st.mission.scenario == Scenario::Manual {
            "The host chooses an XWA mission"
        } else if st.first_player.is_none() {
            t::OBSTACLE_ROLL
        } else if !st.mission.ready() {
            t::OBSTACLE_OBJECTIVES
        } else if placing == Some(me) {
            t::OBSTACLE_YOUR_TURN
        } else if st.obstacles.ready() {
            t::OBSTACLE_DONE
        } else {
            t::OBSTACLE_THEIR_TURN
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(status).font(th.body_strong()));
            w::muted(ui, &format!("{progress} / 6"));
        });
        let mut tool = None;
        let pool = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = th.sp.xs;
            for player in PlayerId::ALL {
                if !tokens.iter().any(|t| t.owner == player) {
                    continue;
                }
                ui.vertical(|ui| {
                    ui.set_width(width.min(3. * TILE_W + 2. * th.sp.xs));
                    let name = names.get(player);
                    ui.add(
                        egui::Label::new(
                            RichText::new(name)
                                .font(th.small_strong())
                                .color(th.player(player.index() + 1)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(name);
                    ui.horizontal_wrapped(|ui| {
                        for token in tokens.iter().filter(|t| t.owner == player) {
                            let Some(def) = lookup(&token.xws) else {
                                continue;
                            };
                            let placed = token.pose.map(|_| token.flipped());
                            let enabled = placed.is_none() && placing == Some(me);
                            if tile(ui, def, false, enabled, placed) {
                                tool = Grab::new(st, token).map(Tool::Obstacle);
                            }
                        }
                    });
                });
            }
        };
        if touch && width < full {
            ui.vertical(pool);
        } else {
            ui.horizontal(pool);
        }
        ui.add_space(th.sp.xs);
        if !st.obstacles.ready() {
            ui.label(t::OBSTACLE_DISTANCE);
        }
        w::muted(
            ui,
            if touch {
                "Place the center in the teal area. Drag your last obstacle to adjust it before the next placement."
            } else {
                t::OBSTACLE_DRAG
            },
        );
        if progress == 0 && !self.live {
            ui.horizontal_wrapped(|ui| {
                if ui.add(button(Kind::Secondary, t::OBSTACLE_EDIT)).clicked() {
                    self.edit = true;
                }
                if !self.live && ui.add(button(Kind::Ghost, t::OBSTACLE_CLEAR)).clicked() {
                    out.push(GameCmd::Propose(Action::SelectObstacles {
                        xws: Vec::new(),
                    }));
                }
            });
        }
        if tool.is_some() {
            // `ui.close()` zwija wnętrze okna egui na stałe, także po Cancel.
            ui.close_kind(egui::UiKind::Window);
        }
        tool
    }
}

const TILE_W: f32 = 72.;

fn tile_columns(width: f32, gap: f32) -> usize {
    (((width + gap) / (TILE_W + gap)).floor() as usize).clamp(1, 6)
}

pub(super) fn covered(overlays: &Overlays) -> bool {
    overlays.menu
        || overlays.settings
        || overlays.help
        || overlays.watch
        || overlays.report
        || overlays.tutorial.is_open()
}

/// Jedna przewijana powierzchnia. Rozmiar wyznaczamy z aktualnej wysokości
/// ekranu, żeby egui nie zachowało wysokości krótszego widoku po powiększeniu.
pub(super) fn window(
    ctx: &egui::Context,
    open: &mut bool,
    gallery: bool,
    contents: impl FnOnce(&mut Ui),
) {
    let screen = ctx.content_rect();
    let id = egui::Id::new((
        "setup_obstacles",
        gallery,
        screen.height() < 645.,
        screen.width() < 540.,
    ));
    let touch = crate::mobile::touch_ui();
    let height = (screen.height() - if touch { 145. } else { 105. }).clamp(
        120.,
        if gallery {
            540.
        } else if touch {
            380.
        } else {
            306.
        },
    );
    let width = if touch {
        (screen.width() - 48.).clamp(TILE_W, 452.)
    } else {
        screen.width().min(494.)
    };
    let window = egui::Window::new(t::OBSTACLES)
        .id(id)
        .order(egui::Order::Foreground);
    let window = if touch {
        window.anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
    } else {
        window.default_pos(screen.center() - vec2(width, height) * 0.5)
    };
    window
        .open(open)
        .collapsible(false)
        .default_size(vec2(width, height))
        .resizable(!touch)
        .scroll([!touch, true])
        .show(ctx, contents);
    super::game_menu::raise(ctx, id);
}

/// Miniatury mają ten sam przelicznik mm na piksele. Wypełnienie składamy
/// z części wypukłych, bo cała przeszkoda może mieć głębokie wcięcia.
fn tile(
    ui: &mut Ui,
    def: &ObstacleDef,
    selected: bool,
    enabled: bool,
    placed_side: Option<bool>,
) -> bool {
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
    let hover = resp.hovered();
    let glow = anim::open_for(ui.ctx(), resp.id.with("glow"), hover, th.dur.fast);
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
        Stroke::new(1. + glow, if hover { th.col.accent } else { border }),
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
    let map = |p: &icewing_core::geometry::Vec2| {
        center + vec2(p.x as f32, -p.y as f32) * (0.45 + glow * 0.04)
    };
    let ink = if enabled { icon } else { th.col.text_faint };
    let mut mesh = egui::Mesh::default();
    let flipped = placed_side.unwrap_or(false);
    for part in def.shape_on(Pose::default(), flipped).parts() {
        let start = mesh.vertices.len() as u32;
        for point in part.points() {
            mesh.colored_vertex(map(point), ink.gamma_multiply(0.65));
        }
        for i in start + 2..mesh.vertices.len() as u32 {
            mesh.add_triangle(start, i - 1, i);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    let poly = def.outline_on(Pose::default(), flipped);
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
    let mut hint = format!("{} · {}", t::obstacle_kind(def.kind), def.xws);
    if let Some(side) = placed_side {
        hint.push_str(" · ");
        hint.push_str(t::obstacle_side(side));
    }
    let resp = resp.on_hover_text(hint);
    enabled
        && resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::Measure;
    use icewing_core::reducer::apply;

    #[test]
    fn obstacle_columns_fit_without_horizontal_scrolling() {
        for width in [72., 200., 224., 272., 302., 318., 452., 600.] {
            let columns = tile_columns(width, 4.) as f32;
            assert!(columns * TILE_W + (columns - 1.) * 4. <= width);
            assert!(columns == 6. || (columns + 1.) * TILE_W + columns * 4. > width);
        }
    }

    #[test]
    fn cancelling_placement_reopens_the_pool_with_six_clickable_tiles() {
        let mut st = GameState::new(GameId([4; 16]));
        let me = PlayerId::Host;
        for (player, set) in PlayerId::ALL.into_iter().zip(CATALOG.chunks(3)) {
            let xws = set.iter().map(|d| d.xws.to_owned()).collect();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        st.first_player = Some(me);
        let mut choices = Choices::default();
        choices.sync(&st, me, &ImportState::default(), false);
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut overlays = Overlays::default();
        Setup::Place.open(me, &mut overlays);
        let mut measure = Measure::default();
        let mut frame = |events, overlays: &mut Overlays, measure: &mut Measure| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1280., 720.),
                )),
                events,
                ..Default::default()
            };
            let mut out = Vec::new();
            let mut output = ctx.run_ui(input, |ui| {
                window(ui.ctx(), &mut overlays.obstacles, choices.editing(), |ui| {
                    if let Some(tool) =
                        choices.panel(ui, &st, me, &t::PlayerNames::default(), &mut out)
                    {
                        measure.tool = tool;
                    }
                });
            });
            output.textures_delta.clear();
            assert!(out.is_empty());
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    let egui::Shape::Text(text) = s.shape else {
                        return None;
                    };
                    let center = text.pos + text.galley.size() * 0.5;
                    (s.clip_rect.contains(center)
                        && st
                            .obstacles
                            .tokens
                            .iter()
                            .any(|t| t::obstacle_key(&t.xws) == text.galley.text()))
                    .then_some(center)
                })
                .collect::<Vec<_>>()
        };
        for index in [0, 5] {
            frame(vec![], &mut overlays, &mut measure);
            let tiles = frame(vec![], &mut overlays, &mut measure);
            assert_eq!(tiles.len(), 6);
            let pos = tiles[index];
            for pressed in [true, false] {
                frame(
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    &mut overlays,
                    &mut measure,
                );
            }
            assert!(matches!(measure.tool, Tool::Obstacle(_)));
            assert!(!overlays.obstacles);
            assert!(overlays.cancel_placement(&mut measure));
            assert_eq!(measure.tool, Tool::None);
            assert!(overlays.obstacles);
        }
    }

    #[test]
    fn gallery_keeps_all_tiles_visible_after_reopening_and_resizing() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut choices = Choices::default();
        let mut frame = |size, gallery| {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                window(ui.ctx(), &mut true, gallery, |ui| {
                    if gallery {
                        ui.set_width(6. * TILE_W + 5. * theme::of(ui).sp.xs);
                        choices.gallery(ui, &mut Vec::new());
                    } else {
                        ui.label(t::OBSTACLE_WAIT);
                    }
                });
            });
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter(|s| {
                    matches!(&s.shape, egui::Shape::Text(text)
                    if s.clip_rect.contains(text.pos + text.galley.size() * 0.5)
                        && CATALOG.iter().any(|d| t::obstacle_key(d.xws) == text.galley.text()))
                })
                .count()
        };
        for size in [vec2(1280., 720.), vec2(640., 390.), vec2(1024., 768.)] {
            frame(size, false);
            frame(size, true);
            let visible = frame(size, true);
            if size.y >= 720. {
                assert_eq!(visible, CATALOG.len(), "screen {size:?}");
            } else {
                assert!(visible >= 6, "screen {size:?}");
            }
        }
    }

    #[test]
    fn live_xws_submits_once_and_the_selection_is_final() {
        let mut st = GameState::new(GameId([7; 16]));
        let me = PlayerId::Host;
        let mut import = ImportState::default();
        let xws = ["coreasteroid0", "gascloud5", "pomdebris3"]
            .map(String::from)
            .to_vec();
        import.obstacles = Some((st.game_id, xws.clone()));
        let mut choices = Choices::default();
        assert_eq!(choices.sync(&st, me, &import, true), None);
        assert_eq!(Setup::step(&st, me, false), Setup::Import);
        assert_eq!(Setup::step(&st, me, true), Setup::WaitingForSquad);
        st.players[0].squad = Some(icewing_core::squad::SquadInfo {
            name: "Test".into(),
            faction: "rebelalliance".into(),
            points_set: "xwa".into(),
            points: 50,
        });
        let action = choices.sync(&st, me, &import, true).unwrap();
        assert_eq!(action, Action::SelectObstacles { xws });
        assert_eq!(choices.sync(&st, me, &import, true), None);
        apply(&mut st, me, &action).unwrap();
        assert_eq!(choices.sync(&st, me, &import, true), None);
        assert_eq!(Setup::step(&st, me, false), Setup::WaitingForSquad);
        assert_eq!(Setup::step(&st, me.opponent(), false), Setup::Import);
        st.players[1].squad = st.players[0].squad.clone();
        assert_eq!(Setup::step(&st, me, false), Setup::Waiting);
        apply(&mut st, me.opponent(), &action).unwrap();
        assert_eq!(Setup::step(&st, me, false), Setup::Mission);
        apply(
            &mut st,
            me,
            &Action::SetScenario {
                scenario: Scenario::Scramble,
            },
        )
        .unwrap();
        assert_eq!(Setup::step(&st, me, false), Setup::Roll);
        apply(&mut st, me, &Action::Undo).unwrap();
        assert_eq!(Setup::step(&st, me, false), Setup::Mission);
        assert!(icewing_core::rules::validate_live(&st, me, &Action::Undo).is_err());
        assert_eq!(choices.sync(&st, me, &import, true), None);
        assert!(!choices.edit);
        assert_eq!(Setup::step(&st, me, false), Setup::Mission);
    }

    #[test]
    fn live_setup_follows_turns_without_reopening_a_dismissed_gallery() {
        let [me, them] = PlayerId::ALL;
        let mut choices = Choices::default();
        let mut overlays = Overlays::default();
        choices.follow(Setup::WaitingForSquad, me, &mut overlays);
        assert!(!overlays.mission);
        choices.follow(Setup::Mission, me, &mut overlays);
        assert!(overlays.mission);
        choices.follow(Setup::Select, me, &mut overlays);
        assert!(!overlays.mission);
        assert!(overlays.obstacles);
        overlays.obstacles = false;
        choices.follow(Setup::Select, me, &mut overlays);
        assert!(!overlays.obstacles);
        for step in [
            Setup::Waiting,
            Setup::Roll,
            Setup::Objectives,
            Setup::Opponent,
        ] {
            choices.follow(step, me, &mut overlays);
            assert!(!overlays.obstacles);
        }
        overlays.settings = true;
        choices.follow(Setup::Place, me, &mut overlays);
        assert!(!overlays.obstacles);
        overlays.settings = false;
        overlays.watch = true;
        choices.follow(Setup::Place, me, &mut overlays);
        assert!(!overlays.obstacles);
        overlays.watch = false;
        overlays.report = true;
        choices.follow(Setup::Place, me, &mut overlays);
        assert!(!overlays.obstacles);
        overlays.report = false;
        choices.follow(Setup::Place, me, &mut overlays);
        assert!(overlays.obstacles);
        choices.follow(Setup::Finished, me, &mut overlays);
        assert!(!overlays.obstacles);
        choices.follow(Setup::Mission, them, &mut overlays);
        assert!(!overlays.mission);
    }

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
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert!(choices.draft.is_empty());
        st.players[0].squad = Some(icewing_core::squad::SquadInfo {
            name: "Test".into(),
            faction: "rebelalliance".into(),
            points_set: "xwa".into(),
            points: 50,
        });
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert_eq!(choices.draft, xws);
        assert!(st.obstacles.tokens.is_empty());
        choices.toggle("gascloud2");
        assert_eq!(choices.draft, xws);
        choices.toggle("gascloud5");
        choices.toggle("gascloud2");
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert_eq!(choices.draft[2], "gascloud2");
        apply(
            &mut st,
            me,
            &Action::SelectObstacles {
                xws: choices.draft.clone(),
            },
        )
        .unwrap();
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert!(!choices.edit);
        apply(&mut st, me, &Action::Undo).unwrap();
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert!(choices.edit);
        assert_eq!(choices.draft, xws);
        st.game_id = GameId([9; 16]);
        assert_eq!(choices.sync(&st, me, &import, false), None);
        assert!(choices.draft.is_empty());
    }
}
