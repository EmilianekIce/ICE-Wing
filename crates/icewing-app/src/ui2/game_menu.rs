//! Menu gry (D10, krok UI.6): przycisk menu w pasku albo `Esc` bez wybranego statku.
//! `Resume`, `Copy invite code`, `Import squad`, `Settings`, `Controls`, `Go offline`/`Leave
//! game`; przy `Advanced controls` także statki testowe i diagnostyka (seq, hash, dane, RTT).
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
use super::hotkeys::{self, UiCmd, UiCmds};
use super::layout::Layout;
use super::selection::Selected;
use super::theme::{self, Theme};
use super::widgets::{self as w, Kind, button};
use crate::camera::OrbitCamera;
use crate::coords::bevy_to_core_mm;
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox, GameSet};
use crate::measure::Measure;
use crate::pack::Pack;
use crate::profile::hex;
use crate::squad_ui::ImportState;
use crate::testships;
use crate::text as t;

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
            .init_resource::<super::start::StartUi>()
            .add_systems(
                Update,
                (
                    overlay_keys
                        .after(hotkeys::read_keys)
                        .before(hotkeys::apply_cmds),
                    super::start::note_start.before(GameSet),
                    super::help::first_game_help,
                ),
            )
            // Kolejność rysowania = kolejność warstw przy pierwszym pokazaniu: ekran startowy
            // i karty stanu pustego pod menu, okna nad menu, migawka hosta na samym końcu.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    super::start::start_screen,
                    super::start::join_card,
                    super::start::empty_state_cards,
                    game_menu,
                    super::import::import_window,
                    super::settings::settings_window,
                    super::help::help_window,
                    snapshot_modal,
                )
                    .chain()
                    .in_set(UiPanels),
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
    pub mission: bool,
    pub obstacles: bool,
    /// Rozwiń listę mat w ustawieniach w najbliższej klatce (krok `UiOpen("settings.mat")`).
    pub mat_list: bool,
    /// Ściąga sterowania.
    pub help: bool,
    /// Pytanie o wyjście z gry rozwinięte w menu.
    leave_confirm: bool,
    /// Czas egui, do którego widać "Copied" po skopiowaniu kodu zaproszenia.
    pub copied_until: f64,
}

impl Overlays {
    /// Otwiera nakładkę po nazwie (krok skryptu `UiOpen`): `menu`, `settings`,
    /// `settings.mat` (ustawienia z rozwiniętą listą mat), `controls`, `none` (zamyka
    /// wszystkie).
    pub fn open_named(&mut self, name: &str) -> Result<(), String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "menu" => self.menu = true,
            "mission" => {
                self.mission = true;
                self.obstacles = false;
            }
            "obstacles" => {
                self.obstacles = true;
                self.mission = false;
            }
            "settings" => self.settings = true,
            "settings.mat" => {
                self.settings = true;
                self.mat_list = true;
            }
            "controls" | "help" => self.help = true,
            "none" => {
                self.menu = false;
                self.mission = false;
                self.obstacles = false;
                self.settings = false;
                self.mat_list = false;
                self.help = false;
            }
            other => {
                return Err(format!(
                    "unknown window '{other}' (menu|mission|obstacles|settings|settings.mat|controls|none)"
                ));
            }
        }
        Ok(())
    }

    /// `Esc`: zamyka najwyższą nakładkę; zwraca, czy coś zamknął.
    fn close_top(&mut self, import: &mut ImportState) -> bool {
        if self.help {
            self.help = false;
        } else if self.settings {
            self.settings = false;
        } else if import.open {
            import.open = false;
        } else if self.obstacles {
            self.obstacles = false;
        } else if self.mission {
            self.mission = false;
        } else if self.menu {
            self.menu = false;
            self.leave_confirm = false;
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
    selected: Res<Selected>,
    measure: Res<Measure>,
    mut overlays: ResMut<Overlays>,
    mut import: ResMut<ImportState>,
) {
    let menu_allowed =
        game.session.is_some() && selected.ship().is_none() && !measure.captures_clicks();
    cmds.0.retain(|cmd| match cmd {
        UiCmd::Help => {
            overlays.help = !overlays.help;
            true
        }
        UiCmd::Cancel => !overlays.esc(&mut import, menu_allowed),
        _ => true,
    });
}

/// Wiersz menu: tekst z lewej, klawisz z prawej, podświetlenie przy najechaniu.
fn item(ui: &mut Ui, text: &str, key: Option<&str>, danger: bool) -> egui::Response {
    let th = theme::of(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ITEM_H), Sense::click());
    let hovered = resp.hovered();
    let ht = super::anim::open_for(ui.ctx(), resp.id.with("hover"), hovered, th.dur.fast);
    let fill = th.col.hover.gamma_multiply(ht);
    let p = ui.painter();
    p.rect_filled(rect, th.control_radius(), fill);
    let color = if danger {
        th.col.danger_hover
    } else if hovered {
        th.col.text
    } else {
        th.col.text_muted.lerp_to_gamma(th.col.text, 0.6)
    };
    p.text(
        pos2(rect.min.x + th.sp.sm, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        th.body_strong(),
        color,
    );
    if let Some(k) = key {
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
        return Ok(());
    };
    if !overlays.menu {
        overlays.leave_confirm = false;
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
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .show(&ctx, |ui| {
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.sm as i8))
                .show(ui, |ui| {
                    ui.set_width(MENU_W);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    // Kim jestem i stan połączenia (jedna linia, bez techniki).
                    ui.horizontal(|ui| {
                        ui.add_space(th.sp.sm);
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                        ui.painter()
                            .circle_filled(r.center(), 3.5, link_color(th, link));
                        let role = match me {
                            PlayerId::Host => t::HOST,
                            PlayerId::Guest => t::GUEST,
                        };
                        ui.label(
                            RichText::new(role)
                                .font(th.small_strong())
                                .color(th.player(me.index() + 1)),
                        );
                        let peer = game.peer_name.as_deref().unwrap_or(t::link(link));
                        ui.label(
                            RichText::new(peer)
                                .font(th.small())
                                .color(th.col.text_muted),
                        );
                    });
                    ui.add_space(th.sp.xs);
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
                        if item(ui, label, None, false).clicked() {
                            ui.ctx().copy_text(tk.clone());
                            overlays.copied_until = now + COPIED_SECS;
                        }
                    }
                    if st.player(me).squad.is_none() && pack.data().is_some() {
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
                    if item(ui, t::CONTROLS, Some("F1"), false).clicked() {
                        overlays.help = true;
                        overlays.menu = false;
                    }
                    ui.add_space(th.sp.xs);
                    w::divider_h(ui);
                    ui.add_space(th.sp.xs);
                    let online = !game.user_offline;
                    let label = if online { t::GO_OFFLINE } else { t::GO_ONLINE };
                    if item(ui, label, None, false).clicked() {
                        out.push(GameCmd::SetOnline(!online));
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
                        ui.horizontal(|ui| {
                            ui.add_space(th.sp.sm);
                            if ui.add(button(Kind::Danger, t::LEAVE).small()).clicked() {
                                out.push(GameCmd::Leave);
                                overlays.menu = false;
                            }
                            if ui.add(button(Kind::Ghost, t::CANCEL).small()).clicked() {
                                overlays.leave_confirm = false;
                            }
                        });
                    } else if item(ui, t::LEAVE, None, true).clicked() {
                        overlays.leave_confirm = true;
                    }
                    if settings.advanced {
                        advanced(ui, th, s, &game, &pack, &diagnostics, &cams, &mut out);
                    }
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

/// Część menu przy `Advanced controls`: statki testowe (przed własną eskadrą) i diagnostyka.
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
    if st.player(s.me()).squad.is_none() {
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
pub fn modal(id: Id, top: Option<f32>) -> egui::Modal {
    let th = theme::get();
    // Pierwsza klatka obszaru (przebieg mierzenia) ma za górną granicę `default_size`;
    // domyślne 400 px zamroziłoby przewijaną treść na tej wysokości. Duża wartość = ekran.
    let mut area = egui::Modal::default_area(id).default_size(vec2(1200.0, 4000.0));
    if let Some(y) = top {
        area = area.anchor(Align2::CENTER_TOP, vec2(0.0, y));
    }
    egui::Modal::new(id)
        .area(area)
        .frame(w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.lg as i8)))
        // Mieszanie w przestrzeni liniowej: 0,7 daje ok. połowę przyciemnienia na oko.
        .backdrop_color(th.col.app_bg.gamma_multiply(0.7))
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
        ui.set_width(380.0);
        ui.label(
            RichText::new(t::SNAPSHOT_TITLE)
                .font(th.heading())
                .color(th.col.text),
        );
        ui.add_space(th.sp.xs);
        ui.label(
            RichText::new(t::snapshot_body(seq, local))
                .font(th.body())
                .color(th.col.text_muted),
        );
        ui.add_space(th.sp.sm);
        ui.horizontal(|ui| {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn open_by_name() {
        let mut o = Overlays::default();
        o.open_named("Settings").unwrap();
        o.open_named("controls").unwrap();
        o.open_named("menu").unwrap();
        assert!(o.settings && o.help && o.menu);
        o.open_named("none").unwrap();
        assert!(!o.settings && !o.help && !o.menu);
        assert!(o.open_named("journal").is_err());
    }
}
