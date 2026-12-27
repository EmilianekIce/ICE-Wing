//! Karty statków (krok UI.5): prawy dok karty wybranego statku, powiększenie całej karty po
//! najechaniu i podgląd kart statku pod kursorem (`ship_peek`). Zastępuje `cards.rs` (paski
//! z miniaturami znikają: zastępują je zakładki eskadry z UI.4) i `ui.rs`.
//!
//! - Dok (region `Layout::card_dock`, 300 px): nagłówek (inicjatywa, nazwa, kratki zdrowia,
//!   Moc/ładunki, żetony), karta pilota na całą szerokość bez ilustracji, ulepszenia w dwóch
//!   kolumnach po 138 px bez szarego panelu i górnej grafiki (P-D6; karta bez przycięcia,
//!   pozioma, na dwie kolumny). Wysuwa się przy wyborze statku, `C` chowa.
//! - Karty i zasoby klika się wprost (P-D7, krok P.5; pod kartami nie ma przycisków): klik
//!   w kartę własnego statku używa jej zdolności (`card_view::card_click`; kilka zdolności =
//!   małe menu przy karcie), klik w kratkę ładunku wydaje ładunek tej karty, klik w glif Mocy
//!   wydaje Moc, ikona w rogu karty dwustronnej ją obraca. Odmowa zasad = toast z gry. `-`/`+`
//!   Mocy i ładunków tylko przy `Advanced controls` (prawy klik). `Alt` + klik = wskazanie.
//! - Najechanie na kartę na 0,25 s = cała karta (z szarą częścią) obok doku, w granicach okna.
//! - Podgląd statku pod kursorem stoi w wolnym środku stołu (`Layout::center`) po stronie
//!   przeciwnej do kursora; karty maleją, gdy się nie mieszczą.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use egui::{Align2, Color32, Id, Pos2, Rect, RichText, Sense, Ui, pos2, vec2};
use icewing_core::action::Action;
use icewing_core::geometry::ObjectId;
use icewing_core::signal::CardSlot;
use icewing_core::state::{Counter, GameState, PlayerId, Ship as StateShip};

use super::anim;
use super::card_view::{
    self as cv, CardClick, CardCx, CardKey, CardSlotLocal, CropMode, card_view, pulse_color,
    pulse_frame,
};
use super::icons::{Sym, UiImages};
use super::layout::{self, Layout, LayoutFlags};
use super::selection::Selected;
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, Stat, button};
use crate::abilities_ui;
use crate::coords::{point_in_base, viewport_to_egui};
use crate::data_update::{AppSettings, CardView};
use crate::game::{Game, GameCmd, GameInbox};
use crate::pack::Pack;
use crate::table::{Selection, Ship};
use crate::testships;
use crate::text as t;

/// Szerokość kolumny ulepszeń w doku i w podglądzie (dwie kolumny + odstęp = 284).
pub const UPGRADE_W: f32 = 138.0;
/// Odstęp kart.
const GAP: f32 = 8.0;
/// Karta pilota w podglądzie statku (pionowa i pozioma Standard Loadout).
const PEEK_PILOT_W: f32 = 230.0;
const PEEK_PILOT_WIDE_W: f32 = 340.0;
/// Powiększenie: karta ulepszenia i pionowa karta pilota, pozioma karta pilota.
const ZOOM_W: f32 = 420.0;
const ZOOM_WIDE_W: f32 = 640.0;
/// Po tylu sekundach najechania karta się powiększa.
const ZOOM_DELAY: f64 = 0.25;
/// Kratki zdrowia: wysokość rzędu w doku i w podglądzie.
const HEALTH_ROW_H: f32 = 8.0;

pub struct CardDockPlugin;

impl Plugin for CardDockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CardsUi>()
            .add_systems(Update, find_peek_ship)
            .add_systems(EguiPrimaryContextPass, card_overlay.in_set(super::UiPanels));
    }
}

/// Licznik edytowany w doku (`-`/`+` po kliknięciu plakietki, D2; tylko własny statek).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// Kadłub i tarcze (klik w kratki zdrowia).
    Health,
    Counter(Counter),
}

/// Stan kart na ekranie (lokalny, nie wchodzi do gry).
#[derive(Resource)]
pub struct CardsUi {
    /// Zakładki własnej eskadry i żetony przeciwnika widoczne (krok skryptu `Cards`; czyta je
    /// UI.4).
    pub own_open: bool,
    pub opp_open: bool,
    /// Dok karty wybranego statku wysunięty (`C`, `ShowCards`).
    pub panel_open: bool,
    /// Karty podświetlone ramką w kolorze wskazującego gracza (co klatkę z `pointer.rs`).
    pub pulse: Vec<(CardKey, Color32)>,
    /// Powiększenie wymuszone krokiem skryptu `HoverCard` (zrzut bez kursora).
    pub force_hover: Option<CardKey>,
    /// Podgląd wymuszony krokiem skryptu `HoverShip` (zrzut bez kursora).
    pub force_peek: Option<ObjectId>,
    /// Statek pod kursorem na stole i punkt kursora (z `find_peek_ship`).
    peek: Option<(ObjectId, Pos2)>,
    /// Podgląd zamówiony przez inny panel w tej albo poprzedniej klatce ([`Self::request_peek`]).
    requested_peek: Option<ObjectId>,
    /// Karta pod kursorem i od kiedy (czas egui), do opóźnienia powiększenia.
    hover: Option<(CardKey, f64)>,
    /// Ostatni prostokąt i statek doku (dok wysuwa się z nimi przy chowaniu).
    last_dock: Option<(Rect, ObjectId)>,
    /// Przewinięcie doku wymuszone krokiem skryptu `CardScroll` (punkty od góry).
    pub scroll_to: Option<f32>,
    edit: Option<(ObjectId, Edit)>,
    /// Karta z otwartym menu zdolności (P-D7; klik w kartę z kilkoma zdolnościami albo krok
    /// skryptu `ClickCard` bez `pick`).
    pub menu: Option<CardKey>,
}

impl Default for CardsUi {
    fn default() -> Self {
        Self {
            own_open: true,
            opp_open: true,
            panel_open: true,
            pulse: Vec::new(),
            force_hover: None,
            force_peek: None,
            peek: None,
            requested_peek: None,
            hover: None,
            last_dock: None,
            scroll_to: None,
            edit: None,
            menu: None,
        }
    }
}

impl CardsUi {
    /// Stan z kroku skryptu `Cards` (`panel` = dok).
    pub fn set_open(&mut self, own: bool, opponent: bool, panel: bool) {
        self.own_open = own;
        self.opp_open = opponent;
        self.panel_open = panel;
    }

    /// Kolor wskazania którejś karty statku (zakładka statku pulsuje, gdy karty nie widać).
    pub fn ship_pulse(&self, ship: ObjectId) -> Option<Color32> {
        pulse_color(&self.pulse, |k| k.ship == ship)
    }

    /// Podgląd kart statku jak po najechaniu na statek (najechanie na zakładkę eskadry albo
    /// plakietkę przeciwnika, UI.4); wołać co klatkę, póki trwa najechanie.
    pub fn request_peek(&mut self, ship: ObjectId) {
        self.requested_peek = Some(ship);
    }
}

/// Moc albo ładunki: ikona na każdy punkt, zużyte czerwone (decyzja użytkownika 2026-12-02,
/// `widgets::unit_pips`, UI.4); `clickable` (własny statek): klik wydaje 1 (P-D7), a przy
/// `Advanced controls` prawy klik otwiera `-`/`+` u wołającego.
fn stat_chip(
    ui: &mut Ui,
    id: Id,
    stat: Stat,
    value: u16,
    max: u16,
    clickable: bool,
    advanced: bool,
) -> egui::Response {
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            w::unit_pips(ui, stat.into(), i32::from(max.max(value)), i32::from(value));
            ui.label(
                egui::RichText::new(format!("{value}/{max}")).font(theme::of(ui).body_strong()),
            );
        })
        .response;
    if !clickable {
        return r;
    }
    let r = ui
        .interact(r.rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if advanced {
        r.on_hover_text(t::ADJUST_BY_HAND)
    } else {
        r
    }
}

/// Zwykły klik (bez `Alt`, który jest wskazaniem).
fn plain_click(ui: &Ui, r: &egui::Response) -> bool {
    r.clicked() && !ui.input(|i| i.modifiers.alt)
}

// --- Dane statku do nagłówka --------------------------------------------------------------------

/// Maksimum kadłuba i tarcz (statek testowy: z katalogu).
fn health_max(ship: &StateShip) -> (u16, u16) {
    match &ship.card {
        Some(c) => (c.hull, c.shields),
        None => testships::by_name(&ship.name).map_or(
            (ship.counter(Counter::Hull), ship.counter(Counter::Shields)),
            |s| (s.hull, s.shields),
        ),
    }
}

fn player_no(p: PlayerId) -> u8 {
    p.index() + 1
}

/// Nagłówek karty statku: inicjatywa, nazwa, podpis, kratki zdrowia, Moc, żetony.
/// `mine`: klik w kratki zdrowia otwiera `-`/`+`, klik w glif Mocy wydaje
/// 1 (P-D7; `-`/`+` Mocy i ładunków tylko przy `advanced`, prawym klikiem); `tools`: przyciski
/// po prawej stronie nazwy.
#[allow(clippy::too_many_arguments)]
fn ship_header(
    ui: &mut Ui,
    cx: &CardCx,
    id: ObjectId,
    ship: &StateShip,
    mine: bool,
    advanced: bool,
    edit: &mut Option<(ObjectId, Edit)>,
    out: &mut Vec<GameCmd>,
    tools: impl FnOnce(&mut Ui),
) {
    let th = theme::of(ui);
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.sm;
        w::ship_badge(
            ui,
            icewing_core::rules::initiative(cx.state, id),
            player_no(ship.owner),
            24.0,
        );
        let right = 64.0;
        let name_w = (ui.available_width() - right).max(40.0);
        let g = w::fit_name(ui.painter(), &ship.name, th.heading(), th.col.text, name_w);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, 24.0), Sense::hover());
        ui.painter().galley(
            pos2(r.min.x, r.center().y - g.size().y * 0.5),
            g,
            th.col.text,
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), tools);
    });
    w::muted(ui, &t::dock_subtitle(mine, ship.card.as_ref()));
    // Kadłub i tarcze kratkami; u właściciela klik otwiera `-`/`+`.
    let (hull_max, shield_max) = health_max(ship);
    let hp = w::health_bar(
        ui,
        (i32::from(ship.counter(Counter::Hull)), i32::from(hull_max)),
        (
            i32::from(ship.counter(Counter::Shields)),
            i32::from(shield_max),
        ),
        width,
        HEALTH_ROW_H,
    );
    if mine {
        let hp = ui
            .interact(
                hp.rect.expand(3.0),
                Id::new(("dock_hp", id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hp.clicked() {
            toggle(edit, id, Edit::Health);
        }
        if *edit == Some((id, Edit::Health)) {
            ui.horizontal_wrapped(|ui| {
                stepper(ui, t::HULL, id, ship, Counter::Hull, hull_max, out);
                ui.add_space(th.sp.sm);
                stepper(ui, t::SHIELDS, id, ship, Counter::Shields, shield_max, out);
            });
        }
    }
    // Moc i żetony statku.
    let card = ship.card.as_ref();
    let force = card.map_or(0, |c| c.force);
    let value = ship.counter(Counter::Force);
    if force > 0 || value > 0 || !ship.tokens.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(th.sp.xs + 2., th.sp.xs);
            if force > 0 || value > 0 {
                let r = stat_chip(
                    ui,
                    Id::new(("dock_stat", id, Counter::Force)),
                    Stat::Force,
                    value,
                    force,
                    mine,
                    advanced,
                );
                if mine && plain_click(ui, &r) {
                    out.push(GameCmd::Propose(abilities_ui::force_action(cx.state, id)));
                }
                if mine && advanced && r.secondary_clicked() {
                    toggle(edit, id, Edit::Counter(Counter::Force));
                }
                if mine && advanced && *edit == Some((id, Edit::Counter(Counter::Force))) {
                    plus_minus(ui, id, ship, Counter::Force, out);
                }
            }
            for (tok, n) in &ship.tokens {
                token_glyph(ui, th, Sym::token(tok), *n);
            }
        });
    }
    for (&slot, state) in &ship.card_state {
        for (token, n) in &state.tokens {
            ui.label(t::card_token(cx.state, id, slot, token, *n));
        }
    }
}

fn toggle(edit: &mut Option<(ObjectId, Edit)>, id: ObjectId, what: Edit) {
    *edit = if *edit == Some((id, what)) {
        None
    } else {
        Some((id, what))
    };
}

/// Żeton jako glif w kolorze rodzaju (liczba obok, gdy więcej niż jeden).
fn token_glyph(ui: &mut Ui, th: &Theme, sym: Sym, n: u16) {
    let glyphs = theme::symbols_ready(ui.ctx());
    let side = if glyphs { 22.0 } else { 26.0 };
    let extra = if n > 1 { 10.0 } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(vec2(side + extra, th.size.chip_h), Sense::hover());
    let gr = Rect::from_min_size(r.min, vec2(side, r.height()));
    w::paint_sym(ui.painter(), gr, sym, w::token_color(th, sym));
    if n > 1 {
        ui.painter().text(
            pos2(gr.max.x - 1.0, r.center().y + 4.0),
            Align2::LEFT_CENTER,
            n.to_string(),
            th.font_strong(11.0),
            th.col.text,
        );
    }
}

/// `-`/`+` licznika (wartość ustawia `SetCounter`, jak dawny panel).
fn plus_minus(ui: &mut Ui, id: ObjectId, ship: &StateShip, c: Counter, out: &mut Vec<GameCmd>) {
    let v = ship.counter(c);
    let minus = ui.add(button(Kind::Secondary, "").glyph(Glyph::Minus).small());
    if minus.clicked() && v > 0 {
        out.push(GameCmd::Propose(Action::SetCounter {
            ship: id,
            counter: c,
            value: v - 1,
        }));
    }
    let plus = ui.add(button(Kind::Secondary, "").glyph(Glyph::Plus).small());
    if plus.clicked() {
        out.push(GameCmd::Propose(Action::SetCounter {
            ship: id,
            counter: c,
            value: v.saturating_add(1),
        }));
    }
}

/// Licznik z nazwą: `Hull - 3/4 +`.
fn stepper(
    ui: &mut Ui,
    label: &str,
    id: ObjectId,
    ship: &StateShip,
    c: Counter,
    max: u16,
    out: &mut Vec<GameCmd>,
) {
    let th = theme::of(ui);
    ui.label(
        RichText::new(label)
            .font(th.small())
            .color(th.col.text_muted),
    );
    let v = ship.counter(c);
    let minus = ui.add(button(Kind::Secondary, "").glyph(Glyph::Minus).small());
    if minus.clicked() && v > 0 {
        out.push(GameCmd::Propose(Action::SetCounter {
            ship: id,
            counter: c,
            value: v - 1,
        }));
    }
    ui.label(
        RichText::new(format!("{v}/{max}"))
            .font(th.body_strong())
            .color(th.col.text),
    );
    let plus = ui.add(button(Kind::Secondary, "").glyph(Glyph::Plus).small());
    if plus.clicked() {
        out.push(GameCmd::Propose(Action::SetCounter {
            ship: id,
            counter: c,
            value: v.saturating_add(1),
        }));
    }
}

// --- Dok ------------------------------------------------------------------------------------------

/// Karta narysowana w tej klatce (do powiększenia i kliknięć).
struct Drawn {
    key: CardKey,
    resp: egui::Response,
    hovered: bool,
}

pub(super) fn charges(ship: &StateShip, slot: CardSlotLocal) -> Option<(Counter, u16, u16)> {
    let card = ship.card.as_ref()?;
    let (counter, max) = match slot {
        CardSlotLocal::Condition(_) => return None,
        CardSlotLocal::Pilot => (Counter::Charges, card.charges),
        CardSlotLocal::Upgrade(i) => (
            Counter::UpgradeCharges(i),
            card.upgrades
                .get(usize::from(i))?
                .charges_on(ship.flipped.contains(&i)),
        ),
    };
    let n = ship.counter(counter);
    (max > 0 || n > 0).then_some((counter, n, max))
}

/// Ikony ładunków pod całą nazwą karty, również po zawinięciu tekstu.
#[allow(clippy::too_many_arguments)]
fn dock_card(
    ui: &mut Ui,
    cx: &CardCx,
    key: CardKey,
    width: f32,
    ship: &StateShip,
    mine: bool,
    advanced: bool,
    edit: &mut Option<(ObjectId, Edit)>,
    out: &mut Vec<GameCmd>,
) -> Drawn {
    let Some((counter, n, max)) = charges(ship, key.slot) else {
        let resp = card_view(ui, cx, key, width, CropMode::Cropped);
        return Drawn {
            key,
            hovered: resp.hovered(),
            resp,
        };
    };
    let mut space = cv::ChargeSpace {
        total: i32::from(max.max(n)),
        available: i32::from(n),
        rect: None,
    };
    let card = cv::draw_card(ui, cx, key, width, CropMode::Cropped, &mut space);
    let mut hovered = card.hovered();
    if let Some(rect) = space.rect {
        let r = ui.interact(
            rect,
            Id::new(("dock_stat", key.ship, counter)),
            if mine { Sense::click() } else { Sense::hover() },
        );
        hovered |= r.hovered();
        if mine {
            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
            if plain_click(ui, &r) {
                out.push(GameCmd::Propose(abilities_ui::charge_action(
                    key.ship,
                    core_slot(key.slot),
                )));
            }
            if advanced && r.secondary_clicked() {
                toggle(edit, key.ship, Edit::Counter(counter));
            }
            if advanced && *edit == Some((key.ship, Edit::Counter(counter))) {
                ui.horizontal(|ui| plus_minus(ui, key.ship, ship, counter, out));
            }
        }
    }
    Drawn {
        key,
        resp: card,
        hovered,
    }
}

/// Ulepszenia w rzędach doku: dwie przycięte obok siebie albo jedna szeroka.
fn upgrade_rows(cx: &CardCx, ship: ObjectId, n: usize) -> Vec<Vec<u8>> {
    let mut rows: Vec<Vec<u8>> = Vec::new();
    let mut half: Option<u8> = None;
    for i in (0..n).filter_map(|i| u8::try_from(i).ok()) {
        if cx
            .state
            .ship(ship)
            .and_then(|s| s.card.as_ref())
            .and_then(|c| c.upgrades.get(usize::from(i)))
            .is_some_and(|u| u.assigned_away())
        {
            continue;
        }

        let wide = cx.view != CardView::Original
            || cv::is_wide(cx, CardKey::upgrade(ship, i), CropMode::Cropped);
        if wide {
            if let Some(h) = half.take() {
                rows.push(vec![h]);
            }
            rows.push(vec![i]);
        } else if let Some(h) = half.take() {
            rows.push(vec![h, i]);
        } else {
            half = Some(i);
        }
    }
    if let Some(h) = half {
        rows.push(vec![h]);
    }
    rows
}

/// Treść doku: nagłówek i karty statku. Zwraca narysowane karty.
#[allow(clippy::too_many_arguments)]
fn dock_body(
    ui: &mut Ui,
    cx: &CardCx,
    id: ObjectId,
    ship: &StateShip,
    session: &icewing_net::Session,
    ui_state: &mut CardsUi,
    advanced: bool,
    out: &mut Vec<GameCmd>,
) -> Vec<Drawn> {
    let th = theme::of(ui);
    let mine = ship.owner == session.me();
    let mut drawn = Vec::new();
    let mut close = false;
    ship_header(
        ui,
        cx,
        id,
        ship,
        mine,
        advanced,
        &mut ui_state.edit,
        out,
        |ui| {
            if w::icon_button(ui, Glyph::Close, t::HIDE_CARD).clicked() {
                close = true;
            }
        },
    );
    if close {
        ui_state.panel_open = false;
    }
    ui.add_space(th.sp.xs);
    let full_w = ui.available_width();
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("card_dock_scroll")
        .auto_shrink([false, false]);
    if let Some(y) = ui_state.scroll_to {
        scroll = scroll.vertical_scroll_offset(y);
    }
    scroll.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, th.sp.xs + 2.0);
        for c in &ship.conditions {
            if c.secret.is_none() {
                drawn.push(dock_card(
                    ui,
                    cx,
                    CardKey::condition(id, c.id),
                    full_w,
                    ship,
                    mine,
                    advanced,
                    &mut ui_state.edit,
                    out,
                ));
                continue;
            }
            let label = if c.from == session.me() {
                session
                    .secrets()
                    .condition(cx.state.game_id, session.me(), c)
                    .map_or_else(
                        || t::CARD_SECRET_MISSING.into(),
                        |(key, _)| t::private_condition(key),
                    )
            } else {
                t::card_name(cx.state, id, CardSlot::Condition(c.id))
            };
            ui.label(label);
        }
        if !ship.damage.is_empty() {
            let up = ship.damage.iter().filter(|c| c.faceup).count();
            w::caption(ui, &t::damage_summary(ship.damage.len(), up));
            for (i, c) in ship.damage.iter().enumerate() {
                if !c.faceup {
                    continue;
                }
                let Some(kind) = c.kind else { continue };
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(th.col.danger, kind.title());
                        if mine
                            && ui
                                .add(button(Kind::Secondary, t::REPAIR_CARD).small())
                                .clicked()
                        {
                            let action =
                                if let Some(ability) = icewing_core::rules::repair_action(kind) {
                                    Action::UseCardAbility {
                                        ship: id,
                                        card: CardSlot::Damage(i as u8),
                                        ability,
                                    }
                                } else {
                                    Action::RepairDamage {
                                        ship: id,
                                        card: i as u8,
                                    }
                                };
                            out.push(GameCmd::Propose(action));
                        }
                    });
                    if let Some(card) = cx.pack.data().and_then(|d| {
                        d.damage_deck
                            .cards
                            .iter()
                            .find(|c| c.title.eq_ignore_ascii_case(kind.title()))
                    }) {
                        ui.label(&card.text);
                    }
                });
            }
        }
        let key = CardKey::pilot(id);
        let drawn_card = dock_card(
            ui,
            cx,
            key,
            full_w,
            ship,
            mine,
            advanced,
            &mut ui_state.edit,
            out,
        );
        drawn.push(drawn_card);
        let Some(card) = &ship.card else {
            return;
        };
        if card.upgrades.is_empty() {
            return;
        }
        ui.add_space(th.sp.xs);
        for row in upgrade_rows(cx, id, card.upgrades.len()) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &i in &row {
                    let wide = row.len() == 1
                        && (cx.view != CardView::Original
                            || cv::is_wide(cx, CardKey::upgrade(id, i), CropMode::Cropped));
                    let cw = if wide { full_w } else { UPGRADE_W };
                    ui.vertical(|ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.y = th.sp.xs;
                        let key = CardKey::upgrade(id, i);
                        let drawn_card = dock_card(
                            ui,
                            cx,
                            key,
                            cw,
                            ship,
                            mine,
                            advanced,
                            &mut ui_state.edit,
                            out,
                        );
                        // Obrót karty dwustronnej: ikona na rogu miniatury, dodana po karcie
                        // (leży nad nią, więc jej klik nie jest klikiem karty).
                        let dual = card.upgrades.get(usize::from(i)).is_some_and(|u| u.dual);
                        if mine && dual && flip_icon(ui, id, i, drawn_card.resp.rect) {
                            out.push(GameCmd::Propose(Action::FlipCard { ship: id, card: i }));
                        }
                        drawn.push(drawn_card);
                    });
                }
            });
        }
    });
    drawn
}

/// Bok ikony obrotu karty dwustronnej na rogu miniatury.
const FLIP_ICON: f32 = 22.0;

/// Ikona obrotu w prawym górnym rogu miniatury karty `card_rect` (P-D7: jedyna droga obrotu
/// ręcznego). Zwraca zwykły klik (bez `Alt`).
fn flip_icon(ui: &mut Ui, ship: ObjectId, idx: u8, card_rect: Rect) -> bool {
    let th = theme::of(ui);
    let rect = Rect::from_min_size(
        pos2(card_rect.max.x - 4.0 - FLIP_ICON, card_rect.min.y + 4.0),
        vec2(FLIP_ICON, FLIP_ICON),
    );
    let r = ui
        .interact(rect, Id::new(("dock_flip", ship, idx)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t::FLIP);
    let p = ui.painter();
    let fill = if r.hovered() {
        Color32::from_black_alpha(230)
    } else {
        Color32::from_black_alpha(170)
    };
    p.rect_filled(rect, th.control_radius(), fill);
    p.rect_stroke(
        rect,
        th.control_radius(),
        egui::Stroke::new(1.0, th.col.border_strong),
        egui::StrokeKind::Inside,
    );
    paint_flip(p, rect.shrink(5.0), th.col.text);
    cv::note_pointed(ui, &r, CardKey::upgrade(ship, idx));
    plain_click(ui, &r)
}

/// Dwie strzałki po okręgu (obrót karty na drugą stronę).
fn paint_flip(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let rad = rect.width().min(rect.height()) * 0.5;
    let st = egui::Stroke::new(1.6, color);
    for half in [0.0_f32, std::f32::consts::PI] {
        let pts: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = half + 0.25 + 2.3 * i as f32 / 10.0;
                c + rad * vec2(a.cos(), a.sin())
            })
            .collect();
        let end = pts[pts.len() - 1];
        let a = half + 0.25 + 2.3;
        // Grot: styczna do okręgu w końcu łuku.
        let tangent = vec2(-a.sin(), a.cos());
        let normal = vec2(a.cos(), a.sin());
        let back = end - tangent * rad * 0.55;
        p.add(egui::Shape::line(pts, st));
        p.line_segment([end, back + normal * rad * 0.35], st);
        p.line_segment([end, back - normal * rad * 0.35], st);
    }
}

/// Karta statku lokalnego ze skryptu (bez stanu gry): obraz pilota albo tekst z danych.
fn local_card(ui: &mut Ui, pack: &Pack, images: &UiImages, ship: &Ship) {
    let th = theme::of(ui);
    ui.label(
        RichText::new(&ship.name)
            .font(th.heading())
            .color(th.col.text),
    );
    if let Some(s) = &ship.ship {
        w::muted(
            ui,
            pack.data().and_then(|d| d.ship(s)).map_or(s, |x| &x.name),
        );
    }
    let full_w = ui.available_width();
    let path = ship.pilot.as_deref().and_then(|p| pack.pilot_image(p));
    if let Some(tex) = path.as_deref().and_then(|p| images.get(p)) {
        w::card_image(ui, tex, full_w, w::Crop::Full);
        return;
    }
    match ship.pilot.as_deref().and_then(|x| pack.pilot(x)) {
        Some(p) => {
            if let Some(a) = p.ability.as_deref().or(p.text.as_deref()) {
                ui.label(RichText::new(a).font(th.body()).color(th.col.text));
            }
        }
        None => {
            w::muted(ui, t::NO_CARD_TEXT);
        }
    }
}

// --- Podgląd statku ------------------------------------------------------------------------------

struct PeekColumn {
    width: f32,
    height: f32,
    // Szerokość kolumny może pochodzić od innej, szerszej karty.
    cards: Vec<(u8, f32)>,
}

fn push_peek_card(cols: &mut Vec<PeekColumn>, max_h: f32, index: u8, size: egui::Vec2) {
    if let Some(col) = cols.last_mut()
        && col.height + GAP + size.y <= max_h
    {
        col.width = col.width.max(size.x);
        col.height += GAP + size.y;
        col.cards.push((index, size.x));
    } else {
        cols.push(PeekColumn {
            width: size.x,
            height: size.y,
            cards: vec![(index, size.x)],
        });
    }
}

/// W podglądzie statku podpis i ikony zajmują oddzielne wiersze.
fn peek_size(ctx: &egui::Context, cx: &CardCx, key: CardKey, width: f32) -> egui::Vec2 {
    let mut size = cv::card_size(cx, key, width, CropMode::Cropped);
    if let Some(ship) = cx.state.ship(key.ship)
        && let Some((_, n, max)) = charges(ship, key.slot)
    {
        let th = theme::get();
        let name = cv::caption(cx.pack, ship, key.slot);
        let title = ctx.fonts_mut(|f| f.layout(name.to_owned(), th.small(), th.col.text, width));
        let icons = [(w::Unit::Charge, i32::from(n), i32::from(max.max(n)))];
        size.y += title.size().y + w::units_height(th, width, &icons, th.size.unit) + 2. * GAP;
    }
    size
}

/// Kolumny podglądu od góry do dołu, z zachowaniem rozmiarów zmierzonych kart.
fn peek_columns(
    ctx: &egui::Context,
    cx: &CardCx,
    ship: ObjectId,
    n: usize,
    max_h: f32,
    scale: f32,
) -> Vec<PeekColumn> {
    let mut cols = Vec::new();
    for i in (0..n).filter_map(|i| u8::try_from(i).ok()) {
        if cx
            .state
            .ship(ship)
            .and_then(|s| s.card.as_ref())
            .and_then(|c| c.upgrades.get(usize::from(i)))
            .is_some_and(|u| u.assigned_away())
        {
            continue;
        }

        let key = CardKey::upgrade(ship, i);
        let cw = if cv::is_wide(cx, key, CropMode::Cropped) {
            (UPGRADE_W * 2.0 + GAP) * scale
        } else {
            UPGRADE_W * scale
        };
        let size = peek_size(ctx, cx, key, cw);
        push_peek_card(&mut cols, max_h, i, size);
    }
    cols
}

/// Rozmiar `size` zmniejszony proporcjonalnie, żeby zmieścił się w `room` (nigdy większy).
fn fit_size(size: egui::Vec2, room: egui::Vec2) -> egui::Vec2 {
    let s = (room.x / size.x.max(1.0))
        .min(room.y / size.y.max(1.0))
        .clamp(0.0, 1.0);
    size * s
}

/// Prostokąt przesunięty do wnętrza `bounds` (większy niż `bounds`: przy lewym górnym rogu).
fn clamp_into(r: Rect, bounds: Rect) -> Rect {
    let x = r.min.x.min(bounds.max.x - r.width()).max(bounds.min.x);
    let y = r.min.y.min(bounds.max.y - r.height()).max(bounds.min.y);
    Rect::from_min_size(pos2(x, y), r.size())
}

/// Najmniejsza skala kart w podglądzie statku (niżej karta byłaby nieczytelna; wtedy podgląd
/// wychodzi poza dół środka stołu).
const PEEK_MIN_SCALE: f32 = 0.4;

/// Podgląd kart statku (tylko do odczytu, warstwa podpowiedzi: nie przechwytuje myszy).
/// Stoi w wolnym środku stołu (`Layout::center`, więc nie na doku ani na pasku przeciwnika):
/// po prawej, gdy kursor jest w lewej połowie, inaczej po lewej; karty maleją, gdy się nie
/// mieszczą.
fn ship_peek(
    ctx: &egui::Context,
    cx: &CardCx,
    layout: &Layout,
    id: ObjectId,
    ship: &StateShip,
    cursor_x: Option<f32>,
) {
    let th = theme::get();
    let pad = th.sp.md;
    let room = layout.center;
    let header_h = 76.0;
    let pilot = CardKey::pilot(id);
    let pilot_w0 = if cv::is_wide(cx, pilot, CropMode::Full) {
        PEEK_PILOT_WIDE_W
    } else {
        PEEK_PILOT_W
    };
    let n = ship.card.as_ref().map_or(0, |c| c.upgrades.len());
    let body_h = room.height() - header_h - pad * 2.0;
    // Największa skala, przy której karta pilota mieści się w wysokości, a kolumny w szerokości.
    let mut scale = 1.0_f32;
    let (pilot_w, cols, body_w) = loop {
        let pilot_w = pilot_w0 * scale;
        let cols = peek_columns(ctx, cx, id, n, body_h, scale);
        let body_w = pilot_w + cols.iter().map(|col| col.width + GAP).sum::<f32>();
        let pilot_h = peek_size(ctx, cx, pilot, pilot_w).y;
        let fits = pilot_h <= body_h && body_w + pad * 2.0 <= room.width();
        if fits || scale <= PEEK_MIN_SCALE {
            break (pilot_w, cols, body_w);
        }
        scale = (scale * 0.9).max(PEEK_MIN_SCALE);
    };
    let width = body_w + pad * 2.0;
    let right_side = cursor_x.is_none_or(|x| x < room.center().x);
    let x = if right_side {
        room.max.x - width
    } else {
        room.min.x
    };
    let mut sink = Vec::new();
    let mut edit = None;
    egui::Area::new(Id::new("ship_peek"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(x.max(room.min.x), room.min.y))
        .interactable(false)
        .constrain(false)
        .show(ctx, |ui| {
            ui.shrink_clip_rect(room);
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(pad as i8))
                .show(ui, |ui| {
                    ui.set_width(body_w);
                    ui.spacing_mut().item_spacing.y = th.sp.xs;
                    ship_header(ui, cx, id, ship, false, false, &mut edit, &mut sink, |_| {});
                    ui.add_space(th.sp.xs);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.vertical(|ui| {
                            ui.set_width(pilot_w);
                            dock_card(
                                ui, cx, pilot, pilot_w, ship, false, false, &mut edit, &mut sink,
                            );
                        });
                        for col in &cols {
                            ui.vertical(|ui| {
                                ui.set_width(col.width);
                                ui.spacing_mut().item_spacing.y = GAP;
                                for &(i, cw) in &col.cards {
                                    dock_card(
                                        ui,
                                        cx,
                                        CardKey::upgrade(id, i),
                                        cw,
                                        ship,
                                        false,
                                        false,
                                        &mut edit,
                                        &mut sink,
                                    );
                                }
                            });
                        }
                    });
                });
        });
}

// --- Powiększenie --------------------------------------------------------------------------------

/// Cała karta (z szarą częścią i ograniczeniami) na lewo od doku (`left_of`), na wysokości
/// karty źródłowej; karta spoza doku (wymuszona krokiem skryptu) na środku okna. Rośnie od
/// rozmiaru karty źródłowej (`t` = postęp otwarcia).
fn zoom(
    ctx: &egui::Context,
    cx: &CardCx,
    layout: &Layout,
    key: CardKey,
    src: Option<(Rect, f32)>,
    t: f32,
) {
    let th = theme::get();
    let m = th.sp.sm;
    let zcx = CardCx {
        view: CardView::Original,
        pulse: &[],
        ..*cx
    };
    let wide = cv::is_wide(&zcx, key, CropMode::Full);
    let full_w = if wide && key.slot == CardSlotLocal::Pilot {
        ZOOM_WIDE_W
    } else {
        ZOOM_W
    };
    let screen = layout.screen;
    // Cała karta w granicach okna: wyższa (albo szersza) niż okno maleje do jego rozmiaru.
    let size = fit_size(
        cv::card_size(&zcx, key, full_w, CropMode::Full),
        screen.shrink(m).size(),
    );
    let target = match src {
        Some((s, left_of)) => Rect::from_min_size(
            pos2(left_of - m - size.x, s.center().y - size.y * 0.5),
            size,
        ),
        None => Rect::from_center_size(screen.center(), size),
    };
    let target = clamp_into(target, screen.shrink(m));
    let from = src.map_or(target, |(s, _)| s);
    let rect = Rect::from_min_max(from.min.lerp(target.min, t), from.max.lerp(target.max, t));
    egui::Area::new(Id::new("card_zoom"))
        .order(egui::Order::Tooltip)
        .fixed_pos(rect.min)
        .interactable(false)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(t.clamp(0.0, 1.0).max(0.3));
            card_view(ui, &zcx, key, rect.width().max(8.0), CropMode::Full);
        });
}

// --- Systemy ---------------------------------------------------------------------------------------

/// Statek gry pod kursorem (baza zawiera punkt stołu pod kursorem), gdy mysz nie jest nad
/// panelem egui i nic nie jest przeciągane. Krok skryptu `HoverShip` wymusza podgląd.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn find_peek_ship(
    game: Res<Game>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    ships: Query<(&Ship, &Transform)>,
    mouse: Res<ButtonInput<MouseButton>>,
    egui_input: Res<EguiWantsInput>,
    mut ui_state: ResMut<CardsUi>,
    settings: Res<AppSettings>,
    mut contexts: EguiContexts,
) {
    let (camera, cam_t) = *camera;
    // Piksele logiczne okna -> punkty egui (P-D1); bez kontekstu egui (pierwsze klatki) bez podglądu.
    let Ok(ppp) = contexts.ctx_mut().map(|c| c.pixels_per_point()) else {
        return;
    };
    let scale = window.scale_factor();
    let screen = |t: &Transform| {
        camera
            .world_to_viewport(cam_t, t.translation)
            .ok()
            .map(|p| viewport_to_egui(p, scale, ppp))
    };
    // Ustawienie `Hover cards` (klawisz `H`).
    let peek = if game.session.is_none() || !settings.hover_cards {
        None
    } else if let Some(id) = ui_state.force_peek {
        ships
            .iter()
            .find(|(s, _)| s.game == Some(id))
            .and_then(|(_, t)| screen(t))
            .map(|p| (id, p))
    } else if egui_input.wants_pointer_input() || mouse.pressed(MouseButton::Left) {
        None
    } else {
        window.cursor_position().and_then(|cursor| {
            let ray = camera.viewport_to_world(cam_t, cursor).ok()?;
            let point = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
            ships
                .iter()
                .find(|(s, t)| s.game.is_some() && point_in_base(t, s.base_mm, point))
                .and_then(|(s, _)| s.game)
                .map(|id| (id, viewport_to_egui(cursor, scale, ppp)))
        })
    };
    if ui_state.peek != peek {
        ui_state.peek = peek;
    }
}

/// Miejsce karty w rdzeniu.
pub fn core_slot(slot: CardSlotLocal) -> CardSlot {
    match slot {
        CardSlotLocal::Pilot => CardSlot::Pilot,
        CardSlotLocal::Upgrade(i) => CardSlot::Upgrade(i),
        CardSlotLocal::Condition(id) => CardSlot::Condition(id),
    }
}

/// Co robi klik gracza `me` w kartę `key` (tabela P-D7; ten sam wynik dla kroku skryptu
/// `ClickCard`). Na karcie przeciwnika gracz może użyć wyłącznie opcji dla
/// atakującego. Pokazujemy je niezależnie od stanu walki, jak dla własnych kart.
pub fn card_click_for(st: &GameState, pack: &Pack, me: PlayerId, key: CardKey) -> CardClick {
    match st.ship(key.ship) {
        Some(ship) if ship.owner == me && ship.card.is_some() => cv::card_click(
            &abilities_ui::dock_buttons(st, pack, ship, core_slot(key.slot)),
        ),
        Some(ship) if ship.card.is_some() => {
            use icewing_core::ability::{When, Window};
            let mut buttons = abilities_ui::dock_buttons(st, pack, ship, core_slot(key.slot));
            buttons.retain(|b| {
                b.program.is_some_and(|(slot, i)| {
                    icewing_core::rules::ability::program(st, ship, slot)
                        .and_then(|p| p.abilities.get(usize::from(i)))
                        .is_some_and(|a| matches!(a.when, When::Window(Window::AttackerChoice)))
                })
            });
            cv::card_click(&buttons)
        }
        _ => CardClick::Nothing,
    }
}

/// Klik w kartę: zdolność do gry (odmowę zasad pokazuje gra jako toast) albo menu przy karcie.
fn click_card(
    st: &GameState,
    pack: &Pack,
    me: PlayerId,
    key: CardKey,
    menu: &mut Option<CardKey>,
    out: &mut Vec<GameCmd>,
) {
    match card_click_for(st, pack, me, key) {
        CardClick::Use(b) => {
            info!("ui: card click {key:?} -> {}", b.label);
            *menu = None;
            out.push(GameCmd::Propose(abilities_ui::use_action(
                key.ship,
                core_slot(key.slot),
                &b,
            )));
        }
        CardClick::Menu(_) => {
            // Drugi klik w tę samą kartę zamyka menu.
            *menu = if *menu == Some(key) { None } else { Some(key) };
        }
        CardClick::Nothing => *menu = None,
    }
}

/// Małe menu zdolności przy karcie `card` (P-D7: karta z kilkoma zdolnościami z danych).
/// Pozycje to etykiety z `abilities.json` w kolejności danych, bez wyszarzania (odmowa zasad =
/// toast). Zwraca prostokąt menu; `true` w drugim polu: wybrano pozycję.
fn ability_menu(
    ctx: &egui::Context,
    layout: &Layout,
    key: CardKey,
    card: Rect,
    items: &[abilities_ui::AbilityButton],
    out: &mut Vec<GameCmd>,
) -> (Rect, bool) {
    let th = theme::get();
    let mut picked = false;
    let resp = egui::Area::new(Id::new("card_ability_menu"))
        .order(egui::Order::Foreground)
        // Na lewo od karty, równo z jej górą: nie zasłania nazwy ani tekstu karty.
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(card.min.x - 4.0, card.min.y))
        .constrain_to(layout.screen)
        .show(ctx, |ui| {
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.xs as i8))
                .show(ui, |ui| {
                    ui.set_max_width(260.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (i, b) in items.iter().enumerate() {
                        let r = ui
                            .add(button(Kind::Secondary, &b.label).small())
                            .on_hover_text(&b.hint);
                        cv::note_pointed(ui, &r, key);
                        if plain_click(ui, &r) {
                            info!("ui: card menu {key:?} -> {i} {}", b.label);
                            out.push(GameCmd::Propose(abilities_ui::use_action(
                                key.ship,
                                core_slot(key.slot),
                                b,
                            )));
                            picked = true;
                        }
                    }
                });
        });
    (resp.response.rect, picked)
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn card_overlay(
    mut contexts: EguiContexts,
    game: Res<Game>,
    selected: Res<Selected>,
    selection: Res<Selection>,
    table_ships: Query<&Ship>,
    pack: Res<Pack>,
    images: Res<UiImages>,
    layout: Res<Layout>,
    settings: Res<AppSettings>,
    mut ui_state: ResMut<CardsUi>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let Some(s) = game.session.as_ref() else {
        // Statek lokalny ze skryptu (bez gry): sama karta pilota.
        if let Some(ship) = selection
            .0
            .and_then(|e| table_ships.get(e).ok())
            .filter(|s| s.game.is_none())
        {
            let rect = layout::compute(
                ctx.content_rect().size(),
                LayoutFlags {
                    dock: true,
                    ..LayoutFlags::default()
                },
            )
            .card_dock;
            let frame = w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8));
            w::panel_at(&ctx, Id::new("card_dock_local"), rect, frame, |ui| {
                local_card(ui, &pack, &images, ship);
            });
        }
        return Ok(());
    };
    let st = s.state();
    let me = s.me();
    let selected = selected.ship().filter(|id| st.ship(*id).is_some());
    let pulse = std::mem::take(&mut ui_state.pulse);
    let cx = CardCx {
        state: st,
        pack: &pack,
        images: &images,
        view: settings.card_view,
        pulse: &pulse,
    };
    let mut out = Vec::new();
    let mut drawn: Vec<Drawn> = Vec::new();

    // Dok: wysuwa się z prawej krawędzi i zanika.
    let visible = ui_state.panel_open && selected.is_some();
    let open_t = anim::open(&ctx, Id::new("card_dock_open"), visible);
    if let (true, Some(id)) = (visible, selected) {
        ui_state.last_dock = Some((layout.card_dock, id));
    }
    let dock_ship = ui_state
        .last_dock
        .map(|(r, id)| (if visible { layout.card_dock } else { r }, id))
        .filter(|(_, id)| st.ship(*id).is_some());
    let mut dock_rect = None;
    if open_t > 0.0
        && let Some((rect, id)) = dock_ship
        && let Some(ship) = st.ship(id)
    {
        let rect = rect.translate(anim::slide(open_t, vec2(rect.width() + th.sp.lg, 0.0)));
        dock_rect = Some(rect);
        let frame = w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8));
        let advanced = settings.advanced;
        egui::Area::new(Id::new("card_dock"))
            .fixed_pos(rect.min)
            .constrain(false)
            .order(egui::Order::Middle)
            .show(&ctx, |ui| {
                // Inny statek w doku: karty przenikają (D7).
                let swap = anim::swap(ui.ctx(), Id::new("card_dock_swap"), u64::from(id));
                ui.set_opacity(open_t * swap);
                let inner = rect.size() - frame.total_margin().sum();
                frame.show(ui, |ui| {
                    ui.set_min_size(inner);
                    ui.set_max_size(inner);
                    drawn = dock_body(ui, &cx, id, ship, s, &mut ui_state, advanced, &mut out);
                });
            });
    }
    // Schowany dok: uchwyt przy prawej krawędzi (pulsuje, gdy wskazano kartę tego statku).
    if !ui_state.panel_open
        && let Some(id) = selected
    {
        let side = th.size.control_h + th.sp.sm;
        let r = Rect::from_min_size(
            pos2(
                layout.screen.max.x - th.sp.sm - side,
                layout.card_dock.min.y,
            ),
            vec2(side, side),
        );
        let pulse_c = pulse_color(&pulse, |k| k.ship == id);
        w::panel_at(
            &ctx,
            Id::new("card_dock_handle"),
            r,
            w::panel_frame(th).inner_margin(egui::Margin::same(4)),
            |ui| {
                if w::icon_button(ui, Glyph::ChevronLeft, t::SHOW_CARD).clicked() {
                    ui_state.panel_open = true;
                }
                if let Some(c) = pulse_c {
                    pulse_frame(ui.painter(), r, c);
                }
            },
        );
    }

    // Klik w kartę = użycie albo menu zdolności; `Alt` + klik = wskazanie (zbiera `card_view`).
    // Menu żyje tylko przy karcie widocznej w doku wybranego statku (zmiana statku je zamyka).
    let mut menu = ui_state
        .menu
        .filter(|k| visible && Some(k.ship) == selected);
    for d in &drawn {
        if d.resp.clicked() && !ctx.input(|i| i.modifiers.alt) {
            click_card(st, &pack, me, d.key, &mut menu, &mut out);
        }
    }
    if let Some(key) = menu {
        let items = match card_click_for(st, &pack, me, key) {
            CardClick::Menu(items) => items,
            _ => Vec::new(),
        };
        match drawn.iter().find(|d| d.key == key) {
            Some(d) if !items.is_empty() => {
                let card = d.resp.rect;
                let (rect, picked) = ability_menu(&ctx, &layout, key, card, &items, &mut out);
                // Wybór albo klik obok (poza menu i kartą) zamyka menu.
                let outside = ctx.input(|i| {
                    i.pointer.any_click()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|p| !rect.contains(p) && !card.contains(p))
                });
                if picked || outside {
                    menu = None;
                }
            }
            _ => menu = None,
        }
    }
    ui_state.menu = menu;

    // Powiększenie: najechanie 0,25 s albo krok skryptu.
    let now = anim::now(&ctx);
    let hovered = drawn.iter().find(|d| d.hovered);
    ui_state.hover = match (hovered, ui_state.hover) {
        (Some(d), Some((k, since))) if k == d.key => Some((k, since)),
        (Some(d), _) => Some((d.key, now)),
        (None, _) => None,
    };
    let mut zoomed = false;
    if let Some((key, since)) = ui_state.hover
        && let Some(d) = hovered
    {
        let ready = now - since >= ZOOM_DELAY;
        let t = anim::open(&ctx, Id::new(("card_zoom", key)), ready);
        if ready || t > 0.0 {
            let left = dock_rect.map_or(d.resp.rect.min.x, |r| r.min.x);
            zoom(&ctx, &cx, &layout, key, Some((d.resp.rect, left)), t);
            zoomed = true;
        } else {
            ctx.request_repaint();
        }
    }
    if !zoomed
        && let Some(key) = ui_state.force_hover
        && st.ship(key.ship).is_some()
    {
        let src = drawn
            .iter()
            .find(|d| d.key == key)
            .zip(dock_rect)
            .map(|(d, r)| (d.resp.rect, r.min.x));
        zoom(&ctx, &cx, &layout, key, src, 1.0);
        zoomed = true;
    }

    // Podgląd statku pod kursorem albo zamówiony przez inny panel; nie dubluje doku.
    let requested = ui_state.requested_peek.take();
    let peek = requested
        .map(|id| (id, None))
        .or(ui_state.peek.map(|(id, p)| (id, Some(p.x))))
        .filter(|(id, _)| !(visible && Some(*id) == selected));
    if !zoomed
        && settings.hover_cards
        && let Some((id, cursor_x)) = peek
        && let Some(ship) = st.ship(id)
    {
        let pcx = CardCx {
            view: CardView::Original,
            pulse: &[],
            ..cx
        };
        ship_peek(&ctx, &pcx, &layout, id, ship, cursor_x);
    }

    ui_state.pulse = pulse;
    out.extend(cv::take_pointed(&ctx));
    inbox.0.extend(out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_click_uses_holder_and_stable_assignment_id() {
        use crate::script::{Script, Step};
        use PlayerId::{Guest, Host};
        use icewing_core::{GameId, apply, state::ShipCondition};

        let mut st = GameState::new(GameId([7; 16]));
        let script = Script::parse(include_str!(
            "../../../../docs/scripts/uip-ability-multi.ron"
        ))
        .unwrap();
        let Step::Act(spawn) = &script.steps[0] else {
            panic!()
        };
        apply(&mut st, Host, spawn).unwrap();
        // Stan przypisany przez drugą stronę, z programem w jej eskadrze.
        st.players[1].extras.push(ron::from_str(r#"(
            xws: "testcondition", name: "Test condition", kind: Condition,
            program: (abilities: [
                (label: "Automatic", when: Phase(End, Start), mode: Must, steps: [Gain(This, Stress, N(1))]),
                (label: "Gain focus", when: Setup, steps: [Gain(This, Focus, N(1))]),
            ]),
        )"#).unwrap());
        st.abilities.next_condition = 8;
        st.ships
            .get_mut(&1)
            .unwrap()
            .conditions
            .push(ShipCondition {
                id: 7,
                xws: "testcondition".into(),
                from: Guest,
                secret: None,
                pilot_damage: None,
                mission_points: 0,
            });
        let key = CardKey::condition(1, 7);
        let pack = Pack::default();
        let signal = crate::pointer::card_signal(key);
        assert!(crate::pointer::signal_valid(&st, &signal));
        assert_eq!(card_click_for(&st, &pack, Guest, key), CardClick::Nothing);
        assert_eq!(
            card_click_for(&st, &pack, Host, CardKey::condition(1, 0)),
            CardClick::Nothing
        );
        let mut out = vec![];
        click_card(&st, &pack, Host, key, &mut None, &mut out);
        let [GameCmd::Propose(act)] = out.as_slice() else {
            panic!()
        };
        assert_eq!(
            *act,
            Action::UseCardAbility {
                ship: 1,
                card: CardSlot::Condition(7),
                ability: 1,
            }
        );
        apply(&mut st, Host, act).unwrap();
        assert_eq!(
            st.ship(1)
                .unwrap()
                .token_count(icewing_core::state::Token::Focus),
            1
        );
        let hidden = &mut st.ships.get_mut(&1).unwrap().conditions[0];
        hidden.secret = Some([0; 32]);
        hidden.xws.clear();
        assert!(!crate::pointer::signal_valid(&st, &signal));
        assert_eq!(card_click_for(&st, &pack, Host, key), CardClick::Nothing);
        st.ships.get_mut(&1).unwrap().conditions.clear();
        assert!(!crate::pointer::signal_valid(&st, &signal));
        assert_eq!(card_click_for(&st, &pack, Host, key), CardClick::Nothing);
    }

    #[test]
    fn charge_click_does_not_activate_the_card() {
        use crate::script::{Script, Step};
        use icewing_core::{GameId, apply};
        let mut st = GameState::new(GameId([7; 16]));
        let mut script = Script::parse(include_str!(
            "../../../../docs/scripts/uip-ability-multi.ron"
        ))
        .unwrap();
        let Step::Act(spawn) = &mut script.steps[0] else {
            panic!()
        };
        let Action::SpawnSquad { squad, .. } = spawn else {
            panic!()
        };
        squad.ships[0].charges = 3;
        squad.ships[0].pilot.name = "Blue Squadron Escort with a very long title".into();
        apply(&mut st, PlayerId::Host, spawn).unwrap();
        let ship = st.ship(1).unwrap();
        for view in [CardView::Names, CardView::Descriptions, CardView::Original] {
            for (key, counter, slot, width) in [
                (CardKey::pilot(1), Counter::Charges, CardSlot::Pilot, 280.),
                (
                    CardKey::upgrade(1, 0),
                    Counter::UpgradeCharges(0),
                    CardSlot::Upgrade(0),
                    UPGRADE_W,
                ),
            ] {
                let ctx = egui::Context::default();
                ctx.set_fonts(theme::fonts(None));
                let cx = CardCx {
                    state: &st,
                    pack: &Pack::default(),
                    images: &UiImages::default(),
                    view,
                    pulse: &[],
                };
                let frame = |events| {
                    let mut out = Vec::new();
                    let mut clicked = false;
                    let mut hovered = false;
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            let drawn = dock_card(
                                ui, &cx, key, width, ship, true, false, &mut None, &mut out,
                            );
                            hovered = drawn.hovered;
                            clicked = drawn.resp.clicked();
                        },
                    );
                    output.textures_delta.clear();
                    (clicked, hovered, out)
                };
                frame(vec![]);
                let rect = ctx
                    .read_response(Id::new(("dock_stat", key.ship, counter)))
                    .unwrap()
                    .rect;
                assert_eq!(rect.width(), w::pips_width(theme::get(), 3));
                let pos = rect.center();
                assert!(
                    frame(vec![egui::Event::PointerMoved(pos)]).1,
                    "{view:?} {slot:?}"
                );
                let event = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(vec![egui::Event::PointerMoved(pos), event(true)]);
                let (clicked, _, out) = frame(vec![event(false)]);
                assert!(!clicked);
                assert!(
                    matches!(out.as_slice(),[GameCmd::Propose(a)] if *a==abilities_ui::charge_action(1,slot))
                );
            }
        }
    }

    #[test]
    fn alt_click_on_flip_icon_only_points_at_upgrade() {
        let ctx = egui::Context::default();
        let card = Rect::from_min_size(pos2(20.0, 20.0), vec2(140.0, 200.0));
        let pos = pos2(card.right() - 15.0, card.top() + 15.0);
        let frame = |events| {
            let mut flip = false;
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| flip = flip_icon(ui, 3, 2, card));
            // Test obsługuje tylko wejście, bez renderera tekstur.
            output.textures_delta.clear();
            flip
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        for alt in [true, false] {
            let modifiers = egui::Modifiers {
                alt,
                ..Default::default()
            };
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            assert!(!frame(vec![
                egui::Event::ModifiersChanged(modifiers),
                event(true)
            ]));
            assert_eq!(frame(vec![event(false)]), !alt);
            let commands = cv::take_pointed(&ctx);
            if alt {
                assert!(matches!(commands.as_slice(), [GameCmd::Signal(signal)]
                    if *signal == crate::pointer::card_signal(CardKey::upgrade(3, 2))));
            } else {
                assert!(commands.is_empty());
            }
        }
    }

    #[test]
    fn peek_keeps_narrow_cards_at_measured_width() {
        let mut cols = Vec::new();
        let max_h = 200.0 + GAP;
        push_peek_card(&mut cols, max_h, 0, vec2(70.0, 100.0));
        push_peek_card(&mut cols, max_h, 1, vec2(140.0, 100.0));
        push_peek_card(&mut cols, max_h, 2, vec2(70.0, 100.0));
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0].width, 140.0);
        assert_eq!(cols[0].height, max_h);
        assert_eq!(cols[0].cards, [(0, 70.0), (1, 140.0)]);
    }

    #[test]
    fn zoom_and_peek_fit_their_regions() {
        // Karta pilota 420 x 584 przy oknie 1280 x 720 w skali 150% (853 x 480 pkt): maleje do
        // wysokości, proporcja zostaje.
        let s = fit_size(vec2(420.0, 584.0), vec2(837.0, 464.0));
        assert!((s.y - 464.0).abs() < 0.01);
        assert!((s.x / s.y - 420.0 / 584.0).abs() < 1e-4);
        // Mieści się: bez zmian (nie rośnie).
        assert_eq!(
            fit_size(vec2(100.0, 50.0), vec2(800.0, 600.0)),
            vec2(100.0, 50.0)
        );
        // Przesunięcie do wnętrza; za duży prostokąt przy lewym górnym rogu.
        let b = Rect::from_min_max(pos2(8.0, 8.0), pos2(845.0, 472.0));
        let r = clamp_into(
            Rect::from_min_size(pos2(-50.0, 300.0), vec2(200.0, 300.0)),
            b,
        );
        assert_eq!(r.min, pos2(8.0, 172.0));
        let big = clamp_into(
            Rect::from_min_size(pos2(100.0, 100.0), vec2(900.0, 500.0)),
            b,
        );
        assert_eq!(big.min, b.min);
    }

    #[test]
    fn dock_columns_fill_the_dock() {
        // Dwie kolumny i odstęp to szerokość wnętrza doku (300 - 2 x 8).
        assert_eq!(
            UPGRADE_W * 2.0 + GAP,
            layout::DOCK_W - 2.0 * theme::get().sp.sm
        );
    }
}
