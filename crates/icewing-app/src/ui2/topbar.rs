//! Pasek górny (D3, krok UI.3): menu, plakietka połączenia, runda, pięć faz z wyróżnioną
//! bieżącą, linia stanu (powód z `rules::can_advance` albo pierwszy gracz), `Undo` i `Next phase`
//! jako jedyny przycisk `Primary` na ekranie (`Roll first player` w jego miejscu, gdy rzut jest
//! wymagany). Logika przeniesiona z `hud.rs` (`status_panel`, `undo_bar`) i `queue.rs`
//! (`queue_panel`: nagłówek i przyciski).
//!
//! Przycisk menu z lewej otwiera menu gry (`game_menu.rs`, UI.6); zaproszenie i import eskadry
//! jako stany puste są kartami na stole (`start.rs`), nie przyciskami paska.
//!
//! Niczego nie podpowiada: przycisk jest aktywny albo wyszarzony z powodem (`rules`), a linia
//! stanu mówi tylko, czego brakuje do przejścia fazy.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Id, RichText, Ui, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::action::Action;
use icewing_core::rules;
use icewing_core::rules::mission::{self, Scenario, XWA_MISSIONS};
use icewing_core::state::{GameState, Phase, PlayerId, RollSpec};
use icewing_net::{LinkState, Session};

use super::UiPanels;
use super::anim;
use super::game_menu::Overlays;
use super::layout::Layout;
use super::obstacles::Setup;
use super::theme::{self, Theme};
use super::tutorial::{Target, mark};
use super::widgets::{self as w, Glyph, Kind, button};
use crate::data_update::CardData;
use crate::game::{Game, GameCmd, GameInbox};
use crate::hud::undo_state;
use crate::measure::{Measure, Tool};
use crate::text as t;

pub(crate) mod clock;
pub(crate) mod luck;

pub struct TopBarPlugin;

impl Plugin for TopBarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, top_bar.in_set(UiPanels));
    }
}

/// Napis fazy na środku ekranu (D7): ostatnio widziana faza i runda, napis w toku (tekst,
/// początek wg zegara egui).
#[derive(Default)]
struct PhaseBanner {
    seen: Option<(Phase, u16)>,
    shown: Option<(String, f64)>,
}

// Nie zastępuj zwykłej linii stanu przy każdym szybkim potwierdzeniu.
// Odliczanie dotyczy wysłanej propozycji, nie oczekiwania na turę rywala.
#[derive(Default)]
struct HostWait(Option<f64>);

impl HostWait {
    fn seconds(&mut self, now: f64, pending: bool) -> Option<f64> {
        if !pending {
            self.0 = None;
            return None;
        }
        let elapsed = now - *self.0.get_or_insert(now);
        (elapsed >= 0.5).then_some(elapsed)
    }
}

/// Narastanie i gaśnięcie napisu fazy (s).
const BANNER_FADE_IN: f32 = 0.15;
const BANNER_FADE_OUT: f32 = 0.45;

impl PhaseBanner {
    /// Po zmianie fazy albo rundy zaczyna napis (nie przy pierwszej widzianej fazie, czyli po
    /// wczytaniu albo dołączeniu, i nie przy zamrożonym zegarze: tryb zrzutu, `Animations` off).
    fn update(&mut self, phase: Phase, round: u16, now: f64, instant: bool) {
        let cur = (phase, round);
        if let Some(prev) = self.seen
            && prev != cur
            && !instant
        {
            self.shown = Some((t::phase_banner(phase, round, prev.1 != round), now));
        }
        self.seen = Some(cur);
        if instant {
            self.shown = None;
        }
    }

    /// Tekst i widoczność 0..1 w chwili `now`; `None` po końcu.
    fn current(&mut self, now: f64, total: f32) -> Option<(&str, f32)> {
        let elapsed = (now - self.shown.as_ref()?.1) as f32;
        if elapsed >= total {
            self.shown = None;
            return None;
        }
        let a = anim::envelope(elapsed, total, BANNER_FADE_IN, BANNER_FADE_OUT);
        self.shown.as_ref().map(|(s, _)| (s.as_str(), a))
    }
}

/// Rzut o pierwszego gracza trwa (czyjkolwiek).
pub(super) fn first_player_rolling(state: &GameState) -> bool {
    state
        .rolls
        .values()
        .any(|r| matches!(r.spec, RollSpec::FirstPlayer))
}

pub(super) const DRAWING_MISSION: &str = "Drawing a random mission…";

/// Stan przycisku `Roll first player`: `None` = ukryty (wtedy `Next phase`), `Some(Err(powód))`
/// = wyszarzony.
pub fn roll_button(state: &GameState, me: PlayerId) -> Option<Result<(), String>> {
    let setup = state.phase == Phase::Setup
        && (!state.mission.ready()
            || state.obstacles.tokens.len() == 6 && !state.obstacles.ready());
    if (!setup && state.phase != Phase::Planning) || state.first_player.is_some() {
        return None;
    }
    if state.mission_rolling() {
        return Some(Err(DRAWING_MISSION.into()));
    }
    if first_player_rolling(state) {
        return Some(Err(t::ROLLING_FIRST_PLAYER.into()));
    }
    let probe = Action::RollCommit {
        spec: RollSpec::FirstPlayer,
        commit: [0; 32],
    };
    Some(rules::validate(state, me, &probe).map_err(|e| t::rule_reason(state, &e)))
}

/// Indeks bieżącej fazy na pasku faz (`None` w rozstawieniu).
pub fn phase_index(p: Phase) -> Option<usize> {
    match p {
        Phase::Setup => None,
        Phase::Planning => Some(0),
        Phase::System => Some(1),
        Phase::Activation => Some(2),
        Phase::Engagement => Some(3),
        Phase::End => Some(4),
    }
}

/// Rodzaj linii stanu (kolor kropki).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Error,
    Note,
    Blocked,
    Info,
}

/// Linia stanu: błąd, uwaga o danych gościa, powód blokady fazy albo pierwszy gracz.
pub fn status_line(
    names: &t::PlayerNames,
    state: &GameState,
    error: Option<&str>,
    note: Option<&str>,
) -> (StatusKind, String) {
    if let Some(e) = error {
        return (StatusKind::Error, e.to_string());
    }
    if let Some(n) = note {
        return (StatusKind::Note, n.to_string());
    }
    if let Some(player) = state.mission.must_forget() {
        return (
            StatusKind::Blocked,
            format!(
                "{} chooses a ship to discard Ancient Knowledge",
                names.get(player)
            ),
        );
    }
    if let Some(choice) = &state.devices.choice
        && !state.abilities.busy()
        && state.pending.is_empty()
    {
        use icewing_core::rules::devices::DevicePrompt;
        let player = names.get(choice.owner);
        let message = match choice.prompt {
            DevicePrompt::Order => {
                let count = choice.targets.len();
                let noun = if count == 1 { "device" } else { "devices" };
                format!("{player} · {count} {noun} remaining")
            }
            DevicePrompt::Second { .. } => format!("{player} · Thermal Detonators · 1 / 2"),
            DevicePrompt::Mine(id) | DevicePrompt::Seismic(id) => state
                .devices
                .token(id)
                .map(|d| t::device_label(names, d))
                .unwrap_or_else(|| format!("{player} · #{id}")),
        };
        return (StatusKind::Blocked, message);
    }
    if let Some(a) = &state.attack {
        let from = t::ship_label(state, a.attacker);
        let to = t::ship_label(state, a.defender);
        return (StatusKind::Info, format!("{from}  →  {to}"));
    }
    match rules::can_advance(state) {
        Err(e) => (StatusKind::Blocked, t::rule_reason(state, &e)),
        Ok(()) if state.phase == Phase::Setup => (StatusKind::Info, String::new()),
        Ok(()) => (StatusKind::Info, names.first(state.first_player)),
    }
}

fn status_color(th: &Theme, kind: StatusKind, first: Option<PlayerId>) -> Color32 {
    match kind {
        StatusKind::Error => th.col.danger,
        StatusKind::Note => th.col.info,
        StatusKind::Blocked => th.col.warning,
        StatusKind::Info => first.map_or(th.col.text_faint, |p| th.player(p.index() + 1)),
    }
}

fn link_color(th: &Theme, l: LinkState) -> Color32 {
    match l {
        LinkState::Live => th.col.success,
        LinkState::Syncing | LinkState::AwaitingDecision | LinkState::AwaitingData => {
            th.col.warning
        }
        LinkState::Offline => th.col.danger,
        LinkState::Stopped => th.col.text_faint,
    }
}

/// Mała kropka koloru w wierszu.
fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 3.0, color);
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn top_bar(
    mut contexts: EguiContexts,
    mut settings: ResMut<crate::data_update::AppSettings>,
    game: Res<Game>,
    layout: Res<Layout>,
    card: Res<CardData>,
    mut overlays: ResMut<Overlays>,
    mut inbox: ResMut<GameInbox>,
    mut measure: ResMut<Measure>,
    mut banner: Local<PhaseBanner>,
    mut host_wait: Local<HostWait>,
    mut was_over: Local<bool>,
    mut was_forgetting: Local<bool>,
    import: Res<crate::squad_ui::ImportState>,
    mut choices: Local<super::obstacles::Choices>,
    mut console: ResMut<super::console::ConsoleState>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        overlays.menu_button = None;
        overlays.stats = false;
        overlays.mission = false;
        overlays.obstacles = false;
        *choices = Default::default();
        *was_over = false;
        *was_forgetting = false;
        *banner = PhaseBanner::default();
        *host_wait = HostWait::default();
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let rect = layout.top_bar;
    let st = crate::manual::state(&game);
    let manual = s.manual();
    if st.phase != Phase::Setup {
        overlays.obstacles = false;
    }
    // Podsumowanie otwiera zatwierdzona faza, a nie pierwszy głos gracza.
    // Pozostaje dostępne pod wynikiem po przejściu do następnej rundy.
    if manual.is_none()
        && let Some((phase, round)) = banner.seen
        && (phase, round) != (st.phase, st.round)
        && (st.phase == Phase::End || phase == Phase::End)
    {
        // Stół ćwiczeniowy nie ma misji. Zamiast jej podsumowania gracz kończy trening.
        overlays.mission =
            !game.practice && st.phase == Phase::End && !st.mission.scenario.is_strike();
    }
    let forgetting = st.mission.must_forget() == Some(s.me());
    // Let the torpedo reach the port before its result covers the board.
    let finished = if st.mission.scenario.is_strike() && st.phase == Phase::Engagement {
        anim::open_for(
            &ctx,
            Id::new(("campaign_end", st.game_id)),
            st.mission.finished(),
            1.35,
        ) >= 1.
            && st.mission.finished()
    } else {
        st.mission.finished()
    };
    if finished && !*was_over && mission::conceded(st).is_some() {
        overlays.obstacles = false;
    }
    if manual.is_none() && ((finished && !*was_over) || (forgetting && !*was_forgetting)) {
        overlays.mission = true;
    }
    *was_forgetting = forgetting;
    *was_over = finished;
    // Napis fazy na środku (nie przechwytuje myszy; w trybie zrzutu go nie ma).
    let now = anim::now(&ctx);
    let waiting = host_wait.seconds(
        ctx.input(|i| i.time),
        s.is_live() && s.me() == PlayerId::Guest && s.pending_proposals() != 0,
    );
    if manual.is_none() {
        banner.update(st.phase, st.round, now, anim::clock(&ctx).instant());
    }
    if let Some((text, a)) = banner.current(now, th.dur.banner) {
        w::phase_banner(&ctx, text, a);
        ctx.request_repaint();
    }
    let mut out = Vec::new();
    let setup = Setup::current(s);
    let awaiting_squads = matches!(setup, Setup::Import | Setup::WaitingForSquad);
    // sync zapamiętuje import jako obsłużony. Zaczekaj, aż sesja może
    // przyjąć obie listy przeszkód po uzgodnieniu wsparcia i losowaniu.
    if manual.is_none()
        && st.phase == Phase::Setup
        && !crate::game::deploying_campaign(s)
        && !game.triggers.awaiting(s)
        && !st.mission_rolling()
    {
        if let Some(action) = choices.sync(st, s.me(), &import, s.is_live_game()) {
            out.push(GameCmd::Propose(action));
        }
        // Po pierwszym losowaniu nie zamykaj okna z wynikiem pod ręką gracza.
        // Po zamknięciu lub rzucie o pierwszeństwo przechodzimy do kolejnego kroku.
        let reviewing_draw = overlays.mission
            && st.first_player.is_none()
            && !first_player_rolling(st)
            && st.mission_draw().is_some();
        if !import.open && measure.tool == Tool::None && !reviewing_draw {
            choices.follow(setup, s.me(), &mut overlays);
        }
    }
    let (kind, text) = match measure.tool {
        _ if crate::game::deploying_campaign(s)
            && game.error.is_none()
            && card.guest_note.is_none() =>
        {
            (
                StatusKind::Info,
                if s.is_live() {
                    "Preparing formations"
                } else {
                    "Waiting for opponent"
                }
                .to_owned(),
            )
        }
        _ if let Some(d) = manual => (StatusKind::Info, crate::manual::status(d, &game)),
        _ if measure.templates.held() => (
            StatusKind::Info,
            if crate::mobile::touch_ui() {
                "Tap to place · Rotate in Tools"
            } else {
                "Place template · Q/E rotate · Shift 1° · Del return · Esc cancel"
            }
            .into(),
        ),
        _ if let Some(seconds) = waiting
            && game.error.is_none() =>
        {
            (
                StatusKind::Info,
                format!("Waiting for host · {seconds:.1} s"),
            )
        }
        _ if st.mission_rolling() && game.error.is_none() => (
            StatusKind::Info,
            "Waiting for both players to finish the draw".into(),
        ),
        Tool::Obstacle(grab) if game.error.is_none() => {
            let hint = if crate::mobile::touch_ui() {
                "Rotate in Tools"
            } else if grab.dragging() {
                t::OBSTACLE_SETUP
            } else {
                t::ROTATE_SETUP
            };
            (StatusKind::Info, hint.to_owned())
        }
        Tool::Satellite { heading, .. } if game.error.is_none() => (
            StatusKind::Info,
            format!(
                "{}° · {}",
                heading / 1000,
                if crate::mobile::touch_ui() {
                    "Rotate in Tools"
                } else {
                    t::ROTATE_SETUP
                }
            ),
        ),
        Tool::Buoy { heading, .. } if game.error.is_none() => (
            StatusKind::Info,
            format!(
                "{}° · {}",
                heading / 1000,
                if crate::mobile::touch_ui() {
                    "Rotate in Tools"
                } else {
                    t::BUOY_SETUP
                }
            ),
        ),
        _ if game.error.is_none()
            && card.guest_note.is_none()
            && let Some(message) = setup.status(s.me(), &game.names) =>
        {
            (StatusKind::Info, message)
        }
        _ if game.error.is_none()
            && card.guest_note.is_none()
            && s.is_live_game()
            && let Some(ship) = rules::action_required(st) =>
        {
            (
                StatusKind::Blocked,
                t::rule_reason(st, &rules::RuleError::ActionRequired { ship }),
            )
        }
        _ if game.error.is_none()
            && card.guest_note.is_none()
            && s.is_live_game()
            && st.phase == Phase::Planning
            && st.first_player.is_none()
            && matches!(
                rules::can_advance(st),
                Err(rules::RuleError::FirstPlayerMissing)
            ) =>
        {
            (
                StatusKind::Info,
                if first_player_rolling(st) {
                    t::ROLLING_FIRST_PLAYER.into()
                } else {
                    "Both players confirm to roll for first player".into()
                },
            )
        }
        _ => status_line(
            &game.names,
            st,
            game.error.as_deref(),
            card.guest_note.as_deref(),
        ),
    };
    if crate::mobile::touch_ui() {
        let drawer = Id::new("touch_match");
        let mut open = ctx.data(|d| d.get_temp::<bool>(drawer).unwrap_or_default());
        let narrow = rect.width() < 520.;
        let separate_status = rect.height() > super::touch::BAR;
        let mut row = rect;
        if separate_status {
            row.max.y = row.min.y + super::touch::BAR;
            let status = egui::Rect::from_min_max(row.left_bottom(), rect.max);
            w::panel_at(
                &ctx,
                Id::new("touch_status"),
                status,
                egui::Frame::new().fill(th.col.panel),
                |ui| {
                    let color = status_color(th, kind, st.first_player);
                    let label = w::fit_name(
                        ui.painter(),
                        &text,
                        th.small_strong(),
                        color,
                        status.width() - 12.,
                    );
                    ui.painter()
                        .galley(status.center() - label.size() * 0.5, label, color);
                },
            );
        }
        w::panel_at(
            &ctx,
            Id::new("touch_top"),
            row,
            egui::Frame::new()
                .fill(th.col.panel)
                .inner_margin(egui::Margin::symmetric(3, 0)),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    let menu = w::icon_button(ui, Glyph::Menu, t::MENU);
                    overlays.menu_button = Some(menu.rect);
                    if menu.clicked() {
                        overlays.menu = !overlays.menu;
                        open = false;
                    }
                    let caption = format!("{} · {}", round_label(st), t::phase_name(st.phase));
                    let phase = ui.add(button(Kind::Secondary, &caption).small().selected(open));
                    if phase.clicked() {
                        open = !open;
                    }
                    if !narrow && clock::show(ui, s) {
                        out.push(GameCmd::PauseClock(!s.clock_paused()));
                    }
                    egui::ScrollArea::horizontal()
                        .id_salt("touch_step")
                        .auto_shrink([false, false])
                        .min_scrolled_width(0.)
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                if game.solo.is_some() && !game.practice {
                                    bot_mode(ui, &mut settings);
                                }
                                if !s.clock_paused()
                                    && let Some(prompt) =
                                        game.solo.as_ref().and_then(|ai| ai.prompt(st.seq))
                                {
                                    ui.push_id(("bot_step", st.game_id, st.seq), |ui| {
                                        bot_step(ui, prompt, st, &mut out)
                                    });
                                }

                                if right_group(
                                    ui,
                                    s,
                                    &game,
                                    &mut measure,
                                    &mut out,
                                    setup,
                                    &mut overlays,
                                ) {
                                    overlays.mission = false;
                                    overlays.obstacles = false;
                                }
                                if !separate_status && !narrow && !text.is_empty() {
                                    ui.colored_label(
                                        status_color(th, kind, st.first_player),
                                        &text,
                                    );
                                }
                            });
                        });
                });
            },
        );
        if open {
            egui::Window::new("Match")
                .id(drawer)
                .open(&mut open)
                .default_pos(egui::pos2(5., rect.bottom() + 2.))
                .collapsible(false)
                .resizable(true)
                .vscroll(true)
                .max_height((ctx.content_rect().height() - 144.).max(92.))
                .show(&ctx, |ui| {
                    ui.set_width((rect.width() - 48.).clamp(210., 370.));
                    if !text.is_empty() {
                        ui.colored_label(status_color(th, kind, st.first_player), &text);
                    }
                    ui.horizontal_wrapped(|ui| {
                        game_details(
                            ui,
                            s,
                            &game,
                            &mut overlays,
                            &mut measure,
                            &mut out,
                            &mut console,
                            awaiting_squads,
                        );
                    });
                });
        }
        ctx.data_mut(|d| d.insert_temp(drawer, open && !overlays.mission && !overlays.obstacles));
    } else {
        let frame = egui::Frame::new()
            .fill(th.col.panel)
            .inner_margin(egui::Margin::symmetric(th.sp.sm as i8, 0));
        w::panel_at(&ctx, Id::new("ui2_top_bar"), rect, frame, |ui| {
            ui.painter()
                .hline(rect.x_range(), rect.max.y - 0.5, th.border_stroke());
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.sm;
                // Prawa strona najpierw: lewa dostaje to, co zostanie (linia stanu się skraca).
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if right_group(ui, s, &game, &mut measure, &mut out, setup, &mut overlays) {
                        overlays.mission = false;
                        overlays.obstacles = false;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let menu = w::icon_button(ui, Glyph::Menu, t::MENU);
                        overlays.menu_button = Some(menu.rect);
                        if menu.clicked() {
                            overlays.menu = !overlays.menu;
                        }
                        // The normal details and the manual toolbar share a single row.
                        // On smaller windows keep match details behind the score.
                        if let Some(d) = manual
                            && ui.available_width() < 660.
                        {
                            if ui.available_width() > 425. {
                                link_chip(ui, th, s, &game);
                            }
                            if ui.available_width() > 280. && clock::show(ui, s) {
                                out.push(GameCmd::PauseClock(!s.clock_paused()));
                            }
                            crate::manual::score(ui, &game, d, &mut out);
                            let caption =
                                format!("{} · {}  |  {}", st.round, t::phase_name(st.phase), text);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&caption)
                                        .font(th.body_strong())
                                        .color(th.col.accent),
                                )
                                .truncate(),
                            )
                            .on_hover_text(caption);
                            return;
                        }
                        game_details(
                            ui,
                            s,
                            &game,
                            &mut overlays,
                            &mut measure,
                            &mut out,
                            &mut console,
                            awaiting_squads,
                        );
                        if game.solo.is_some() && !game.practice {
                            bot_mode(ui, &mut settings);
                        }
                        if !s.clock_paused()
                            && let Some(prompt) =
                                game.solo.as_ref().and_then(|ai| ai.prompt(st.seq))
                        {
                            ui.push_id(("bot_step", st.game_id, st.seq), |ui| {
                                bot_step(ui, prompt, st, &mut out)
                            });
                        }
                        ui.add_space(th.sp.xs);
                        w::divider_v(ui, 20.0);
                        ui.add_space(th.sp.xs);
                        match phase_index(st.phase) {
                            // Manual bot pace can leave little room before Undo.
                            // Keep the round and phase together in that space.
                            Some(_)
                                if st.mission.scenario.is_campaign()
                                    && ui.available_width() < 260. =>
                            {
                                let caption =
                                    format!("{} · {}", round_label(st), t::phase_name(st.phase));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&caption)
                                            .font(th.body_strong())
                                            .color(th.col.accent),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!("{caption}\n{text}"));
                                if ui.available_width() < 65. {
                                    return;
                                }
                            }
                            Some(i) => {
                                ui.label(w::caption_text(ui, t::ROUND));
                                ui.label(
                                    RichText::new(round_label(st))
                                        .font(th.heading())
                                        .color(th.col.text),
                                );
                                ui.add_space(th.sp.sm);
                                // Cały pasek faz zostawia także miejsce na powód blokady.
                                if ui.available_width() >= 640. {
                                    w::phase_track(ui, Id::new("ui2_phase"), &t::PHASES, i);
                                } else {
                                    ui.label(
                                        RichText::new(t::phase_name(st.phase))
                                            .font(th.body_strong())
                                            .color(th.col.accent),
                                    );
                                }
                            }
                            None => {
                                w::phase_track(
                                    ui,
                                    Id::new("ui2_phase_setup"),
                                    &[t::phase_name(Phase::Setup)],
                                    0,
                                );
                            }
                        }
                        ui.add_space(th.sp.md);
                        if !text.is_empty() {
                            if waiting.is_some() && game.error.is_none()
                                || kind == StatusKind::Note && card.is_fetching()
                            {
                                crate::ui2::widgets::busy(ui);
                            } else {
                                dot(ui, status_color(th, kind, st.first_player));
                            }
                            let color = match kind {
                                StatusKind::Error => th.col.danger,
                                _ => th.col.text_muted,
                            };
                            ui.add(
                                egui::Label::new(RichText::new(&text).font(th.body()).color(color))
                                    .truncate(),
                            )
                            .on_hover_text(text);
                        }
                    });
                });
            });
        });
    }
    crate::manual::show(&ctx, &game, s, &mut out);
    let covered =
        manual.is_some() || overlays.stats || import.open || super::obstacles::covered(&overlays);
    if overlays.obstacles && !covered {
        super::obstacles::window(&ctx, &mut overlays.obstacles, choices.editing(), |ui| {
            if let Some(tool) = choices.panel(ui, st, s.me(), &game.names, &mut out) {
                measure.tool = tool;
            }
        });
    } else if overlays.mission && !covered {
        let choosing = setup == Setup::Mission;
        let window = egui::Window::new(if st.mission.scenario.is_campaign() {
            match st.mission.scenario {
                Scenario::Trilogy(_) => "AI Made · Mission score",
                Scenario::Coruscant => "Campaign · Siege of Coruscant",
                Scenario::Endor => "Campaign · Battle Over Endor",
                _ => "Campaign · Battle of Yavin",
            }
        } else if st.mission.scenario == Scenario::Blitzwing {
            "Mission · Blitzwing"
        } else if choosing && s.me() == PlayerId::Host {
            "Choose a mission"
        } else {
            "Mission · XWA 50P"
        })
        // A scrolled score history must not hide a new mandatory choice.
        .id(if forgetting {
            Id::new(("discard_knowledge", st.game_id, st.round))
        } else if st.mission.finished() {
            Id::new(("final_score", st.game_id))
        } else if choosing {
            Id::new("mission_choice")
        } else {
            Id::new("mission_score")
        })
        .order(egui::Order::Foreground)
        .open(&mut overlays.mission)
        .resizable(true)
        .collapsible(false);
        let window = if choosing {
            window.default_pos(ctx.content_rect().center() - vec2(180., 140.))
        } else if st.mission.scenario.is_strike() {
            let height = if st.mission.finished() { 315. } else { 410. };
            window
                .default_pos(ctx.content_rect().center() - vec2(183., height / 2. + 22.))
                .vscroll(true)
                .default_height(height)
                .max_height((ctx.content_rect().height() - 90.).max(140.))
        } else {
            window
                .default_pos(ctx.content_rect().center() - vec2(185.0, 246.0))
                .hscroll(crate::mobile::touch_ui())
                .vscroll(true)
                .default_height(490.)
                .max_height((ctx.content_rect().height() - 100.).max(200.))
        };
        window.show(&ctx, |ui| {
            mission_panel(
                ui,
                st,
                s.me(),
                &game,
                s.is_live_game(),
                roll_busy(s, &game),
                &mut out,
            );
            if !st.mission_rolling()
                && ((st.phase == Phase::Setup
                    && !st.mission.ready()
                    && setup.label(s.me()).is_none())
                    || st.mission.dropping().is_some())
            {
                ui.separator();
                if let Some(state) = roll_button(st, s.me()) {
                    roll_ui(ui, state, s, &game, &mut out);
                } else if placement_ui(ui, st, s.me(), &game.names, &mut measure) {
                    ui.close_kind(egui::UiKind::Window);
                }
            }
        });
    }
    inbox.0.extend(out);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn game_details(
    ui: &mut Ui,
    s: &Session,
    game: &Game,
    overlays: &mut Overlays,
    measure: &mut Measure,
    out: &mut Vec<GameCmd>,
    console: &mut super::console::ConsoleState,
    awaiting_squads: bool,
) {
    let st = s.state();
    let th = theme::of(ui);
    link_chip(ui, th, s, game);
    if (!crate::mobile::touch_ui() || ui.ctx().content_rect().width() < 520.) && clock::show(ui, s)
    {
        out.push(GameCmd::PauseClock(!s.clock_paused()));
    }
    luck::button(
        ui,
        &mut overlays.stats,
        game.dice_stats.totals(),
        PlayerId::ALL.map(|p| game.names.get(p)),
    );
    if let Some(d) = s.manual() {
        crate::manual::score(ui, game, d, out);
        return;
    }
    if crate::game::deploying_campaign(s) {
        if let Some(battle) = s.campaign() {
            ui.label(t::scenario_name(battle));
        }
        return;
    }
    reserve_menu(ui, st, s.me(), measure, out);
    let mut carriers = crate::measure::buoy_carriers(st, s.me()).peekable();
    if carriers.peek().is_some() || st.devices.tokens.iter().any(|d| d.kind.is_remote()) {
        ui.menu_button("Remotes", |ui| {
            for ship in carriers {
                let active = matches!(measure.tool, Tool::Buoy { ship: id, .. } if id == ship);
                if ui
                    .selectable_label(active, t::place_buoy(st, ship))
                    .on_hover_text(t::BUOY_SETUP)
                    .clicked()
                {
                    measure.tool = if active {
                        Tool::None
                    } else {
                        Tool::Buoy { ship, heading: 0 }
                    };
                    overlays.mission = false;
                    overlays.obstacles = false;
                    ui.close();
                }
            }
            for d in st.devices.tokens.iter().filter(|d| d.kind.is_remote()) {
                ui.label(t::device_label(&game.names, d));
                if d.owner == s.me()
                    && d.kind.is_team()
                    && super::console::team_buttons(ui, s, d, console, out)
                {
                    ui.close();
                }
                if d.owner != s.me() || d.kind != icewing_core::geometry::device::DeviceKind::Drk1 {
                    continue;
                }
                ui.label("Guide heading · speed 2");
                for guide in 0..5 {
                    let deg =
                        (d.pose.heading + 180_000 + i32::from(guide) * 72_000).rem_euclid(360_000);
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{:03.0}°", f64::from(deg) / 1000.));
                        use icewing_core::geometry::Direction::*;
                        for (label, bank) in [
                            ("Bank L", Some(Left)),
                            ("Straight", None),
                            ("Bank R", Some(Right)),
                        ] {
                            if ui.button(label).clicked() {
                                out.push(GameCmd::Propose(Action::RelocateProbe {
                                    device: d.id,
                                    guide,
                                    bank,
                                }));
                                ui.close();
                            }
                        }
                    });
                }
            }
        });
    }
    let label = mission_button_label(st);
    if ui
        .add(
            button(Kind::Secondary, &label)
                .small()
                .disabled(awaiting_squads.then_some(t::SQUADS_REQUIRED))
                .selected(overlays.mission),
        )
        .on_hover_ui(|ui| {
            ui.label(mission_title(st));
            if st.mission.scenario.is_strike() {
                if s.me() == PlayerId::Guest {
                    ui.label(t::campaign_defense(st.mission.scenario));
                    return;
                }
                ui.label(match st.mission.scenario {
                    Scenario::Coruscant => "Extract the Chancellor by the end of round 8.",
                    Scenario::Endor => "Destroy the bridge by the end of round 8.",
                    _ => "Destroy the exhaust port by the end of round 8.",
                });
                return;
            }
            ui.label(format!(
                "{}  {}  –  {}  {}",
                game.names.get(PlayerId::Host),
                st.players[0].score,
                st.players[1].score,
                game.names.get(PlayerId::Guest)
            ));
        })
        .clicked()
    {
        overlays.mission = !overlays.mission;
        overlays.obstacles = false;
    }
    if st.phase == Phase::Setup
        && ui
            .add(
                button(Kind::Secondary, t::OBSTACLES)
                    .small()
                    .disabled(awaiting_squads.then_some(t::SQUADS_REQUIRED))
                    .selected(overlays.obstacles),
            )
            .clicked()
    {
        overlays.obstacles = !overlays.obstacles;
        overlays.mission = false;
        if matches!(measure.tool, Tool::Obstacle(_)) {
            measure.tool = Tool::None;
        }
    }
}

fn deploy_menu(ui: &mut Ui, st: &GameState, id: u32, out: &mut Vec<GameCmd>) {
    let Some(c) = st.reserve.ship(id).and_then(|s| s.card.as_ref()) else {
        return;
    };
    ui.horizontal(|ui| {
        for (rear, label) in [(false, "Front guides"), (true, "Rear guides")] {
            ui.menu_button(label, |ui| {
                for item in &c.dial {
                    let maneuver = item.maneuver;
                    let label = format!(
                        "{} · {}",
                        t::maneuver_name(&maneuver),
                        t::difficulty_name(item.difficulty)
                    );
                    let mut deploy = |ui: &mut Ui, maneuver| {
                        out.push(GameCmd::Propose(Action::Deploy {
                            ship: id,
                            rear,
                            maneuver,
                        }));
                        ui.close();
                    };
                    if maneuver.tallon_offset().is_some() {
                        ui.menu_button(label, |ui| {
                            for (offset, _, name) in super::action_bar::ALIGNMENTS {
                                if ui.button(name).clicked() {
                                    deploy(ui, maneuver.with_tallon_offset(offset));
                                }
                            }
                        });
                    } else if ui.button(label).clicked() {
                        deploy(ui, maneuver);
                    }
                }
            });
        }
    });
}

fn reserve_menu(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    measure: &mut Measure,
    out: &mut Vec<GameCmd>,
) {
    let carrier = st.ships.values().any(|s| {
        s.card.as_ref().is_some_and(|c| {
            c.upgrades.iter().any(|u| {
                matches!(
                    u.card.xws.as_str(),
                    "ghost" | "houndstooth" | "landosmillenniumfalcon"
                )
            })
        })
    });
    if !carrier && st.reserve.ships().next().is_none() {
        return;
    }
    ui.menu_button("Reserve", |ui| {
        for (&ship, s) in st.reserve.ships() {
            if let Some(c) = st.reserve.carrier(ship) {
                ui.label(format!(
                    "{} · aboard {}",
                    t::ship_label(st, ship),
                    t::ship_label(st, c)
                ));
                ui.label(t::ship_label_health(
                    s.counter(icewing_core::state::Counter::Hull),
                    s.counter(icewing_core::state::Counter::Shields),
                ));
                if s.owner == me
                    && st.ship(c).and_then(|s| s.card.as_ref()).is_some_and(|c| {
                        c.upgrades
                            .iter()
                            .any(|u| u.card.xws == "landosmillenniumfalcon")
                    })
                {
                    ui.horizontal(|ui| {
                        ui.label("Use shuttle shields first");
                        for count in 0..=s.counter(icewing_core::state::Counter::Shields).min(10) {
                            if ui
                                .selectable_label(
                                    st.reserve.shared_shields(c) == count,
                                    count.to_string(),
                                )
                                .clicked()
                            {
                                out.push(GameCmd::Propose(Action::ShareShields {
                                    carrier: c,
                                    count,
                                }));
                                ui.close();
                            }
                        }
                    });
                }
                if s.owner == me && st.reserve.emergency().is_none() {
                    deploy_menu(ui, st, ship, out);
                }
                ui.separator();
            } else {
                ui.label(format!("{} · in reserve", t::ship_label(st, ship)));
            }
        }
        for (&ship, _) in st
            .ships
            .iter()
            .filter(|(_, s)| s.owner == me && s.card.is_some())
        {
            ui.menu_button(format!("Dock {}", t::ship_label(st, ship)), |ui| {
                for (&carrier, _) in st
                    .ships
                    .iter()
                    .filter(|&(id, s)| *id != ship && s.owner == me && s.card.is_some())
                {
                    if ui.button(t::ship_label(st, carrier)).clicked() {
                        out.push(GameCmd::Propose(Action::Dock { ship, carrier }));
                        ui.close();
                    }
                }
            });
        }
    });
    if let Some(ship) = rules::reserve::required(st) {
        if st.reserve.ship(ship).is_some_and(|s| s.owner == me) {
            if let Tool::Reinforcement { heading, .. } = measure.tool {
                let rotate = if crate::mobile::touch_ui() {
                    "Tools"
                } else {
                    "Q / E"
                };
                ui.label(format!("{rotate} · {}°", heading / 1000));
            } else if ui
                .button(format!("Place {}", t::ship_label(st, ship)))
                .clicked()
            {
                measure.tool = Tool::Reinforcement {
                    ship,
                    heading: if me == PlayerId::Host { 0 } else { 180000 },
                };
            }
        } else {
            ui.label("Waiting for deployment");
        }
    }
    let Some(id) = st.reserve.emergency() else {
        return;
    };
    egui::Window::new("Emergency deployment")
        .id(Id::new("emergency_deployment"))
        .default_pos(ui.ctx().content_rect().center() - vec2(160., 100.))
        .collapsible(false)
        .resizable(true)
        .show(ui.ctx(), |ui| {
            ui.label(t::ship_label(st, id));
            if st.reserve.ship(id).is_none_or(|s| s.owner != me) {
                ui.label("Waiting for your opponent");
            } else if st.reserve.needs_damage() == Some(id) {
                if ui
                    .add_enabled(
                        st.rolls.is_empty(),
                        egui::Button::new("Roll 1 critical damage"),
                    )
                    .clicked()
                {
                    out.push(GameCmd::Roll(vec![RollSpec::Damage {
                        ship: id,
                        hits: 0,
                        crits: 1,
                    }]));
                }
            } else {
                deploy_menu(ui, st, id, out);
                ui.separator();
                if ui.button("Do not deploy · destroy shuttle").clicked() {
                    out.push(GameCmd::Propose(Action::Abandon { ship: id }));
                }
            }
        });
}

fn round_breakdown(ui: &mut Ui, st: &GameState, round: u16, me: PlayerId, names: &t::PlayerNames) {
    let th = theme::of(ui);
    for player in PlayerId::ALL {
        let Some(row) = st.mission.round_score(round, player) else {
            continue;
        };
        let color = th.player(player.index() + 1);
        let suffix = if player == me { " · You" } else { "" };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{:+}", row.earned))
                    .font(th.heading())
                    .color(color),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{}{suffix}", names.get(player)))
                        .font(th.body_strong())
                        .color(color),
                )
                .truncate(),
            );
        });
        egui::Grid::new(("earned", round, player.index()))
            .num_columns(2)
            .min_col_width(32.)
            .spacing([th.sp.sm, 3.])
            .show(ui, |ui| {
                let mut line = |points: i32, reason: &str| {
                    ui.label(RichText::new(format!("{points:+}")).font(th.body_strong()));
                    ui.add_sized([276., 18.], egui::Label::new(reason).truncate())
                        .on_hover_text(reason);
                    ui.end_row();
                };
                if round == 1 {
                    line(0, "Objectives start in round 2");
                } else {
                    let scenario = t::scenario_name(st.mission.scenario);
                    line(row.objectives, &format!("Objectives · {scenario}"));
                }
                for ship in &row.ships {
                    let reason = if ship.points < 0 {
                        "Adjustment"
                    } else if ship.full {
                        "Destroyed or fled"
                    } else {
                        "Half points"
                    };
                    line(
                        ship.points,
                        &format!("{reason} · #{} {}", ship.ship, ship.name),
                    );
                }
                for (points, reason) in [
                    (row.deficit, "Squad deficit"),
                    (-row.withheld, "Points lost"),
                    (row.reclaimed, "Points on cards"),
                ] {
                    if points != 0 {
                        line(points, reason);
                    }
                }
            });
        ui.add_space(th.sp.xs);
    }
}

fn round_label(st: &GameState) -> String {
    if st.mission.scenario.is_campaign() {
        format!("{}/{}", st.round, mission::campaign::LAST_ROUND)
    } else {
        st.round.to_string()
    }
}

fn mission_button_label(st: &GameState) -> String {
    if st.mission.scenario.is_strike() {
        return match st.mission.scenario {
            Scenario::Coruscant => "Coruscant",
            Scenario::Endor => "Endor",
            _ => "Yavin",
        }
        .into();
    }
    if st.phase != Phase::Setup {
        return format!("{}  –  {}", st.players[0].score, st.players[1].score);
    }
    if st.mission_rolling() || st.mission_draw().is_some() {
        "Mission · Random".into()
    } else {
        "Mission".into()
    }
}

fn mission_title(st: &GameState) -> String {
    if st.mission_rolling() {
        DRAWING_MISSION.into()
    } else if let Some(draw) = st.mission_draw() {
        format!(
            "Random mission #{draw} · {}",
            t::scenario_name(st.mission.scenario)
        )
    } else if st.mission.scenario == Scenario::Manual {
        "Mission and scoring".into()
    } else {
        t::scenario_name(st.mission.scenario).into()
    }
}

fn campaign_panel(ui: &mut Ui, st: &GameState, me: PlayerId, out: &mut Vec<GameCmd>) {
    use mission::campaign::{self, LAST_ROUND, Target};

    let th = theme::of(ui);
    let over = st.mission.finished();
    let scenario = st.mission.scenario;
    let republic = scenario == Scenario::Coruscant;
    let carrier = campaign::carrier(st);
    let generators = [Target::Port, Target::Starboard].map(|t| campaign::destroyed(st, t));
    let (host, guest) = if republic {
        ("Republic", "Separatists")
    } else {
        ("Rebels", "Empire")
    };
    let (title, detail, color) = if over {
        let won = mission::result(st).and_then(|r| r.winner()) == Some(PlayerId::Host);
        let title = match (republic, won) {
            (true, true) => "Republic victory",
            (true, false) => "Separatist victory",
            (false, true) => "Rebel victory",
            (false, false) => "Imperial victory",
        };
        let wiped = mission::score(st, PlayerId::Host).remaining == 0;
        let detail = match (scenario, won, wiped) {
            (Scenario::Yavin, true, _) => "The Death Star is destroyed. Yavin is safe.",
            (Scenario::Yavin, false, true) => {
                "The last Rebel fighter is gone. The station survived."
            }
            (Scenario::Yavin, false, false) => {
                "Time ran out. The Death Star fired on the Rebel base."
            }
            (Scenario::Coruscant, true, _) => "The Chancellor has reached the Republic fleet.",
            (Scenario::Coruscant, false, true) => {
                "The last Republic ship is gone. The rescue failed."
            }
            (Scenario::Coruscant, false, false) => {
                "Time ran out before the Chancellor reached safety."
            }
            (_, true, _) => "The bridge is destroyed. The Imperial flagship is out of the battle.",
            (_, false, true) => "The last Rebel fighter is gone. The bridge survived.",
            (_, false, false) => "The bridge survived the assault.",
        };
        (
            title,
            detail,
            if won == (me == PlayerId::Host) {
                th.col.success
            } else {
                th.col.danger
            },
        )
    } else if me == PlayerId::Guest {
        let title = match scenario {
            Scenario::Coruscant if carrier.is_some() => "Intercept the carrier",
            Scenario::Coruscant => "Defend the rescue site",
            Scenario::Endor if generators == [true, true] => "Bridge exposed",
            Scenario::Endor => "Defend the generators",
            _ if st.round < mission::yavin::FIRST_SHOT => "Guard the trench",
            _ => "Exhaust port exposed",
        };
        (title, t::campaign_defense(scenario), th.col.shield)
    } else {
        match scenario {
            Scenario::Coruscant if carrier.is_some() => (
                "Return to the fleet",
                "End a round with the carrier inside the blue zone.",
                th.col.shield,
            ),
            Scenario::Coruscant => (
                "Rescue the Chancellor",
                "The amber circle marks the pickup site.",
                th.col.warning,
            ),
            Scenario::Endor if generators == [true, true] => (
                "Bridge exposed",
                "The red circle marks the final target.",
                th.col.danger,
            ),
            Scenario::Endor => (
                "Disable the shields",
                "Destroy both generators in either order.",
                th.col.warning,
            ),
            _ if st.round < mission::yavin::FIRST_SHOT => (
                "Approach",
                "The exhaust port opens in round 3.",
                th.col.shield,
            ),
            _ if st.round == LAST_ROUND => (
                "Final approach",
                "This is the last round before the station fires.",
                th.col.danger,
            ),
            _ => ("Trench run", "The exhaust port is open.", th.col.warning),
        }
    };
    ui.label(RichText::new(title).font(th.heading()).color(color));
    ui.label(detail);
    if let Some(id) = carrier {
        ui.label(
            RichText::new(format!("Carrier · {}", t::ship_label(st, id))).color(th.col.shield),
        );
    }
    if scenario == Scenario::Endor {
        ui.horizontal_wrapped(|ui| {
            for (name, down) in ["Port", "Starboard"].into_iter().zip(generators) {
                let (status, color) = if down {
                    (
                        "down",
                        if me == PlayerId::Host {
                            th.col.success
                        } else {
                            th.col.danger
                        },
                    )
                } else {
                    (
                        "online",
                        if me == PlayerId::Host {
                            th.col.warning
                        } else {
                            th.col.success
                        },
                    )
                };
                w::chip(ui, &format!("{name} · {status}"), Some(color));
            }
        });
    }
    ui.add_space(th.sp.xs);
    let gap = 3.;
    let width = (ui.available_width() + gap) / f32::from(LAST_ROUND) - gap;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for round in 1..=LAST_ROUND {
            let (r, _) = ui.allocate_exact_size(vec2(width, 5.), egui::Sense::hover());
            ui.painter().rect_filled(
                r,
                1.,
                if st.round >= round {
                    color
                } else {
                    th.col.raised
                },
            );
        }
    });
    ui.label(w::caption_text(
        ui,
        &format!(
            "Round {} · {}",
            round_label(st),
            match scenario {
                Scenario::Coruscant => "Extraction window",
                Scenario::Endor => "Assault window",
                _ => "Death Star countdown",
            }
        ),
    ));
    let count = |player| {
        st.ships
            .values()
            .filter(|s| s.owner == player && !rules::destroyed(s))
            .count()
    };
    ui.horizontal(|ui| {
        w::chip(
            ui,
            &format!("{host} · {}", count(PlayerId::Host)),
            Some(th.col.danger),
        );
        w::chip(
            ui,
            &format!("{guest} · {}", count(PlayerId::Guest)),
            Some(th.col.shield),
        );
    });
    if !over {
        ui.separator();
        let rules = if me == PlayerId::Host {
            t::campaign_rules(scenario)
        } else {
            match scenario {
                Scenario::Coruscant => {
                    "Republic ships can rescue the Chancellor in the amber circle with 2 successes. The blue ring marks the carrier.\nThe Republic wins if the carrier ends a round inside the blue zone. If you destroy the carrier, another rescue is possible."
                }
                Scenario::Endor => {
                    "The Rebels need 2 successes per generator. Once both fall, 3 successes against the bridge win the battle immediately.\nThe green checks on the table mark destroyed targets."
                }
                _ => {
                    "From round 3, Rebels can fire a proton shot from the amber zone facing the port. Three successes destroy the station.\nFrom round 2, Rebels outside the trench on your half gain stress at round end."
                }
            }
        };
        for line in rules.lines() {
            ui.label(line);
        }
    }
    if !over && me == PlayerId::Guest {
        ui.label("The attacker rolls four dice and can spend Focus before rolling. You win if the attacking fleet is eliminated at round end or the objective remains incomplete after round 8.");
    }
    let mut shots = st
        .roll_results
        .values()
        .rev()
        .filter_map(|r| crate::game::MissionRoll::read(&r.outcome))
        .peekable();
    if shots.peek().is_some() {
        ui.separator();
        w::caption(
            ui,
            match scenario {
                Scenario::Coruscant => "Rescue attempts",
                Scenario::Endor => "Strikes",
                _ => "Proton shots",
            },
        );
        for roll in shots {
            ui.label(t::ship_label(st, roll.ship));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.xs;
                for &face in roll.faces {
                    let (slot, response) =
                        ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
                    super::dice::face_icon(ui.painter(), slot, face, th.col.danger);
                    response.on_hover_text(t::face(face));
                }
                ui.label(t::mission_roll_result(roll));
            });
        }
    }
    if over {
        ui.add_space(th.sp.sm);
        if ui
            .add(button(Kind::Primary, "Back to menu").min_width(ui.available_width()))
            .clicked()
        {
            out.push(GameCmd::Leave);
            ui.close_kind(egui::UiKind::Window);
        }
    }
}

fn mission_panel(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    game: &Game,
    live: bool,
    busy: bool,
    out: &mut Vec<GameCmd>,
) {
    let th = theme::of(ui);
    let names = &game.names;
    let scenario = st.mission.scenario;
    ui.set_width((ui.ctx().content_rect().width() - 36.).clamp(1., 338.));
    if let Some(player) = mission::conceded(st) {
        ui.heading(names.result(Some(player.opponent())));
        ui.label(format!("{} conceded the game.", names.get(player)));
        ui.add_space(th.sp.sm);
        luck::panel(
            ui,
            game.dice_stats.totals(),
            PlayerId::ALL.map(|p| names.get(p)),
        );
        if ui
            .add(button(Kind::Primary, "Back to menu").min_width(ui.available_width()))
            .clicked()
        {
            out.push(GameCmd::Leave);
            ui.close_kind(egui::UiKind::Window);
        }
        return;
    }
    if scenario.is_strike() {
        campaign_panel(ui, st, me, out);
        return;
    }
    if live && st.phase == Phase::Setup && !st.squads_ready() {
        ui.label(t::SQUADS_REQUIRED);
        return;
    }
    if live && st.phase == Phase::Setup && !scenario.is_campaign() && st.obstacles.tokens.len() != 6
    {
        ui.label("Both players must choose three obstacles first.");
        return;
    }
    if st.mission_rolling() {
        ui.horizontal(|ui| {
            crate::ui2::widgets::busy(ui);
            ui.label(RichText::new(DRAWING_MISSION).font(th.body_strong()));
        });
        w::muted(ui, "Waiting for both players to finish the draw.");
        return;
    }
    let draw = st.mission_draw();
    if let Some(number) = draw {
        ui.label(
            RichText::new(format!("Random mission #{number}"))
                .font(th.small_strong())
                .color(th.col.accent),
        );
        ui.label(RichText::new(t::scenario_name(scenario)).font(th.heading()));
    }
    let before_roll = st.first_player.is_none() && !first_player_rolling(st);
    if st.phase == Phase::Setup
        && !scenario.is_campaign()
        && me == PlayerId::Host
        && (!live || before_roll)
    {
        let choosing = live && scenario == Scenario::Manual;
        let buttons = |ui: &mut Ui| {
            let width = if choosing { ui.available_width() } else { 0. };
            if before_roll {
                let label = if draw.is_some() {
                    "Reroll mission"
                } else {
                    "Random mission"
                };
                let roll = ui.add(
                    button(Kind::Primary, label)
                        .min_width(width)
                        .disabled(busy.then_some(t::DICE_BUSY)),
                );
                if roll.clicked() {
                    out.push(GameCmd::Roll(vec![RollSpec::Mission]));
                }
                if draw.is_some() && !busy {
                    roll.on_hover_text("Draw a different mission before rolling for first player.");
                }
            }
            if choosing {
                ui.separator();
            }
            let blitz = mission::blitzwing_squads(st);
            for mode in (!live)
                .then_some(Scenario::Manual)
                .into_iter()
                .chain(blitz.then_some(Scenario::Blitzwing))
                .chain(XWA_MISSIONS)
                .chain((!blitz).then_some(Scenario::Blitzwing))
            {
                if ui
                    .add(
                        button(Kind::Secondary, t::scenario_name(mode))
                            .disabled((mode == Scenario::Blitzwing && !blitz).then_some(
                                "Both players need two XWA ships worth 25 points in total.",
                            ))
                            .min_width(width)
                            .selected(mode == scenario),
                    )
                    .clicked()
                    && mode != scenario
                {
                    out.push(GameCmd::Propose(Action::SetScenario { scenario: mode }));
                }
            }
        };
        if choosing {
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 110.).max(80.))
                .show(ui, buttons);
        } else {
            ui.horizontal_wrapped(buttons);
        }
    } else if live && scenario == Scenario::Manual {
        ui.label(format!(
            "{} chooses the mission.",
            names.get(PlayerId::Host)
        ));
    } else if draw.is_none() {
        ui.label(w::caption_text(ui, t::scenario_name(scenario)));
    }
    if live && scenario == Scenario::Manual {
        return;
    }
    let scoring = match scenario {
        Scenario::Manual => {
            "From round 2, each player enters their own objective points in the End Phase."
        }
        Scenario::Blitzwing => {
            "Two ships worth 25 points per side. 15 minutes, 60 seconds per Planning phase. From round 2, score 4 at range 0–2 of the satellite, 1 each if contested, 0 outside. Reach 25 points or eliminate the opposing squad."
        }
        Scenario::ChanceEngagement => {
            "At the start of each End Phase from round 2, measure from the nearest base edge to the satellite. Range 0–2 (up to 200 mm) scores 2 points each if contested, 4 if uncontested."
        }
        Scenario::Assault => t::ASSAULT_SCORING,
        Scenario::Scramble => t::SCRAMBLE_SCORING,
        Scenario::AncientKnowledge => t::KNOWLEDGE_SCORING,
        Scenario::Salvage => t::SALVAGE_SCORING,
        Scenario::Trilogy(battle) => {
            ui.label(t::trilogy_briefing(battle).1);
            super::start::trilogy_chart(ui, battle, st.round);
            t::campaign_rules(scenario)
        }
        Scenario::Yavin | Scenario::Coruscant | Scenario::Endor => {
            unreachable!("campaign has its own briefing")
        }
    };
    if st.phase == Phase::Setup {
        ui.separator();
        ui.label(scoring);
        if !st.mission.ready() {
            ui.label(t::OBJECTIVE_DISTANCE);
            ui.label(
                if matches!(scenario, Scenario::Assault | Scenario::Salvage) {
                    t::OWN_EDGE_FIRST
                } else {
                    t::OPPOSITE_EDGE
                },
            );
        }
        return;
    }
    if st.mission.finished()
        && let Some(result) = mission::result(st)
    {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} – {}", st.players[0].score, st.players[1].score))
                    .font(th.heading())
                    .color(th.col.text),
            );
            let result = names.result(result.winner());
            ui.add(
                egui::Label::new(
                    RichText::new(&result)
                        .font(th.heading())
                        .color(th.col.accent),
                )
                .truncate(),
            )
            .on_hover_text(result);
        });
    }
    ui.add_space(th.sp.sm);
    if st.mission.finished() {
        ui.label("Final score · The player who ended the game can undo that step.");
        ui.add_space(th.sp.xs);
        luck::panel(
            ui,
            game.dice_stats.totals(),
            PlayerId::ALL.map(|p| names.get(p)),
        );
        ui.add_space(th.sp.xs);
    } else if let Some(player) = st.mission.must_forget() {
        if player == me {
            ui.label(t::FORGET_KNOWLEDGE);
            for (&ship, s) in &st.ships {
                if s.owner != me || !st.mission.knows(ship) {
                    continue;
                }
                let label = format!("Discard  ·  {}", t::ship_label(st, ship));
                if ui
                    .add(button(Kind::Primary, &label).min_width(ui.available_width()))
                    .clicked()
                {
                    out.push(GameCmd::Propose(Action::ForgetKnowledge { ship }));
                    ui.close_kind(egui::UiKind::Window);
                }
            }
        } else {
            ui.label(format!(
                "Waiting for {} to choose a ship to discard Ancient Knowledge.",
                names.get(player)
            ));
        }
        ui.separator();
    } else if scenario == Scenario::Manual
        && st.phase == Phase::End
        && (2..=mission::LAST_ROUND).contains(&st.round)
    {
        ui.horizontal(|ui| {
            ui.label("Your objectives this round");
            let current = st.mission.objectives(st.round, me);
            for points in [0, 2, 4] {
                if ui
                    .add(
                        button(Kind::Secondary, &points.to_string())
                            .min_width(34.0)
                            .selected(current == points),
                    )
                    .clicked()
                    && current != points
                {
                    out.push(GameCmd::Propose(Action::SetObjectives { points }));
                }
            }
        });
        ui.label(format!(
            "Opponent this round   +{}",
            st.mission.objectives(st.round, me.opponent())
        ));
    }
    let scores = PlayerId::ALL.map(|p| mission::score(st, p));
    if st.phase == Phase::End {
        ui.label(RichText::new(format!("Round {} · Points earned", st.round)).font(th.heading()));
        round_breakdown(ui, st, st.round, me, names);
        ui.separator();
    }
    egui::Grid::new("mission_points")
        .num_columns(3)
        .spacing([th.sp.lg, 4.])
        .show(ui, |ui| {
            ui.label(w::caption_text(ui, "Match totals"));
            for p in PlayerId::ALL {
                let name = if p == me {
                    format!("{} · You", names.get(p))
                } else {
                    names.get(p).to_owned()
                };
                ui.add_sized(
                    [98., 20.],
                    egui::Label::new(
                        RichText::new(&name)
                            .color(th.player(p.index() + 1))
                            .font(th.body_strong()),
                    )
                    .truncate(),
                )
                .on_hover_text(&name);
            }
            ui.end_row();
            for (name, values) in [
                ("Total", scores.map(|s| s.total())),
                ("Ships remaining", scores.map(|s| s.remaining)),
                ("Destroyed", scores.map(|s| s.destroyed)),
                ("Half points", scores.map(|s| s.half)),
                ("Deficit", scores.map(|s| s.deficit)),
                ("Objectives", scores.map(|s| s.objectives)),
                ("Points lost", scores.map(|s| s.withheld)),
                ("Points on cards", scores.map(|s| s.reclaimed)),
            ] {
                if matches!(name, "Points lost" | "Points on cards") && values == [0, 0] {
                    continue;
                }
                let font = if name == "Total" {
                    th.heading()
                } else {
                    th.body()
                };
                ui.label(RichText::new(name).font(font.clone()));
                for n in values {
                    ui.add_sized(
                        [98., 18.],
                        egui::Label::new(
                            RichText::new(n.to_string())
                                .font(font.clone())
                                .color(th.col.text),
                        ),
                    );
                }
                ui.end_row();
            }
        });
    if st.round > 1 {
        for round in (1..=st.round.saturating_sub(1).min(mission::LAST_ROUND)).rev() {
            let [Some(a), Some(b)] = PlayerId::ALL.map(|p| st.mission.round_score(round, p)) else {
                continue;
            };
            let title = format!("Round {round}     {:+}   /   {:+}", a.earned, b.earned);
            ui.collapsing(title, |ui| round_breakdown(ui, st, round, me, names));
        }
    }
    ui.separator();
    ui.label(scoring);
}

fn bot_mode(ui: &mut Ui, settings: &mut ResMut<'_, crate::data_update::AppSettings>) {
    let label = if settings.bot_pace.manual {
        "Bot: manual"
    } else {
        "Bot: auto"
    };
    if ui
        .add(button(Kind::Secondary, label))
        .on_hover_text("Switch between automatic play and one action per click")
        .clicked()
    {
        settings.bot_pace.manual = !settings.bot_pace.manual;
    }
}

fn bot_step(
    ui: &mut Ui,
    prompt: crate::game::solo::Prompt,
    st: &GameState,
    out: &mut Vec<GameCmd>,
) {
    use crate::game::solo::Prompt;
    let mut next = button(Kind::Primary, "Next").min_width(94.);
    if prompt == Prompt::Manual {
        next = next.key(super::hotkeys::SOLO_NEXT_KEY);
    }
    if ui
        .add(next)
        .on_hover_text("Allow one bot action now. You can change the pace in Settings → Solo play.")
        .clicked()
    {
        out.push(GameCmd::SoloNext {
            game_id: st.game_id,
            seq: st.seq,
        });
    }
}

/// Plakietka połączenia: kropka stanu sieci i nazwa przeciwnika; RTT po najechaniu.
fn link_chip(ui: &mut Ui, th: &Theme, s: &Session, game: &Game) {
    let link = s.link_state();
    let note = game.net_note.as_deref().filter(|_| link != LinkState::Live);
    let names = PlayerId::ALL.map(|p| game.names.get(p));
    let tight = ui.available_width() < 786.;
    let first = s.state().first_player;
    let tip = format!(
        "{} · {}\n{} · {}\n{}\n{}",
        names[0],
        t::HOST,
        names[1],
        t::GUEST,
        game.names.first(first),
        t::link_tip(link, s.rtt().map(|d| d.as_millis()), note)
    );
    let w = if tight { 58. } else { 100. };
    let (dot_rect, response) = ui.allocate_exact_size(vec2(8., 18.), egui::Sense::hover());
    ui.painter()
        .circle_filled(dot_rect.center(), 3.5, link_color(th, link));
    response.on_hover_text(&tip);
    for (i, &name) in names.iter().enumerate() {
        if i > 0 {
            ui.label(
                RichText::new("vs")
                    .font(th.small())
                    .color(th.col.text_faint),
            );
        }
        player_name(ui, name, PlayerId::ALL[i], first, w).on_hover_text(&tip);
    }
}

/// Stałe miejsce na obu graczy. Znacznik nie wypiera informacji o fazie
/// i pozostaje widoczny także przy długim nicku lub komunikacie o błędzie.
fn player_name(
    ui: &mut Ui,
    name: &str,
    player: PlayerId,
    first: Option<PlayerId>,
    width: f32,
) -> egui::Response {
    let th = theme::of(ui);
    let ink = th.player(player.index() + 1);
    let (r, response) = ui.allocate_exact_size(vec2(width, 36.), egui::Sense::hover());
    let p = ui.painter();
    let mut at = r.center();
    if first == Some(player) {
        p.rect(
            r,
            th.control_radius(),
            ink.gamma_multiply(0.13),
            egui::Stroke::new(1., ink),
            egui::StrokeKind::Inside,
        );
        at.y -= 6.;
        p.text(
            r.center() + vec2(0., 8.),
            egui::Align2::CENTER_CENTER,
            "FIRST",
            th.font_strong(10.),
            th.col.text,
        );
    }
    let g = w::fit_name(p, name, th.small_strong(), ink, width - 8.);
    p.galley(at - g.size() * 0.5, g, ink);
    response
}

fn roll_busy(s: &Session, game: &Game) -> bool {
    !Game::can_roll(s) || !game.dice_queue.is_empty()
}

fn roll_ui(
    ui: &mut Ui,
    state: Result<(), String>,
    s: &Session,
    game: &Game,
    out: &mut Vec<GameCmd>,
) {
    let reason = match &state {
        Err(why) => Some(why.as_str()),
        Ok(()) if roll_busy(s, game) => Some(t::DICE_BUSY),
        Ok(()) => None,
    };
    let resp = ui.add(button(Kind::Primary, t::ROLL_FIRST_PLAYER).disabled(reason));
    if resp.clicked() {
        out.push(GameCmd::Roll(vec![RollSpec::FirstPlayer]));
    }
}

/// Wspólny przycisk okna misji i górnego paska. Narzędzie przejmuje stół
/// dopiero po kliknięciu przez właściwego gracza.
fn placement_ui(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    names: &t::PlayerNames,
    measure: &mut Measure,
) -> bool {
    let scenario = st.mission.scenario;
    let (player, index, tool, hint) = if let Some((player, index, from, _)) = st.mission.dropping()
    {
        (
            player,
            usize::from(index),
            Tool::DropCache { index, from },
            t::DROP_CACHE,
        )
    } else {
        let Some(player) = mission::placing(st) else {
            return false;
        };
        let index = st.mission.satellites().len();
        (
            player,
            index,
            Tool::Satellite {
                scenario,
                index,
                heading: 0,
            },
            t::SATELLITE_SETUP,
        )
    };
    let cache = matches!(scenario, Scenario::AncientKnowledge | Scenario::Salvage);
    if player != me {
        ui.label(
            RichText::new(t::placing_satellite(names.get(player), index, cache))
                .color(theme::of(ui).player(player.index() + 1)),
        );
        return false;
    }
    let active = measure.tool == tool
        || matches!(measure.tool, Tool::Satellite { scenario: s, index: i, .. }
        if matches!(tool, Tool::Satellite { .. }) && scenario == s && index == i);
    let text = t::place_satellite(index, active, cache);
    if ui
        .add(button(Kind::Primary, &text).selected(active))
        .on_hover_text(hint)
        .clicked()
    {
        measure.tool = if active { Tool::None } else { tool };
        return !active;
    }
    false
}

fn placement_controls(ui: &mut Ui, measure: &mut Measure, overlays: &mut Overlays) {
    if ui
        .add(button(Kind::Secondary, t::CANCEL).key("Esc"))
        .clicked()
    {
        overlays.cancel_placement(measure);
        return;
    }
    if let Tool::Obstacle(grab) = &mut measure.tool {
        // Podczas przeciągania gracz trzyma LPM, więc odwraca żeton klawiszem F.
        if !grab.dragging() && ui.add(button(Kind::Secondary, t::FLIP).key("F")).clicked() {
            grab.flip();
        }
        let th = theme::of(ui);
        ui.label(
            RichText::new(t::obstacle_side(grab.flipped()))
                .font(th.small_strong())
                .color(th.col.accent),
        );
    }
}

/// Prawa grupa (od prawej): zmiana fazy, rzut lub rozstawienie oraz `Undo`.
fn right_group(
    ui: &mut Ui,
    s: &Session,
    game: &Game,
    measure: &mut Measure,
    out: &mut Vec<GameCmd>,
    setup: Setup,
    overlays: &mut Overlays,
) -> bool {
    let st = s.state();
    let me = s.me();
    if crate::game::deploying_campaign(s) {
        return false;
    }
    let waiting = s.pending_proposals() > 0;
    if let Some(d) = s.manual() {
        crate::manual::controls(ui, s, d, game, out);
        return false;
    }
    let mut placing = false;
    let roll = if s.is_live_game() && st.phase == Phase::Planning {
        None
    } else {
        roll_button(st, me)
    };
    match roll {
        _ if st.mission.must_forget() == Some(me) && !overlays.mission => {
            if ui.add(button(Kind::Primary, "Choose ship")).clicked() {
                overlays.obstacles = false;
                overlays.mission = true;
            }
        }
        _ if st.mission_rolling() => {
            ui.label(DRAWING_MISSION);
            crate::ui2::widgets::busy(ui);
        }
        _ if matches!(measure.tool, Tool::Obstacle(_) | Tool::Buoy { .. }) => {
            placement_controls(ui, measure, overlays);
        }
        _ if let Some(label) = setup.label(me) => {
            let active = matches!(setup, Setup::Select | Setup::Place)
                || setup == Setup::Mission && me == PlayerId::Host;
            if active {
                if ui.add(button(Kind::Primary, label)).clicked() {
                    setup.open(me, overlays);
                }
            } else {
                ui.label(label);
            }
        }
        Some(state) => roll_ui(ui, state, s, game, out),
        None if let Some(choice) = &st.devices.choice
            && !st.abilities.busy() =>
        {
            let label = t::device_choice(choice.owner == me, choice.prompt);
            use icewing_core::rules::devices::DevicePrompt;
            let label = match choice.prompt {
                DevicePrompt::Mine(id) | DevicePrompt::Seismic(id) => format!("#{id} · {label}"),
                _ => label.to_owned(),
            };
            ui.label(RichText::new(label).color(theme::of(ui).player(choice.owner.index() + 1)));
        }
        None if mission::placing(st).is_some() || st.mission.dropping().is_some() => {
            placing = placement_ui(ui, st, me, &game.names, measure)
        }
        None => {
            let paired = s.is_live_game();
            let mine = s.phase_ready(me);
            let theirs = s.phase_ready(me.opponent());
            let reason = match s.can_confirm_phase() {
                Err(_) if first_player_rolling(st) => Some(t::ROLLING_FIRST_PLAYER.into()),
                Ok(()) if paired && !s.is_live() => {
                    Some("Waiting for the other player to connect".to_owned())
                }
                Ok(()) if mine => Some("Waiting for the other player to confirm".to_owned()),
                Err(e) => Some(t::rule_reason(st, &e)),
                Ok(()) if waiting => Some(t::UNDO_WAIT.to_string()),
                Ok(()) => None,
            };
            let resp = ui.add(
                button(
                    if st.attack.is_some() || super::dice::required_roll(st).is_some() {
                        Kind::Secondary
                    } else {
                        Kind::Primary
                    },
                    if st.mission.finished() {
                        "Game over"
                    } else if mine {
                        "Waiting 1/2"
                    } else if mission::result(st).is_some() || s.timed_finish() {
                        if theirs {
                            "Finish game 1/2"
                        } else {
                            "Finish game"
                        }
                    } else if theirs {
                        "Next phase 1/2"
                    } else {
                        t::NEXT_PHASE
                    },
                )
                .key("Enter")
                .disabled(reason.as_deref()),
            );
            if reason.is_none() {
                mark(ui, Target::NextPhase, resp.rect);
                let resp = if mission::result(st).is_some() || s.timed_finish() {
                    resp.on_hover_text("Confirm the final score")
                } else {
                    resp.on_hover_text(t::next_phase_hint(st.phase, st.round))
                };
                let resp = if paired {
                    resp.on_hover_text(if theirs {
                        "Your opponent is ready. Click to confirm."
                    } else {
                        "Both players must confirm. Changing the board clears both confirmations."
                    })
                } else {
                    resp
                };
                if resp.clicked() {
                    out.push(GameCmd::Propose(Action::NextPhase));
                }
            }
        }
    }
    if crate::mobile::touch_ui() {
        return placing;
    }
    crate::manual::start_button(ui, game, out);
    let (last, block) = undo_state(
        s,
        game.bot
            .as_ref()
            .filter(|_| game.solo.is_some() && !game.practice),
        &game.names,
    );
    let resp = ui.add(
        button(Kind::Ghost, t::UNDO)
            .glyph(Glyph::Undo)
            .key("Ctrl+Z")
            .disabled(block.as_deref()),
    );
    if block.is_none()
        && let Some(l) = &last
    {
        let resp = resp.on_hover_text(t::undo_button(l));
        if resp.clicked() {
            out.push(GameCmd::Propose(Action::Undo));
        }
    }
    placing
}

#[cfg(test)]
mod tests {
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::reducer::apply;
    use icewing_core::state::GameId;

    use super::*;

    #[test]
    fn solo_next_click_only_authorizes_the_displayed_position() {
        let mut st = GameState::new(GameId([7; 16]));
        st.seq = 38;
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let frame = |events| {
            let mut out = vec![];
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        bot_step(ui, crate::game::solo::Prompt::Manual, &st, &mut out)
                    });
                },
            );
            output.textures_delta.clear();
            assert!(output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(txt) if txt.galley.text() == "N")
            }));
            let pos = output
                .shapes
                .iter()
                .find_map(|s| {
                    let egui::Shape::Text(txt) = &s.shape else {
                        return None;
                    };
                    (txt.galley.text() == "Next").then(|| txt.pos + txt.galley.size() * 0.5)
                })
                .unwrap();
            (pos, out)
        };
        let (pos, empty) = frame(vec![]);
        assert!(empty.is_empty());
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(
            frame(vec![egui::Event::PointerMoved(pos), click(true)])
                .1
                .is_empty()
        );
        assert!(matches!(frame(vec![click(false)]).1.as_slice(),
            [GameCmd::SoloNext { game_id, seq: 38 }] if *game_id == st.game_id));
    }

    #[test]
    fn host_wait_does_not_flash_or_outlive_pending_actions() {
        let mut wait = HostWait::default();
        assert_eq!(wait.seconds(1., true), None);
        assert_eq!(wait.seconds(1.25, true), None);
        assert_eq!(wait.seconds(1.5, true), Some(0.5));
        assert_eq!(wait.seconds(3., false), None);
        assert_eq!(wait.seconds(4., true), None);
    }

    #[test]
    fn pool_flip_and_cancel_fit_in_the_small_top_bar() {
        let mut st = GameState::new(GameId([7; 16]));
        let xws = ["coreasteroid5", "yt2400debris0", "gascloud5"]
            .map(String::from)
            .to_vec();
        apply(&mut st, PlayerId::Host, &Action::SelectObstacles { xws }).unwrap();
        let grab = crate::measure::obstacles::Grab::new(&st, &st.obstacles.tokens[0]).unwrap();
        let mut measure = Measure {
            tool: Tool::Obstacle(grab),
            ..Default::default()
        };
        let mut overlays = Overlays::default();
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.));
        let mut bar = screen;
        bar.set_height(theme::get().size.top_bar_h);
        let mut frame = |events, m: &mut Measure| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_height(bar.height());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    placement_controls(ui, m, &mut overlays);
                });
            });
            output.textures_delta.clear();
            let center = |label: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| {
                        let egui::Shape::Text(t) = &s.shape else {
                            return None;
                        };
                        let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                        (t.galley.text() == label
                            && bar.contains_rect(r)
                            && s.clip_rect.contains_rect(r))
                        .then_some(r.center())
                    })
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            let flip = center(t::FLIP);
            assert!(flip.x < center(t::CANCEL).x);
            let Tool::Obstacle(current) = m.tool else {
                panic!("lost placement tool")
            };
            assert!(center(t::obstacle_side(current.flipped())).x < flip.x);
            flip
        };
        let pos = frame(vec![], &mut measure);
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), event], &mut measure);
        }
        assert!(matches!(measure.tool, Tool::Obstacle(g) if g.flipped()));
        assert!(!overlays.obstacles);
    }

    #[test]
    fn first_player_marker_follows_the_roll_without_shifting_either_name() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        for width in [58., 100.] {
            let mut last = None;
            for first in [None, Some(PlayerId::Host), Some(PlayerId::Guest)] {
                let mut rects = [egui::Rect::NOTHING; 2];
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    ui.horizontal(|ui| {
                        for p in PlayerId::ALL {
                            rects[p.index() as usize] =
                                player_name(ui, "A very long player name", p, first, width).rect;
                        }
                    });
                });
                output.textures_delta.clear();
                if let Some(old) = last {
                    assert_eq!(rects, old);
                }
                last = Some(rects);
                let marks: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == "FIRST" => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .collect();
                if let Some(p) = first {
                    assert_eq!(marks.len(), 1);
                    assert!(rects[p.index() as usize].contains(marks[0]));
                } else {
                    assert!(marks.is_empty());
                }
            }
        }
    }

    fn two_ships(phase: Phase) -> GameState {
        let mut st = GameState::new(GameId([7; 16]));
        for (owner, y) in [(PlayerId::Host, -300_000), (PlayerId::Guest, 300_000)] {
            apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    owner,
                    size: BaseSize::Small,
                    pose: Pose::new(0, y, 0),
                    name: "Kestrel".into(),
                },
            )
            .unwrap();
        }
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SetPhase { phase, round: 1 },
        )
        .unwrap();
        st
    }

    fn mission_frame(
        ctx: &egui::Context,
        st: &GameState,
        me: PlayerId,
        events: Vec<egui::Event>,
    ) -> (std::collections::BTreeMap<String, egui::Pos2>, Vec<GameCmd>) {
        let mut out = Vec::new();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            mission_panel(ui, st, me, &Default::default(), true, false, &mut out);
        });
        output.textures_delta.clear();
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                (screen.contains_rect(r) && s.clip_rect.contains(r.center()))
                    .then(|| (t.galley.text().to_owned(), r.center()))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        (labels, out)
    }

    #[test]
    fn the_final_score_also_includes_dice_luck_for_both_players() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut st = two_ships(Phase::End);
        st.round = mission::LAST_ROUND;
        st.mission.scenario = Scenario::ChanceEngagement;
        for player in &mut st.players {
            player.squad = Some(icewing_core::squad::SquadInfo {
                name: "Test".into(),
                faction: "rebelalliance".into(),
                points_set: "xwa".into(),
                points: 50,
            });
        }
        let labels = |st: &GameState, me| mission_frame(&ctx, st, me, vec![]).0;
        assert!(!labels(&st, PlayerId::Host).contains_key("DICE LUCK"));
        apply(&mut st, PlayerId::Host, &Action::NextPhase).unwrap();
        for me in PlayerId::ALL {
            let shown = labels(&st, me);
            for name in [
                "DICE LUCK",
                "Red dice",
                "Green dice",
                "Avg. 45%",
                "Avg. 40%",
                "—",
            ] {
                assert!(shown.contains_key(name), "{name}: {shown:?}");
            }
        }
        apply(&mut st, PlayerId::Host, &Action::Undo).unwrap();
        assert!(!labels(&st, PlayerId::Guest).contains_key("DICE LUCK"));
    }

    #[test]
    fn only_the_scorer_can_click_a_ship_to_discard_knowledge() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        for scorer in PlayerId::ALL {
            let mut st = two_ships(Phase::End);
            st.round = 2;
            st.mission.scenario = Scenario::AncientKnowledge;
            // Rendering fixture for the pending decision. Both sides have Knowledge.
            let mut mission = serde_json::to_value(&st.mission).unwrap();
            mission["caches"]["knowledge"] = serde_json::json!([1, 2]);
            mission["caches"]["forget"] = serde_json::json!(scorer);
            st.mission = serde_json::from_value(mission).unwrap();
            let frame = |me, events| mission_frame(&ctx, &st, me, events);
            let waiting = frame(scorer.opponent(), vec![]).0;
            assert!(
                waiting
                    .keys()
                    .any(|label| label.starts_with("Waiting for "))
            );
            assert!(!waiting.keys().any(|label| label.starts_with("Discard")));
            let labels = frame(scorer, vec![]).0;
            let ship = u32::from(scorer.index()) + 1;
            assert_eq!(
                labels.keys().filter(|l| l.starts_with("Discard")).count(),
                1
            );
            let pos = labels[&format!("Discard  ·  #{ship} Kestrel")];
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(scorer, vec![egui::Event::PointerMoved(pos), event(true)]);
            let (_, out) = frame(scorer, vec![event(false)]);
            assert!(
                matches!(out.as_slice(), [GameCmd::Propose(Action::ForgetKnowledge {ship: id})] if *id == ship)
            );
            apply(&mut st, scorer, &Action::ForgetKnowledge { ship }).unwrap();
            assert_eq!(st.mission.must_forget(), None);
            assert!(!st.mission.knows(ship));
            assert!(st.mission.knows(3 - ship));
        }
    }

    #[test]
    fn random_mission_click_starts_a_shared_roll_and_both_players_see_the_result() {
        let [host, guest] = PlayerId::ALL;
        let mut st = GameState::new(GameId([7; 16]));
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let frame = |st: &GameState, me, events| mission_frame(&ctx, st, me, events);
        let click = |st: &GameState, label: &str| {
            let pos = frame(st, host, vec![]).0[label];
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(st, host, vec![egui::Event::PointerMoved(pos), event(true)]);
            frame(st, host, vec![event(false)]).1
        };
        assert!(!frame(&st, host, vec![]).0.contains_key("Random mission"));
        st.players[0].squad = Some(icewing_core::squad::SquadInfo {
            name: "Test".into(),
            faction: "rebelalliance".into(),
            points_set: "xwa".into(),
            points: 50,
        });
        assert!(!frame(&st, host, vec![]).0.contains_key("Random mission"));
        st.players[1].squad = st.players[0].squad.clone();
        assert!(!frame(&st, guest, vec![]).0.contains_key("Random mission"));
        for player in PlayerId::ALL {
            let xws = ["coreasteroid5", "yt2400debris0", "gascloud5"]
                .map(String::from)
                .to_vec();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        for (number, label) in [(1, "Random mission"), (2, "Reroll mission")] {
            let previous = st.mission.scenario;
            let commands = click(&st, label);
            let [GameCmd::Roll(specs)] = &commands[..] else {
                panic!("expected a shared mission roll, got {commands:?}");
            };
            assert_eq!(specs.as_slice(), [RollSpec::Mission]);
            let roll = st.next_roll;
            let seed_a = [7; 32];
            let commit = Action::RollCommit {
                spec: specs[0].clone(),
                commit: icewing_core::fair::roll_commit(&seed_a),
            };
            rules::validate_live(&st, host, &commit).unwrap();
            apply(&mut st, host, &commit).unwrap();
            for player in PlayerId::ALL {
                let labels = frame(&st, player, vec![]).0;
                assert!(labels.contains_key(DRAWING_MISSION));
                assert!(!labels.contains_key(label));
                assert!(!labels.contains_key(t::scenario_name(Scenario::Assault)));
                assert_eq!(roll_button(&st, player), Some(Err(DRAWING_MISSION.into())));
            }
            apply(
                &mut st,
                guest,
                &Action::RollContribute {
                    roll,
                    seed_b: [9; 32],
                },
            )
            .unwrap();
            apply(&mut st, host, &Action::RollReveal { roll, seed_a }).unwrap();
            assert_eq!(st.mission_draw(), Some(number));
            assert_ne!(st.mission.scenario, previous);
            assert!(XWA_MISSIONS.contains(&st.mission.scenario));
            assert_eq!(mission_button_label(&st), "Mission · Random");
            for player in PlayerId::ALL {
                let labels = frame(&st, player, vec![]).0;
                assert!(labels.contains_key(&format!("Random mission #{number}")));
                assert!(labels.contains_key(t::scenario_name(st.mission.scenario)));
                assert_eq!(labels.contains_key("Reroll mission"), player == host);
            }
        }
        let other = XWA_MISSIONS
            .into_iter()
            .find(|&s| s != st.mission.scenario)
            .unwrap();
        let commands = click(&st, t::scenario_name(other));
        let [GameCmd::Propose(action @ Action::SetScenario { scenario })] = &commands[..] else {
            panic!("expected a manual mission selection, got {commands:?}");
        };
        assert_eq!(*scenario, other);
        let mut manual = st.clone();
        apply(&mut manual, host, action).unwrap();
        assert_eq!(manual.mission_draw(), None);
        assert_eq!(mission_button_label(&manual), "Mission");
        let mut rolling = st.clone();
        apply(
            &mut rolling,
            host,
            &Action::RollCommit {
                spec: RollSpec::FirstPlayer,
                commit: [1; 32],
            },
        )
        .unwrap();
        assert!(
            !frame(&rolling, host, vec![])
                .0
                .contains_key("Reroll mission")
        );
        st.first_player = Some(host);
        assert!(!frame(&st, host, vec![]).0.contains_key("Reroll mission"));
    }

    #[test]
    fn setup_roll_and_satellite_button_follow_the_mission() {
        let me = PlayerId::Host;
        let mut st = two_ships(Phase::Setup);
        assert_eq!(roll_button(&st, me), None);
        let scenario = Scenario::Assault;
        apply(&mut st, me, &Action::SetScenario { scenario }).unwrap();
        assert_eq!(roll_button(&st, me), Some(Ok(())));
        st.first_player = Some(me);
        assert_eq!(roll_button(&st, me), None);
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let frame = |player, events, m: &mut Measure| {
            let mut close = false;
            let mut pos = egui::Pos2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    pos = ui.cursor().min + vec2(16.0, 12.0);
                    close = placement_ui(ui, &st, player, &Default::default(), m);
                },
            );
            output.textures_delta.clear();
            (close, pos)
        };
        let mut m = Measure::default();
        for player in [me.opponent(), me, me] {
            let pos = frame(player, vec![], &mut m).1;
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(
                player,
                vec![egui::Event::PointerMoved(pos), event(true)],
                &mut m,
            );
            let entering = player == me && !m.captures_clicks();
            assert_eq!(frame(player, vec![event(false)], &mut m).0, entering);
            assert_eq!(m.captures_clicks(), entering);
        }
    }

    #[test]
    fn roll_button_only_in_planning_before_the_roll() {
        let st = two_ships(Phase::Planning);
        // Bez tarcz: przycisk jest, ale wyszarzony z powodem.
        assert_eq!(
            roll_button(&st, PlayerId::Host),
            Some(Err("2 ships without a dial".into()))
        );
        assert_eq!(
            roll_button(&two_ships(Phase::Activation), PlayerId::Host),
            None
        );
        let mut decided = st.clone();
        decided.first_player = Some(PlayerId::Guest);
        assert_eq!(roll_button(&decided, PlayerId::Host), None);
    }

    #[test]
    fn device_order_reports_the_current_players_group() {
        use icewing_core::rules::devices::{DeviceChoice, DevicePrompt};
        let mut st = two_ships(Phase::Activation);
        st.devices.choice = Some(DeviceChoice {
            owner: PlayerId::Guest,
            prompt: DevicePrompt::Order,
            targets: vec![3, 4],
        });
        assert_eq!(
            status_line(&t::PlayerNames::default(), &st, None, None).1,
            "Guest · 2 devices remaining"
        );
        st.devices.choice.as_mut().unwrap().targets.pop();
        assert_eq!(
            status_line(&t::PlayerNames::default(), &st, None, None).1,
            "Guest · 1 device remaining"
        );
    }

    #[test]
    fn status_line_prefers_error_then_note_then_block() {
        let st = two_ships(Phase::Planning);
        assert_eq!(
            status_line(&t::PlayerNames::default(), &st, None, None),
            (StatusKind::Blocked, "2 ships without a dial".into())
        );
        assert_eq!(
            status_line(&t::PlayerNames::default(), &st, Some("boom"), Some("note")),
            (StatusKind::Error, "boom".into())
        );
        assert_eq!(
            status_line(&t::PlayerNames::default(), &st, None, Some("note")).0,
            StatusKind::Note
        );
        let mut free = two_ships(Phase::System);
        free.first_player = Some(PlayerId::Guest);
        assert_eq!(
            status_line(&t::PlayerNames::default(), &free, None, None),
            (StatusKind::Info, "First player: Guest".into())
        );
        assert_eq!(
            status_line(
                &t::PlayerNames::default(),
                &two_ships(Phase::Setup),
                None,
                None
            ),
            (StatusKind::Info, String::new())
        );
    }

    #[test]
    fn phase_banner_only_after_a_change_and_not_when_frozen() {
        let mut b = PhaseBanner::default();
        // Pierwsza widziana faza (wczytanie, dołączenie): bez napisu.
        b.update(Phase::Planning, 1, 0.0, false);
        assert!(b.current(0.1, 1.2).is_none());
        b.update(Phase::System, 1, 1.0, false);
        assert_eq!(b.current(1.6, 1.2), Some(("System", 1.0)));
        assert!(b.current(2.3, 1.2).is_none());
        // Nowa runda z numerem.
        b.update(Phase::Planning, 2, 3.0, false);
        assert_eq!(
            b.current(3.5, 1.2).map(|(s, _)| s.to_string()),
            Some("Round 2 \u{b7} Planning".to_string())
        );
        // Zamrożony zegar: nigdy.
        b.update(Phase::System, 2, 4.0, true);
        assert!(b.current(4.5, 1.2).is_none());
    }

    #[test]
    fn phases_on_the_bar_match_the_round() {
        assert_eq!(phase_index(Phase::Setup), None);
        for (i, p) in [
            Phase::Planning,
            Phase::System,
            Phase::Activation,
            Phase::Engagement,
            Phase::End,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(phase_index(p), Some(i));
            assert_eq!(t::PHASES[i], t::phase_name(p));
        }
    }
}
