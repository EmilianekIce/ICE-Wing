//! Ekran startowy i dołączanie (D10, krok UI.6).
//!
//! - Ekran startowy: pole `Your name` (zapamiętane w `settings.ron`), duże `Host a game`
//!   i `Join a game` (pole na kod zaproszenia + `Paste`; `Join` aktywny, gdy pole niepuste),
//!   pod spodem `Continue` z ostatnimi zapisami (tylko gdy są). Koło zębate w rogu = ustawienia.
//!   Żadnych wersji danych ani diagnostyki; sieć lokalna tylko przy `Diagnostics and network`.
//! - Bez paczki: komunikat, a gra (statkami testowymi) tylko przy `Diagnostics and network`.
//! - Błąd startu: jeden komunikat po ludzku (szczegóły po najechaniu) i `Back`.
//! - W grze: karta "Joining the game" u gościa do pierwszego połączenia, karta "Invite your
//!   opponent" u hosta do połączenia (kod dalej w menu gry) i "Import your squad" w rozstawieniu
//!   bez własnej eskadry. To stany puste (czego brakuje, żeby zacząć), nie podpowiedzi zasad.

use crate::profile::SystemTime;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::egui::{
    self, Align, Align2, Id, Order, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui,
    epaint::RectShape, pos2, vec2,
};
use bevy_egui::{EguiClipboard, EguiContexts};
use icewing_core::rules;
use icewing_core::save::SaveFile;
use icewing_core::state::{Phase, PlayerId};
use icewing_net::{LinkState, RelayChoice, Ticket};

use super::anim;
use super::game_menu::{COPIED_SECS, Overlays};
use super::layout::Layout;
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox, NetSettings};
use crate::pack::Pack;
use crate::squad_ui::ImportState;
use crate::testships;
use crate::text as t;

/// Szerokość kolumny ekranu startowego.
const START_W: f32 = 620.0;
/// Wysokość dużego przycisku.
const BIG_H: f32 = 44.0;
/// Ile ostatnich zapisów pokazuje `Continue`.
const MAX_SAVES: usize = 4;
/// Szerokość kart stanu pustego w grze.
const CARD_W: f32 = 400.0;

/// Co ostatnio uruchomiono (tytuł i treść komunikatu o błędzie).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartKind {
    Host,
    /// `bad_code`: kod zaproszenia się nie czyta (np. z `--join`, bo ekran sprawdza go sam).
    Join {
        bad_code: bool,
    },
}

/// Zapis na liście `Continue`.
#[derive(Debug, Clone)]
struct SaveRow {
    path: PathBuf,
    line: String,
    age: String,
}

/// Stan ekranu startowego (lokalny).
#[derive(Resource, Default)]
pub struct StartUi {
    /// Pola wypełnione z ustawień przy tym pokazaniu ekranu.
    ready: bool,
    name: String,
    code: String,
    /// Komunikat pod polem kodu (zły kod, pusty schowek).
    code_error: Option<&'static str>,
    lan_only: bool,
    /// Wybór relay z wiersza poleceń (wraca po wyłączeniu "tylko sieć lokalna").
    cli_relay: Option<RelayChoice>,
    saves: Vec<SaveRow>,
    /// Ostatnie polecenie startu (z ekranu albo z wiersza poleceń).
    pub last: Option<StartKind>,
}

/// Zapamiętuje, czy ostatni start to host czy gość (polecenia z ekranu, wiersza poleceń
/// i skryptu idą przez skrzynkę gry przed jej obsługą).
pub fn note_start(inbox: Res<GameInbox>, mut st: ResMut<StartUi>) {
    for c in &inbox.0 {
        match c {
            GameCmd::Host { .. } => st.last = Some(StartKind::Host),
            GameCmd::Join { ticket } => {
                st.last = Some(StartKind::Join {
                    bad_code: ticket.trim().parse::<Ticket>().is_err(),
                })
            }
            _ => {}
        }
    }
}

/// Opis zapisu: runda i frakcje z odtworzonego stanu, wiek z daty pliku.
fn save_row(path: PathBuf, modified: Option<SystemTime>) -> SaveRow {
    let line = crate::profile::read(&path)
        .ok()
        .and_then(|b| SaveFile::from_bytes(&b).ok())
        .and_then(|s| s.checked_restore().ok())
        .map_or_else(
            || t::CONTINUE.to_string(),
            |st| {
                let f =
                    PlayerId::ALL.map(|p| st.player(p).squad.as_ref().map(|q| q.faction.clone()));
                t::save_line(st.round, st.phase, [f[0].as_deref(), f[1].as_deref()])
            },
        );
    let age = modified
        .and_then(|m| m.elapsed().ok())
        .map_or_else(String::new, |d| t::ago(d.as_secs()));
    SaveRow { path, line, age }
}

/// Mieszanie kolorów (jak w widżetach).
fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Duży przycisk ekranu startowego (wysokość [`BIG_H`]); wyłączony pokazuje powód.
fn big_button(ui: &mut Ui, kind: Kind, text: &str, width: f32, disabled: Option<&str>) -> Response {
    let th = theme::of(ui);
    let sense = if disabled.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, BIG_H), sense);
    let on = disabled.is_none();
    let ht = anim::open_for(
        ui.ctx(),
        resp.id.with("hover"),
        on && resp.hovered(),
        th.dur.fast,
    );
    let pt = anim::open_for(
        ui.ctx(),
        resp.id.with("press"),
        on && resp.is_pointer_button_down_on(),
        th.dur.fast,
    );
    let c = &th.col;
    let (fill, stroke, text_col) = match (kind, on) {
        (_, false) => (c.raised.gamma_multiply(0.7), c.border, c.text_faint),
        (Kind::Primary, true) => (
            mix(mix(c.accent, c.accent_hover, ht), c.accent_pressed, pt),
            mix(c.accent, c.accent_hover, ht),
            c.on_accent,
        ),
        (Kind::Danger, true) => (mix(c.danger_soft, c.danger, ht), c.danger, c.text),
        (_, true) => (
            mix(mix(c.raised, c.hover, ht), c.pressed, pt),
            mix(c.border, c.border_strong, ht),
            c.text,
        ),
    };
    let rect = rect.translate(vec2(0., pt - ht * (1. - pt)));
    let p = ui.painter();
    p.add(RectShape::new(
        rect,
        th.control_radius(),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    ));
    if on && (kind == Kind::Primary || ht > 0.) {
        let alpha = if kind == Kind::Primary {
            0.4
        } else {
            ht * 0.25
        };
        p.hline(
            rect.left() + 7.0..=rect.right() - 7.0,
            rect.top() + 1.,
            Stroke::new(1.0, anim::fade(egui::Color32::WHITE, alpha * (1. - pt))),
        );
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        th.font_strong(15.0),
        text_col,
    );
    match disabled {
        Some(reason) => w::reason_tooltip(resp, reason),
        None => resp.on_hover_cursor(egui::CursorIcon::PointingHand),
    }
}

/// Pole tekstu w stylu motywu (większy margines niż domyślny).
fn field<'a>(text: &'a mut String, hint: &str, th: &Theme, width: f32) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .font(th.body())
        .margin(vec2(10.0, 7.0))
        .desired_width(width)
        .hint_text(RichText::new(hint).color(th.col.text_faint))
}

/// Pole gwiazd rysowane w punktach UI. Położenia są stałe, przy włączonych
/// animacjach tylko największe gwiazdy zmieniają jasność.
fn chart(p: &egui::Painter, r: Rect, th: &Theme) {
    let beat = anim::pulse(p.ctx());
    let blue = th.col.info;
    for i in 1..=240u32 {
        let h = i.wrapping_mul(2654435761);
        let v = h.wrapping_mul(h.rotate_left(11) | 1);
        let c = r.min
            + vec2(
                r.width() * (h as f32 / u32::MAX as f32),
                r.height() * (v as f32 / u32::MAX as f32),
            );
        if (c.x - r.center().x).abs() < 226. && c.y < r.center().y {
            continue;
        }
        if i % 23 == 0 {
            let pulse = if i % 2 == 0 { beat } else { 1. - beat };
            let col = if i % 3 == 0 {
                th.col.accent_hover
            } else {
                blue
            };
            p.circle_filled(c, 5. + pulse * 3., anim::fade(col, 0.055));
            for d in [vec2(4., 0.), vec2(0., 4.)] {
                p.line_segment(
                    [c - d, c + d],
                    Stroke::new(1., anim::fade(col, 0.3 + pulse * 0.27)),
                );
            }
            p.circle_filled(c, 1.3, anim::fade(th.col.text, 0.65 + 0.3 * pulse));
        } else {
            p.circle_filled(
                c,
                0.6 + (i % 3) as f32 * 0.22,
                anim::fade(th.col.text, 0.17 + (i % 5) as f32 * 0.09),
            );
        }
    }
    // Dwa nachylone tory i ich podziałka.
    for (angle, color) in [(-0.31, blue), (0.18, th.col.accent_hover)] {
        let orbit = |a: f32| {
            let (s, c) = a.sin_cos();
            let x = r.width() * 0.43 * c;
            let y = r.height() * 0.30 * s;
            r.center() + vec2(x - y * angle, x * angle + y)
        };
        let step = std::f32::consts::TAU / 144.;
        let path = (0..144).map(|i| orbit(i as f32 * step)).collect();
        p.add(egui::Shape::closed_line(
            path,
            Stroke::new(1., anim::fade(color, 0.17)),
        ));
        for i in (0..144).step_by(3) {
            let a = i as f32 * step;
            let c = orbit(a);
            let normal = (orbit(a + 0.01) - c).normalized().rot90();
            let d = normal * if i % 12 == 0 { 4.0 } else { 1.5 };
            p.line_segment([c - d, c + d], Stroke::new(1., anim::fade(color, 0.26)));
        }
        let node = orbit(if angle < 0. { 0.1 } else { 3.4 });
        p.circle_filled(node, 7., th.col.panel);
        p.circle_stroke(node, 7., (1., anim::fade(color, 0.65)));
        p.circle_filled(node, 3., color);
    }
}

fn backdrop(ctx: &egui::Context, th: &Theme) {
    let r = ctx.content_rect();
    let top = th.col.app_bg;
    let bottom = egui::Color32::from_rgb(15, 35, 55);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), th.col.app_bg);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.colored_vertex(r.center(), egui::Color32::from_rgb(28, 57, 85));
    for i in 0..4 {
        mesh.add_triangle(i, (i + 1) % 4, 4);
    }
    egui::Area::new(Id::new("ui2_start_bg"))
        .order(Order::Background)
        .fixed_pos(r.min)
        .interactable(false)
        .show(ctx, |ui| {
            // Obszar musi mieć rozmiar, inaczej egui uznaje go za pusty i nie maluje.
            ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().add(mesh);
            chart(ui.painter(), r, th);
        });
}

/// Tytuł: nazwa, kreska akcentu, podtytuł.
fn title(ui: &mut Ui, th: &Theme) {
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(t::APP_TITLE.to_uppercase())
                .font(th.font_strong(46.0))
                .extra_letter_spacing(8.0)
                .color(th.col.text),
        );
        let (r, _) = ui.allocate_exact_size(vec2(228.0, 14.0), Sense::hover());
        let p = ui.painter();
        let c = r.center();
        let t = anim::reveal(ui.ctx(), ui.id().with("wings"), 1, 0.1);
        for d in [-1., 1.] {
            let at = |x, y| c + vec2(x * d, y);
            p.line_segment(
                [at(38., 0.), at(38. + 76. * t, 0.)],
                Stroke::new(1., th.col.border_strong),
            );
            p.add(egui::Shape::convex_polygon(
                vec![at(3., 1.), at(10., -3.), at(31., -3.), at(20., 1.)],
                th.col.accent,
                Stroke::NONE,
            ));
            p.add(egui::Shape::convex_polygon(
                vec![at(0., -7.), at(6., -1.), at(0., 7.)],
                th.col.accent_hover,
                Stroke::NONE,
            ));
        }
        ui.add_space(th.sp.sm);
        ui.label(
            RichText::new(t::START_SUBTITLE)
                .font(th.font(14.0))
                .color(th.col.text_muted),
        );
    });
}

/// Ramka kafelka (host, dołączenie) o stałej wysokości.
fn tile<R>(ui: &mut Ui, th: &Theme, size: egui::Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .fill(th.col.sunken)
        .stroke(th.border_stroke())
        .corner_radius(th.panel_radius())
        .inner_margin(egui::Margin::same(th.sp.md as i8));
    let inner = size - frame.total_margin().sum();
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(Align::Min), |ui| {
        frame
            .show(ui, |ui| {
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                add(ui)
            })
            .inner
    })
    .inner
}

#[cfg(feature = "self-update")]
fn update_notice(
    ctx: &egui::Context,
    th: &Theme,
    update: &mut crate::app_update::AppUpdate,
    overlays: &Overlays,
) -> bool {
    use crate::app_update::Status;
    let status = &update.status;
    let details = t::app_update_popup(status);
    egui::Area::new(Id::new("ui2_start_version"))
        .anchor(Align2::LEFT_TOP, vec2(th.sp.lg, th.sp.lg))
        .order(Order::Middle)
        .show(ctx, |ui| {
            let color = match status {
                Status::Installed(_) | Status::Downloading { .. } => th.col.accent,
                _ => th.col.text_muted,
            };
            let text = RichText::new(t::app_update_status(status))
                .font(th.small())
                .color(color);
            if details.is_some() {
                let label = ui
                    .add(egui::Label::new(text).sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if label.clicked() {
                    update.popup = true;
                }
                if let Status::Failed(error) = status {
                    label.on_hover_text(error.as_str());
                }
            } else {
                ui.label(text);
            }
        });
    let Some((title, body)) = details else {
        return false;
    };
    if !update.popup || overlays.settings || overlays.help {
        return false;
    }
    let id = Id::new("ui2_app_update");
    let response = super::game_menu::modal(id, None).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(180., CARD_W));
        ui.horizontal(|ui| {
            let color = match status {
                Status::Installed(_) => th.col.success,
                Status::Failed(_) | Status::RestartFailed { .. } => th.col.warning,
                _ => th.col.accent,
            };
            ui.label(w::caption_text(ui, "Application update").color(color));
            if let Status::Downloading { percent, .. } = status {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{percent}%"))
                            .font(th.body_strong())
                            .color(color),
                    );
                });
            }
        });
        ui.add_space(th.sp.xs);
        card_title(ui, th, &title);
        if let Status::Downloading { percent, .. } = status {
            ui.add_space(th.sp.xs);
            ui.add(
                egui::ProgressBar::new(f32::from(*percent) / 100.)
                    .desired_height(th.sp.sm)
                    .fill(th.col.accent),
            );
        }
        ui.add_space(th.sp.sm);
        card_body(ui, th, &body);
        let action = match status {
            Status::Failed(_) => t::CLOSE,
            Status::RestartFailed { .. } => t::QUIT_APP,
            _ => return false,
        };
        ui.add_space(th.sp.md);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), th.size.control_h),
            egui::Layout::right_to_left(Align::Center),
            |ui| {
                ui.add(button(Kind::Primary, action).min_width(96.))
                    .clicked()
            },
        )
        .inner
    });
    super::game_menu::raise(ctx, id);
    if matches!(status, Status::Failed(_)) && (response.inner || response.should_close()) {
        update.popup = false;
    }
    response.inner && matches!(status, Status::RestartFailed { .. })
}

/// Ekran startowy (bez sesji).
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn start_screen(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    mut net: ResMut<NetSettings>,
    mut st: ResMut<StartUi>,
    mut observer: ResMut<crate::observer::WindowFeed>,
    #[cfg(feature = "self-update")] mut update: ResMut<crate::app_update::AppUpdate>,
    #[cfg(feature = "self-update")] mut exit: MessageWriter<AppExit>,
    mut inbox: ResMut<GameInbox>,
    mut settings: ResMut<AppSettings>,
    pack: Res<Pack>,
    mut overlays: ResMut<Overlays>,
    mut clipboard: ResMut<EguiClipboard>,
) -> Result {
    let in_game = game.session.is_some() || !inbox.0.is_empty();
    #[cfg(feature = "self-update")]
    let in_game = {
        if let Some(preview) = overlays.update_preview.take() {
            update.status = preview;
            update.popup = true;
        }
        in_game && !update.blocks_start()
    };
    if in_game {
        st.ready = false;
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    if !st.ready {
        st.ready = true;
        if st.cli_relay.is_none() {
            st.cli_relay = Some(net.relay.clone());
            st.lan_only = matches!(net.relay, RelayChoice::Disabled);
        }
        st.name = match settings.player_name.trim() {
            "" if net.name != t::NAME_HINT => net.name.clone(),
            n => n.to_string(),
        };
        st.saves = net
            .profile
            .host_saves()
            .into_iter()
            .take(MAX_SAVES)
            .map(|e| save_row(e.path, e.modified))
            .collect();
    }
    let th = theme::get();
    backdrop(&ctx, th);
    #[cfg(feature = "self-update")]
    {
        if update_notice(&ctx, th, &mut update, &overlays) {
            exit.write(AppExit::Success);
        }
        if update.blocks_start() && update.popup {
            return Ok(());
        }
    }
    // Pierwsze uruchomienie (pusta nazwa w ustawieniach, bez `--name`): tylko okno nazwy.
    if needs_name(&settings, &net) {
        let confirmed = name_window(&ctx, th, &mut st.name);
        if confirmed {
            let name = st.name.clone();
            remember_name(&mut net, &mut settings, &name);
        }
        return Ok(());
    }
    let no_pack = pack.data().is_none();
    let blocked = (no_pack && !settings.advanced).then_some(t::NO_PACK_ADVANCED);
    #[cfg(feature = "self-update")]
    let blocked = update
        .blocks_start()
        .then_some(t::WAIT_FOR_UPDATE)
        .or(blocked);
    let mut cmd = None;

    // Ustawienia w prawym górnym rogu.
    egui::Area::new(Id::new("ui2_start_settings"))
        .anchor(Align2::RIGHT_TOP, vec2(-th.sp.lg, th.sp.lg))
        .order(Order::Middle)
        .show(&ctx, |ui| {
            if ui
                .add(button(Kind::Ghost, t::SETTINGS).glyph(Glyph::Sliders))
                .clicked()
            {
                overlays.settings = true;
            }
        });

    let max_h = (ctx.content_rect().height() - 88.).max(200.);
    egui::Area::new(Id::new("ui2_start"))
        .anchor(Align2::CENTER_CENTER, vec2(6.0, 0.0))
        .order(Order::Middle)
        .show(&ctx, |ui| {
            ui.set_width(START_W + 14.);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .min_scrolled_height(max_h)
                .max_height(max_h)
                .show(ui, |ui| {
                    ui.set_width(START_W);
                    title(ui, th);
                    ui.add_space(th.sp.lg * 2.0);
                    if let Some(err) = game.error.clone() {
                        if error_card(ui, th, st.last, &err) {
                            game.error = None;
                        }
                        return;
                    }
                    w::panel_frame(th)
                        .inner_margin(egui::Margin::same(th.sp.lg as i8 + 4))
                        .show(ui, |ui| {
                            ui.set_width(START_W - 2.0 * (th.sp.lg + 4.0));
                            let inner_w = ui.available_width();
                            if no_pack {
                                no_pack_note(ui, th, settings.advanced);
                                ui.add_space(th.sp.md);
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t::NAME_PLAYING_AS)
                                        .font(th.body())
                                        .color(th.col.text_muted),
                                );
                                let nick = if settings.player_name.trim().is_empty() {
                                    st.name.as_str()
                                } else {
                                    settings.player_name.as_str()
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(t::clip_name(nick))
                                            .font(th.heading())
                                            .color(th.col.text),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(nick);
                            });
                            ui.add_space(th.sp.lg);
                            let gap = th.sp.md;
                            let tile_w = (inner_w - gap) * 0.5;
                            let tile_size = vec2(tile_w, 148.0);
                            let has_code = !st.code.trim().is_empty();
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                tile(ui, th, tile_size, |ui| {
                                    ui.label(w::caption_text(ui, t::HOST_GAME).color(th.col.info));
                                    ui.label(
                                        RichText::new(t::HOST_GAME_HINT)
                                            .font(th.body())
                                            .color(th.col.text_muted),
                                    );
                                    ui.with_layout(egui::Layout::bottom_up(Align::Min), |ui| {
                                        let kind = if has_code {
                                            Kind::Secondary
                                        } else {
                                            Kind::Primary
                                        };
                                        let w = ui.available_width();
                                        if big_button(ui, kind, t::HOST_GAME, w, blocked).clicked()
                                        {
                                            cmd = Some(GameCmd::Host { load: None });
                                        }
                                    });
                                });
                                tile(ui, th, tile_size, |ui| {
                                    ui.label(w::caption_text(ui, t::JOIN_GAME).color(th.col.info));
                                    let w_all = ui.available_width();
                                    let mut enter = false;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = th.sp.xs + 2.0;
                                        let paste_w = 58.0;
                                        let r = ui.add(field(
                                            &mut st.code,
                                            t::INVITE_CODE_HINT,
                                            th,
                                            w_all - paste_w - th.sp.xs - 2.0,
                                        ));
                                        if r.changed() {
                                            st.code_error = None;
                                        }
                                        enter = r.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let paste = ui
                                            .add(
                                                button(Kind::Secondary, t::PASTE)
                                                    .min_width(paste_w)
                                                    .disabled(blocked),
                                            )
                                            .clicked();
                                        if let Some(text) =
                                            w::pasted_text(&mut clipboard, "invite", paste)
                                        {
                                            if text.trim().is_empty() {
                                                st.code_error = Some(t::EMPTY_CLIPBOARD);
                                            } else {
                                                st.code = text.trim().to_owned();
                                                st.code_error = None;
                                            }
                                        }
                                    });
                                    match st.code_error {
                                        Some(e) => {
                                            ui.label(
                                                RichText::new(e)
                                                    .font(th.small())
                                                    .color(th.col.danger),
                                            );
                                        }
                                        None => {
                                            ui.label(
                                                RichText::new(t::JOIN_GAME_HINT)
                                                    .font(th.small())
                                                    .color(th.col.text_faint),
                                            );
                                        }
                                    }
                                    ui.with_layout(egui::Layout::bottom_up(Align::Min), |ui| {
                                        let kind = if has_code {
                                            Kind::Primary
                                        } else {
                                            Kind::Secondary
                                        };
                                        let reason =
                                            blocked.or((!has_code).then_some(t::JOIN_GAME_HINT));
                                        let w = ui.available_width();
                                        let clicked =
                                            big_button(ui, kind, t::JOIN_GAME, w, reason).clicked();
                                        if (clicked || (enter && reason.is_none())) && has_code {
                                            match st.code.trim().parse::<Ticket>() {
                                                Ok(_) => {
                                                    cmd = Some(GameCmd::Join {
                                                        ticket: st.code.trim().to_string(),
                                                    })
                                                }
                                                Err(_) => st.code_error = Some(t::BAD_INVITE),
                                            }
                                        }
                                    });
                                });
                            });
                            if !st.saves.is_empty() {
                                ui.add_space(th.sp.lg);
                                w::caption(ui, t::CONTINUE);
                                ui.add_space(2.0);
                                for row in &st.saves {
                                    ui.horizontal(|ui| {
                                        let width = (ui.available_width() - 98.).max(56.);
                                        ui.allocate_ui(vec2(width, 34.), |ui| {
                                            if save_button(ui, th, row, blocked).clicked() {
                                                cmd = Some(GameCmd::Host {
                                                    load: Some(row.path.clone()),
                                                });
                                            }
                                        });
                                        if ui
                                            .add_enabled(
                                                blocked.is_none(),
                                                button(Kind::Secondary, "Replay").small(),
                                            )
                                            .on_hover_text("Open in ICE-Wing Observer")
                                            .clicked()
                                        {
                                            observer.open_save(&row.path, &pack);
                                        }
                                    });
                                }
                                if observer.playing_save()
                                    && ui
                                        .add(button(Kind::Ghost, "Close replay").small())
                                        .clicked()
                                {
                                    observer.stop();
                                }
                                if let Some(error) = &observer.error {
                                    ui.colored_label(th.col.danger, error);
                                }
                            }
                            if settings.advanced && !cfg!(target_arch = "wasm32") {
                                ui.add_space(th.sp.md);
                                w::divider_h(ui);
                                ui.add_space(th.sp.sm);
                                let mut lan = st.lan_only;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(t::LAN_ONLY)
                                            .font(th.body())
                                            .color(th.col.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            super::settings::switch(
                                                ui,
                                                Id::new("ui2_start_lan"),
                                                &mut lan,
                                            );
                                        },
                                    );
                                });
                                st.lan_only = lan;
                            }
                        });
                    ui.add_space(20.);
                });
        });
    if let Some(c) = cmd {
        // Nazwa z ustawień (mogła się zmienić w oknie ustawień) idzie do `Hello`; `--name`
        // zostaje, gdy ustawienia są puste.
        let name = match settings.player_name.trim() {
            "" => st.name.clone(),
            n => n.to_string(),
        };
        remember_name(&mut net, &mut settings, &name);
        net.relay = if st.lan_only {
            RelayChoice::Disabled
        } else {
            st.cli_relay
                .clone()
                .filter(|r| !matches!(r, RelayChoice::Disabled))
                .unwrap_or_default()
        };
        st.ready = false;
        inbox.0.push(c);
    }
    Ok(())
}

/// Czy pytać o nazwę: ustawienia bez nazwy i bez `--name` (tryb skryptu ma nazwę domyślną).
fn needs_name(settings: &AppSettings, net: &NetSettings) -> bool {
    settings.player_name.trim().is_empty() && net.name == t::NAME_HINT
}

/// Nazwa do `Hello` i do ustawień (1-24 znaki; pusta = `Player`).
fn remember_name(net: &mut NetSettings, settings: &mut AppSettings, name: &str) {
    let name = t::clip_name(name);
    net.name = if name.is_empty() {
        t::NAME_HINT.to_string()
    } else {
        name.clone()
    };
    if settings.player_name != name {
        settings.player_name = name;
    }
}

/// Okno pierwszego uruchomienia: pole nazwy i `Continue` (pusta nazwa niedozwolona).
fn name_window(ctx: &egui::Context, th: &Theme, name: &mut String) -> bool {
    let mut confirmed = false;
    egui::Area::new(Id::new("ui2_start_name"))
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -12.0))
        .order(Order::Middle)
        .show(ctx, |ui| {
            ui.set_width(START_W);
            title(ui, th);
            ui.add_space(th.sp.lg * 2.0);
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.lg as i8 + 4))
                .show(ui, |ui| {
                    ui.set_width(START_W - 2.0 * (th.sp.lg + 4.0));
                    let inner_w = ui.available_width();
                    w::caption(ui, t::NAME_FIRST_TITLE);
                    let r = ui.add(field(name, t::NAME_HINT, th, inner_w).char_limit(t::NAME_MAX));
                    // Pole pod oknem aktualizacji nie może przejąć klawiatury.
                    let active = ui.memory(|mem| mem.allows_interaction(r.layer_id));
                    if active {
                        r.request_focus();
                    }
                    ui.label(
                        RichText::new(t::NAME_FIRST_HINT)
                            .font(th.small())
                            .color(th.col.text_faint),
                    );
                    ui.add_space(th.sp.md);
                    let ok = !t::clip_name(name).is_empty();
                    let enter =
                        active && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let w = ui.available_width();
                    let clicked = big_button(
                        ui,
                        Kind::Primary,
                        t::NAME_CONFIRM,
                        w,
                        (!ok).then_some(t::NAME_FIRST_HINT),
                    )
                    .clicked();
                    confirmed = ok && (clicked || enter);
                });
        });
    confirmed
}

/// Wiersz zapisu: opis z lewej, wiek i strzałka z prawej.
fn save_button(ui: &mut Ui, th: &Theme, row: &SaveRow, blocked: Option<&str>) -> Response {
    let width = ui.available_width();
    let sense = if blocked.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), sense);
    let ht = anim::open_for(
        ui.ctx(),
        resp.id.with("hover"),
        blocked.is_none() && resp.hovered(),
        th.dur.fast,
    );
    let p = ui.painter();
    p.rect_filled(rect, th.control_radius(), th.col.hover.gamma_multiply(ht));
    let age = p.layout_no_wrap(row.age.clone(), th.small(), th.col.text_faint);
    let color = mix(th.col.text_muted, th.col.text, 0.5 + ht * 0.5);
    let mut job =
        egui::text::LayoutJob::simple_singleline(row.line.clone(), th.body_strong(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - age.size().x - 42.).max(1.));
    let g = p.layout_job(job);
    p.galley(
        pos2(rect.min.x + th.sp.sm, rect.center().y - g.size().y * 0.5),
        g,
        color,
    );
    let arrow = Rect::from_center_size(
        pos2(rect.max.x - th.sp.sm - 6.0, rect.center().y),
        vec2(12.0, 12.0),
    );
    w::paint_glyph(
        p,
        arrow,
        Glyph::ChevronRight,
        mix(th.col.text_faint, th.col.accent, ht),
    );
    p.text(
        pos2(arrow.min.x - th.sp.sm, rect.center().y),
        Align2::RIGHT_CENTER,
        &row.age,
        th.small(),
        th.col.text_faint,
    );
    match blocked {
        Some(r) => w::reason_tooltip(resp, r),
        None => resp.on_hover_cursor(egui::CursorIcon::PointingHand),
    }
}

/// Uwaga o braku paczki na ekranie startowym.
fn no_pack_note(ui: &mut Ui, th: &Theme, advanced: bool) {
    egui::Frame::new()
        .fill(th.col.accent_soft)
        .stroke(Stroke::new(1.0, th.col.warning.gamma_multiply(0.5)))
        .corner_radius(th.control_radius())
        .inner_margin(egui::Margin::same(th.sp.md as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(t::NO_PACK_TITLE)
                    .font(th.body_strong())
                    .color(th.col.warning),
            );
            ui.label(
                RichText::new(t::NO_PACK_BODY)
                    .font(th.small())
                    .color(th.col.text_muted),
            );
            if !advanced {
                ui.label(
                    RichText::new(t::NO_PACK_ADVANCED)
                        .font(th.small())
                        .color(th.col.text),
                );
            }
        });
}

/// Komunikat o nieudanym starcie z `Back`; zwraca `true` po kliknięciu `Back`.
fn error_card(ui: &mut Ui, th: &Theme, last: Option<StartKind>, raw: &str) -> bool {
    let (title, body) = match last {
        Some(StartKind::Join { bad_code: true }) => (t::JOIN_FAILED, t::BAD_INVITE),
        Some(StartKind::Join { .. }) => (t::JOIN_FAILED, t::START_FAILED_BODY),
        _ => (t::START_FAILED, t::START_FAILED_BODY),
    };
    let mut back = false;
    w::panel_frame(th)
        .inner_margin(egui::Margin::same(th.sp.lg as i8 + 4))
        .show(ui, |ui| {
            ui.set_width(START_W - 2.0 * (th.sp.lg + 4.0));
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, th.col.danger);
                ui.label(RichText::new(title).font(th.heading()).color(th.col.text));
            });
            ui.add_space(th.sp.xs);
            ui.label(RichText::new(body).font(th.body()).color(th.col.text_muted));
            ui.add_space(th.sp.md);
            ui.horizontal(|ui| {
                back = ui
                    .add(button(Kind::Primary, t::BACK).min_width(96.0))
                    .clicked();
                ui.add_space(th.sp.sm);
                w::muted(ui, t::ERROR_DETAILS).on_hover_text(raw);
            });
        });
    back
}

/// Karta na środku stołu w prostokącie `center`.
fn center_card(
    ctx: &egui::Context,
    id: &str,
    center: Rect,
    dy: f32,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let th = theme::get();
    egui::Area::new(Id::new(id))
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(center.center() + vec2(0.0, dy))
        .order(Order::Middle)
        .show(ctx, |ui| {
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.lg as i8))
                .show(ui, |ui| {
                    ui.set_width(CARD_W);
                    add(ui);
                });
        })
        .response
        .rect
}

fn card_title(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(RichText::new(text).font(th.heading()).color(th.col.text));
}

fn card_body(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(RichText::new(text).font(th.body()).color(th.col.text_muted));
}

/// Kod może jeszcze nie być gotowy albo zostać w pamięci po wyłączeniu sieci.
/// O wyświetleniu kart połączenia decyduje tryb wybrany przez gracza.
fn waiting_for_peer(game: &Game) -> bool {
    !game.user_offline && game.peer_name.is_none()
}

/// Gość przed uzgodnieniem stanu gry, także przy wznowieniu z dysku.
pub fn join_card(
    mut contexts: EguiContexts,
    game: Res<Game>,
    card: Res<crate::data_update::CardData>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        return Ok(());
    };
    if !game.joining() || game.offer.is_some() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let status = match s.link_state() {
        LinkState::Syncing => "Synchronizing the game with the host…",
        LinkState::AwaitingData => card.guest_note.as_deref().unwrap_or("Checking card data…"),
        _ => t::CONNECTING,
    };
    if join_dialog(
        &ctx,
        status,
        game.net_note.as_deref(),
        game.error.as_deref(),
    ) {
        inbox.0.push(GameCmd::Leave);
    }
    Ok(())
}

fn join_dialog(ctx: &egui::Context, status: &str, note: Option<&str>, error: Option<&str>) -> bool {
    let th = theme::get();
    let id = Id::new("ui2_join_card");
    let response = super::game_menu::modal(id, None).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(180., CARD_W));
        if let Some(reason) = error {
            card_title(ui, th, t::JOIN_FAILED);
            ui.add_space(th.sp.xs);
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 160.).max(60.))
                .show(ui, |ui| card_body(ui, th, reason));
            ui.add_space(th.sp.md);
            ui.add(button(Kind::Primary, t::BACK).min_width(96.))
                .clicked()
        } else {
            card_title(ui, th, t::JOINING);
            ui.add_space(th.sp.xs);
            ui.horizontal(|ui| {
                ui.spinner();
                card_body(ui, th, status);
            });
            if let Some(n) = note {
                w::muted(ui, n);
            }
            ui.add_space(th.sp.md);
            ui.add(button(Kind::Secondary, t::CANCEL)).clicked()
        }
    });
    response.inner
}

/// Stany puste w grze: zaproszenie (host bez gościa) i import eskadry (rozstawienie bez
/// własnych statków). Najwyżej jeden przycisk `Primary`, i tylko gdy `Next phase` stoi.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn empty_state_cards(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    pack: Res<Pack>,
    settings: Res<AppSettings>,
    mut import: ResMut<ImportState>,
    mut overlays: ResMut<Overlays>,
    mut inbox: ResMut<GameInbox>,
    measure: Res<crate::measure::Measure>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        return Ok(());
    };
    // Karty nie mogą zakrywać okien rozstawiania ani maty podczas ćwiczeń.
    if overlays.mission
        || overlays.obstacles
        || matches!(
            measure.tool,
            crate::measure::Tool::Satellite { .. }
                | crate::measure::Tool::Buoy { .. }
                | crate::measure::Tool::Obstacle(_)
        )
    {
        return Ok(());
    }
    let st = s.state();
    let me = s.me();
    let waiting = waiting_for_peer(&game);
    let invite = me == PlayerId::Host && waiting;
    let squad = !import.open
        && st.phase == Phase::Setup
        && st.player(me).squad.is_none()
        && !st.ships.values().any(|x| x.owner == me);
    if !invite && !squad {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let now = ctx.input(|i| i.time);
    // Primary tylko, gdy pasek nie ma aktywnego `Next phase`.
    let primary_free = rules::can_advance(st).is_err();
    let mut out = Vec::new();
    // Dwie karty jedna nad drugą, razem wyśrodkowane (wysokości z poprzedniej klatki).
    let gap = th.sp.md;
    let h_inv = ctx.data(|d| d.get_temp::<f32>(Id::new("ui2_invite_h")).unwrap_or(150.0));
    let h_imp = ctx.data(|d| d.get_temp::<f32>(Id::new("ui2_import_h")).unwrap_or(150.0));
    let total = match (invite, squad) {
        (true, true) => h_inv + gap + h_imp,
        (true, false) => h_inv,
        _ => h_imp,
    };
    let top = -total * 0.5;
    // Pod pasem toastów (zdarzenia startu nie zasłaniają kart), do dołu stołu: konsoli i zakładek
    // jeszcze nie ma, bo nie ma własnych statków.
    let region = Rect::from_min_max(
        pos2(layout.center.min.x, layout.toasts.max.y + th.sp.sm),
        pos2(
            layout.center.max.x,
            layout.console.max.y.max(layout.toasts.max.y + th.sp.sm),
        ),
    );
    if invite {
        let r = center_card(&ctx, "ui2_invite_card", region, top + h_inv * 0.5, |ui| {
            card_title(ui, th, t::INVITE_TITLE);
            ui.add_space(th.sp.xs);
            card_body(ui, th, t::INVITE_BODY);
            ui.add_space(th.sp.md);
            match &game.ticket {
                Some(tk) => {
                    ui.horizontal(|ui| {
                        let copied = now < overlays.copied_until;
                        let kind = if primary_free {
                            Kind::Primary
                        } else {
                            Kind::Secondary
                        };
                        let label = if copied {
                            t::INVITE_COPIED
                        } else {
                            t::COPY_INVITE
                        };
                        let mut b = button(kind, label).min_width(150.0);
                        if copied {
                            b = b.glyph(Glyph::Check);
                        }
                        if ui.add(b).clicked() {
                            ui.ctx().copy_text(tk.clone());
                            overlays.copied_until = now + COPIED_SECS;
                        }
                        ui.add_space(th.sp.sm);
                        ui.spinner();
                        w::muted(ui, t::WAITING_FOR_OPPONENT);
                    });
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        w::muted(ui, t::PREPARING_INVITE);
                    });
                }
            }
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("ui2_invite_h"), r.height()));
    }
    if squad {
        let dy = if invite {
            top + h_inv + gap + h_imp * 0.5
        } else {
            0.0
        };
        let primary = primary_free && !invite;
        let r = center_card(&ctx, "ui2_import_card", region, dy, |ui| {
            if let Some(list) = s.pending_squad() {
                card_title(ui, th, "Squad ready");
                ui.add_space(th.sp.xs);
                let name = if list.name.trim().is_empty() {
                    &list.faction
                } else {
                    &list.name
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{name}  ·  {} pts", list.points))
                            .font(th.body_strong())
                            .color(th.col.text),
                    )
                    .truncate(),
                )
                .on_hover_text(name);
                let pilots = list
                    .ships
                    .iter()
                    .map(|ship| ship.pilot.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.add(
                    egui::Label::new(
                        RichText::new(&pilots)
                            .font(th.body())
                            .color(th.col.text_muted),
                    )
                    .truncate(),
                )
                .on_hover_text(pilots);
                ui.add_space(th.sp.sm);
                card_body(
                    ui,
                    th,
                    "Your squad stays private until your opponent submits theirs.",
                );
                return;
            }
            card_title(ui, th, t::IMPORT_CARD_TITLE);
            ui.add_space(th.sp.xs);
            let has_data = pack.data().is_some();
            card_body(
                ui,
                th,
                if has_data {
                    t::IMPORT_CARD_BODY
                } else {
                    t::NO_DATA_FOR_IMPORT
                },
            );
            ui.add_space(th.sp.md);
            let kind = if primary {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            if ui
                .add(
                    button(kind, t::IMPORT_SQUAD_SHORT)
                        .min_width(150.0)
                        .disabled((!has_data).then_some(t::NO_DATA_FOR_IMPORT)),
                )
                .clicked()
            {
                import.open = true;
            }
            if settings.advanced {
                ui.add_space(th.sp.sm);
                w::caption(ui, t::ADD_TEST_SHIP);
                ui.horizontal_wrapped(|ui| {
                    for (i, ship) in testships::CATALOG.iter().enumerate() {
                        if ui.add(button(Kind::Ghost, ship.name).small()).clicked() {
                            out.push(GameCmd::PlaceTestShip(i));
                        }
                    }
                });
            }
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("ui2_import_h"), r.height()));
    }
    inbox.0.extend(out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_shows_the_reason_and_a_working_back_button() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 450.));
        let reason = t::data_unavailable(&[3; 32], "Check both card versions");
        let frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..default()
            };
            let mut leave = false;
            let mut output = ctx.run_ui(input, |ui| {
                leave = join_dialog(ui.ctx(), t::CONNECTING, None, Some(&reason));
            });
            output.textures_delta.clear();
            (output.shapes, leave)
        };
        frame(vec![]);
        let (shapes, _) = frame(vec![]);
        let label = |expected: &str| {
            shapes.iter().find_map(|s| {
                let egui::Shape::Text(text) = &s.shape else {
                    return None;
                };
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == expected
                    && screen.contains_rect(rect)
                    && s.clip_rect.contains_rect(rect))
                .then_some(rect)
            })
        };
        assert!(label(&reason).is_some());
        assert!(label(t::CONNECTING).is_none());
        let pos = label(t::BACK).unwrap().center();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        assert!(frame(vec![click(false)]).1);
    }

    #[test]
    fn going_offline_hides_pending_and_ready_invites() {
        let mut game = Game::default();
        for ticket in [None, Some("invite".to_owned())] {
            game.ticket = ticket;
            assert!(waiting_for_peer(&game));
            game.user_offline = true;
            assert!(!waiting_for_peer(&game));
            game.user_offline = false;
            assert!(waiting_for_peer(&game));
        }
        game.peer_name = Some("Guest".into());
        assert!(!waiting_for_peer(&game));
    }

    #[cfg(feature = "self-update")]
    #[test]
    fn update_dialog_fits_and_only_a_failed_install_can_be_dismissed() {
        use crate::app_update::{AppUpdate, Status};
        let args = crate::args::Args::parse(["--offline".into()]).unwrap();
        let mut update = AppUpdate::start(&args, &AppSettings::default());
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 480.));
        let frame = |update: &mut AppUpdate, events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                update_notice(ui.ctx(), theme::get(), update, &Overlays::default());
            });
            output.textures_delta.clear();
            output.shapes
        };
        for status in [
            Status::Downloading {
                version: "2.0.0".into(),
                percent: 62,
            },
            Status::Installed("2.0.0".into()),
            Status::RestartFailed {
                version: "2.0.0".into(),
                error: "Access denied".into(),
            },
            Status::Failed("Cannot save update".into()),
        ] {
            update.status = status;
            update.popup = true;
            let (title, _) = t::app_update_popup(&update.status).unwrap();
            let action = match update.status {
                Status::Failed(_) => Some(t::CLOSE),
                Status::RestartFailed { .. } => Some(t::QUIT_APP),
                _ => None,
            };
            frame(&mut update, vec![]);
            let shapes = frame(&mut update, vec![]);
            for label in std::iter::once(title.as_str()).chain(action) {
                assert!(
                    shapes.iter().any(|s| {
                        let egui::Shape::Text(text) = &s.shape else {
                            return false;
                        };
                        let rect = Rect::from_min_size(text.pos, text.galley.size());
                        text.galley.text() == label
                            && screen.contains_rect(rect)
                            && s.clip_rect.contains_rect(rect)
                    }),
                    "missing or clipped {label}"
                );
            }
            frame(
                &mut update,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            assert_eq!(update.popup, update.blocks_start());
        }
    }

    fn net(name: &str) -> NetSettings {
        NetSettings {
            profile: crate::profile::Profile {
                dir: std::env::temp_dir(),
            },
            name: name.into(),
            relay: RelayChoice::default(),
            bind: None,
            ticket_file: None,
        }
    }

    #[test]
    fn first_run_asks_for_name_only_once() {
        let mut settings = AppSettings::default();
        let mut n = net(t::NAME_HINT);
        // Pusta nazwa, bez `--name`: pytanie.
        assert!(needs_name(&settings, &n));
        // `--name` albo nazwa w ustawieniach: bez pytania.
        assert!(!needs_name(&settings, &net("Biggs")));
        remember_name(&mut n, &mut settings, "  Wedge  ");
        assert_eq!(settings.player_name, "Wedge");
        assert_eq!(n.name, "Wedge");
        assert!(!needs_name(&settings, &n));
        // Nazwa jest przycinana do 24 znaków.
        remember_name(&mut n, &mut settings, &"x".repeat(40));
        assert_eq!(settings.player_name.chars().count(), t::NAME_MAX);
    }

    #[test]
    fn save_lines_are_readable() {
        assert_eq!(
            t::save_line(1, Phase::Setup, [None, None]),
            "Setup \u{b7} no squads yet"
        );
        assert_eq!(
            t::save_line(
                3,
                Phase::Activation,
                [Some("rebelalliance"), Some("galacticempire")]
            ),
            "Round 3 \u{b7} Rebel Alliance vs Galactic Empire"
        );
        assert_eq!(
            t::save_line(2, Phase::Planning, [Some("resistance"), None]),
            "Round 2 \u{b7} Resistance vs no squad"
        );
        assert_eq!(t::ago(5), "just now");
        assert_eq!(t::ago(600), "10 min ago");
        assert_eq!(t::ago(7200), "2 h ago");
        assert_eq!(t::ago(90_000), "yesterday");
        assert_eq!(t::ago(3 * 86_400), "3 days ago");
    }

    #[test]
    fn unreadable_save_still_lists() {
        let row = save_row(PathBuf::from("does-not-exist.icesave"), None);
        assert_eq!(row.line, t::CONTINUE);
        assert!(row.age.is_empty());
    }
}
