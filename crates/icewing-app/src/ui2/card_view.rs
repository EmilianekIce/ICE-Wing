//! Jedna karta statku (krok UI.5; dawniej `cards.rs::card_view` i `ui.rs`): obraz z paczki
//! przycięty prostokątem UV (P-D6: bez szarego panelu i górnej grafiki) albo cały, a bez obrazu widok tekstowy z danych w użyciu.
//!
//! Wszystkie widoki kart (dok, podgląd statku, powiększenie) rysuje [`card_view`], więc
//! wskazywanie (`Alt` + klik, 10b.5), puls wskazania i klik aktywujący kartę są w jednym
//! miejscu. Klik w kartę (decyzja użytkownika 2026-12-02: "klik w kartę aktywuje ją"; P-D7)
//! wybiera zdolność wg [`card_click`]; kilka zdolności = małe menu przy karcie.

use std::collections::BTreeSet;

use bevy_egui::egui::{
    self, Color32, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use icewing_core::squad::{ShipCard, UpgradeCard};
use icewing_core::state::{CardState, Counter, GameState, Token};
use icewing_data::CardCrop;

use super::icons::{Sym, UiImages};
use super::theme::{self, Theme};
use super::widgets::{self as w, Crop};
use crate::abilities_ui::AbilityButton;
use crate::data_update::CardView;
use crate::game::GameCmd;
use crate::pack::Pack;
use crate::text as t;
use icewing_core::geometry::ObjectId;

/// Proporcje kart (szerokość / wysokość), gdy obrazu jeszcze nie ma: pilot pionowo,
/// ulepszenie poziomo (obrazy paczki 503 x 700 i 700 x 503). Po wczytaniu liczy się tekstura.
const PILOT_ASPECT: f32 = 503.0 / 700.0;
const UPGRADE_ASPECT: f32 = 700.0 / 503.0;

/// Karta w doku. Stan wskazuje stałe id przypisania, nie pozycję w zmiennej liście.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardSlotLocal {
    Pilot,
    Upgrade(u8),
    Condition(u32),
}

/// Jedna karta na stole: statek i miejsce karty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardKey {
    pub ship: ObjectId,
    pub slot: CardSlotLocal,
}

impl CardKey {
    pub fn pilot(ship: ObjectId) -> Self {
        Self {
            ship,
            slot: CardSlotLocal::Pilot,
        }
    }

    pub fn upgrade(ship: ObjectId, i: u8) -> Self {
        Self {
            ship,
            slot: CardSlotLocal::Upgrade(i),
        }
    }

    pub fn condition(ship: ObjectId, id: u32) -> Self {
        Self {
            ship,
            slot: CardSlotLocal::Condition(id),
        }
    }
}

/// Jak pokazać kartę: przyciętą o szary panel (dok, podgląd) albo całą (powiększenie).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropMode {
    Cropped,
    Full,
}

/// Karty pilotów w innym układzie niż klasyczny (ilustracja w górnej połowie, statystyki
/// z boku): całe także w doku (P-D6, wyjątki z arkusza kontrolnego P.4: 10 kart `-wartime`
/// i 8 kart `-legendsandrelics`). Special Operatives mają nazwę nad ilustracją.
const PILOT_FULL_SUFFIXES: [&str; 3] = ["-wartime", "-legendsandrelics", "-specialoperatives"];

/// Przycięcie karty pilota: pionowa bez ilustracji, wyjątki z [`PILOT_FULL_SUFFIXES`] całe.
pub fn pilot_crop(xws: &str) -> Crop {
    if PILOT_FULL_SUFFIXES.iter().any(|s| xws.ends_with(s)) {
        Crop::Full
    } else {
        Crop::Pilot
    }
}

/// Przycięcie z indeksu paczki (brak wpisu albo stara paczka bez `card_crops` = cała karta).
pub fn crop_of(c: Option<CardCrop>) -> Crop {
    match c {
        Some(CardCrop::Left) => Crop::Left,
        Some(CardCrop::Right) => Crop::Right,
        None => Crop::Full,
    }
}

// Źródłowe skany tych czterech ulepszeń mają Open w pliku podstawowym
// i Closed w -sideb. W danych kart i programach efektów kolejność jest odwrotna.
// Dotyczy tylko klucza obrazu i odpowiadającego mu kadrowania.
fn upgrade_image_key(xws: &str, flipped: bool) -> String {
    let open_first = matches!(
        xws,
        "servomotorsfoils" | "integratedsfoils" | "stabilizedsfoils" | "pivotwing"
    );
    if flipped != open_first {
        format!("{xws}-sideb")
    } else {
        xws.to_string()
    }
}

/// Ścieżka obrazu i strona szarego panelu wybranej grafiki. Dla ulepszeń
/// mapowanie stron w plikach paczki określa `upgrade_image_key`.
/// Ścieżka `None`: brak obrazu (wtedy widok tekstowy; strona B bez obrazu nie pokazuje
/// strony A, żeby nie mylić).
pub fn card_image(
    pack: &Pack,
    card: &ShipCard,
    flipped: &BTreeSet<u8>,
    slot: CardSlotLocal,
) -> (Option<String>, Crop) {
    match slot {
        // Stany wyświetlamy z danych obowiązujących w sesji.
        CardSlotLocal::Condition(_) => (None, Crop::Full),
        CardSlotLocal::Pilot => (
            pack.pilot_image(&card.pilot.xws),
            pilot_crop(&card.pilot.xws),
        ),
        CardSlotLocal::Upgrade(i) => {
            let Some(u) = card.upgrades.get(usize::from(i)) else {
                return (None, Crop::Full);
            };
            let base = pack
                .data()
                .and_then(|d| d.upgrade(&u.card.xws))
                .map_or(u.card.xws.as_str(), |x| x.xws.as_str());
            let key = upgrade_image_key(base, flipped.contains(&i));
            (
                pack.card_image("upgrades", &key),
                crop_of(pack.card_crop("upgrades", &key)),
            )
        }
    }
}

/// Ścieżka obrazu karty (bez przycięcia).
#[cfg(test)]
pub fn card_image_path(
    pack: &Pack,
    card: &ShipCard,
    flipped: &BTreeSet<u8>,
    slot: CardSlotLocal,
) -> Option<String> {
    card_image(pack, card, flipped, slot).0
}

/// Wszystko, czego potrzebuje [`card_view`].
#[derive(Clone, Copy)]
pub struct CardCx<'a> {
    pub hover: bool,
    pub names: &'a crate::text::PlayerNames,
    pub state: &'a GameState,
    /// Tylko w podglądzie po utracie statku. Nie dodajemy statku do stanu gry.
    pub lost: Option<(ObjectId, &'a icewing_core::state::Ship)>,
    pub pack: &'a Pack,
    pub images: &'a UiImages,
    pub view: CardView,
    /// Karty wskazane przez graczy (kolor ramki).
    pub pulse: &'a [(CardKey, Color32)],
}

impl CardCx<'_> {
    pub(super) fn ship(&self, id: ObjectId) -> Option<&icewing_core::state::Ship> {
        self.state.ship(id).or_else(|| {
            self.lost
                .and_then(|(key, ship)| (key == id).then_some(ship))
        })
    }
}

/// Obraz karty w tej klatce.
enum Tex {
    Ready(super::icons::UiTex, Crop),
    Loading(Crop),
    None,
}

fn tex_of(cx: &CardCx, key: CardKey, mode: CropMode) -> Tex {
    if cx.view != CardView::Original {
        return Tex::None;
    }
    let Some(ship) = cx.ship(key.ship) else {
        return Tex::None;
    };
    let Some(card) = ship.card.as_ref() else {
        return Tex::None;
    };
    let (path, crop) = card_image(cx.pack, card, &ship.flipped, key.slot);
    let crop = match mode {
        CropMode::Cropped => crop,
        CropMode::Full => Crop::Full,
    };
    let Some(path) = path else {
        return Tex::None;
    };
    match cx.images.get(&path) {
        Some(tex) => Tex::Ready(tex, crop),
        None if cx.images.failed(&path) => Tex::None,
        None => Tex::Loading(crop),
    }
}

/// Proporcja tekstury przed wczytaniem obrazu.
fn guess_tex_aspect(slot: CardSlotLocal) -> f32 {
    match slot {
        CardSlotLocal::Pilot => PILOT_ASPECT,
        CardSlotLocal::Upgrade(_) | CardSlotLocal::Condition(_) => UPGRADE_ASPECT,
    }
}

/// Proporcja (szer. / wys.) przed wczytaniem obrazu.
fn guess_aspect(slot: CardSlotLocal, crop: Crop) -> f32 {
    w::cropped_aspect(crop, guess_tex_aspect(slot))
}

/// Proporcja karty (szer. / wys.) tak, jak się pokaże; `None`: widok tekstowy (wysokość
/// zależy od tekstu).
pub fn card_aspect(cx: &CardCx, key: CardKey, mode: CropMode) -> Option<f32> {
    match tex_of(cx, key, mode) {
        Tex::Ready(tex, crop) => Some(w::cropped_aspect(crop, tex.aspect())),
        Tex::Loading(crop) => Some(guess_aspect(key.slot, crop)),
        Tex::None => None,
    }
}

/// Karta pokazuje się szeroko (na dwie kolumny doku): pozioma i nieprzycięta (nowy układ kart
/// bez szarego panelu, poziome karty pilotów Standard Loadout). Przycięte ulepszenie bywa
/// szersze niż wysokie, ale zostaje w jednej kolumnie.
pub fn is_wide(cx: &CardCx, key: CardKey, mode: CropMode) -> bool {
    let (crop, aspect) = match tex_of(cx, key, mode) {
        Tex::Ready(tex, crop) => (crop, tex.aspect()),
        Tex::Loading(crop) => (crop, guess_tex_aspect(key.slot)),
        Tex::None => return false,
    };
    aspect > 1.0 && w::crop_uv(crop, aspect).width() >= 1.0
}

/// Jedna karta o szerokości `width`. Odpowiedź reaguje na klik i najechanie; `Alt` + klik
/// zapisuje wskazanie (wtedy `clicked()` wołający ma pominąć, patrz [`pointed`]).
pub fn card_view(ui: &mut Ui, cx: &CardCx, key: CardKey, width: f32, mode: CropMode) -> Response {
    draw_card(ui, cx, key, width, mode, &mut CardResources::default())
}

pub(super) const MARKER_SIZE: f32 = 22.;

/// Stan konkretnej karty i obszary ikon. Dok rejestruje je nad klikalną kartą
/// dopiero po narysowaniu jej tła, tekstu i grafiki.
#[derive(Default)]
pub(super) struct CardResources<'a> {
    pub charges: Option<(Counter, u16, u16)>,
    pub markers: Option<&'a CardState>,
    pub charge_rect: Option<egui::Rect>,
    /// Brak rodzaju żetonu oznacza bezpieczniki IG-11.
    pub marker_rects: Vec<(egui::Rect, Option<Token>)>,
}
impl CardResources<'_> {
    fn pips(&mut self, ui: &mut Ui) {
        if let Some((_, n, max)) = self.charges {
            self.charge_rect =
                Some(w::unit_pips(ui, w::Unit::Charge, i32::from(max.max(n)), i32::from(n)).rect);
        }
    }

    pub(super) fn icons(&mut self, ui: &mut Ui) {
        let Some(state) = self.markers else {
            self.pips(ui);
            return;
        };
        let th = theme::of(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = MARKER_SIZE;
            ui.spacing_mut().item_spacing = vec2(th.size.unit_group_gap, th.sp.xs);
            self.pips(ui);
            for (&token, &count) in &state.tokens {
                let sym = Sym::token(&token);
                let icon = super::console::token_icon(ui, sym, count, MARKER_SIZE);
                self.marker_rects.push((icon.rect, Some(token)));
            }
            if state.fuses > 0 {
                let label = RichText::new(t::fuses(state.fuses))
                    .font(th.body_strong())
                    .color(th.col.orange_token);
                self.marker_rects.push((ui.label(label).rect, None));
            }
        });
    }

    fn title(&mut self, ui: &mut Ui, title: RichText, dual: bool) {
        if dual && !crate::mobile::touch_ui() {
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - 26.).max(20.));
                ui.add(egui::Label::new(title).wrap());
            });
        } else {
            ui.add(egui::Label::new(title).wrap());
        }
        self.icons(ui);
    }
}

pub(super) fn caption<'a>(
    pack: &'a Pack,
    ship: &'a icewing_core::state::Ship,
    slot: CardSlotLocal,
) -> &'a str {
    match slot {
        CardSlotLocal::Pilot => &ship.name,
        CardSlotLocal::Condition(id) => ship
            .conditions
            .iter()
            .find(|c| c.id == id && c.secret.is_none())
            .map_or(t::CARD_FACEDOWN, |c| {
                pack.data()
                    .and_then(|d| d.condition(&c.xws))
                    .map_or_else(|| t::condition_name(&c.xws), |card| &card.name)
            }),
        CardSlotLocal::Upgrade(i) => ship
            .card
            .as_ref()
            .and_then(|c| c.upgrades.get(usize::from(i)))
            .map_or("", |u| upgrade_side(pack, u, ship.flipped.contains(&i)).0),
    }
}

pub(super) fn draw_card(
    ui: &mut Ui,
    cx: &CardCx,
    key: CardKey,
    width: f32,
    mode: CropMode,
    resources: &mut CardResources<'_>,
) -> Response {
    let mut resp = match tex_of(cx, key, mode) {
        Tex::Ready(tex, crop) => w::card_image(ui, tex, width, crop),
        Tex::Loading(crop) => {
            let size = vec2(width, width / guess_aspect(key.slot, crop));
            let r = w::card_placeholder(ui, size, |ui| {
                w::muted(ui, t::CARD_LOADING);
            });
            ui.interact(r.rect, ui.id().with(("card_wait", key)), Sense::click())
        }
        Tex::None => text_card(ui, cx, key, width, resources),
    };
    if (resources.charges.is_some() || resources.markers.is_some())
        && resources.charge_rect.is_none()
        && resources.marker_rects.is_empty()
        && let Some(ship) = cx.ship(key.ship)
    {
        let th = theme::of(ui);
        let name = caption(cx.pack, ship, key.slot);
        let caption = ui.scope(|ui| {
            resources.title(
                ui,
                RichText::new(name).font(th.small()).color(th.col.text),
                false,
            )
        });
        resp = resp.union(ui.interact(
            caption.response.rect,
            ui.id().with(("card_caption", key)),
            Sense::click(),
        ));
    }
    let hover = super::anim::open_for(
        ui.ctx(),
        resp.id.with("outline"),
        cx.hover && cx.lost.is_none() && resp.hovered(),
        theme::of(ui).dur.fast,
    );
    if hover > 0. {
        let color = super::anim::fade(theme::of(ui).col.accent_hover, hover);
        ui.painter().rect_stroke(
            resp.rect,
            6,
            egui::Stroke::new(2., color),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(color) = pulse_color(cx.pulse, |k| k == key) {
        pulse_frame(ui.painter(), resp.rect, color);
    }
    if cx.lost.is_none() {
        note_pointed(ui, &resp, key);
    }
    resp
}

// --- Widok tekstowy ----------------------------------------------------------------------------

/// Nazwa aktywnej strony także w skróconym widoku i bez obrazka.
fn upgrade_side<'a>(
    pack: &'a Pack,
    u: &'a UpgradeCard,
    side_b: bool,
) -> (&'a str, Option<&'a icewing_data::UpgradeSide>) {
    let side = pack
        .data()
        .and_then(|d| d.upgrade(&u.card.xws))
        .and_then(|c| c.sides.get(usize::from(side_b)).or(c.sides.first()));
    let title = match side {
        Some(s) if u.dual && !s.title.is_empty() => s.title.as_str(),
        _ => u.card.name.as_str(),
    };
    (title, side)
}

/// Widok tekstowy karty z danych w użyciu (tekst z YASB bywa nowszy niż obraz).
fn text_card(
    ui: &mut Ui,
    cx: &CardCx,
    key: CardKey,
    width: f32,
    resources: &mut CardResources<'_>,
) -> Response {
    let th = theme::of(ui);
    let Some(ship) = cx.ship(key.ship) else {
        return ui.allocate_exact_size(vec2(width, 10.0), Sense::click()).1;
    };
    let frame = egui::Frame::new()
        .fill(th.col.raised)
        .stroke(th.border_stroke())
        .corner_radius(th.panel_radius())
        .inner_margin(egui::Margin::same(th.sp.sm as i8));
    let narrow = width < 200.0;
    let inner = frame.show(ui, |ui| {
        ui.set_width(width - th.sp.sm * 2.0);
        ui.spacing_mut().item_spacing.y = th.sp.xs;
        let names = cx.view == CardView::Names;
        if names && crate::mobile::touch_ui() {
            ui.set_min_height(44. - frame.total_margin().sum().y);
        }
        match (key.slot, &ship.card) {
            (CardSlotLocal::Condition(id), _) => {
                let c = ship
                    .conditions
                    .iter()
                    .find(|c| c.id == id && c.secret.is_none());
                let card = c.and_then(|c| cx.pack.data()?.condition(&c.xws));
                let name = card.map_or_else(
                    || {
                        c.and_then(|c| {
                            cx.state
                                .player(c.from)
                                .extras
                                .iter()
                                .find(|x| x.xws == c.xws)
                        })
                        .map_or_else(|| caption(cx.pack, ship, key.slot), |x| x.name.as_str())
                    },
                    |card| &card.name,
                );
                resources.title(
                    ui,
                    RichText::new(name)
                        .font(th.body_strong())
                        .color(th.col.text),
                    false,
                );
                if !names && let Some(text) = card.and_then(|c| c.ability.as_deref()) {
                    ui.label(RichText::new(text).font(th.body()).color(th.col.text));
                }
            }
            (CardSlotLocal::Pilot, Some(card)) => {
                if names {
                    resources.title(
                        ui,
                        RichText::new(&card.pilot.name)
                            .font(th.body_strong())
                            .color(th.col.text),
                        false,
                    );
                } else {
                    pilot_text(ui, th, cx.pack, card, resources);
                }
            }
            (CardSlotLocal::Pilot, None) => {
                ui.label(
                    RichText::new(&ship.name)
                        .font(th.heading())
                        .color(th.col.text),
                );
                w::muted(
                    ui,
                    &format!("{}, {}", t::TEST_SHIP, t::base_size(ship.size)),
                );
            }
            (CardSlotLocal::Upgrade(i), Some(card)) => {
                if let Some(u) = card.upgrades.get(usize::from(i)) {
                    let (title, side) = upgrade_side(cx.pack, u, ship.flipped.contains(&i));
                    if !names {
                        ui.label(w::caption_text(ui, &u.slot));
                    }
                    resources.title(
                        ui,
                        RichText::new(title)
                            .font(th.body_strong())
                            .color(th.col.text),
                        u.dual && names,
                    );
                    if !names {
                        upgrade_text_view(ui, th, side, narrow);
                    }
                }
            }
            (CardSlotLocal::Upgrade(_), None) => {}
        }
    });
    ui.interact(
        inner.response.rect,
        ui.id().with(("card_text", key)),
        Sense::click(),
    )
}

fn pilot_text(
    ui: &mut Ui,
    th: &Theme,
    pack: &Pack,
    card: &ShipCard,
    resources: &mut CardResources<'_>,
) {
    let p = pack.pilot(&card.pilot.xws);
    let title = format!(
        "{}{}",
        "\u{2022}".repeat(usize::from(card.limited)),
        card.pilot.name
    );
    resources.title(
        ui,
        RichText::new(title).font(th.heading()).color(th.col.text),
        false,
    );
    if let Some(c) = p.and_then(|p| p.caption.as_deref()) {
        ui.label(
            RichText::new(c)
                .italics()
                .font(th.small())
                .color(th.col.text_muted),
        );
    }
    w::muted(ui, &t::card_summary(card));
    w::muted(ui, &t::card_stats(card));
    w::divider_h(ui);
    match p {
        Some(p) => {
            if let Some(a) = p.ability.as_deref().or(p.text.as_deref()) {
                ui.label(RichText::new(a).font(th.body()).color(th.col.text));
            }
            if let Some(sa) = &p.ship_ability {
                ui.label(
                    RichText::new(format!("{}: {}", sa.name, sa.text))
                        .font(th.small())
                        .color(th.col.text_muted),
                );
            }
        }
        None => {
            w::muted(ui, t::NO_CARD_TEXT);
        }
    }
}

fn upgrade_text_view(
    ui: &mut Ui,
    th: &Theme,
    side: Option<&icewing_data::UpgradeSide>,
    narrow: bool,
) {
    let size = if narrow { th.text.small } else { th.text.body };
    let Some(side) = side else {
        w::muted(ui, t::NO_CARD_TEXT);
        return;
    };
    if let Some(text) = side.ability.as_deref() {
        ui.label(RichText::new(text).font(th.font(size)).color(th.col.text));
    } else if let Some(flavor) = side.text.as_deref() {
        ui.label(
            RichText::new(flavor)
                .font(th.font(size))
                .italics()
                .color(th.col.text_muted),
        );
    }
}

// --- Klik w kartę --------------------------------------------------------------------------------

/// Skutek kliknięcia w kartę własnego statku (P-D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardClick {
    /// Broń z tej karty. Po deklaracji klik ponownie obsługuje jej zdolności.
    Attack(u8),
    /// Ta zdolność: jedyna z `abilities.json` albo ogłoszenie karty bez wpisu (puste `ops`).
    Use(AbilityButton),
    /// Kilka zdolności z `abilities.json`: małe menu przy karcie z ich etykietami (wybór,
    /// którego wymaga karta, nie pytanie silnika).
    Menu(Vec<AbilityButton>),
    /// Karta bez tekstu zdolności: klik nic nie robi (bez komunikatu).
    Nothing,
}

/// Co robi klik w kartę (P-D7): zdolności z `data\abilities.json` (poziom 2) - jedna od razu,
/// kilka w menu; karta bez wpisu, ale z tekstem zdolności: ogłoszenie (poziom 3). Wydanie
/// ładunku i Mocy (poziom 1) nie idzie przez kartę, tylko przez klik w kratkę ładunku i glif
/// Mocy.
pub fn card_click(buttons: &[AbilityButton]) -> CardClick {
    let mut data: Vec<AbilityButton> = buttons.iter().filter(|b| b.level == 2).cloned().collect();
    match data.len() {
        0 => buttons
            .iter()
            .find(|b| b.level == 3)
            .map_or(CardClick::Nothing, |b| CardClick::Use(b.clone())),
        1 => CardClick::Use(data.remove(0)),
        _ => CardClick::Menu(data),
    }
}

// --- Wskazywanie (krok 10b.5) --------------------------------------------------------------------

/// Karty wskazane w tej klatce (`Alt` + klik), w pamięci egui do końca przebiegu nakładki.
#[derive(Clone, Default)]
struct PointedCards(Vec<CardKey>);

fn pointed_id() -> egui::Id {
    egui::Id::new("cards_pointed")
}

/// Klik z `Alt` (wskazanie, nie użycie karty).
pub fn pointed(ui: &Ui, resp: &Response) -> bool {
    resp.clicked() && ui.input(|i| i.modifiers.alt)
}

/// `Alt` + klik w kartę: zapisuje wskazanie (zamiast zwykłego kliknięcia).
pub(super) fn note_pointed(ui: &Ui, resp: &Response, key: CardKey) {
    if !pointed(ui, resp) {
        return;
    }
    ui.ctx().data_mut(|d| {
        let list = &mut d.get_temp_mut_or_default::<PointedCards>(pointed_id()).0;
        if !list.contains(&key) {
            list.push(key);
        }
    });
}

/// Wskazania kart z tej klatki jako polecenia `Signal` (jedno na kartę i klik).
pub fn take_pointed(ctx: &egui::Context) -> Vec<GameCmd> {
    ctx.data_mut(|d| d.remove_temp::<PointedCards>(pointed_id()))
        .map_or_else(Vec::new, |p| {
            p.0.into_iter()
                .map(|k| GameCmd::Signal(crate::pointer::card_signal(k)))
                .collect()
        })
}

/// Kolor pierwszej pulsującej karty spełniającej warunek.
pub fn pulse_color(
    pulse: &[(CardKey, Color32)],
    pred: impl Fn(CardKey) -> bool,
) -> Option<Color32> {
    pulse.iter().find(|(k, _)| pred(*k)).map(|(_, c)| *c)
}

/// Ramka wskazania: gruba linia w kolorze gracza i cieńsza jasna wewnątrz (czytelna na obrazie
/// karty i na ciemnym tle), rysowana do środka prostokąta (dok przycina rysunek do przewijania).
pub fn pulse_frame(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let th = theme::get();
    painter.rect_stroke(
        rect,
        th.r.panel,
        Stroke::new(4.0, color),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect.shrink(4.0),
        th.r.small,
        Stroke::new(1.0, Color32::from_white_alpha(170)),
        StrokeKind::Inside,
    );
}

/// Rozmiar karty o szerokości `width` (wysokość widoku tekstowego jest nieznana do rysowania:
/// wtedy proporcja przybliżona).
pub fn card_size(cx: &CardCx, key: CardKey, width: f32, mode: CropMode) -> Vec2 {
    let aspect = card_aspect(cx, key, mode).unwrap_or_else(|| guess_aspect(key.slot, Crop::Full));
    vec2(width, width / aspect.max(0.01))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use icewing_core::action::AbilityOp;
    use icewing_core::geometry::BaseSize;
    use icewing_core::squad::CardRef;
    use icewing_data::MediaIndex;

    fn card_ref(xws: &str) -> CardRef {
        CardRef {
            xws: xws.into(),
            name: xws.into(),
        }
    }

    fn upgrade(xws: &str, dual: bool) -> UpgradeCard {
        UpgradeCard {
            illicit_options: Vec::new(),
            card: card_ref(xws),
            slot: "Configuration".into(),
            points: 0,
            charges: 0,
            dual,
            charge_recover: 0,
            charges_b: 0,
            charge_recover_b: 0,
            attack: None,
            program: Default::default(),
            bar: Default::default(),
            program_b: Default::default(),
        }
    }

    fn ship_card(upgrades: Vec<UpgradeCard>) -> ShipCard {
        ShipCard {
            pilot: card_ref("luke"),
            ship: card_ref("t65xwing"),
            faction: "rebelalliance".into(),
            size: BaseSize::Small,
            initiative: 5,
            points: 5,
            loadout: 0,
            limited: 1,
            attacks: Vec::new(),
            agility: 2,
            hull: 4,
            shields: 2,
            charges: 0,
            force: 2,
            dial: Vec::new(),
            upgrades,
            charge_recover: 0,
            force_recover: 1,
            turret_front_rear: false,
            turret_slots: Vec::new(),
            program: Default::default(),
            bar: Default::default(),
            ship_program: Default::default(),
            ship_ability_name: None,
            droid: false,
        }
    }

    #[test]
    fn printed_sides_follow_ability_programs_including_closed_wings() {
        for key in [
            "servomotorsfoils",
            "integratedsfoils",
            "stabilizedsfoils",
            "pivotwing",
        ] {
            assert_eq!(upgrade_image_key(key, false), format!("{key}-sideb"));
            assert_eq!(upgrade_image_key(key, true), key);
        }
        for key in [
            "landingstruts",
            "grapplingstruts",
            "repulsorliftstabilizers",
            "swivelwing",
            "proudtradition",
        ] {
            assert_eq!(upgrade_image_key(key, false), key);
            assert_eq!(upgrade_image_key(key, true), format!("{key}-sideb"));
        }
    }

    /// Paczka w katalogu tymczasowym z plikami obrazów i indeksem.
    fn temp_pack(tag: &str, crops: &[(&str, CardCrop)]) -> (Pack, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("icewing-cv-{tag}-{}", std::process::id()));
        let up = dir.join("media/cards/upgrades");
        let pilots = dir.join("media/cards/pilots");
        std::fs::create_dir_all(&up).unwrap();
        std::fs::create_dir_all(&pilots).unwrap();
        for f in ["foils.png", "foils-sideb.png", "r2.png"] {
            std::fs::write(up.join(f), b"x").unwrap();
        }
        std::fs::write(pilots.join("luke.png"), b"x").unwrap();
        let mut index = MediaIndex {
            format: 1,
            ships: Default::default(),
            pilot_models: Default::default(),
            cards: Default::default(),
            files: Default::default(),
            card_crops: Default::default(),
            image_sizes: Default::default(),
        };
        let mut ups = BTreeMap::new();
        for k in ["foils", "foils-sideb", "r2"] {
            ups.insert(k.to_string(), format!("media/cards/upgrades/{k}.png"));
        }
        // Wpis w indeksie bez pliku na dysku też nie daje obrazu.
        ups.insert("ghost".into(), "media/cards/upgrades/ghost.png".into());
        index.cards.insert("upgrades".into(), ups);
        let mut pl = BTreeMap::new();
        pl.insert(
            "luke".to_string(),
            "media/cards/pilots/luke.png".to_string(),
        );
        index.cards.insert("pilots".into(), pl);
        if !crops.is_empty() {
            index.card_crops.insert(
                "upgrades".into(),
                crops.iter().map(|(k, c)| (k.to_string(), *c)).collect(),
            );
        }
        let pack = Pack {
            dir: Some(dir.clone()),
            media: Some(index),
            ..Default::default()
        };
        (pack, dir)
    }

    #[test]
    fn image_path_picks_side_b_and_none_without_image() {
        let (pack, dir) = temp_pack("path", &[]);
        let card = ship_card(vec![
            upgrade("foils", true),
            upgrade("r2", false),
            upgrade("nothere", false),
            upgrade("ghost", false),
        ]);
        let none = BTreeSet::new();
        let flipped: BTreeSet<u8> = [0, 1].into_iter().collect();
        let path = |f: &BTreeSet<u8>, slot| card_image_path(&pack, &card, f, slot);
        assert_eq!(
            path(&none, CardSlotLocal::Pilot).as_deref(),
            Some("media/cards/pilots/luke.png")
        );
        assert_eq!(
            path(&none, CardSlotLocal::Upgrade(0)).as_deref(),
            Some("media/cards/upgrades/foils.png")
        );
        assert_eq!(
            path(&flipped, CardSlotLocal::Upgrade(0)).as_deref(),
            Some("media/cards/upgrades/foils-sideb.png")
        );
        // Strona B bez obrazu: brak obrazu (nie strona A).
        assert_eq!(path(&flipped, CardSlotLocal::Upgrade(1)), None);
        assert_eq!(path(&none, CardSlotLocal::Upgrade(2)), None);
        assert_eq!(path(&none, CardSlotLocal::Upgrade(3)), None);
        assert_eq!(path(&none, CardSlotLocal::Upgrade(9)), None);
        // Bez paczki z grafiką: nic.
        assert_eq!(
            card_image_path(&Pack::default(), &card, &none, CardSlotLocal::Pilot),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crop_follows_pack_index_per_side() {
        let (pack, dir) = temp_pack(
            "crop",
            &[
                ("foils", CardCrop::Right),
                ("foils-sideb", CardCrop::Left),
                ("r2", CardCrop::Left),
            ],
        );
        let card = ship_card(vec![upgrade("foils", true), upgrade("r2", false)]);
        let none = BTreeSet::new();
        let flipped: BTreeSet<u8> = [0].into_iter().collect();
        let crop = |f: &BTreeSet<u8>, slot| card_image(&pack, &card, f, slot).1;
        assert_eq!(crop(&none, CardSlotLocal::Upgrade(0)), Crop::Right);
        assert_eq!(crop(&flipped, CardSlotLocal::Upgrade(0)), Crop::Left);
        assert_eq!(crop(&none, CardSlotLocal::Upgrade(1)), Crop::Left);
        // Pilot: stała aplikacji (pionowy przycięty, poziomy cały, rozstrzyga `crop_uv`).
        assert_eq!(crop(&none, CardSlotLocal::Pilot), Crop::Pilot);
        // Paczka bez `card_crops`: wszystko całe (nie błąd).
        let (old, dir2) = temp_pack("crop-old", &[]);
        assert_eq!(
            card_image(&old, &card, &none, CardSlotLocal::Upgrade(1)).1,
            Crop::Full
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn crop_from_index_entry_and_pilot_exceptions() {
        assert_eq!(crop_of(Some(CardCrop::Left)), Crop::Left);
        assert_eq!(crop_of(Some(CardCrop::Right)), Crop::Right);
        assert_eq!(crop_of(None), Crop::Full);
        assert_eq!(pilot_crop("lukeskywalker"), Crop::Pilot);
        assert_eq!(pilot_crop("tezanasz-wartime"), Crop::Full);
        assert_eq!(pilot_crop("torradoza-specialoperatives"), Crop::Full);
        assert_eq!(pilot_crop("quinlanvos-legendsandrelics"), Crop::Full);
    }

    fn button(label: &str, level: u8) -> AbilityButton {
        AbilityButton {
            program: None,
            label: label.into(),
            ops: if level == 3 {
                Vec::new()
            } else {
                vec![AbilityOp::CardCharge(-1)]
            },
            hint: String::new(),
            level,
        }
    }

    #[test]
    fn card_click_follows_table_p_d7() {
        // Jedna zdolność z danych (Luke: Recover 1 Force) -> ona, nie wydanie Mocy.
        let luke = [
            button("Spend Force", 1),
            button("Recover 1 Force", 2),
            button("Use", 3),
        ];
        assert_eq!(card_click(&luke), CardClick::Use(luke[1].clone()));
        // Dwie zdolności z danych (Zizi Tlo) -> menu z nimi, bez ładunku i ogłoszenia.
        let two = [
            button("Spend charge", 1),
            button("Charge: gain focus", 2),
            button("Charge: gain evade", 2),
            button("Use", 3),
        ];
        assert_eq!(
            card_click(&two),
            CardClick::Menu(vec![two[1].clone(), two[2].clone()])
        );
        // Bez wpisu w danych, z tekstem (R5 z ładunkami) -> ogłoszenie, nie wydanie ładunku.
        let r5 = [button("Spend charge", 1), button("Use", 3)];
        assert_eq!(card_click(&r5), CardClick::Use(r5[1].clone()));
        assert!(matches!(card_click(&r5), CardClick::Use(b) if b.ops.is_empty()));
        // Bez tekstu zdolności (np. +1 kadłuba): nic, także gdy karta ma ładunki.
        assert_eq!(card_click(&[button("Spend charge", 1)]), CardClick::Nothing);
        assert_eq!(card_click(&[]), CardClick::Nothing);
    }
}
