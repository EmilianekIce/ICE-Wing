//! Menu gry (D10, krok UI.6): przycisk menu w pasku albo `Esc` bez wybranego statku.
//! `Resume`, `Copy invite code`, `Import squad`, `Settings`, `Tutorial`, `Controls`, `Donate`, `Report a bug`, `Go offline`/`Leave
//! game`; przy `Diagnostics and network` także statki testowe i diagnostyka (seq, hash, dane, RTT).
//!
//! Tu jest też stan nakładek ([`Overlays`]: menu, ustawienia, ściąga), obsługa `Esc`/`F1`
//! dla nich i okno decyzji o migawce hosta (przeniesione z `hud.rs`), rysowane na końcu
//! i podnoszone na wierzch, żeby było nad każdą nakładką.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Id, Rect, RichText, Sense, Ui, pos2, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::state::PlayerId;
use icewing_net::{LinkState, Session};

use super::UiPanels;
use super::card_dock::CardsUi;
use super::hotkeys::{self, UiCmd, UiCmds};
use super::layout::Layout;
use super::selection::Selected;
use super::theme::{self, Theme};
use super::tutorial::Tutorial;
use super::widgets::{self as w, Kind, button};
use crate::camera::OrbitCamera;
use crate::coords::bevy_to_core_mm;
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox, GameSet, NetSettings};
use crate::measure::{Measure, Tool};
use crate::observer::Sharing;
use crate::pack::Pack;
use crate::profile::hex;
use crate::squad_ui::ImportState;
use crate::testships;
use crate::text as t;

mod report;
mod support;

/// Szerokość menu.
const MENU_W: f32 = 280.0;
/// Wysokość wiersza menu.
const ITEM_H: f32 = 30.0;
/// Jak długo po skopiowaniu kodu zaproszenia widać "Copied" (s).
pub const COPIED_SECS: f64 = 2.0;

pub struct GameMenuPlugin;

impl Plugin for GameMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Overlays>()
            .init_resource::<crate::observer::WindowFeed>()
            .init_resource::<Sharing>()
            .add_systems(Update, crate::observer::broadcast.after(GameSet))
            .add_systems(Update, crate::observer::publish.after(GameSet))
            .init_resource::<super::start::StartUi>()
            .add_systems(
                EguiPrimaryContextPass,
                super::tutorial::begin.before(UiPanels),
            )
            .add_systems(
                EguiPrimaryContextPass,
                super::tutorial::coach.after(UiPanels),
            )
            .add_systems(
                Update,
                (
                    overlay_keys
                        .after(hotkeys::read_keys)
                        .before(crate::measure::ToolInput)
                        .before(hotkeys::apply_cmds),
                    super::start::note_start.before(GameSet),
                    super::tutorial::switch_table.after(GameSet),
                ),
            )
            // Kolejność rysowania = kolejność warstw przy pierwszym pokazaniu: ekran startowy
            // i karty stanu pustego pod menu, okna nad menu, migawka hosta na samym końcu.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    super::start::start_screen,
                    super::start::empty_state_cards,
                    game_menu,
                    watch_window,
                    super::import::import_window,
                    super::settings::settings_window,
                    report::window,
                    super::help::help_window,
                    super::tutorial::window,
                )
                    .chain()
                    .in_set(UiPanels),
            )
            // Dołączenie i decyzja o zastąpieniu zapisu działają już przed
            // udostępnieniem paneli gry.
            .add_systems(
                EguiPrimaryContextPass,
                (super::start::join_card, support::window, snapshot_modal)
                    .chain()
                    .after(UiPanels),
            );
    }
}

/// Nakładki interfejsu otwarte w tej chwili (lokalne, nie wchodzą do gry).
#[derive(Resource, Debug, Default)]
pub struct Overlays {
    /// Menu gry.
    pub menu: bool,
    /// Prostokąt przycisku menu w pasku w tej klatce (klik w niego nie zamyka menu jako
    /// "obok").
    pub menu_button: Option<Rect>,
    pub settings: bool,
    /// Jednorazowy podgląd ze skryptu. Tryb skryptu wyłącza rzeczywistą aktualizację.
    #[cfg(feature = "self-update")]
    pub update_preview: Option<crate::app_update::Status>,
    pub watch: bool,
    pub(super) report: bool,
    pub(super) stats: bool,
    pub mission: bool,
    pub obstacles: bool,
    /// Rozwiń listę mat w ustawieniach w najbliższej klatce (krok `UiOpen("settings.mat")`).
    pub mat_list: bool,
    pub layout_page: bool,
    /// Ściąga sterowania.
    pub help: bool,
    pub(super) tutorial: Tutorial,
    /// Pytanie o wyjście z gry rozwinięte w menu.
    leave_confirm: bool,
    concede_confirm: bool,
    /// Czas egui, do którego widać "Copied" po skopiowaniu kodu zaproszenia.
    pub copied_until: f64,
}

/// Również narzędzia stołu i kamera czytają fizyczne klawisze poza tabelą skrótów.
pub(crate) fn table_input(overlays: Res<Overlays>, game: Res<Game>) -> bool {
    !overlays.tutorial.is_open() && !game.choosing_support()
}

impl Overlays {
    /// Otwiera nakładkę po nazwie (krok skryptu `UiOpen`): `menu`, `report`, `stats`, `settings`,
    /// `settings.mat` (ustawienia z rozwiniętą listą mat), `controls`, `tutorial`, `none` (zamyka
    /// wszystkie).
    pub fn open_named(&mut self, name: &str) -> Result<(), String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "menu" => self.menu = true,
            "watch" => self.watch = true,
            "report" => self.report = true,
            "stats" => self.stats = true,
            "mission" => {
                self.mission = true;
                self.obstacles = false;
            }
            "obstacles" => {
                self.obstacles = true;
                self.mission = false;
            }
            "settings" => self.settings = true,
            #[cfg(feature = "self-update")]
            "update.downloading" => {
                self.update_preview = Some(crate::app_update::Status::Downloading {
                    version: "1.0.0".into(),
                    percent: 62,
                });
            }
            #[cfg(feature = "self-update")]
            "update.installed" => {
                self.update_preview = Some(crate::app_update::Status::Installed("1.0.0".into()));
            }
            "settings.layout" => {
                self.settings = true;
                self.layout_page = true;
            }
            "settings.mat" => {
                self.settings = true;
                self.mat_list = true;
            }
            "controls" | "help" => self.help = true,
            "tutorial" => self.tutorial = Tutorial::Start,
            "none" => {
                self.menu = false;
                self.watch = false;
                self.report = false;
                self.stats = false;
                self.mission = false;
                self.obstacles = false;
                self.settings = false;
                self.mat_list = false;
                self.layout_page = false;
                self.help = false;
                self.tutorial = Tutorial::Closed;
            }
            other => {
                return Err(format!(
                    "unknown window '{other}' (menu|watch|report|stats|mission|obstacles|settings|settings.layout|settings.mat|controls|tutorial|none)"
                ));
            }
        }
        Ok(())
    }

    /// Cancel i Esc odkładają żeton do puli. Przeciąganie żetonu już leżącego
    /// na stole i ustawianie boi nie zaczynają się w oknie przeszkód.
    pub(super) fn cancel_placement(&mut self, measure: &mut Measure) -> bool {
        if measure.templates.cancel() {
            return true;
        }
        match measure.tool {
            Tool::Obstacle(grab) if !grab.dragging() => {
                self.mission = false;
                self.obstacles = true;
            }
            Tool::Obstacle(_) | Tool::Buoy { .. } => {}
            _ if crate::mobile::touch_ui() && measure.captures_clicks() => {}
            _ => return false,
        }
        measure.tool = Tool::None;
        true
    }

    /// `Esc`: zamyka najwyższą nakładkę; zwraca, czy coś zamknął.
    fn close_top(&mut self, import: &mut ImportState) -> bool {
        if self.stats {
            self.stats = false;
        } else if self.help {
            self.help = false;
        } else if self.report {
            self.report = false;
        } else if self.watch {
            self.watch = false;
        } else if self.settings {
            self.settings = false;
            self.layout_page = false;
            self.mat_list = false;
        } else if import.open {
            import.open = false;
        } else if self.obstacles {
            self.obstacles = false;
        } else if self.mission {
            self.mission = false;
        } else if self.menu {
            self.menu = false;
            self.leave_confirm = false;
            self.concede_confirm = false;
        } else {
            return false;
        }
        true
    }

    /// Jedno `Esc` w warstwie nakładek: zamyka najwyższą nakładkę albo, gdy żadnej nie ma
    /// i `menu_allowed` (bez wybranego statku i bez narzędzia miarki), otwiera menu gry.
    /// `true` = wciśnięcie zużyte (nie idzie dalej do konsoli statku); `false` = konsola
    /// rozbraja cel, podgląd i szczegóły, potem zdejmuje wybór statku.
    fn esc(&mut self, import: &mut ImportState, menu_allowed: bool) -> bool {
        if self.close_top(import) {
            return true;
        }
        if menu_allowed {
            self.menu = true;
            return true;
        }
        false
    }
}

/// `Esc` i `F1` z tabeli klawiszy: zamknięcie nakładki, menu gry bez wybranego statku, ściąga.
/// `Esc` zużyte tutaj ([`Overlays::esc`]) znika z poleceń, żeby jedno wciśnięcie nie zamknęło
/// nakładki i jednocześnie nie rozbroiło konsoli albo nie zdjęło wyboru statku. Pozostałe `Esc`
/// obsługuje konsola statku (przez `hotkeys::apply_cmds`): najpierw cel, podgląd i szczegóły,
/// potem wybór statku; menu otwiera dopiero następne `Esc`, już bez wyboru.
pub fn overlay_keys(
    mut cmds: ResMut<UiCmds>,
    game: Res<Game>,
    mut cards: ResMut<CardsUi>,
    selected: Res<Selected>,
    mut measure: ResMut<Measure>,
    mut overlays: ResMut<Overlays>,
    mut import: ResMut<ImportState>,
) {
    // Nawigacja należy do okna egui. Enter i Ctrl+Z nie mogą trafić do rozgrywki.
    if overlays.tutorial.is_open() || game.choosing_support() {
        cmds.0.clear();
        return;
    }
    let menu_allowed =
        game.session.is_some() && selected.ship().is_none() && !measure.captures_clicks();
    cmds.0.retain(|cmd| match cmd {
        UiCmd::Help => {
            overlays.help = !overlays.help;
            true
        }
        UiCmd::Cancel if !overlays.stats && cards.pinned_lost.take().is_some() => false,
        UiCmd::Cancel => {
            !overlays.esc(&mut import, menu_allowed) && !overlays.cancel_placement(&mut measure)
        }
        UiCmd::SoloNext => {
            !overlays.report
                && !overlays.menu
                && !overlays.settings
                && !overlays.help
                && !overlays.watch
                && !overlays.stats
                && !overlays.mission
                && !overlays.obstacles
                && cards.menu.is_none()
        }
        _ => !overlays.report,
    });
}

/// Wiersz menu: tekst z lewej, klawisz z prawej, podświetlenie przy najechaniu.
fn item(ui: &mut Ui, text: &str, key: Option<&str>, danger: bool) -> egui::Response {
    let th = theme::of(ui);
    let width = ui.available_width();
    let touch = crate::mobile::touch_ui();
    let height = if touch { 44. } else { ITEM_H };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let ht = super::anim::open_for(ui.ctx(), resp.id.with("hover"), hovered, th.dur.fast);
    let accent = if danger {
        th.col.danger_hover
    } else {
        th.col.accent
    };
    let fill = if danger {
        th.col.danger_soft
    } else {
        th.col.accent_soft
    }
    .gamma_multiply(ht);
    let p = ui.painter();
    p.rect_filled(rect, th.control_radius(), fill);
    if ht > 0. {
        p.rect_stroke(
            rect,
            th.control_radius(),
            egui::Stroke::new(1., accent.gamma_multiply(ht * 0.62)),
            egui::StrokeKind::Inside,
        );
        p.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 2., rect.center().y), vec2(3., 16. * ht)),
            2.,
            accent.gamma_multiply(ht),
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if danger {
        th.col.danger_hover
    } else if hovered {
        th.col.text
    } else {
        th.col.text_muted.lerp_to_gamma(th.col.text, 0.6)
    };
    p.text(
        pos2(rect.min.x + th.sp.sm + 3. * ht, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        th.body_strong(),
        color,
    );
    if let Some(k) = key.filter(|k| !touch || !matches!(*k, "Esc" | "F1")) {
        let g = p.layout_no_wrap(k.to_string(), th.small_strong(), th.col.text_faint);
        let size = vec2(g.size().x + 10.0, 18.0);
        let kr = Rect::from_min_size(
            pos2(
                rect.max.x - th.sp.sm - size.x,
                rect.center().y - size.y * 0.5,
            ),
            size,
        );
        p.rect(
            kr,
            th.r.small,
            th.col.sunken,
            egui::Stroke::new(1.0, th.col.border_strong),
            egui::StrokeKind::Inside,
        );
        p.galley(
            pos2(
                kr.center().x - g.size().x * 0.5,
                kr.center().y - g.size().y * 0.5,
            ),
            g,
            th.col.text_faint,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn link_color(th: &Theme, l: LinkState) -> egui::Color32 {
    match l {
        LinkState::Live => th.col.success,
        LinkState::Syncing | LinkState::AwaitingDecision | LinkState::AwaitingData => {
            th.col.warning
        }
        LinkState::Offline => th.col.danger,
        LinkState::Stopped => th.col.text_faint,
    }
}

/// Menu gry pod przyciskiem menu w pasku.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn game_menu(
    mut contexts: EguiContexts,
    game: Res<Game>,
    net: Res<NetSettings>,
    mut sharing: ResMut<Sharing>,
    layout: Res<Layout>,
    mut overlays: ResMut<Overlays>,
    mut inbox: ResMut<GameInbox>,
    diagnostics: Res<DiagnosticsStore>,
    cams: Query<&OrbitCamera>,
    pack: Res<Pack>,
    mut import: ResMut<ImportState>,
    settings: Res<AppSettings>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        overlays.menu = false;
        overlays.leave_confirm = false;
        overlays.concede_confirm = false;
        return Ok(());
    };
    if !overlays.menu {
        overlays.leave_confirm = false;
        overlays.concede_confirm = false;
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let st = s.state();
    let me = s.me();
    let link = s.link_state();
    let now = ctx.input(|i| i.time);
    let mut out = Vec::new();
    let pos = pos2(
        layout.top_bar.min.x + th.sp.sm,
        layout.top_bar.max.y + th.sp.xs,
    );
    let shown = egui::Area::new(Id::new("ui2_game_menu"))
        .default_pos(pos).movable(true)
        .order(egui::Order::Foreground)
        .show(&ctx, |ui| {
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.sm as i8))
                .show(ui, |ui| {
                    let touch = crate::mobile::touch_ui();
                    let width = if touch { 340. } else { MENU_W };
                    ui.set_width(width.min((ctx.content_rect().width() - 4. * th.sp.sm).max(130.)));
                    let bottom = if touch { 48. } else { 0. };
                    let height = (ctx.content_rect().bottom() - pos.y - 3. * th.sp.sm - bottom).max(58.);
                    egui::ScrollArea::vertical()
                        .id_salt("game-menu-items")
                        .max_height(height)
                        .min_scrolled_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            // Kim jestem i stan połączenia (jedna linia, bez techniki).
                            ui.horizontal(|ui| {
                                ui.add_space(th.sp.sm);
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(r.center(), 3.5, link_color(th, link));
                                let name = game.names.get(me);
                                let role = if me == PlayerId::Host {
                                    t::HOST
                                } else {
                                    t::GUEST
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{role} · {name}"))
                                            .font(th.small_strong())
                                            .color(th.player(me.index() + 1)),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(name);
                            });
                            ui.add_space(th.sp.xs);
                            support::review(ui,&game);
                            if item(ui, t::RESUME, Some("Esc"), false).clicked() {
                                overlays.menu = false;
                            }
                            if me == PlayerId::Host
                                && let Some(tk) = &game.ticket
                            {
                                let label = if now < overlays.copied_until {
                                    t::INVITE_COPIED
                                } else {
                                    t::COPY_INVITE
                                };
                                if item(ui, label, None, false).clicked() && w::copy_text(ui, tk) {
                                    overlays.copied_until = now + COPIED_SECS;
                                }
                            }
                            if game.solo.is_none()
                                && item(
                                    ui,
                                    "Share observer link",
                                    sharing.link().map(|_| "Live"),
                                    false,
                                )
                                .clicked()
                            {
                                sharing.start(&game, &net.relay);
                                overlays.watch = true;
                                overlays.menu = false;
                            }
                            if s.campaign().is_none() && st.player(me).squad.is_none()
                                && s.pending_squad().is_none()
                                && pack.data().is_some()
                            {
                                let r = item(ui, t::IMPORT_SQUAD, None, false);
                                if r.clicked() {
                                    import.open = true;
                                    overlays.menu = false;
                                }
                            }
                            if item(ui, t::SETTINGS, None, false).clicked() {
                                overlays.settings = true;
                                overlays.menu = false;
                            }
                            let tutorial = if game.practice {
                                item(ui, "Restart tutorial", None, false)
                            } else {
                                item(ui, t::TUTORIAL, Some("New window"), false)
                                    .on_hover_text("Practice at a separate table. This game and its clock keep running.")
                            };
                            if tutorial.clicked() {
                                overlays.tutorial = Tutorial::Start;
                                overlays.menu = false;
                            }
                            if item(ui, t::CONTROLS, Some("F1"), false).clicked() {
                                overlays.help = true;
                                overlays.menu = false;
                            }
                            if w::donate_link(item(ui, t::DONATE, Some("Ko-fi"), false)) {
                                overlays.menu = false;
                            }
                            if game.practice {
                                if item(ui, "Exit tutorial", None, true).clicked() {
                                    overlays.tutorial = Tutorial::Exit;
                                    overlays.menu = false;
                                }
                                return;
                            }
                            if item(ui, report::TITLE, None, false).clicked() {
                                report::open(&mut overlays);
                                overlays.menu = false;
                            }
                            ui.add_space(th.sp.xs);
                            w::divider_h(ui);
                            ui.add_space(th.sp.xs);
                            let online = !game.user_offline;
                            let label = if online { t::GO_OFFLINE } else { t::GO_ONLINE };
                            if game.solo.is_none() && item(ui, label, None, false).clicked() {
                                out.push(GameCmd::SetOnline(!online));
                            }
                            if st.squads_ready() && !st.mission.finished() && s.manual().is_none()
                                && !overlays.leave_confirm {
                                if overlays.concede_confirm {
                                    ui.label(format!("Concede to {}? This ends the game and cannot be undone.", game.names.get(me.opponent())));
                                    let ready = s.is_live() && st.rolls.is_empty() && s.pending_proposals() == 0 && !s.manual_pending();
                                    if !ready {
                                        w::muted(ui, "Waiting for connection or pending actions.");
                                    }
                                    let row = ui.horizontal_wrapped(|ui| {
                                        if ui.add_enabled(ready, button(Kind::Danger, "Confirm surrender").small()).clicked() {
                                            out.push(GameCmd::Propose(icewing_core::Action::Concede));
                                            overlays.menu = false;
                                            overlays.concede_confirm = false;
                                        }
                                        if ui.add(button(Kind::Ghost, t::CANCEL).small()).clicked() {
                                            overlays.concede_confirm = false;
                                        }
                                    });
                                    if ui.data_mut(|d| d.remove_temp::<bool>(Id::new("reveal_concede"))) == Some(true) {
                                        row.response.scroll_to_me(Some(egui::Align::BOTTOM));
                                    }
                                    return;
                                }
                                if item(ui, "Surrender", None, true).clicked() {
                                    overlays.concede_confirm = true;
                                    ui.data_mut(|d| d.insert_temp(Id::new("reveal_concede"), true));
                                }
                            }
                            if overlays.leave_confirm {
                                ui.add_space(th.sp.xs);
                                ui.horizontal_wrapped(|ui| {
                                    ui.add_space(th.sp.sm);
                                    ui.label(
                                        RichText::new(t::LEAVE_CONFIRM)
                                            .font(th.small())
                                            .color(th.col.text_muted),
                                    );
                                });
                                let row = ui.horizontal(|ui| {
                                    ui.add_space(th.sp.sm);
                                    if ui.add(button(Kind::Danger, t::LEAVE).small()).clicked() {
                                        out.push(GameCmd::Leave);
                                        overlays.menu = false;
                                    }
                                    if ui.add(button(Kind::Ghost, t::CANCEL).small()).clicked() {
                                        overlays.leave_confirm = false;
                                    }
                                });
                                if touch && ui.data_mut(|d| d.remove_temp::<bool>(Id::new("reveal_leave"))) == Some(true) {
                                    row.response.scroll_to_me(Some(egui::Align::BOTTOM));
                                }
                            } else if item(ui, t::LEAVE, None, true).clicked() {
                                overlays.leave_confirm = true;
                                if touch {
                                    ui.data_mut(|d| d.insert_temp(Id::new("reveal_leave"), true));
                                }
                            }
                            if settings.advanced {
                                advanced(ui, th, s, &game, &pack, &diagnostics, &cams, &mut out);
                            }
                        });
                });
        });
    // Klik obok menu (poza przyciskiem menu) zamyka menu.
    let clicked_elsewhere = shown.response.clicked_elsewhere()
        && !ctx
            .pointer_interact_pos()
            .is_some_and(|p| overlays.menu_button.is_some_and(|r| r.contains(p)));
    if clicked_elsewhere {
        overlays.menu = false;
    }
    inbox.0.extend(out);
    Ok(())
}

/// Część menu przy `Diagnostics and network`: statki testowe (przed własną eskadrą) i diagnostyka.
#[allow(clippy::too_many_arguments)]
fn advanced(
    ui: &mut Ui,
    th: &Theme,
    s: &Session,
    game: &Game,
    pack: &Pack,
    diagnostics: &DiagnosticsStore,
    cams: &Query<&OrbitCamera>,
    out: &mut Vec<GameCmd>,
) {
    let st = s.state();
    ui.add_space(th.sp.xs);
    w::divider_h(ui);
    ui.add_space(th.sp.xs);
    ui.spacing_mut().item_spacing.y = th.sp.xs;
    if pack.data().is_none() && !s.is_live_game() && st.player(s.me()).squad.is_none() {
        w::section(
            ui,
            Id::new("ui2_menu_test"),
            t::ADD_TEST_SHIP,
            false,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (i, ship) in testships::CATALOG.iter().enumerate() {
                        if ui.add(button(Kind::Ghost, ship.name).small()).clicked() {
                            out.push(GameCmd::PlaceTestShip(i));
                        }
                    }
                });
            },
        );
    }
    w::section(ui, Id::new("ui2_menu_diag"), t::DIAGNOSTICS, false, |ui| {
        diagnostics_body(ui, s, game, pack, diagnostics, cams);
    });
}

/// Diagnostyka: `seq`, skrót stanu, klatki, wersja danych, RTT, kamera.
fn diagnostics_body(
    ui: &mut Ui,
    s: &Session,
    game: &Game,
    pack: &Pack,
    diagnostics: &DiagnosticsStore,
    cams: &Query<&OrbitCamera>,
) {
    let st = s.state();
    let hash = game.hash().map(|h| hex(&h)).unwrap_or_default();
    ui.monospace(format!(
        "seq {}  hash {}",
        st.seq,
        &hash[..hash.len().min(16)]
    ))
    .on_hover_text(&hash);
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .map_or("-".into(), |f| format!("{f:.0}"));
    w::muted(
        ui,
        &format!(
            "game {}  pending {}  FPS {fps}  {}",
            hex(&st.game_id.0[..4]),
            s.pending_proposals(),
            t::rtt_line(s.rtt().map(|d| d.as_millis()))
        ),
    );
    let data = hex(&s.data_version().data_hash);
    let origin = match (&pack.active.info, pack.data()) {
        (Some(i), _) => t::origin_short(i.origin),
        (None, Some(_)) => "pack",
        (None, None) => "none",
    };
    ui.monospace(format!("data {} ({origin})", &data[..16]))
        .on_hover_text(&data);
    if let Some(n) = &game.net_note {
        w::muted(ui, n);
    }
    if let Ok(cam) = cams.single() {
        let f = bevy_to_core_mm(cam.focus);
        w::muted(
            ui,
            &format!(
                "camera {:.0}° / {:.0}° / {:.0} mm at ({:.0}, {:.0})",
                cam.heading.to_degrees(),
                cam.pitch.to_degrees(),
                cam.distance,
                f.x,
                f.y
            ),
        );
    }
}

/// Okno modalne w stylu motywu (ustawienia, ściąga, import, migawka): przyciemniony stół,
/// rama panelu; `top` = stała odległość od góry ekranu (wysokie okna: przewijana treść ma
/// wtedy stałą wysokość), inaczej środek ekranu.
pub struct Dialog {
    id: Id,
    top: Option<f32>,
}

pub fn modal(id: Id, top: Option<f32>) -> Dialog {
    Dialog { id, top }
}

impl Dialog {
    pub fn show<T>(
        self,
        ctx: &egui::Context,
        content: impl FnOnce(&mut egui::Ui) -> T,
    ) -> egui::ModalResponse<T> {
        let Self { id, top } = self;
        let th = theme::get();
        let touch = crate::mobile::touch_ui();
        let key = id.with("dialog_geometry");
        let (mut offset, mut size) = ctx
            .data(|d| d.get_temp::<(egui::Vec2, Option<egui::Vec2>)>(key))
            .unwrap_or_default();
        let screen = ctx.content_rect();
        let margin = th.sp.lg;
        let bounds = (screen.size() - egui::Vec2::splat(2. * margin + 8.)).max(vec2(1., 1.));
        let (align, origin) = top.map_or((Align2::CENTER_CENTER, egui::Vec2::ZERO), |y| {
            (Align2::CENTER_TOP, vec2(0., y))
        });
        let area = egui::Modal::default_area(id)
            .default_size(vec2(1200., 4000.))
            .anchor(align, origin + offset);
        let response = egui::Modal::new(id)
            .area(area)
            .frame(w::panel_frame(th).inner_margin(egui::Margin::same(margin as i8)))
            .backdrop_color(th.col.app_bg.gamma_multiply(0.7))
            .show(ctx, |ui| {
                if touch {
                    return content(ui);
                }
                let result = if let Some(s) = size {
                    let s = s.min(bounds);
                    ui.set_min_size(s);
                    ui.set_max_size(s);
                    egui::ScrollArea::both()
                        .id_salt("dialog_scroll")
                        .auto_shrink([false, false])
                        .show(ui, content)
                        .inner
                } else {
                    content(ui)
                };
                let rect = ui.min_rect();
                let bar = egui::Rect::from_center_size(
                    rect.center_top() - vec2(0., margin * 0.5),
                    vec2(rect.width(), margin),
                );
                let drag = ui
                    .interact(bar, id.with("move"), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::Move);
                ui.painter().line_segment(
                    [bar.center() - vec2(22., 0.), bar.center() + vec2(22., 0.)],
                    egui::Stroke::new(3., th.col.border_strong),
                );
                let grip = egui::Rect::from_min_size(rect.max, egui::Vec2::splat(margin));
                let resize = ui
                    .interact(grip, id.with("resize"), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
                ui.painter().line_segment(
                    [grip.left_bottom(), grip.right_top()],
                    egui::Stroke::new(2., th.col.border_strong),
                );
                // The modal's full-screen backdrop can own the egui drag.
                // Keep the grab on the original handle while the pointer moves.
                let grab_key = id.with("dialog_grab");
                let (pressed, down, pointer) = ui.input(|i| {
                    (
                        i.pointer.primary_pressed(),
                        i.pointer.primary_down(),
                        i.pointer.interact_pos(),
                    )
                });
                let mut grab = ui.data(|d| d.get_temp::<(bool, egui::Pos2)>(grab_key));
                if !down || pressed {
                    grab = None;
                }
                if pressed
                    && let Some(p) = pointer
                    && (bar.contains(p) || grip.contains(p))
                    && ui.memory(|m| m.top_modal_layer() == Some(ui.layer_id()))
                {
                    grab = Some((grip.contains(p), p));
                }
                let movement = grab.zip(pointer).map(|((corner, prev), p)| {
                    grab = Some((corner, p));
                    (corner, p - prev)
                });
                ui.data_mut(|d| {
                    if let Some(g) = grab {
                        d.insert_temp(grab_key, g);
                    } else {
                        d.remove::<(bool, egui::Pos2)>(grab_key);
                    }
                });
                if resize.double_clicked() || drag.double_clicked() {
                    offset = egui::Vec2::ZERO;
                    size = None;
                } else if let Some((true, delta)) = movement {
                    let next = (rect.size() + delta).max(vec2(260., 130.)).min(bounds);
                    let diff = next - rect.size();
                    offset += vec2(diff.x * 0.5, if top.is_some() { 0. } else { diff.y * 0.5 });
                    size = Some(next);
                } else if let Some((false, delta)) = movement {
                    let dest = (rect.min + delta).clamp(
                        screen.min + egui::Vec2::splat(margin),
                        (screen.max - rect.size() - egui::Vec2::splat(margin))
                            .max(screen.min + egui::Vec2::splat(margin)),
                    );
                    offset += dest - rect.min;
                }
                result
            });
        if !touch {
            ctx.data_mut(|d| d.insert_temp(key, (offset, size)));
        }
        response
    }
}

/// Okno modalne na wierzch (nad toasty, które pojawiają się później).
pub fn raise(ctx: &egui::Context, id: Id) {
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, id));
}

/// Gość: host ma inny stan gry; decyzja, czy przyjąć jego migawkę (z `hud.rs`). Zawsze nad
/// wszystkimi nakładkami.
pub fn snapshot_modal(
    mut contexts: EguiContexts,
    game: Res<Game>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    let (Some(seq), Some(s)) = (game.offer, game.session.as_ref()) else {
        return Ok(());
    };
    let local = s.state().seq;
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let id = Id::new("snapshot_offer");
    modal(id, None).show(&ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 48.).clamp(210., 380.));
        ui.label(
            RichText::new(t::SNAPSHOT_TITLE)
                .font(th.heading())
                .color(th.col.text),
        );
        ui.add_space(th.sp.xs);
        let body = RichText::new(t::snapshot_body(seq, local))
            .font(th.body())
            .color(th.col.text_muted);
        if crate::mobile::touch_ui() {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 164.).max(60.))
                .show(ui, |ui| ui.label(body));
        } else {
            ui.label(body);
        }
        crate::manual::offered_history(ui, s, &game);
        ui.add_space(th.sp.sm);
        ui.horizontal_wrapped(|ui| {
            if ui.add(button(Kind::Primary, t::ACCEPT)).clicked() {
                inbox.0.push(GameCmd::AcceptSnapshot);
            }
            if ui.add(button(Kind::Secondary, t::DECLINE)).clicked() {
                inbox.0.push(GameCmd::DeclineSnapshot);
            }
        });
    });
    raise(&ctx, id);
    Ok(())
}

fn watch_window(
    mut contexts: EguiContexts,
    game: Res<Game>,
    net: Res<NetSettings>,
    mut overlays: ResMut<Overlays>,
    mut sharing: ResMut<Sharing>,
    mut copied_until: Local<f64>,
) -> Result {
    if game.session.is_none() || game.solo.is_some() || !overlays.watch {
        *copied_until = 0.;
        overlays.watch = false;
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let id = Id::new("obs_window");
    let mut close = false;
    let response = modal(id, None).show(&ctx, |ui| {
        let touch = crate::mobile::touch_ui();
        let margin = if touch { 48. } else { 64. };
        ui.set_width((ctx.content_rect().width() - margin).clamp(210., 446.));
        ui.spacing_mut().item_spacing.y = th.sp.sm;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Share observer link").font(th.heading()).color(th.col.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, w::Glyph::Close, t::CLOSE).clicked();
            });
        });
        let reserve = if touch { 98. } else { 135. };
        let height = (ctx.content_rect().height() - reserve).max(90.);
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.label("Anyone with the link can watch live in a browser without taking a player seat.");
                w::muted(ui, "Viewers can’t see hidden dials, private choices or chat. They can’t rewind or save the match.");
                w::divider_h(ui);
                if let Some(mut link) = sharing.link() {
                    ui.add(egui::TextEdit::singleline(&mut link).interactive(!touch)
                        .font(th.small()).desired_width(f32::INFINITY).margin(vec2(8., 6.)));
                    let now = ui.input(|i| i.time);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(button(Kind::Primary, "Copy observer link")).clicked()
                            && w::copy_text(ui, link)
                        {
                            *copied_until = now + COPIED_SECS;
                        }
                        if now < *copied_until {
                            ui.colored_label(th.col.success, "Copied");
                        }
                    });
                    w::muted(ui, "Closing this panel keeps your link active. Going offline or leaving the game ends it.");
                } else if sharing.active() {
                    ui.horizontal(|ui| {
                        crate::ui2::widgets::busy(ui);
                        ui.label("Creating a live link…");
                    });
                } else if let Some(error) = sharing.error {
                    ui.colored_label(th.col.warning, error);
                }
                ui.horizontal_wrapped(|ui| {
                    if sharing.active() {
                        let label = if sharing.link().is_some() { "Stop sharing" } else { "Cancel" };
                        if ui.add(button(Kind::Danger, label)).clicked() {
                            sharing.stop();
                            close = true;
                        }
                    } else if matches!(net.relay, icewing_net::RelayChoice::Default)
                        && !game.user_offline
                        && ui.add(button(Kind::Primary, "Create link")).clicked()
                    {
                        sharing.start(&game, &net.relay);
                    }
                    if ui.add(button(Kind::Secondary, t::CLOSE)).clicked() {
                        close = true;
                    }
                });
            });
    });
    raise(&ctx, id);
    if close || response.backdrop_response.clicked() {
        overlays.watch = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_can_be_dragged_and_resized() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let frame = |events| {
            let mut rect = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(1280., 720.),
                    )),
                    events,
                    ..default()
                },
                |ui| {
                    rect = modal(Id::new("drag_dialog"), None)
                        .show(ui.ctx(), |ui| {
                            ui.set_min_size(vec2(320., 200.));
                        })
                        .response
                        .rect
                        .shrink(theme::get().sp.lg + 1.);
                },
            );
            output.textures_delta.clear();
            rect
        };
        frame(vec![]);
        let start = frame(vec![]);
        let drag = |pos: egui::Pos2, delta: egui::Vec2| {
            let click = |pos, pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), click(pos, true)]);
            frame(vec![egui::Event::PointerMoved(pos + delta)]);
            frame(vec![click(pos + delta, false)]);
            frame(vec![])
        };
        let moved = drag(start.center_top() - vec2(0., 6.), vec2(50., 25.));
        assert!(moved.left() > start.left() + 40., "{start:?} -> {moved:?}");
        let sized = drag(moved.max + vec2(5., 5.), vec2(70., 40.));
        assert!(
            sized.width() > moved.width() + 50.,
            "{moved:?} -> {sized:?}"
        );
    }

    #[test]
    fn esc_closes_the_top_overlay_first() {
        let mut o = Overlays {
            menu: true,
            settings: true,
            help: true,
            ..Overlays::default()
        };
        let mut import = ImportState::default();
        import.open = true;
        assert!(o.close_top(&mut import) && !o.help && o.settings);
        assert!(o.close_top(&mut import) && !o.settings && import.open);
        assert!(o.close_top(&mut import) && !import.open && o.menu);
        assert!(o.close_top(&mut import) && !o.menu);
        assert!(!o.close_top(&mut import));
    }

    /// Jedno `Esc` = jedna warstwa: nakładka, potem (z wybranym statkiem) konsola, a menu
    /// dopiero bez wyboru; wciśnięcie zużyte przez nakładkę nie idzie do konsoli.
    #[test]
    fn esc_is_handled_once_per_press() {
        let mut o = Overlays {
            help: true,
            ..Overlays::default()
        };
        let mut import = ImportState::default();
        // Wybrany statek: Esc zamyka ściągę i na tym koniec.
        assert!(o.esc(&mut import, false));
        assert!(!o.help && !o.menu);
        // Dalej z wyborem: Esc idzie do konsoli, menu się nie otwiera.
        assert!(!o.esc(&mut import, false));
        assert!(!o.menu);
        // Bez wyboru: menu, a następne Esc je zamyka.
        assert!(o.esc(&mut import, true));
        assert!(o.menu);
        assert!(o.esc(&mut import, true));
        assert!(!o.menu);
    }

    #[test]
    fn only_the_prompt_captures_table_commands() {
        let mut app = App::new();
        let overlays = Overlays {
            tutorial: Tutorial::Welcome,
            ..default()
        };
        app.insert_resource(overlays)
            .init_resource::<CardsUi>()
            .init_resource::<Game>()
            .init_resource::<Measure>()
            .init_resource::<Selected>()
            .init_resource::<ImportState>()
            .insert_resource(UiCmds(vec![
                UiCmd::Primary,
                UiCmd::Undo,
                UiCmd::NextPhase,
                UiCmd::Help,
            ]))
            .add_systems(Update, overlay_keys);
        app.update();
        assert!(app.world().resource::<UiCmds>().0.is_empty());
        let mut overlays = app.world_mut().resource_mut::<Overlays>();
        assert!(overlays.tutorial.is_open() && !overlays.help);
        overlays.open_named("none").unwrap();
        assert!(!overlays.tutorial.is_open());
        app.world_mut().resource_mut::<Game>().practice = true;
        app.world_mut()
            .resource_mut::<UiCmds>()
            .0
            .push(UiCmd::Primary);
        app.update();
        assert_eq!(app.world().resource::<UiCmds>().0, [UiCmd::Primary]);
        app.world_mut().resource_mut::<CardsUi>().pinned_lost = Some((Default::default(), 7));
        app.world_mut().resource_mut::<UiCmds>().0 = vec![UiCmd::Cancel];
        app.update();
        assert!(app.world().resource::<CardsUi>().pinned_lost.is_none());
        assert!(app.world().resource::<UiCmds>().0.is_empty());
        assert!(!app.world().resource::<Overlays>().menu);
    }

    #[test]
    fn solo_next_cannot_advance_the_bot_behind_an_overlay() {
        let mut app = App::new();
        app.init_resource::<Overlays>()
            .init_resource::<CardsUi>()
            .init_resource::<Game>()
            .init_resource::<Measure>()
            .init_resource::<Selected>()
            .init_resource::<ImportState>()
            .init_resource::<UiCmds>()
            .add_systems(Update, overlay_keys);
        for name in [
            "menu",
            "settings",
            "controls",
            "tutorial",
            "report",
            "watch",
            "stats",
            "mission",
            "obstacles",
            "none",
        ] {
            let mut overlays = app.world_mut().resource_mut::<Overlays>();
            overlays.open_named("none").unwrap();
            overlays.open_named(name).unwrap();
            app.world_mut().resource_mut::<UiCmds>().0 = vec![UiCmd::SoloNext];
            app.update();
            assert_eq!(
                app.world().resource::<UiCmds>().0.is_empty(),
                name != "none",
                "{name}"
            );
        }
    }

    #[test]
    fn open_by_name() {
        let mut o = Overlays::default();
        o.open_named("stats").unwrap();
        assert!(o.stats);
        assert!(o.esc(&mut ImportState::default(), true));
        assert!(!o.stats && !o.menu);
        o.open_named("report").unwrap();
        assert!(o.report);
        assert!(o.esc(&mut ImportState::default(), true));
        assert!(!o.report && !o.menu);
        o.open_named("report").unwrap();
        o.open_named("Settings").unwrap();
        o.open_named("controls").unwrap();
        o.open_named("menu").unwrap();
        assert!(o.settings && o.help && o.menu);
        o.open_named("none").unwrap();
        assert!(!o.settings && !o.help && !o.menu && !o.report);
        assert!(o.open_named("journal").is_err());
    }
}
