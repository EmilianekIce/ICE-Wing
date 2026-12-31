//! Karty statków (krok UI.5): prawy dok karty wybranego statku, powiększenie całej karty po
//! prawym kliknięciu i podgląd kart statku pod kursorem (`ship_peek`). Zastępuje `cards.rs` (paski
//! z miniaturami znikają: zastępują je zakładki eskadry z UI.4) i `ui.rs`.
//!
//! - Dok (region `Layout::card_dock`, 300 px): nagłówek (inicjatywa, nazwa, kratki zdrowia,
//!   Moc/ładunki, żetony), karta pilota na całą szerokość bez ilustracji, ulepszenia w dwóch
//!   kolumnach po 138 px bez szarego panelu i górnej grafiki (P-D6; karta bez przycięcia,
//!   pozioma, na dwie kolumny). Wysuwa się przy wyborze statku, `C` chowa.
//! - Klik karty uruchamia program zdolności, Alt + klik wskazuje ją rywalowi.
//!   Kadłub, osłony, żetony, ładunki i Moc to odczyt stanu gry.
//! - Prawy klik pokazuje całą kartę obok doku do ponownego kliknięcia lub zjechania z karty.
//! - Podgląd statku pod kursorem stoi w wolnym środku stołu (`Layout::center`) po stronie
//!   przeciwnej do kursora; karty maleją, gdy się nie mieszczą.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use egui::{Align2, Color32, Id, Pos2, Rect, RichText, Sense, Ui, pos2, vec2};
use icewing_core::action::Action;
use icewing_core::geometry::ObjectId;
use icewing_core::rules::{self, Weapon};
use icewing_core::signal::CardSlot;
use icewing_core::state::{Counter, GameState, Phase, PlayerId, Ship as StateShip};

use super::anim;
use super::card_view::{
    self as cv, CardClick, CardCx, CardKey, CardSlotLocal, CropMode, card_view, pulse_color,
    pulse_frame,
};
use super::console::{ConsoleState, Pick};
use super::icons::UiImages;
use super::layout::{self, Layout, LayoutFlags};
use super::selection::Selected;
use super::theme;
use super::widgets::{self as w, Glyph, Kind, button};
use crate::abilities_ui;
use crate::coords::viewport_to_egui;
use crate::data_update::{AppSettings, CardView};
use crate::game::{Game, GameCmd, GameInbox};
use crate::pack::Pack;
use crate::table::{Selection, Ship};
use crate::testships;
use crate::text as t;

/// Maksymalna szerokość kolumny ulepszeń w doku i w podglądzie.
pub const UPGRADE_W: f32 = 138.0;
/// Odstęp kart.
const GAP: f32 = 8.0;
/// Karta pilota w podglądzie statku (pionowa i pozioma Standard Loadout).
const PEEK_PILOT_W: f32 = 230.0;
const PEEK_PILOT_WIDE_W: f32 = 340.0;
/// Powiększenie: karta ulepszenia i pionowa karta pilota, pozioma karta pilota.
const ZOOM_W: f32 = 420.0;
const ZOOM_WIDE_W: f32 = 640.0;
/// Kratki zdrowia: wysokość rzędu w doku i w podglądzie.
const HEALTH_ROW_H: f32 = 8.0;

pub struct CardDockPlugin;

impl Plugin for CardDockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CardsUi>()
            .add_systems(Update, find_peek_ship.after(crate::table::HitTest))
            .add_systems(EguiPrimaryContextPass, card_overlay.in_set(super::UiPanels));
    }
}

/// Stan kart na ekranie (lokalny, nie wchodzi do gry).
#[derive(Resource)]
pub struct CardsUi {
    /// Widoczność własnej eskadry w skrypcie.
    pub own_open: bool,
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
    /// Przypięcie szarej zakładki działa także przy wyłączonym Hover cards.
    pub(super) pinned_lost: Option<(icewing_core::GameId, ObjectId)>,
    /// Karta otwarta prawym przyciskiem, dopóki kursor jest nad jej miniaturą.
    preview: Option<CardKey>,
    /// Ostatni prostokąt i statek doku (dok wysuwa się z nimi przy chowaniu).
    last_dock: Option<(Rect, ObjectId)>,
    /// Przewinięcie doku wymuszone krokiem skryptu `CardScroll` (punkty od góry).
    pub scroll_to: Option<f32>,
    /// Karta z otwartym menu zdolności (P-D7; klik w kartę z kilkoma zdolnościami albo krok
    /// skryptu `ClickCard` bez `pick`).
    pub menu: Option<CardKey>,
    queue_for: Option<(icewing_core::GameId, ObjectId)>,
    /// Dotknięcie nazwy otwiera kartę bez wykonywania jej zdolności.
    reader: Option<(icewing_core::GameId, CardKey)>,
    reader_image: bool,
}

impl Default for CardsUi {
    fn default() -> Self {
        Self {
            own_open: true,
            panel_open: true,
            pulse: Vec::new(),
            force_hover: None,
            force_peek: None,
            peek: None,
            requested_peek: None,
            pinned_lost: None,
            preview: None,
            last_dock: None,
            scroll_to: None,
            menu: None,
            queue_for: None,
            reader: None,
            reader_image: false,
        }
    }
}

impl CardsUi {
    /// Kolor wskazania którejś karty statku (zakładka statku pulsuje, gdy karty nie widać).
    pub fn ship_pulse(&self, ship: ObjectId) -> Option<Color32> {
        pulse_color(&self.pulse, |k| k.ship == ship)
    }

    /// Podgląd kart statku jak po najechaniu na statek (najechanie na zakładkę eskadry albo
    /// plakietkę przeciwnika, UI.4); wołać co klatkę, póki trwa najechanie.
    pub fn request_peek(&mut self, ship: ObjectId) {
        self.requested_peek = Some(ship);
    }

    fn shortcut(&mut self, action: Action, ctrl: bool) -> Option<GameCmd> {
        let queue = self.queue_for.take().is_some() || ctrl;
        route_action(action, queue)
    }

    fn preview<'a>(&mut self, drawn: &'a [Drawn]) -> Option<&'a Drawn> {
        let current = drawn.iter().find(|d| d.hovered).filter(|d| {
            if d.secondary {
                self.preview != Some(d.key)
            } else {
                self.preview == Some(d.key) && !d.resp.clicked()
            }
        });
        self.preview = current.map(|d| d.key);
        current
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

/// Nagłówek karty statku. Zwraca kliknięcie zamknięcia w doku. W podglądzie
/// cała szerokość obok inicjatywy jest dostępna na pełną nazwę statku.
fn ship_header(
    ui: &mut Ui,
    cx: &CardCx,
    id: ObjectId,
    ship: &StateShip,
    mine: bool,
    closable: bool,
) -> bool {
    let th = theme::of(ui);
    let width = ui.available_width();
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.sm;
        let init = if cx.lost.is_some() {
            ship.initiative()
        } else {
            rules::initiative(cx.state, id)
        };
        w::ship_badge(ui, init, player_no(ship.owner), 24.0);
        let right = if closable {
            th.size.control_h + th.sp.sm
        } else {
            0.
        };
        let name_w = (ui.available_width() - right).max(40.0);
        let g = ui
            .painter()
            .layout(ship.name.clone(), th.heading(), th.col.text, name_w);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, g.size().y.max(24.)), Sense::hover());
        ui.painter().galley(
            pos2(r.min.x, r.center().y - g.size().y * 0.5),
            g,
            th.col.text,
        );
        if closable {
            closed = w::icon_button(ui, Glyph::Close, t::HIDE_CARD).clicked();
        }
    });
    let subtitle = t::dock_subtitle(mine, ship.card.as_ref());
    if cx.lost.is_some() {
        w::muted(ui, &format!("Lost · {subtitle}"));
    } else {
        w::muted(ui, &subtitle);
    }
    // Kadłub i tarcze wprost ze stanu po rozliczeniu efektów.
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
    hp.on_hover_text(format!(
        "{} {}/{} · {} {}/{}",
        t::HULL,
        ship.counter(Counter::Hull),
        hull_max,
        t::SHIELDS,
        ship.counter(Counter::Shields),
        shield_max
    ));
    // Moc i żetony statku.
    let card = ship.card.as_ref();
    let force = card.map_or(0, |c| c.force);
    let value = ship.counter(Counter::Force);
    let tokens = if cx.lost.is_some() {
        // Namierzenia przy celu i żetony misji dotyczą aktualnego stołu.
        ship.tokens
            .iter()
            .filter(|(token, _)| !matches!(token, icewing_core::state::Token::Lock { .. }))
            .map(|(token, n)| (super::icons::Sym::token(token), *n, t::token_name(token)))
            .collect()
    } else {
        super::console::token_syms(id, cx.state, cx.names)
    };
    if force > 0 || value > 0 || !tokens.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(th.sp.xs + 2., th.sp.xs);
            if force > 0 || value > 0 {
                w::unit_pips(
                    ui,
                    w::Unit::Force,
                    i32::from(force.max(value)),
                    i32::from(value),
                )
                .on_hover_text(format!("Force {value}/{force}"));
            }
            for (sym, n, tip) in tokens {
                super::console::token_glyph(ui, sym, n, &tip, 22.);
            }
        });
    }
    if cx.lost.is_some() {
        return closed;
    }
    for (&slot, state) in &ship.card_state {
        // Pilot i ulepszenia mają swoje ikony także w podglądzie obu eskadr.
        // Dla pozostałych źródeł zostaw opis, gdy nie mają własnej karty na ekranie.
        if matches!(slot, CardSlot::Pilot | CardSlot::Upgrade(_))
            || (closable
                && matches!(slot, CardSlot::Condition(id)
                if ship.conditions.iter().any(|c| c.id == id && c.secret.is_none())))
        {
            continue;
        }
        for (token, n) in &state.tokens {
            ui.label(t::card_token(cx.state, id, slot, token, *n));
        }
    }
    closed
}

// --- Dok ------------------------------------------------------------------------------------------

/// Karta narysowana w tej klatce (do powiększenia i kliknięć).
struct Drawn {
    key: CardKey,
    resp: egui::Response,
    hovered: bool,
    secondary: bool,
    read: bool,
    flip: Option<Box<Action>>,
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

fn card_resources(ship: &StateShip, slot: CardSlotLocal) -> cv::CardResources<'_> {
    cv::CardResources {
        charges: charges(ship, slot),
        markers: ship.card_state.get(&core_slot(slot)),
        ..Default::default()
    }
}

/// Ikony ładunków i żetonów pod całą nazwą karty, również po zawinięciu tekstu.
fn dock_card(
    ui: &mut Ui,
    cx: &CardCx,
    key: CardKey,
    width: f32,
    ship: &StateShip,
    mine: bool,
) -> Drawn {
    if crate::mobile::touch_ui() && cx.lost.is_none() {
        return touch_card(ui, cx, key, width, ship, mine);
    }
    let mut resources = card_resources(ship, key.slot);
    let card = cv::draw_card(ui, cx, key, width, CropMode::Cropped, &mut resources);
    let mut hovered = card.hovered();
    let mut secondary = card.secondary_clicked();
    if let (Some((counter, n, max)), Some(rect)) = (resources.charges, resources.charge_rect) {
        let r = ui.interact(
            rect,
            Id::new(("dock_stat", key.ship, counter)),
            if mine { Sense::click() } else { Sense::hover() },
        );
        hovered |= r.hovered();
        secondary |= r.secondary_clicked();
        // Przechwytujemy klik nad ładunkami, aby nie aktywował karty pod nimi.
        if cx.hover {
            r.on_hover_text(format!("{} {n}/{max}", t::counter_name(counter)));
        }
    }
    if cx.lost.is_none()
        && let Some(markers) = resources.markers
    {
        for (rect, token) in resources.marker_rects {
            let r = ui.interact(rect, Id::new(("dock_marker", key, token)), Sense::click());
            hovered |= r.hovered();
            secondary |= r.secondary_clicked();
            cv::note_pointed(ui, &r, key);
            let tip = match token {
                Some(t) => t::card_token(
                    cx.state,
                    key.ship,
                    core_slot(key.slot),
                    &t,
                    markers.tokens[&t],
                ),
                None => t::card_name(cx.state, key.ship, core_slot(key.slot)),
            };
            if cx.hover {
                r.on_hover_text(tip);
            }
        }
    }
    Drawn {
        key,
        resp: card,
        hovered,
        secondary,
        read: false,
        flip: None,
    }
}

/// Nazwa i liczniki po lewej. Przycisk użycia jest zawsze taki sam, niezależnie
/// od legalności, okna i liczby zdolności. Rozlicza go zwykły click_card.
fn touch_card(
    ui: &mut Ui,
    cx: &CardCx,
    key: CardKey,
    width: f32,
    ship: &StateShip,
    mine: bool,
) -> Drawn {
    let flip = match key.slot {
        CardSlotLocal::Upgrade(i)
            if mine
                && ship
                    .card
                    .as_ref()
                    .and_then(|c| c.upgrades.get(usize::from(i)))
                    .is_some_and(|u| u.dual) =>
        {
            flip_action(cx.state, key.ship, i)
        }
        _ => None,
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let label_w = (width - 60. - if flip.is_some() { 52. } else { 0. }).max(72.);
        let mut resources = card_resources(ship, key.slot);
        let name = ui
            .vertical(|ui| {
                ui.set_width(label_w);
                cv::draw_card(ui, cx, key, label_w, CropMode::Cropped, &mut resources)
            })
            .inner;
        let resp = ui.add_sized([54., 44.], egui::Button::new("Use"));
        cv::note_pointed(ui, &resp, key);
        let flip = flip.filter(|_| {
            let r = ui.add_sized([48., 44.], egui::Button::new(t::FLIP));
            cv::note_pointed(ui, &r, key);
            plain_click(ui, &r)
        });
        Drawn {
            key,
            resp,
            hovered: false,
            secondary: false,
            read: plain_click(ui, &name),
            flip: flip.map(Box::new),
        }
    })
    .inner
}

/// Czytnik ma własne przewijanie, także w poziomie telefonu. Zmiana
/// ilustracji na tekst i z powrotem nie zmienia ustawień gracza.
fn touch_reader(
    ctx: &egui::Context,
    cx: &CardCx,
    key: CardKey,
    image: &mut bool,
    manual: bool,
) -> (bool, bool) {
    let size = ctx.content_rect().size();
    let width = (size.x - 56.).clamp(160., ZOOM_WIDE_W);
    let mut close = false;
    let mut activate = false;
    let modal = super::game_menu::modal(Id::new(("read_card", key)), None).show(ctx, |ui| {
        ui.set_width(width);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(image, false, "Text");
            ui.selectable_value(image, true, "Image");
            if !manual {
                let use_card = ui.button("Use");
                cv::note_pointed(ui, &use_card, key);
                activate = plain_click(ui, &use_card);
            }
            close = ui.button("Close").clicked();
        });
        let view = if *image {
            CardView::Original
        } else {
            CardView::Descriptions
        };
        let full = CardCx { view, ..*cx };
        let bar = ui.spacing().scroll.allocated_width();
        // The modal remembers its previous height. Always give the scroll area
        // the screen budget again after a short description or a rotation.
        let height = (size.y - ui.min_rect().height() - 64.).max(40.);
        egui::ScrollArea::vertical()
            .id_salt(("text_or_image", *image))
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut resources = cx
                    .ship(key.ship)
                    .map(|ship| card_resources(ship, key.slot))
                    .unwrap_or_default();
                cv::draw_card(
                    ui,
                    &full,
                    key,
                    width - bar - 2.,
                    CropMode::Full,
                    &mut resources,
                );
            });
    });
    (close || modal.should_close() || activate, activate)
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

/// Zostaw miejsce na uchwyt także wtedy, gdy karty jeszcze nie wymagają
/// przewijania. Inaczej pasek zwęża i skraca karty, znika po ich zmieszczeniu
/// i w kolejnej klatce cykl zaczyna się od nowa.
fn dock_scroll(ui: &mut Ui, scroll_to: Option<f32>, draw: impl FnOnce(&mut Ui)) {
    let width = (ui.available_width() - ui.spacing().scroll.allocated_width()).max(1.);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("card_dock_scroll")
        .min_scrolled_height(0.)
        .auto_shrink([false, false]);
    if let Some(y) = scroll_to {
        scroll = scroll.vertical_scroll_offset(y);
    }
    scroll.show(ui, |ui| {
        ui.set_width(width);
        draw(ui);
    });
}

fn trigger_bar(
    ui: &mut Ui,
    st: &GameState,
    id: ObjectId,
    queue: &crate::game::triggers::Triggers,
    cards: &mut CardsUi,
    out: &mut Vec<GameCmd>,
) {
    let count = queue.items().len();
    let armed = cards.queue_for == Some((st.game_id, id));
    let label = if armed {
        "Choose a card · Cancel"
    } else {
        "+ Trigger"
    };
    ui.horizontal(|ui| {
        if ui
            .add(button(Kind::Secondary, label).small().selected(armed))
            .on_hover_text(
                "Choose an ability to use as soon as it is legal. You can also Ctrl-click a card.",
            )
            .clicked()
        {
            cards.queue_for = (!armed).then_some((st.game_id, id));
            cards.menu = None;
        }
        w::caption(ui, &format!("{count} / {}", crate::game::triggers::LIMIT));
    });
    for entry in queue.items() {
        let src = entry.src;
        ui.horizontal(|ui| {
            if queue.pending(src) {
                ui.spinner();
            } else if w::icon_button(ui, Glyph::Close, "Remove trigger").clicked() {
                out.push(GameCmd::CancelTrigger(src));
            }
            let name = format!("{} · {}", t::ship_label(st, src.ship), entry.spec.label);
            ui.add(egui::Label::new(&name).truncate())
                .on_hover_text(name);
        });
    }
}

/// Treść doku: nagłówek i karty statku. Zwraca narysowane karty.
#[allow(clippy::too_many_arguments)]
fn dock_body(
    ui: &mut Ui,
    cx: &CardCx,
    id: ObjectId,
    ship: &StateShip,
    session: &icewing_net::Session,
    triggers: &crate::game::triggers::Triggers,
    ui_state: &mut CardsUi,
    out: &mut Vec<GameCmd>,
    edit: &mut Option<icewing_core::manual::ManualOp>,
) -> Vec<Drawn> {
    let th = theme::of(ui);
    let mine = ship.owner == session.me();
    let mut drawn = Vec::new();
    let touch = crate::mobile::touch_ui();
    let manual = session.manual().is_some();
    let editing = session
        .manual()
        .is_some_and(|d| d.editor == session.me() && !d.review)
        && !session.manual_pending();
    let show_card =
        |ui: &mut Ui, key: CardKey, width: f32, op: &mut Option<icewing_core::manual::ManualOp>| {
            if !manual {
                return dock_card(ui, cx, key, width, ship, mine);
            }
            let mut resources = card_resources(ship, key.slot);
            let resp = cv::draw_card(ui, cx, key, width, CropMode::Cropped, &mut resources);
            let read = touch && plain_click(ui, &resp);
            let hovered = !touch && resp.hovered();
            let secondary = resp.secondary_clicked();
            ui.add_enabled_ui(editing, |ui| {
                if let Some(change) = super::console::manual::card_controls(
                    ui,
                    session.state(),
                    cx.state,
                    id,
                    core_slot(key.slot),
                ) {
                    *op = Some(change);
                }
            });
            Drawn {
                key,
                resp,
                hovered,
                secondary,
                read,
                flip: None,
            }
        };
    if !touch {
        if ship_header(ui, cx, id, ship, mine, true) {
            ui_state.panel_open = false;
        }
        ui.add_space(th.sp.xs);
    }
    if !touch && !manual {
        trigger_bar(ui, cx.state, id, triggers, ui_state, out);
    }
    dock_scroll(ui, ui_state.scroll_to, |ui| {
        if touch && ship_header(ui, cx, id, ship, mine, true) {
            ui_state.panel_open = false;
        }
        if touch && !manual {
            trigger_bar(ui, cx.state, id, triggers, ui_state, out);
        }
        let full_w = ui.available_width();
        let half_w = ((full_w - GAP) * 0.5).clamp(1., UPGRADE_W);
        ui.spacing_mut().item_spacing = vec2(GAP, th.sp.xs + 2.0);
        for c in &ship.conditions {
            if c.secret.is_none() {
                drawn.push(show_card(ui, CardKey::condition(id, c.id), full_w, edit));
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
        if manual {
            w::section(
                ui,
                ui.id().with(("manual_damage", id)),
                "Damage cards",
                !ship.damage.is_empty(),
                |ui| {
                    ui.add_enabled_ui(editing, |ui| {
                        if let Some(op) = super::console::manual::damage_controls(ui, cx.state, id)
                        {
                            *edit = Some(op);
                        }
                    });
                },
            );
        } else if !ship.damage.is_empty() {
            let up = ship.damage.iter().filter(|c| c.faceup).count();
            w::caption(ui, &t::damage_summary(ship.damage.len(), up));
            for (i, c) in ship.damage.iter().enumerate() {
                if !c.faceup {
                    continue;
                }
                let Some(kind) = c.kind else { continue };
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(th.col.danger, kind.title());
                        if mine && let Some(ability) = icewing_core::rules::repair_action(kind) {
                            let ctrl = ui.input(|i| i.modifiers.ctrl);
                            let repair = ui
                                .add_enabled(
                                    ui_state.queue_for.is_none() && !ctrl,
                                    button(Kind::Secondary, t::REPAIR_CARD).small(),
                                )
                                .on_disabled_hover_text("Damage card repairs cannot be queued.");
                            if plain_click(ui, &repair) {
                                let action = Action::UseCardAbility {
                                    ship: id,
                                    card: CardSlot::Damage(i as u8),
                                    ability,
                                };
                                out.extend(ui_state.shortcut(action, ctrl));
                            }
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
        let drawn_card = show_card(ui, key, full_w, edit);
        if mine {
            super::tutorial::mark(ui, super::tutorial::Target::Card, drawn_card.resp.rect);
        }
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
                    let cw = if wide { full_w } else { half_w };
                    ui.vertical(|ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.y = th.sp.xs;
                        let key = CardKey::upgrade(id, i);
                        let mut drawn_card = show_card(ui, key, cw, edit);
                        if mine {
                            super::tutorial::mark(
                                ui,
                                super::tutorial::Target::Upgrade(i),
                                drawn_card.resp.rect,
                            );
                        }
                        // Obrót karty dwustronnej: ikona na rogu miniatury, dodana po karcie
                        // (leży nad nią, więc jej klik nie jest klikiem karty).
                        let dual = card.upgrades.get(usize::from(i)).is_some_and(|u| u.dual);
                        if !manual
                            && !touch
                            && mine
                            && dual
                            && let Some(action) = flip_action(cx.state, id, i)
                            && flip_icon(ui, id, i, drawn_card.resp.rect, cx.hover)
                        {
                            drawn_card.flip = Some(Box::new(action));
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

/// Skrót wyłącznie do zdolności obrotu tej karty. Nie sprawdza aktualnego
/// okna ani kosztu. Rozliczy je silnik, jak przy kliknięciu na karcie.
fn flip_action(st: &GameState, ship: ObjectId, idx: u8) -> Option<Action> {
    use icewing_core::ability::{CardSel, Mode, Step};
    let card = CardSlot::Upgrade(idx);
    let program = icewing_core::rules::ability::program(st, st.ship(ship)?, card)?;
    let index = program.abilities.iter().position(|a| {
        a.mode == Mode::May && matches!(a.steps.as_slice(), [Step::Flip(CardSel::This)])
    })?;
    Some(Action::UseCardAbility {
        ship,
        card,
        ability: u8::try_from(index).ok()?,
    })
}

/// Ikona obrotu w prawym górnym rogu miniatury karty. Zwraca zwykły klik (bez `Alt`).
fn flip_icon(ui: &mut Ui, ship: ObjectId, idx: u8, card_rect: Rect, hover: bool) -> bool {
    let th = theme::of(ui);
    let rect = Rect::from_min_size(
        pos2(card_rect.max.x - 4.0 - FLIP_ICON, card_rect.min.y + 4.0),
        vec2(FLIP_ICON, FLIP_ICON),
    );
    let r = ui.interact(rect, Id::new(("dock_flip", ship, idx)), Sense::click());
    let r = if hover {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(t::FLIP)
    } else {
        r
    };
    let p = ui.painter();
    let h = super::anim::open_for(
        ui.ctx(),
        r.id.with("focus"),
        hover && r.hovered(),
        th.dur.fast,
    );
    let fill = Color32::from_black_alpha(170).lerp_to_gamma(th.col.hover, h);
    p.rect_filled(rect, th.control_radius(), fill);
    p.rect_stroke(
        rect,
        th.control_radius(),
        egui::Stroke::new(
            1.0 + h,
            th.col.border_strong.lerp_to_gamma(th.col.accent_hover, h),
        ),
        egui::StrokeKind::Inside,
    );
    paint_flip(
        p,
        rect.shrink(5.0 - h),
        th.col.text.lerp_to_gamma(th.col.accent_hover, h),
    );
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
    if let Some(ship) = cx.ship(key.ship) {
        let resources = card_resources(ship, key.slot);
        if resources.charges.is_none() && resources.markers.is_none() {
            return size;
        }
        let th = theme::get();
        let name = cv::caption(cx.pack, ship, key.slot);
        let title = ctx.fonts_mut(|f| f.layout(name.to_owned(), th.small(), th.col.text, width));
        let charges_h = resources.charges.map_or(0., |(_, n, max)| {
            let icons = [(w::Unit::Charge, i32::from(n), i32::from(max.max(n)))];
            w::units_height(th, width, &icons, th.size.unit)
        });
        let markers_h = resources.markers.map_or(0., |_| cv::MARKER_SIZE);
        size.y += title.size().y + charges_h.max(markers_h) + 2. * GAP;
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

/// Minimalna skala przy układaniu kolumn. Podgląd jeszcze raz dopasowuje
/// gotowy rysunek, gdy np. nazwy, żetony lub tekst zastępczy zajęły więcej miejsca.
const PEEK_MIN_SCALE: f32 = 0.4;

fn peek_transform(source: Rect, room: Rect, right_side: bool) -> egui::emath::TSTransform {
    let size = fit_size(source.size(), room.size());
    let scale = size.x / source.width().max(1.);
    let x = if right_side {
        room.right() - size.x
    } else {
        room.left()
    };
    let offset = pos2(x, room.top()) - source.min * scale;
    egui::emath::TSTransform::new(offset, scale)
}

/// Podgląd kart statku, tylko do odczytu. Przypięte karty utraconego statku
/// zasłaniają również kliknięcia w stół pod nimi.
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
    mine: bool,
) {
    let th = theme::get();
    let pad = th.sp.md;
    let mut room = layout.center;
    let right_side = cursor_x.is_none_or(|x| x < room.center().x);
    if let Some(x) = cursor_x {
        if right_side {
            room.min.x = room.left().max(x + GAP);
        } else {
            room.max.x = room.right().min(x - GAP);
        }
    }
    if !room.is_positive() {
        return;
    }
    let header_h = if ship.tokens.is_empty() && ship.counter(Counter::Force) == 0 {
        76.
    } else {
        102.
    };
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
        let body_w = (pilot_w + cols.iter().map(|col| col.width + GAP).sum::<f32>()).max(218.);
        let pilot_h = peek_size(ctx, cx, pilot, pilot_w).y;
        let fits = pilot_h <= body_h
            && cols.iter().all(|c| c.height <= body_h)
            && body_w + pad * 2.0 <= room.width();
        if fits || scale <= PEEK_MIN_SCALE {
            break (pilot_w, cols, body_w);
        }
        scale = (scale * 0.9).max(PEEK_MIN_SCALE);
    };
    let lost = cx.lost.is_some();
    let shown = egui::Area::new(Id::new(if lost { "lost_ship_peek" } else { "ship_peek" }))
        .order(if lost {
            egui::Order::Foreground
        } else {
            egui::Order::Tooltip
        })
        .fixed_pos(room.min)
        .interactable(lost)
        .constrain(false)
        .show(ctx, |ui| {
            // Skala i pozycja wynikają z rozmiaru po ułożeniu całej zawartości.
            ui.set_clip_rect(Rect::EVERYTHING);
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(pad as i8))
                .show(ui, |ui| {
                    ui.set_width(body_w);
                    ui.spacing_mut().item_spacing.y = th.sp.xs;
                    ship_header(ui, cx, id, ship, mine, false);
                    ui.add_space(th.sp.xs);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.vertical(|ui| {
                            ui.set_width(pilot_w);
                            dock_card(ui, cx, pilot, pilot_w, ship, false);
                        });
                        for col in &cols {
                            ui.vertical(|ui| {
                                ui.set_width(col.width);
                                ui.spacing_mut().item_spacing.y = GAP;
                                for &(i, cw) in &col.cards {
                                    dock_card(ui, cx, CardKey::upgrade(id, i), cw, ship, false);
                                }
                            });
                        }
                    });
                });
        });
    let response = shown.response;
    let transform = peek_transform(response.rect, room, right_side);
    if lost {
        ctx.set_transform_layer(response.layer_id, transform);
    } else {
        ctx.transform_layer_shapes(response.layer_id, transform);
    }
}

// --- Powiększenie --------------------------------------------------------------------------------

/// Cała karta (z szarą częścią i ograniczeniami) obok doku, na wysokości
/// karty źródłowej; karta spoza doku (wymuszona krokiem skryptu) na środku okna. Rośnie od
/// rozmiaru karty źródłowej (`t` = postęp otwarcia).
fn zoom(
    ctx: &egui::Context,
    cx: &CardCx,
    screen: Rect,
    key: CardKey,
    src: Option<(Rect, Rect)>,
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
    let mut resources = cx
        .state
        .ship(key.ship)
        .map(|ship| card_resources(ship, key.slot))
        .filter(|r| r.markers.is_some());
    let footer = resources
        .as_ref()
        .map_or(0., |_| cv::MARKER_SIZE + 2. * th.sp.xs);
    // Cała karta w granicach okna: wyższa (albo szersza) niż okno maleje do jego rozmiaru.
    let size = fit_size(
        cv::card_size(&zcx, key, full_w, CropMode::Full),
        screen.shrink(m).size() - vec2(0., footer),
    );
    let target = match src {
        Some((s, dock)) => {
            let x = if dock.center().x < screen.center().x {
                dock.right() + m
            } else {
                dock.left() - m - size.x
            };
            Rect::from_min_size(pos2(x, s.center().y - size.y * 0.5), size)
        }
        None => Rect::from_center_size(screen.center(), size),
    };
    let mut bounds = screen.shrink(m);
    bounds.max.y -= footer;
    let target = clamp_into(target, bounds);
    let from = src.map_or(target, |(s, _)| s);
    let rect = Rect::from_min_max(from.min.lerp(target.min, t), from.max.lerp(target.max, t));
    egui::Area::new(Id::new("card_zoom"))
        .order(egui::Order::Tooltip)
        .fixed_pos(rect.min)
        .interactable(false)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(t.clamp(0.0, 1.0).max(0.3));
            ui.spacing_mut().item_spacing.y = 0.;
            card_view(ui, &zcx, key, rect.width().max(8.0), CropMode::Full);
            if let Some(resources) = &mut resources {
                egui::Frame::new()
                    .fill(th.col.raised)
                    .inner_margin(egui::Margin::same(th.sp.xs as i8))
                    .show(ui, |ui| {
                        ui.set_width((rect.width() - 2. * th.sp.xs).max(cv::MARKER_SIZE));
                        resources.icons(ui);
                    });
            }
        });
}

// --- Systemy ---------------------------------------------------------------------------------------

/// Statek gry pod kursorem (podstawka albo widoczny kadłub), gdy mysz nie jest nad
/// panelem egui i nic nie jest przeciągane. Krok skryptu `HoverShip` wymusza podgląd.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn find_peek_ship(
    game: Res<Game>,
    hit: Res<crate::table::ShipHit>,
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
    if crate::mobile::touch_ui() && ui_state.force_peek.is_none() {
        return;
    }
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
    let peek = if game.session.is_none() || !settings.zoom_cards_on_hover || !settings.hover_cards {
        None
    } else if let Some(id) = ui_state.force_peek {
        if game.lost.get(id).is_some() {
            Some((id, Pos2::ZERO))
        } else {
            ships
                .iter()
                .find(|(s, _)| s.game == Some(id))
                .and_then(|(_, t)| screen(t))
                .map(|p| (id, p))
        }
    } else if egui_input.wants_pointer_input() || mouse.pressed(MouseButton::Left) {
        None
    } else {
        window.cursor_position().and_then(|cursor| {
            let (ship, _) = ships.get(hit.entity?).ok()?;
            Some((ship.game?, viewport_to_egui(cursor, scale, ppp)))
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
    card_intent(st, pack, me, key, false)
}

fn card_intent(st: &GameState, pack: &Pack, me: PlayerId, key: CardKey, queue: bool) -> CardClick {
    match st.ship(key.ship) {
        Some(ship) if ship.owner == me && ship.card.is_some() => {
            // W swojej kolejce lub po przyznaniu dodatkowego ataku klik uzbraja broń.
            // Pozostałe okna (m.in. przeładowanie, modyfikacja, po ataku) należą do
            // zdolności karty. Nie sprawdzamy tu celu, ładunków ani wymagań broni.
            if !queue
                && let CardSlotLocal::Upgrade(card) = key.slot
                && st.attack.is_none()
                && (rules::ability::attack_grant(st, key.ship).is_some()
                    || (st.phase == Phase::Engagement
                        && !ship.engaged
                        && rules::is_current(st, key.ship)))
                && rules::weapon(ship, Weapon::Card { card }).is_some()
            {
                return CardClick::Attack(card);
            }
            let mut buttons = abilities_ui::dock_buttons(st, pack, ship, core_slot(key.slot));
            // Wybrana zmiana jest przełącznikiem. Kolejny klik usuwa ją
            // zamiast dokładać ponownie tę samą premię.
            for src in st.devices.adjustments(key.ship) {
                if let Some(b) = buttons
                    .iter_mut()
                    .find(|b| b.program == Some((src.card, src.ability)))
                {
                    b.hint = format!("{} is active. Click to clear it.", b.label);
                    b.label = format!("Clear · {}", b.label);
                }
            }
            cv::card_click(&buttons)
        }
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

/// Kolejkowanie nie może zastąpić nieobsługiwanej deklaracji natychmiastową akcją.
fn route_action(action: Action, queue: bool) -> Option<GameCmd> {
    if !queue {
        return Some(GameCmd::Propose(action));
    }
    let Action::UseCardAbility {
        ship,
        card,
        ability,
    } = action
    else {
        return None;
    };
    // Po usunięciu uszkodzenia ten sam indeks może wskazywać inną kopię.
    if matches!(card, CardSlot::Damage(_)) {
        return None;
    }
    Some(GameCmd::QueueTrigger(rules::ability::AbilityRef {
        ship,
        card,
        ability,
    }))
}

fn ability_command(key: CardKey, b: &abilities_ui::AbilityButton, queue: bool) -> Option<GameCmd> {
    route_action(
        abilities_ui::use_action(key.ship, core_slot(key.slot), b),
        queue,
    )
}

/// Klik w kartę: zdolność do gry (odmowę zasad pokazuje gra jako toast) albo menu przy karcie.
fn click_card(
    intent: CardClick,
    queue: bool,
    key: CardKey,
    menu: &mut Option<CardKey>,
    console: &mut ConsoleState,
    out: &mut Vec<GameCmd>,
) {
    match intent {
        CardClick::Attack(card) => {
            *menu = None;
            console.arm_card = Some((key.ship, card));
        }
        CardClick::Use(b) if b.program.is_some() => {
            info!("ui: card click {key:?} -> {}", b.label);
            *menu = None;
            out.extend(ability_command(key, &b, queue));
        }
        CardClick::Menu(items) if items.iter().any(|b| b.program.is_some()) => {
            // Drugi klik w tę samą kartę zamyka menu.
            *menu = if *menu == Some(key) { None } else { Some(key) };
        }
        _ => *menu = None,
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
    queue: bool,
    out: &mut Vec<GameCmd>,
) -> (Rect, bool) {
    let th = theme::get();
    let mut picked = false;
    if crate::mobile::touch_ui() {
        let modal =
            super::game_menu::modal(Id::new(("touch_card_menu", key)), None).show(ctx, |ui| {
                ui.set_width((layout.screen.width() - 56.).clamp(160., 380.));
                egui::ScrollArea::vertical()
                    .max_height((layout.screen.height() - 120.).max(44.))
                    .min_scrolled_height(0.)
                    .show(ui, |ui| {
                        for b in items {
                            let r = ui.add_sized(
                                [ui.available_width(), 44.],
                                egui::Button::new(&b.label).wrap(),
                            );
                            cv::note_pointed(ui, &r, key);
                            if plain_click(ui, &r) {
                                out.extend(ability_command(key, b, queue));
                                picked = true;
                            }
                        }
                    });
                picked |= ui.button(t::CANCEL).clicked();
            });
        return (layout.screen, picked || modal.should_close());
    }
    let resp = egui::Area::new(Id::new(("card_ability_menu", key)))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(card.center())
        .movable(true)
        .constrain_to(layout.screen)
        .show(ctx, |ui| {
            w::panel_frame(th)
                .inner_margin(egui::Margin::same(th.sp.xs as i8))
                .show(ui, |ui| {
                    ui.set_max_width(260.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (i, b) in items.iter().enumerate() {
                        let r = ui.add(button(Kind::Secondary, &b.label).small());
                        r.context_menu(|ui| {
                            ui.label(&b.hint);
                        });
                        cv::note_pointed(ui, &r, key);
                        if plain_click(ui, &r) {
                            info!("ui: card menu {key:?} -> {i} {}", b.label);
                            out.extend(ability_command(
                                key,
                                b,
                                queue || ui.input(|i| i.modifiers.ctrl),
                            ));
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
    mut game: ResMut<Game>,
    selected: Res<Selected>,
    selection: Res<Selection>,
    table_ships: Query<&Ship>,
    pack: Res<Pack>,
    images: Res<UiImages>,
    layout: Res<Layout>,
    mut settings: ResMut<AppSettings>,
    mut ui_state: ResMut<CardsUi>,
    mut console: ResMut<ConsoleState>,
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
                    prefs: settings.layout,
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
    let Some(st) = game.state() else {
        return Ok(());
    };
    let manual = crate::manual::active(&game);
    let mut edit = None;
    let me = s.me();
    let selected = selected.ship().filter(|id| st.ship(*id).is_some());
    if manual || !ui_state.panel_open || ui_state.queue_for != selected.map(|id| (st.game_id, id)) {
        ui_state.queue_for = None;
    }
    let pulse = std::mem::take(&mut ui_state.pulse);
    let cx = CardCx {
        hover: settings.zoom_cards_on_hover,
        names: &game.names,
        state: st,
        lost: None,
        pack: &pack,
        images: &images,
        view: if crate::mobile::touch_ui() {
            CardView::Names
        } else {
            settings.card_view
        },
        pulse: &pulse,
    };
    let mut out = Vec::new();
    let mut drawn: Vec<Drawn> = Vec::new();

    let left = !crate::mobile::touch_ui() && settings.layout.cards_left;
    let visible = ui_state.panel_open && selected.is_some();
    let open_t = if crate::mobile::touch_ui() {
        f32::from(visible)
    } else {
        anim::open(&ctx, Id::new("card_dock_open"), visible)
    };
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
        let rect = rect.translate(anim::slide(
            open_t,
            vec2((rect.width() + th.sp.lg) * if left { -1. } else { 1. }, 0.0),
        ));
        dock_rect = Some(rect);
        let frame = w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8));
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
                    if crate::mobile::touch_ui() {
                        ui.set_clip_rect(ui.clip_rect().intersect(rect));
                        ui.push_id(id, |ui| {
                            drawn = dock_body(
                                ui,
                                &cx,
                                id,
                                ship,
                                s,
                                &game.triggers,
                                &mut ui_state,
                                &mut out,
                                &mut edit,
                            );
                        });
                    } else {
                        drawn = dock_body(
                            ui,
                            &cx,
                            id,
                            ship,
                            s,
                            &game.triggers,
                            &mut ui_state,
                            &mut out,
                            &mut edit,
                        );
                    }
                });
            });
    }
    if visible && !ui_state.panel_open && !crate::mobile::touch_ui() {
        settings.layout.hide_cards = true;
    }
    // Schowany dok: uchwyt przy krawędzi (pulsuje, gdy wskazano kartę tego statku).
    if !crate::mobile::touch_ui()
        && !ui_state.panel_open
        && let Some(id) = selected
    {
        let side = th.size.control_h + th.sp.sm;
        let r = Rect::from_min_size(
            pos2(
                if left {
                    th.sp.sm
                } else {
                    layout.screen.max.x - th.sp.sm - side
                },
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
                let handle = w::icon_button(
                    ui,
                    if left {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronLeft
                    },
                    t::SHOW_CARD,
                );
                super::tutorial::mark(ui, super::tutorial::Target::CardHandle, handle.rect);
                if handle.clicked() {
                    ui_state.panel_open = true;
                    settings.layout.hide_cards = false;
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
        .filter(|k| !manual && visible && Some(k.ship) == selected);
    for d in &mut drawn {
        if let Some(frame) = st.abilities.runs.last()
            && frame.src.ship == d.key.ship
            && (frame.src.card == core_slot(d.key.slot)
                || (frame.src.card == CardSlot::ShipAbility
                    && core_slot(d.key.slot) == CardSlot::Pilot))
        {
            ctx.data_mut(|data| {
                data.insert_temp(
                    Id::new(("source_card", st.game_id, frame.src.ship, frame.src.card)),
                    d.resp.rect.center(),
                )
            });
        }
        if d.read {
            ui_state.reader = Some((st.game_id, d.key));
            menu = None;
            if d.key == CardKey::pilot(d.key.ship) {
                super::tutorial::record(&ctx, super::tutorial::Target::Read, d.resp.rect);
            }
        } else if let Some(action) = d.flip.take() {
            menu = None;
            out.extend(ui_state.shortcut(*action, ctx.input(|i| i.modifiers.ctrl)));
        } else if !manual && d.resp.clicked() && !ctx.input(|i| i.modifiers.alt) {
            let queue = ui_state.queue_for.is_some() || ctx.input(|i| i.modifiers.ctrl);
            click_card(
                card_intent(st, &pack, me, d.key, queue),
                queue,
                d.key,
                &mut menu,
                &mut console,
                &mut out,
            );
            ui_state.queue_for = (queue && menu.is_some()).then_some((st.game_id, d.key.ship));
        }
        if let Some(Pick::CardAttack { ship, card }) = console.pick
            && d.key.ship == ship
            && d.key.slot == CardSlotLocal::Upgrade(card)
        {
            pulse_frame(
                &d.resp.ctx.layer_painter(d.resp.layer_id),
                d.resp.rect,
                th.col.accent,
            );
        }
    }
    if let Some((game_id, key)) = ui_state.reader.take()
        && game_id == st.game_id
        && visible
        && drawn.iter().any(|d| d.key == key)
    {
        let (close, activate) = touch_reader(&ctx, &cx, key, &mut ui_state.reader_image, manual);
        if !close {
            ui_state.reader = Some((game_id, key));
        }
        if activate {
            let queue = ui_state.queue_for.is_some();
            click_card(
                card_intent(st, &pack, me, key, queue),
                queue,
                key,
                &mut menu,
                &mut console,
                &mut out,
            );
            ui_state.queue_for = (queue && menu.is_some()).then_some((st.game_id, key.ship));
        }
    }
    if let Some(key) = menu {
        let queue = ui_state.queue_for.is_some();
        let items = match card_intent(st, &pack, me, key, queue) {
            CardClick::Menu(items) => items,
            _ => Vec::new(),
        };
        match drawn.iter().find(|d| d.key == key) {
            Some(d) if !items.is_empty() => {
                let card = d.resp.rect;
                let (rect, picked) =
                    ability_menu(&ctx, &layout, key, card, &items, queue, &mut out);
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
        if menu.is_none() {
            ui_state.queue_for = None;
        }
    }
    ui_state.menu = menu;

    // Prawy klik tylko czyta kartę. W skryptach powiększenie nadal wymusza HoverCard.
    let zoom_area = if game.practice {
        super::tutorial::zoom_area(&layout)
    } else {
        layout.screen
    };
    let previews = if visible && settings.zoom_cards_on_hover {
        drawn.as_slice()
    } else {
        &[]
    };
    let mut zoomed = false;
    let preview = ui_state.preview(previews);
    let opening = anim::open(&ctx, Id::new("card_zoom_open"), preview.is_some());
    if let Some(d) = preview {
        if selected == Some(d.key.ship) && d.key == CardKey::pilot(d.key.ship) {
            super::tutorial::record(&ctx, super::tutorial::Target::Read, d.resp.rect);
        }
        let src = (d.resp.rect, dock_rect.unwrap_or(d.resp.rect));
        zoom(&ctx, &cx, zoom_area, d.key, Some(src), opening);
        zoomed = true;
    }
    if !zoomed
        && settings.zoom_cards_on_hover
        && let Some(key) = ui_state.force_hover
        && st.ship(key.ship).is_some()
    {
        let src = drawn
            .iter()
            .find(|d| d.key == key)
            .zip(dock_rect)
            .map(|(d, r)| (d.resp.rect, r));
        zoom(&ctx, &cx, zoom_area, key, src, 1.0);
        zoomed = true;
    }

    // Podgląd statku pod kursorem albo zamówiony przez inny panel; nie dubluje doku.
    let pinned = ui_state
        .pinned_lost
        .filter(|(game_id, id)| *game_id == st.game_id && game.lost.get(*id).is_some())
        .map(|(_, id)| id);
    let peek = pinned
        .or(ui_state.requested_peek.take())
        .map(|id| (id, None))
        .or(ui_state.peek.map(|(id, p)| (id, Some(p.x))))
        .filter(|(id, _)| !(visible && Some(*id) == selected));
    if !zoomed
        && ((settings.zoom_cards_on_hover && settings.hover_cards && !crate::mobile::touch_ui())
            || pinned.is_some())
        && let Some((id, cursor_x)) = peek
        && let Some(ship) = st.ship(id).or_else(|| game.lost.get(id))
    {
        let pcx = CardCx {
            lost: st.ship(id).is_none().then_some((id, ship)),
            view: CardView::Original,
            pulse: &[],
            ..cx
        };
        ship_peek(&ctx, &pcx, &layout, id, ship, cursor_x, ship.owner == me);
    }

    ui_state.pulse = pulse;
    out.extend(cv::take_pointed(&ctx));
    inbox.0.extend(out);
    if let Some(op) = edit {
        crate::manual::add(&mut game, op);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
    fn dock_routes_every_optional_program_to_its_own_slot() {
        use icewing_core::{GameId, ability::Mode, apply, geometry::Pose, xws::Catalog};
        use icewing_data::{PackData, squad::PackCatalog};
        let dir = std::path::PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let data = PackData::load(&dir).unwrap();
        let catalog = PackCatalog::new(&data, None);
        let pack = Pack::new(None, crate::pack::active_from(data.clone()));
        let mut st = GameState::new(GameId([7; 16]));
        let owner = PlayerId::Host;
        let mut routed = 0;
        let mut checked = 0;
        let mut verify = |st: &GameState, key: CardKey, slots: &[CardSlot]| {
            let click = card_click_for(st, &pack, owner, key);
            let buttons = match click {
                CardClick::Use(b) => vec![b],
                CardClick::Menu(menu) => menu,
                _ => vec![],
            };
            let actual: Vec<_> = buttons
                .iter()
                .filter(|b| b.program.is_some())
                .map(|b| abilities_ui::use_action(1, core_slot(key.slot), b))
                .collect();
            let mut expected = Vec::new();
            for &slot in slots {
                if let Some(program) = rules::ability::program(st, &st.ships[&1], slot) {
                    for (i, a) in program.abilities.iter().enumerate() {
                        if a.mode == Mode::May {
                            expected.push(Action::UseCardAbility {
                                ship: 1,
                                card: slot,
                                ability: i as u8,
                            });
                        }
                    }
                }
            }
            assert_eq!(actual, expected, "{} {key:?}", st.ships[&1].name);
            routed += actual.len();
            checked += 1;
        };
        apply(
            &mut st,
            owner,
            &Action::SpawnTestShip {
                owner,
                size: icewing_core::geometry::BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "Catalog".into(),
            },
        )
        .unwrap();
        for p in &data.pilots {
            let mut card = catalog.pilot(&p.xws).unwrap().unwrap();
            // Także warianty drugiego szablonu detonatorów i indeksy inne niż zero.
            let pair = catalog
                .upgrade("thermaldetonators", "Device", &card)
                .unwrap();
            card.upgrades.push(pair);
            let index = card.upgrades.len() as u8;
            let ship = st.ships.get_mut(&1).unwrap();
            ship.name = p.xws.clone();
            ship.size = card.size;
            ship.card = Some(card.clone());
            verify(
                &st,
                CardKey::pilot(1),
                &[CardSlot::Pilot, CardSlot::ShipAbility],
            );
            for u in &data.upgrades {
                let mut equipped = card.clone();
                let upgrade = catalog.upgrade(&u.xws, &u.slot, &equipped).unwrap();
                let dual = upgrade.dual;
                catalog.upgrade_stats(&u.xws, &mut equipped);
                equipped.upgrades.push(upgrade);
                st.ships.get_mut(&1).unwrap().card = Some(equipped);
                let key = CardKey::upgrade(1, index);
                let mut slots = vec![CardSlot::Upgrade(index)];
                if u.sides.first().is_some_and(|s| s.ship_ability.is_some()) {
                    slots.push(CardSlot::ShipAbility);
                }
                if u.xws == "vectoredcannonsrz1" {
                    assert!(
                        matches!(card_click_for(&st,&pack,owner,key),CardClick::Use(ref b) if b.program==Some((CardSlot::ShipAbility,0)))
                    );
                }
                verify(&st, key, &slots);
                if dual {
                    st.ships.get_mut(&1).unwrap().flipped.insert(index);
                    verify(&st, key, &slots);
                    st.ships.get_mut(&1).unwrap().flipped.remove(&index);
                }
            }
        }
        assert!(routed > 0);
        eprintln!("Card dock: {checked} clicks, {routed} optional actions");
    }

    #[test]
    fn pilot_card_full_throttle_keeps_the_regular_action_after_evade_or_skip() {
        use PlayerId::{Guest, Host};
        use icewing_core::action::{AbilityInput, ShipAction};
        use icewing_core::geometry::{BaseSize, Maneuver, Pose};
        use icewing_core::squad::{DialManeuver, Difficulty};
        use icewing_core::state::{ActionKind, Token};
        use icewing_core::{GameId, apply};

        let mut st = GameState::new(GameId([7; 16]));
        apply(
            &mut st,
            Host,
            &Action::SpawnTestShip {
                owner: Host,
                size: BaseSize::Small,
                pose: Pose::new(0, -200_000, 0),
                name: "Ric Olié".into(),
            },
        )
        .unwrap();
        let maneuver = Maneuver::straight(3);
        let mut card = testships::test_card("Ric Olié", 5, &["Front Arc"]);
        card.ship_ability_name = Some("Full Throttle".into());
        card.ship_program = ron::from_str(
            r#"(abilities:[(
            label:"Evade after fast maneuver", when:Event(ManeuverExecuted,This),
            cond:Maneuver(speed:Some((3,5)),full:true),
            steps:[GrantAction(who:This,filter:Kinds([Evade]),color:Some(White))],
        )])"#,
        )
        .unwrap();
        card.bar = Some(ron::from_str("[(kind:Standard(Focus),color:White)]").unwrap());
        card.dial.push(DialManeuver {
            maneuver,
            difficulty: Difficulty::White,
        });
        let ship = st.ships.get_mut(&1).unwrap();
        ship.counters.insert(Counter::Hull, 3);
        ship.card = Some(card);
        st.phase = Phase::Activation;
        let key = CardKey::pilot(1);
        let pack = Pack::default();
        let pilot_click = card_click_for(&st, &pack, Host, key);
        assert_eq!(card_click_for(&st, &pack, Guest, key), CardClick::Nothing);
        for action in [
            Action::DialCommit {
                ship: 1,
                commit: icewing_core::fair::dial_commit(&maneuver, &[0; 32]),
            },
            Action::DialReveal {
                ship: 1,
                maneuver,
                nonce: [0; 32],
            },
            Action::ExecuteManeuver { ship: 1, maneuver },
        ] {
            apply(&mut st, Host, &action).unwrap();
        }
        assert_eq!(card_click_for(&st, &pack, Host, key), pilot_click);
        let mut out = vec![];
        click_card(
            card_intent(&st, &pack, Host, key, true),
            true,
            key,
            &mut None,
            &mut ConsoleState::default(),
            &mut out,
        );
        assert!(matches!(
            out.as_slice(),
            [GameCmd::QueueTrigger(rules::ability::AbilityRef {
                ship: 1,
                card: CardSlot::ShipAbility,
                ability: 0,
            })]
        ));
        out.clear();
        click_card(
            card_click_for(&st, &pack, Host, key),
            false,
            key,
            &mut None,
            &mut ConsoleState::default(),
            &mut out,
        );
        let [GameCmd::Propose(use_ship)] = out.as_slice() else {
            panic!()
        };
        assert_eq!(
            *use_ship,
            Action::UseCardAbility {
                ship: 1,
                card: CardSlot::ShipAbility,
                ability: 0
            }
        );
        rules::validate_live(&st, Host, use_ship).unwrap();
        apply(&mut st, Host, use_ship).unwrap();
        assert!(matches!(
            super::super::action_bar::fixed_grant(&st, 1),
            Some(([ActionKind::Evade], Difficulty::White))
        ));
        for take_evade in [false, true] {
            let mut st = st.clone();
            let response = if take_evade {
                Action::PerformAction {
                    ship: 1,
                    action: ShipAction::Evade,
                    difficulty: Difficulty::White,
                }
            } else {
                Action::AbilityInput {
                    input: AbilityInput::Done,
                }
            };
            rules::validate_live(&st, Host, &response).unwrap();
            apply(&mut st, Host, &response).unwrap();
            assert_eq!(rules::action_required(&st), Some(1));
            let actions = rules::available_actions(&st, 1);
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0].kind.action_kind(), Some(ActionKind::Focus));
            let focus = Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            };
            rules::validate_live(&st, Host, &focus).unwrap();
            apply(&mut st, Host, &focus).unwrap();
            assert_eq!(
                st.ships[&1].token_count(Token::Evade),
                u16::from(take_evade)
            );
            assert_eq!(st.ships[&1].token_count(Token::Focus), 1);
            assert_eq!(rules::action_required(&st), None);
        }
    }

    #[test]
    fn lost_ship_peek_draws_pilot_and_loadout_without_enabling_actions() {
        use crate::script::{Script, Step};
        use icewing_core::{GameId, apply};
        let mut st = GameState::new(GameId([7; 16]));
        let script = Script::parse(include_str!(
            "../../../../docs/scripts/uip-ability-multi.ron"
        ))
        .unwrap();
        let Step::Act(spawn) = &script.steps[0] else {
            panic!()
        };
        apply(&mut st, PlayerId::Host, spawn).unwrap();
        let ship = st.ships.remove(&1).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let layout = layout::compute(vec2(1280., 720.), LayoutFlags::default());
        let cx = CardCx {
            hover: true,
            names: &t::PlayerNames::default(),
            state: &st,
            lost: Some((1, &ship)),
            pack: &Pack::default(),
            images: &UiImages::default(),
            view: CardView::Original,
            pulse: &[],
        };
        for me in PlayerId::ALL {
            let frame = || {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(layout.screen),
                        ..default()
                    },
                    |_| ship_peek(&ctx, &cx, &layout, 1, &ship, None, me == ship.owner),
                )
            };
            frame().textures_delta.clear();
            let mut drawn = frame();
            drawn.textures_delta.clear();
            let text = drawn
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            for label in [
                "Lost ·",
                "Blue Squadron Escort",
                "Reserve battery",
                "Squadron relay",
            ] {
                assert!(text.contains(label), "{text}");
            }
            assert_eq!(
                card_click_for(&st, cx.pack, me, CardKey::pilot(1)),
                CardClick::Nothing
            );
            assert!(cv::take_pointed(&ctx).is_empty());
        }
    }

    #[test]
    fn card_attack_uses_its_own_slot_in_regular_and_bonus_attacks() {
        use crate::measure::{AutoOverlay, auto_overlay, pick_weapon, pick_window};
        use crate::script::{Script, Step};
        use PlayerId::{Guest, Host};
        use icewing_core::{GameId, apply};
        let pack = Pack::default();
        let key = CardKey::upgrade(1, 1);
        for bonus in [false, true] {
            let mut st = GameState::new(GameId([7; 16]));
            let script =
                Script::parse(include_str!("../../../../docs/scripts/e12b-no-pack.ron")).unwrap();
            for step in script.steps {
                let (who, step) = match step {
                    Step::Guest(inner) => (Guest, *inner),
                    step => (Host, step),
                };
                let Step::Act(mut action) = step else {
                    continue;
                };
                if let Action::SpawnSquad {
                    player: Host,
                    squad,
                } = &mut action
                {
                    let card = &mut squad.ships[0];
                    // Tylna broń główna nie ma celu. Obie bronie specjalne mają go w łuku.
                    card.attacks[0].arc = "Rear Arc".into();
                    card.upgrades = ron::from_str(
                        r#"[
                        (card: (xws: "cannon", name: "Cannon"), slot: "Cannon", points: 0,
                         charges: 0, dual: false, attack: Some((arc: "Front Arc", value: 3,
                         min_range: 1, max_range: 3, ordnance: false))),
                        (card: (xws: "torpedo", name: "Torpedo"), slot: "Torpedo", points: 0,
                         charges: 2, dual: false, attack: Some((arc: "Front Arc", value: 4,
                         min_range: 2, max_range: 3, ordnance: true, charge_cost: 1)),
                         program: (abilities: [(label: "Convert", when: Window(ModifyAttackDice),
                            steps: [DiceChange(from: Hit, to: Crit, count: N(1))])])),
                    ]"#,
                    )
                    .unwrap();
                    card.program = ron::from_str(
                        r#"(abilities: [(label: "Bonus", when: Phase(Activation, Start),
                            steps: [BonusAttack(who: This, weapon: Slot("Torpedo"))])])"#,
                    )
                    .unwrap();
                }
                if bonus && let Action::SetPhase { phase, .. } = &mut action {
                    *phase = Phase::Activation;
                }
                apply(&mut st, who, &action).unwrap();
            }
            if bonus {
                apply(
                    &mut st,
                    Host,
                    &Action::UseCardAbility {
                        ship: 1,
                        card: CardSlot::Pilot,
                        ability: 0,
                    },
                )
                .unwrap();
                assert!(rules::ability::attack_grant(&st, 1).is_some());
            }
            assert_eq!(pick_weapon(&st, 1, 2, None), Weapon::Primary { arc: 0 });
            assert_eq!(card_click_for(&st, &pack, Guest, key), CardClick::Nothing);
            assert_eq!(card_click_for(&st, &pack, Host, key), CardClick::Attack(1));
            let pick = Pick::CardAttack { ship: 1, card: 1 };
            assert_eq!(
                crate::ui2::more::attack_pick(&st, 1),
                if bonus { pick } else { Pick::Attack(1) }
            );
            assert!(pick_window(&st, Host, pick));
            let mut console = ConsoleState::default();
            console.pick = Some(pick);
            assert!(matches!(
                auto_overlay(&st, &console),
                Some(AutoOverlay::Bands { range: (2, 3), .. })
            ));
            let declare = |card| Action::Engage {
                ship: 1,
                target: 2,
                weapon: Weapon::Card { card },
            };
            if bonus {
                assert!(apply(&mut st, Host, &declare(0)).is_err());
            }
            apply(&mut st, Host, &declare(1)).unwrap();
            assert_eq!(st.attack.as_ref().unwrap().weapon, Weapon::Card { card: 1 });
            assert_eq!(st.ship(1).unwrap().counter(Counter::UpgradeCharges(1)), 1);
            assert!(matches!(
                card_click_for(&st, &pack, Host, key),
                CardClick::Use(_)
            ));
        }
    }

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
        click_card(
            card_click_for(&st, &pack, Host, key),
            false,
            key,
            &mut None,
            &mut ConsoleState::default(),
            &mut out,
        );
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

    fn card_marker_fixture() -> GameState {
        use crate::script::{Script, Step};
        use icewing_core::{GameId, apply};

        let mut st = GameState::new(GameId([7; 16]));
        let script =
            Script::parse(include_str!("../../../../docs/scripts/ui-card-tokens.ron")).unwrap();
        for step in script.steps {
            let (who, step) = match step {
                Step::Guest(inner) => (PlayerId::Guest, *inner),
                step => (PlayerId::Host, step),
            };
            if let Step::Act(action) = step {
                apply(&mut st, who, &action).unwrap();
            }
        }
        st
    }

    #[test]
    fn card_markers_follow_their_slot_without_activating_abilities() {
        use icewing_core::state::Token;
        let st = card_marker_fixture();
        let ship = st.ship(1).unwrap();
        assert!(ship.tokens.is_empty());
        for (view, mine) in [
            (CardView::Names, true),
            (CardView::Descriptions, true),
            (CardView::Original, false),
        ] {
            let ctx = egui::Context::default();
            ctx.set_fonts(theme::fonts(None));
            let cx = CardCx {
                hover: true,
                names: &t::PlayerNames::default(),
                state: &st,
                lost: None,
                pack: &Pack::default(),
                images: &UiImages::default(),
                view,
                pulse: &[],
            };
            let frame = |events| {
                let mut secondary = None;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(UPGRADE_W);
                        for i in 0..4 {
                            let key = CardKey::upgrade(1, i);
                            let drawn = dock_card(ui, &cx, key, UPGRADE_W, ship, mine);
                            assert!(!drawn.resp.clicked());
                            if drawn.secondary && drawn.hovered {
                                secondary = Some(key);
                            }
                        }
                    },
                );
                output.textures_delta.clear();
                secondary
            };
            frame(vec![]);
            let marker = |i, token: Option<Token>| {
                ctx.read_response(Id::new(("dock_marker", CardKey::upgrade(1, i), token)))
                    .map(|r| r.rect)
            };
            // ATP bez ładunków. Dwie kalkulacje zajmują miejsce na ikonę i liczbę.
            let calc = marker(0, Some(Token::Calculate)).unwrap();
            assert!(calc.width() > cv::MARKER_SIZE);
            assert!(marker(0, Some(Token::Stress)).is_none());
            // Babu ma jednocześnie ładunki i odłożony stres.
            let charges = ctx
                .read_response(Id::new(("dock_stat", 1_u32, Counter::UpgradeCharges(1))))
                .unwrap();
            let stress = marker(1, Some(Token::Stress)).unwrap();
            assert!(!charges.rect.intersects(stress));
            for token in [Token::Stress, Token::Ion, Token::Jam, Token::Tractor] {
                assert!(marker(2, Some(token)).is_some());
            }
            assert!(marker(3, None).is_some());
            for pos in [stress.center(), charges.rect.center()] {
                let button = |button, pressed| egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    button(egui::PointerButton::Secondary, true),
                ]);
                assert_eq!(
                    frame(vec![button(egui::PointerButton::Secondary, false)]),
                    Some(CardKey::upgrade(1, 1))
                );
                if mine || pos == stress.center() {
                    frame(vec![button(egui::PointerButton::Primary, true)]);
                    assert_eq!(
                        frame(vec![button(egui::PointerButton::Primary, false)]),
                        None
                    );
                }
            }
        }
    }

    #[test]
    fn dock_preview_requires_right_click_and_closes_on_leave_or_second_click() {
        let st = card_marker_fixture();
        let ship = st.ship(1).unwrap();
        let key = CardKey::pilot(1);
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let cx = CardCx {
            hover: true,
            names: &t::PlayerNames::default(),
            state: &st,
            lost: None,
            pack: &Pack::default(),
            images: &UiImages::default(),
            view: CardView::Names,
            pulse: &[],
        };
        let mut cards = CardsUi::default();
        let mut frame = |events| {
            let mut center = Pos2::ZERO;
            let mut clicked = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(280.);
                    let drawn = dock_card(ui, &cx, key, 280., ship, true);
                    center = drawn.resp.rect.center();
                    clicked = drawn.resp.clicked();
                    cards.preview(&[drawn]);
                },
            );
            out.textures_delta.clear();
            (center, clicked, cards.preview)
        };
        let pos = frame(vec![]).0;
        assert_eq!(frame(vec![egui::Event::PointerMoved(pos)]).2, None);
        for _ in 0..24 {
            assert_eq!(frame(vec![]).2, None);
        }
        let event = |button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };
        for expected in [Some(key), None, Some(key)] {
            frame(vec![event(egui::PointerButton::Secondary, true)]);
            assert_eq!(
                frame(vec![event(egui::PointerButton::Secondary, false)]),
                (pos, false, expected)
            );
            assert_eq!(frame(vec![]).2, expected);
        }
        assert_eq!(
            frame(vec![egui::Event::PointerMoved(pos + vec2(320., 0.))]).2,
            None
        );
        frame(vec![
            egui::Event::PointerMoved(pos),
            event(egui::PointerButton::Primary, true),
        ]);
        assert_eq!(
            frame(vec![event(egui::PointerButton::Primary, false)]),
            (pos, true, None)
        );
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
                    hover: true,
                    names: &t::PlayerNames::default(),
                    state: &st,
                    lost: None,
                    pack: &Pack::default(),
                    images: &UiImages::default(),
                    view,
                    pulse: &[],
                };
                let frame = |events| {
                    let mut clicked = false;
                    let mut hovered = false;
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            let drawn = dock_card(ui, &cx, key, width, ship, true);
                            hovered = drawn.hovered;
                            clicked = drawn.resp.clicked();
                        },
                    );
                    output.textures_delta.clear();
                    (clicked, hovered)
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
                let (clicked, _) = frame(vec![event(false)]);
                assert!(!clicked);
            }
        }
    }

    #[test]
    fn flip_shortcut_queues_once_and_damage_repairs_stay_manual() {
        let mut cards = CardsUi::default();
        let armed = Some((icewing_core::GameId([5; 16]), 3));
        let action = |card| Action::UseCardAbility {
            ship: 3,
            card,
            ability: 1,
        };
        let flip = action(CardSlot::Upgrade(2));
        let repair = action(CardSlot::Damage(0));
        for (intent, ctrl) in [(armed, false), (None, true), (armed, true)] {
            cards.queue_for = intent;
            assert!(matches!(
                cards.shortcut(flip.clone(), ctrl),
                Some(GameCmd::QueueTrigger(rules::ability::AbilityRef {
                    ship: 3,
                    card: CardSlot::Upgrade(2),
                    ability: 1,
                }))
            ));
            assert!(cards.queue_for.is_none());
            cards.queue_for = intent;
            assert!(cards.shortcut(repair.clone(), ctrl).is_none());
            assert!(cards.queue_for.is_none());
        }
        for action in [flip, repair] {
            assert!(
                matches!(cards.shortcut(action.clone(), false), Some(GameCmd::Propose(a)) if a == action)
            );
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
            let mut output = ctx.run_ui(input, |ui| flip = flip_icon(ui, 3, 2, card, true));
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
    fn hover_fits_after_tokens_or_a_long_caption_expand_the_panel() {
        let room = Rect::from_min_size(pos2(533., 132.), vec2(226., 231.));
        for size in [vec2(520., 395.), vec2(191., 340.), vec2(115., 117.)] {
            let source = Rect::from_min_size(room.min, size);
            for right in [true, false] {
                let fit = peek_transform(source, room, right) * source;
                assert!(room.expand(0.01).contains_rect(fit));
                assert!((fit.top() - room.top()).abs() < 0.01);
                if right {
                    assert!((fit.right() - room.right()).abs() < 0.01);
                } else {
                    assert!((fit.left() - room.left()).abs() < 0.01);
                }
            }
        }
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
    fn dock_card_keeps_its_width_at_the_scroll_threshold() {
        use crate::ui2::icons::UiTex;
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        // Oryginalna karta 0-66 przy 282 pkt ma wysokość 290 pkt,
        // przy 276 pkt z uchwytem już tylko 284. W 287 mieści się co druga.
        let frame = |height| {
            let mut card = Rect::NOTHING;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(282.);
                ui.set_height(height);
                dock_scroll(ui, None, |ui| {
                    let tex = UiTex {
                        id: egui::TextureId::User(1),
                        size: vec2(376., 523.),
                    };
                    let width = ui.available_width();
                    card = w::card_image(ui, tex, width, w::Crop::Pilot).rect;
                });
            });
            output.textures_delta.clear();
            card
        };
        let initial = frame(287.);
        assert_eq!(initial.width(), 276.);
        for height in [287., 287., 287., 260., 260., 310., 310., 287.] {
            assert_eq!(frame(height), initial);
        }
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
