//! Dwa skrzydła transmisji. Dane wyłącznie z publicznej klatki obserwatora.
//! Kierunek układu zależy od strony ekranu, kolory i animacje od właściciela.

use super::public::{Cue, Frame, Kind};
use crate::{
    bases,
    pack::Pack,
    text,
    ui2::{
        anim, console,
        icons::Sym,
        theme,
        widgets::{self as w, Unit},
    },
};
use bevy_egui::egui::{
    self, Align2, Color32 as Color, FontFamily, FontId, Id, Painter, Rect, Sense, Shape, Stroke,
    pos2, vec2,
};
use icewing_core::{
    geometry::ObjectId,
    rules,
    signal::CardSlot,
    state::{Counter, PlayerId, Ship},
};
use std::sync::Arc;

const SHIPS: &str = "observer-ships";
const BASE: Color = Color::from_rgb(9, 15, 25);
const STEEL: Color = Color::from_rgb(24, 36, 51);
const WHITE: Color = Color::from_rgb(246, 249, 255);
const TEXT: Color = Color::from_rgb(195, 210, 229);
const MUTED: Color = Color::from_rgb(147, 170, 196);
const GOLD: Color = Color::from_rgb(255, 187, 78);
const CORAL: Color = Color::from_rgb(255, 121, 101);
const CYAN: Color = Color::from_rgb(98, 197, 255);

/// Ta sama tabela sylwetek i te same dane co na nadrukach podstawek.
pub fn install_fonts(ctx: &egui::Context, defs: &mut egui::FontDefinitions, pack: &Pack) {
    install_ship_font(defs, pack);
    let has_font = defs.font_data.contains_key(SHIPS);
    let Some(data) = pack.data() else { return };
    for ship in &data.ships {
        if has_font && bases::ship_glyph(&ship.xws).is_some() {
            continue;
        }
        let Some(key) = bases::icon_key(&ship.xws) else {
            continue;
        };
        let id = silhouette_id(key);
        if ctx.data(|d| d.get_temp::<egui::TextureHandle>(id).is_some()) {
            continue;
        }
        let Some(img) = bases::load_icon(pack, key) else {
            continue;
        };
        let size = img.texture_descriptor.size;
        let size = [size.width as usize, size.height as usize];
        let Some(pixels) = img.data else { continue };
        if size.contains(&0) || pixels.len() != size[0] * size[1] * 4 {
            continue;
        }
        // Jak na podstawce, zachowujemy maskę oryginalnej sylwetki z paczki.
        let mask = egui::ColorImage::new(
            size,
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| Color::from_white_alpha(p[3]))
                .collect(),
        );
        let handle = ctx.load_texture(
            format!("observer/{key}"),
            mask,
            egui::TextureOptions::LINEAR,
        );
        ctx.data_mut(|d| d.insert_temp(id, handle));
    }
}

fn silhouette_id(key: &str) -> Id {
    Id::new(("observer-ship-icon", key))
}

fn install_ship_font(defs: &mut egui::FontDefinitions, pack: &Pack) {
    let Some(dir) = &pack.dir else { return };
    let Some(rel) = pack.media_file(bases::SHIP_FONT_KEY) else {
        return;
    };
    let Ok(data) = crate::media::read_file(dir.join(rel)) else {
        return;
    };
    if ttf_parser::Face::parse(&data, 0).is_err() {
        return;
    }
    defs.font_data
        .insert(SHIPS.to_owned(), Arc::new(egui::FontData::from_owned(data)));
    defs.families
        .insert(FontFamily::Name(SHIPS.into()), vec![SHIPS.to_owned()]);
}

fn gradient(p: &Painter, r: Rect, left: Color, right: Color) {
    let mut m = egui::Mesh::default();
    for (point, col) in [
        (r.left_top(), left),
        (r.right_top(), right),
        (r.right_bottom(), right),
        (r.left_bottom(), left),
    ] {
        m.colored_vertex(point, col);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}

/// Układ od zewnętrznej krawędzi w kierunku maty. Odbicie dotyczy pól,
/// nigdy glifów ani cyfr. Projekt w punktach dla obrazu 1080p.
struct Wing {
    p: Painter,
    rect: Rect,
    right: bool,
    scale: f32,
    tone: Color,
    ships: bool,
}

impl Wing {
    fn width(&self) -> f32 {
        self.rect.width() / self.scale
    }
    fn height(&self) -> f32 {
        self.rect.height() / self.scale
    }
    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let w = w.max(0.);
        let x = if self.right { self.width() - x - w } else { x };
        Rect::from_min_size(
            self.rect.min + vec2(x, y) * self.scale,
            vec2(w, h.max(0.)) * self.scale,
        )
    }
    fn band(&self, rect: Rect, outer: Color, inner: Color) {
        let (left, right) = if self.right {
            (inner, outer)
        } else {
            (outer, inner)
        };
        gradient(&self.p, rect, left, right);
    }
    fn box_color(&self, r: Rect, fill: Color) {
        self.p.rect_filled(r, 0., fill);
    }
    fn text(&self, r: Rect, text: &str, size: f32, bold: bool, ink: Color) {
        if !r.is_positive() || text.is_empty() {
            return;
        }
        let th = theme::get();
        let size = (size * self.scale).max(8.).min(r.height());
        let font = if bold {
            th.font_strong(size)
        } else {
            th.font(size)
        };
        let g = w::fit_name(&self.p, text, font, ink, r.width());
        let x = if self.right {
            r.right() - g.size().x
        } else {
            r.left()
        };
        self.p
            .galley(pos2(x, r.center().y - g.size().y * 0.5), g, ink);
    }
    fn center(&self, r: Rect, text: &str, size: f32, ink: Color) {
        if !r.is_positive() || text.is_empty() {
            return;
        }
        let font = theme::get().font_strong((size * self.scale).max(8.).min(r.height()));
        let mut g = self.p.layout_no_wrap(text.to_owned(), font.clone(), ink);
        if g.size().x > r.width() {
            let fit = (font.size * r.width() / g.size().x).max(6.);
            g = w::fit_name(&self.p, text, theme::get().font_strong(fit), ink, r.width());
        }
        self.p.galley(r.center() - g.size() * 0.5, g, ink);
    }
    fn silhouette(&self, ship: &Ship, rect: Rect, ink: Color) -> bool {
        let Some(card) = ship.card.as_ref() else {
            return false;
        };
        let xws = &card.ship.xws;
        if self.ships
            && let Some(glyph) = bases::ship_glyph(xws)
        {
            let f = FontId::new(
                rect.width().min(rect.height()) * 1.22,
                FontFamily::Name(SHIPS.into()),
            );
            self.p
                .text(rect.center(), Align2::CENTER_CENTER, glyph, f, ink);
            return true;
        }
        let Some(key) = bases::icon_key(xws) else {
            return false;
        };
        let Some(texture) = self
            .p
            .ctx()
            .data(|d| d.get_temp::<egui::TextureHandle>(silhouette_id(key)))
        else {
            return false;
        };
        let native = texture.size_vec2();
        let scale = (rect.width() / native.x).min(rect.height() / native.y);
        self.p.image(
            texture.id(),
            Rect::from_center_size(rect.center(), native * scale),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            ink,
        );
        true
    }
    fn header(&self, frame: &Frame, player: PlayerId, group: &[Row<'_>]) {
        let active = group.iter().find(|r| r.active());
        let w = self.width();
        let ctx = self.p.ctx();
        let key = Id::new(("broadcast_score", player));
        let (label, score) = if frame.state.mission.scenario.is_strike() {
            let ships = frame
                .state
                .ships
                .values()
                .filter(|s| s.owner == player && !rules::destroyed(s))
                .count();
            ("SHIPS", ships as u16)
        } else {
            ("SCORE", frame.state.player(player).score)
        };
        let pulse = anim::flash(ctx, key, i64::from(score)).strength;
        let level = anim::open(ctx, key.with("active"), active.is_some());
        let c = self.tone;
        let tint = BASE.lerp_to_gamma(c, 0.24 + level * 0.065 + pulse * 0.09);
        self.band(
            self.area(0., 0., w, 119.),
            tint,
            BASE.lerp_to_gamma(c, 0.055),
        );
        self.band(self.area(0., 0., w, 5.), c, c.gamma_multiply(0.25));
        self.box_color(self.area(0., 118., w, 1.), c.gamma_multiply(0.43));
        // Pochyły segment wyniku, zawsze od strony stołu.
        let point = |x, y| self.area(x, y, 0., 0.).min;
        let mut points = vec![
            point(w - 94., 5.),
            point(w, 5.),
            point(w, 118.),
            point(w - 122., 118.),
        ];
        if self.right {
            points.reverse();
        }
        self.p.add(Shape::convex_polygon(
            points,
            BASE.lerp_to_gamma(c, 0.12 + 0.20 * pulse),
            Stroke::NONE,
        ));
        for (inset, opacity) in [(0., 0.9), (6., 0.35), (12., 0.15)] {
            self.p.line_segment(
                [point(w - 94. - inset, 5.), point(w - 122. - inset, 118.)],
                Stroke::new(self.scale * 2., c.gamma_multiply(opacity)),
            );
        }
        self.center(self.area(w - 92., 12., 86., 20.), label, 13., c);
        self.center(
            self.area(w - 104., 29., 100., 77.),
            &score.to_string(),
            60. + pulse * 7.,
            WHITE.lerp_to_gamma(GOLD, pulse),
        );
        let squad = frame.state.player(player).squad.as_ref();
        let faction = squad
            .map(|s| s.faction.as_str())
            .or_else(|| {
                group
                    .iter()
                    .find_map(|r| r.ship.card.as_ref().map(|s| s.faction.as_str()))
            })
            .unwrap_or("");
        let title = if faction.is_empty() {
            "SQUADRON".into()
        } else {
            text::faction(faction).to_uppercase()
        };
        self.text(self.area(21., 13., w - 144., 21.), &title, 14., true, c);
        let nick = &frame.names[usize::from(player.index())];
        let name_w = w - 151.;
        let full = self.p.layout_no_wrap(
            nick.clone(),
            theme::get().font_strong(38. * self.scale),
            WHITE,
        );
        let font_size = (38. * name_w * self.scale / full.size().x.max(1.)).clamp(23., 38.);
        self.text(
            self.area(19., 34., name_w, 48.),
            nick,
            font_size,
            true,
            WHITE,
        );
        let first = frame.state.first_player == Some(player);
        let mut x = 21.;
        if first {
            self.box_color(self.area(x, 86., 102., 21.), GOLD.gamma_multiply(0.15));
            self.center(self.area(x, 86., 102., 21.), "FIRST PLAYER", 12.5, GOLD);
            x += 114.;
        }
        if let Some(row) = active {
            self.p
                .circle_filled(point(x + 4., 96.), (3.6 + anim::pulse(ctx)) * self.scale, c);
            self.text(
                self.area(x + 15., 85., w - x - 155., 22.),
                row.role.label(),
                13.,
                true,
                c,
            );
        } else if !first && let Some(s) = squad {
            self.text(self.area(x, 84., w - 163., 24.), &s.name, 15., false, TEXT);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Attack,
    Defense,
    Active,
    Out,
    Reserve,
    Idle,
}

impl Role {
    fn label(self) -> &'static str {
        match self {
            Self::Attack => "ATTACKING",
            Self::Defense => "DEFENDING",
            Self::Active => "ACTIVE",
            Self::Out => "DESTROYED",
            Self::Reserve => "OFF BOARD",
            Self::Idle => "",
        }
    }
}

struct Row<'a> {
    id: ObjectId,
    ship: &'a Ship,
    frame: &'a Frame,
    role: Role,
    initiative: u8,
}

impl Row<'_> {
    fn active(&self) -> bool {
        matches!(self.role, Role::Attack | Role::Defense | Role::Active)
    }
}

fn rows(frame: &Frame, player: PlayerId) -> Vec<Row<'_>> {
    let mut rows: Vec<_> = frame
        .roster
        .iter()
        .filter(|(_, s)| s.owner == player)
        .map(|(&id, ship)| {
            let present = frame.state.ships.contains_key(&id);
            let role = if frame.attack.as_ref().is_some_and(|a| a.attacker == id) {
                Role::Attack
            } else if frame.attack.as_ref().is_some_and(|a| a.defender == id) {
                Role::Defense
            } else if rules::destroyed(ship) {
                Role::Out
            } else if !present {
                Role::Reserve
            } else if frame.attack.is_none()
                && frame.cue.as_ref().and_then(|cue| cue.actor) == Some(id)
            {
                Role::Active
            } else {
                Role::Idle
            };
            let initiative = ship.initiative();
            Row {
                id,
                ship,
                frame,
                role,
                initiative,
            }
        })
        .collect();
    // Najwyższa inicjatywa na górze, numer egzemplarza rozstrzyga remisy.
    rows.sort_by_key(|r| (std::cmp::Reverse(r.ship.initiative()), r.id));
    rows
}

/// Wymiary zarezerwowane przed rysowaniem. Przy dużej eskadrze zwężamy
/// odstępy. Nie przewijamy listy statków na antenie.
#[derive(Clone, Copy)]
struct Layout {
    gap: f32,
    top: f32,
    height: f32,
}

impl Layout {
    fn new(height: f32, count: usize, upgrades: usize) -> Self {
        let n = count.max(1) as f32;
        // Dla mniejszych eskadr zostaw miejsce na ostatnie zagrania.
        // Rozmiar nie zależy od liczby zdarzeń ani chwilowych zmian zdrowia.
        let history = match count {
            1..=3 => 187.,
            4 => 110.,
            _ => 0.,
        };
        let top = 134.;
        let gap = (50. / n).clamp(4., 12.);
        let max_h = (201. + 26. * upgrades as f32).min(354.);
        let height = ((height - history - top - 64. - (n - 1.) * gap) / n).clamp(0., max_h);
        Self { gap, top, height }
    }
    fn y(self, i: usize) -> f32 {
        self.top + (self.height + self.gap) * i as f32
    }
}

fn resources(ship: &Ship) -> Vec<w::UnitGroup> {
    let s = console::stats(ship);
    [
        (Unit::Hull, s.hull),
        (Unit::Shield, s.shields),
        (Unit::Force, s.force),
        (Unit::Charge, s.charges),
    ]
    .into_iter()
    .filter(|(unit, (now, max))| matches!(unit, Unit::Hull | Unit::Shield) || *now > 0 || *max > 0)
    .map(|(unit, (now, max))| (unit, now, max.max(now)))
    .collect()
}

/// Na pasku sumujemy identyczne glify,
/// zachowując oddzielny licznik odkrytych uszkodzeń.
fn token_counts(row: &Row<'_>) -> Vec<(Sym, u16)> {
    let mut groups = std::collections::BTreeMap::<Sym, u16>::new();
    for (token, n) in &row.ship.tokens {
        if matches!(token, icewing_core::state::Token::Lock { .. }) {
            continue;
        }
        let entry = groups.entry(Sym::token(token)).or_default();
        *entry = entry.saturating_add(*n);
    }
    let incoming = row.frame.state.ships.values().fold(0u16, |n, source| {
        n.saturating_add(source.token_count(icewing_core::state::Token::Lock { target: row.id }))
    });
    if incoming > 0 {
        groups.insert(Sym::TokenLocked, incoming);
    }
    let crits = row.ship.damage.iter().filter(|c| c.faceup).count() as u16;
    if crits > 0 {
        groups.insert(Sym::TokenCrit, crits);
    }
    if let Some((sym, _)) = crate::tokens_ui::mission_marker(&row.frame.state, row.id) {
        groups.insert(sym, 1);
    }
    groups.into_iter().collect()
}

fn token_tooltip(ui: &mut egui::Ui, row: &Row<'_>, sym: Sym) {
    let mut names = text::PlayerNames::default();
    for player in PlayerId::ALL {
        names.set(player, &row.frame.names[usize::from(player.index())]);
    }
    if sym == Sym::TokenCrit {
        for kind in row
            .ship
            .damage
            .iter()
            .filter(|c| c.faceup)
            .filter_map(|c| c.kind)
        {
            ui.label(kind.title());
        }
    }
    if sym == Sym::TokenCrit || !row.frame.state.ships.contains_key(&row.id) {
        ui.label(format!(
            "{} · #{} {}",
            names.get(row.ship.owner),
            row.id,
            row.ship.name
        ));
        return;
    }
    for (token, count, label) in console::token_syms(row.id, &row.frame.state, &names) {
        if token == sym {
            ui.label(format!("{count} × {label}"));
        }
    }
}

impl Wing {
    /// Każda statystyka używa dokładnie tego samego glifu co konsola.
    fn counters(&self, row: &Row<'_>, key: Id, y: f32, h: f32) -> f32 {
        let width = self.width() - 46.;
        let groups = resources(row.ship);
        let tokens = token_counts(row);
        let roomy = h > 204.;
        let stats_h = if roomy {
            40.
        } else if h > 130. {
            34.
        } else {
            27.
        };
        let cell = if roomy { 74. } else { 60. };
        let size = stats_h * 0.81;
        let stats_w = groups.len() as f32 * cell;
        let slots = (width - stats_w - 6.) / tokens.len().max(1) as f32;
        let own_line = slots < 27. && !tokens.is_empty();
        let th = theme::get();
        let flashes = w::units_flash(self.p.ctx(), key, &groups);
        for (i, &(unit, now, max)) in groups.iter().enumerate() {
            let x = 23. + cell * i as f32;
            let flash = flashes[i];
            let live = unit.color(th);
            let effect = if flash.rising {
                th.col.success
            } else {
                th.col.spent
            };
            let ink = if now == 0 && max > 0 {
                th.col.spent
            } else {
                live
            };
            let value = if now == 0 && max > 0 {
                th.col.danger
            } else {
                WHITE
            };
            let r = self.area(x, y, cell - 4., stats_h);
            if flash.strength > 0. {
                self.box_color(r, effect.gamma_multiply(flash.strength * 0.45));
            }
            let icon = self.area(x, y + (stats_h - size) * 0.5, size, size);
            w::paint_unit(
                &self.p,
                icon,
                unit,
                ink.lerp_to_gamma(WHITE, flash.strength),
            );
            let count = self.area(x + size + 1., y, cell - size - 4., stats_h);
            self.text(count, &now.to_string(), size * 0.84, true, value);
        }
        let token_h = if own_line { 25. } else { stats_h };
        let token_y = if own_line { y + stats_h + 2. } else { y };
        let token_w = if own_line {
            width / tokens.len() as f32
        } else {
            slots
        }
        .min(37.);
        let token_x = if own_line {
            23.
        } else {
            self.width() - 23. - token_w * tokens.len() as f32
        };
        for (i, &(token, n)) in tokens.iter().enumerate() {
            let x = token_x + i as f32 * token_w;
            let s = token_h.min(token_w) - 2.;
            let r = self.area(x + (token_w - s) * 0.5, token_y + (token_h - s) * 0.5, s, s);
            let flash = anim::flash(
                self.p.ctx(),
                key.with(("token", token.glyph().0, token == Sym::TokenLocked)),
                i64::from(n),
            );
            let color = w::token_color(th, token);
            w::paint_sym(
                &self.p,
                r,
                token,
                color.lerp_to_gamma(WHITE, flash.strength),
            );
            if n > 1 {
                let badge = self.area(x + token_w - 15., token_y + token_h - 15., 15., 15.);
                self.p.rect_filled(badge, 3., BASE);
                self.center(badge, &n.to_string(), 13., WHITE);
            }
            let cell = self.area(x, token_y, token_w, token_h);
            if self
                .p
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| cell.contains(p))
            {
                egui::Tooltip::always_open(
                    self.p.ctx().clone(),
                    self.p.layer_id(),
                    key.with(("token_tip", i)),
                    egui::PopupAnchor::Pointer,
                )
                .gap(12.)
                .show(|ui| token_tooltip(ui, row, token));
            }
        }
        let used = stats_h + if own_line { token_h + 2. } else { 0. };
        let count = groups.iter().map(|g| g.2).sum::<i32>();
        let dot = ((width - 24.) / count.max(1) as f32 - 1.).min(21.);
        let equipment = row.ship.card.as_ref().map_or(0, |c| c.upgrades.len());
        let spare = h
            - ((h * 0.36).clamp(41., 84.)
                + 12.
                + used
                + if equipment > 0 {
                    18. + equipment.div_ceil(2) as f32 * 19.
                } else {
                    0.
                });
        if count <= 0 || dot * self.scale < 11. || spare < dot + 10. {
            return used;
        }
        let mut x = 23.;
        for &(unit, now, max) in &groups {
            for index in 0..max {
                let c = if index < now {
                    unit.color(th)
                } else {
                    th.col.spent
                };
                w::paint_unit(&self.p, self.area(x, y + used + 3., dot, dot), unit, c);
                x += dot + 1.;
            }
            if max > 0 {
                x += 8.;
            }
        }
        used + dot + 5.
    }

    fn upgrades(&self, row: &Row<'_>, key: Id, y: f32, height: f32) {
        let Some(card) = row.ship.card.as_ref() else {
            return;
        };
        let list = &card.upgrades;
        if list.is_empty() || height < 12. {
            return;
        }
        let width = self.width() - 48.;
        let n = list.len();
        let line_h = if height >= n as f32 * 25. { 25. } else { 19. };
        let lines = ((height / line_h).floor() as usize).max(1);
        let columns = if n <= lines { 1 } else { 2 };
        let limit = (lines * columns).min(n);
        let pages = n.div_ceil(limit);
        let ctx = self.p.ctx();
        // Długi ekwipunek się zmienia. Nazwisko i życie pozostają nieruchome.
        let page = if pages > 1 && !anim::clock(ctx).instant() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            (anim::now(ctx) / 6.) as usize % pages
        } else {
            0
        };
        let alpha = anim::swap(ctx, key.with("loadout"), page as u64);
        let col_w = width / columns as f32;
        let line_h = line_h.min(height);
        let text_h = (line_h * 0.74).min(16.5);
        for (at, u) in list.iter().enumerate().skip(page * limit).take(limit) {
            let i = at % limit;
            let x = 24. + (i % columns) as f32 * col_w;
            let top = y + (i / columns) as f32 * line_h;
            let side_b = row.ship.flipped.contains(&(at as u8));
            let max = u.charges_on(side_b);
            let now = row.ship.counter(Counter::UpgradeCharges(at as u8));
            let charged = max > 0 || now > 0;
            let charge_w = if charged { 39. } else { 0. };
            let markers = row.ship.card_state.get(&CardSlot::Upgrade(at as u8));
            // Od zewnętrznej krawędzi do nazwy: żetony, licznik, rząd ładunków.
            let mut end = x + col_w;
            if let Some(markers) = markers {
                let size = line_h.min(20.);
                if markers.fuses > 0 {
                    end -= 70.;
                    self.center(
                        self.area(end, top, 70., line_h),
                        &text::fuses(markers.fuses),
                        text_h,
                        anim::fade(GOLD, alpha),
                    );
                }
                for (token, &count) in markers.tokens.iter().rev() {
                    if count > 1 {
                        end -= 19.;
                        self.center(
                            self.area(end, top, 19., line_h),
                            &count.to_string(),
                            text_h,
                            anim::fade(TEXT, alpha),
                        );
                    }
                    end -= size + 2.;
                    let sym = Sym::token(token);
                    let icon = self.area(end, top + (line_h - size) * 0.5, size, size);
                    w::paint_sym(
                        &self.p,
                        icon,
                        sym,
                        anim::fade(w::token_color(theme::get(), sym), alpha),
                    );
                }
            }
            let show_slot = columns == 1 && line_h >= 23. && end - x - charge_w >= 300.;
            if show_slot {
                self.text(
                    self.area(x, top, 136., line_h),
                    &u.slot.to_uppercase(),
                    12.5,
                    true,
                    anim::fade(MUTED, alpha),
                );
            } else {
                self.box_color(
                    self.area(x, top + line_h * 0.39, 4., line_h * 0.22),
                    anim::fade(self.tone, alpha * 0.75),
                );
            }
            let inset = if show_slot { 144. } else { 12. };
            let label = if side_b {
                format!("{} · B", u.card.name)
            } else {
                u.card.name.clone()
            };
            let mut available = end - x - inset - charge_w - 7.;
            let size = line_h.min(20.);
            let total = max.max(now);
            let extra = f32::from(total.saturating_sub(1)) * size;
            let detailed = total > 1
                && size * self.scale >= 11.
                && extra < available
                && self
                    .p
                    .layout_no_wrap(label.clone(), theme::get().font(text_h * self.scale), TEXT)
                    .size()
                    .x
                    <= (available - extra) * self.scale;
            if detailed {
                available -= extra;
            }
            self.text(
                self.area(x + inset, top, available, line_h),
                &label,
                text_h,
                false,
                anim::fade(TEXT, alpha),
            );
            if charged {
                let flash = anim::flash(ctx, key.with(("charges", at)), i64::from(now));
                let c = if now == 0 {
                    theme::get().col.spent
                } else {
                    theme::get().col.charge
                };
                let c = anim::fade(c.lerp_to_gamma(WHITE, flash.strength), alpha);
                let icons = if detailed { total } else { 1 };
                for j in 0..icons {
                    let pos = self.area(
                        end - charge_w - f32::from(icons - 1 - j) * size,
                        top + (line_h - size) * 0.5,
                        size,
                        size,
                    );
                    let ink = if j < now {
                        c
                    } else {
                        anim::fade(theme::get().col.spent, alpha)
                    };
                    w::paint_unit(&self.p, pos, Unit::Charge, ink);
                }
                self.center(
                    self.area(end - 20., top, 17., line_h),
                    &now.to_string(),
                    text_h,
                    c,
                );
            }
        }
    }

    fn identity(&self, row: &Row<'_>, height: f32) {
        let width = self.width();
        let h = (height * 0.36).clamp(41., 84.);
        let size = (h - 5.).clamp(32., 70.);
        let cost = row.ship.card.as_ref().map(|c| c.points);
        let has_role = row.role != Role::Idle;
        let title_size = (h * 0.4).clamp(18., 26.);
        let x = if self.silhouette(
            row.ship,
            self.area(15., (h - size) * 0.5 + 3., size, size),
            self.tone,
        ) {
            24. + size
        } else {
            20.
        };
        let init = (title_size + 5.).min(31.);
        let line = h * 0.36 + 3.;
        let badge = self.area(x, line - init * 0.5, init, init);
        self.p
            .rect_filled(badge, 4., self.tone.gamma_multiply(0.17));
        self.p.rect_stroke(
            badge,
            4.,
            Stroke::new(1., self.tone.gamma_multiply(0.56)),
            egui::StrokeKind::Inside,
        );
        self.center(
            badge,
            &row.initiative.to_string(),
            title_size * 0.85,
            self.tone,
        );
        let name_x = x + init + 8.;
        let end = if cost.is_some() {
            width - 79.
        } else {
            width - 20.
        };
        let pilot = self.area(
            name_x,
            line - title_size * 0.65,
            end - name_x,
            title_size * 1.3,
        );
        self.text(pilot, &row.ship.name, title_size, true, WHITE);
        if let Some(points) = cost {
            let slot = self.area(width - 73., line - 12., 55., 24.);
            self.p.rect_filled(slot, 3., Color::from_white_alpha(14));
            self.center(slot, &format!("{points} PT"), 14., TEXT);
        }
        let sub = (h * 0.8 + 4.).max(line + title_size * 0.65 + 8.);
        if let Some(card) = row.ship.card.as_ref() {
            let chassis = self.area(
                x,
                sub - 10.,
                width - x - if has_role { 127. } else { 21. },
                21.,
            );
            self.text(
                chassis,
                &card.ship.name,
                (h * 0.28).clamp(13., 17.),
                false,
                TEXT,
            );
        }
        if has_role {
            let col = match row.role {
                Role::Out => CORAL,
                Role::Reserve => MUTED,
                _ => GOLD,
            };
            self.center(
                self.area(width - 118., sub - 9., 100., 19.),
                row.role.label(),
                13.,
                col,
            );
        }
    }

    fn card(&self, ui: &mut egui::Ui, row: &Row<'_>, focus: Option<ObjectId>) -> bool {
        let w = self.width();
        let h = self.height();
        let ctx = self.p.ctx();
        let key = Id::new(("broadcast_ship", row.id));
        let r = self.area(9., 0., w - 18., h);
        let available = !matches!(row.role, Role::Reserve | Role::Out);
        let response = ui.interact(
            r,
            key,
            if available {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let pointed = available && response.hovered();
        let hovered = anim::open(ctx, key.with("hover"), pointed);
        let selected = anim::open(ctx, key.with("camera"), focus == Some(row.id));
        let active = anim::open(ctx, key.with("action"), row.active());
        let hot = selected.max(active).max(hovered);
        let stats = console::stats(row.ship);
        let hit = anim::flash(
            ctx,
            key.with("integrity"),
            i64::from(stats.hull.0 + stats.shields.0),
        );
        let effect = if hit.rising {
            theme::get().col.success
        } else {
            CORAL
        };
        let accent = self.tone.lerp_to_gamma(GOLD, selected);
        let bg = STEEL
            .lerp_to_gamma(accent, 0.06 + 0.14 * hot)
            .lerp_to_gamma(effect, hit.strength * 0.45);
        self.band(r, bg, BASE.lerp_to_gamma(STEEL, 0.45 + 0.34 * hot));
        self.box_color(
            self.area(9., 0., w - 18., 1.),
            WHITE.gamma_multiply(0.12 + hot * 0.18),
        );
        self.box_color(
            self.area(9., 0., 3. + 2. * hot, h),
            accent.gamma_multiply(0.40 + 0.60 * hot),
        );
        if hot > 0. {
            self.p.rect_stroke(
                r,
                0.,
                Stroke::new(self.scale * 1.5, anim::fade(accent, hot * 0.92)),
                egui::StrokeKind::Inside,
            );
        }
        if active > 0. {
            let v = anim::pulse(ctx);
            self.band(
                self.area(9., 0., (w - 18.) * (0.6 + 0.4 * v), 3.),
                anim::fade(self.tone, active),
                Color::TRANSPARENT,
            );
        }
        self.identity(row, h);
        let y = (h * 0.36).clamp(41., 84.) + if h < 160. { 10. } else { 12. };
        let stats_height = self.counters(row, key, y, h);
        let mut end = y + stats_height;
        let crits = row
            .ship
            .damage
            .iter()
            .filter(|c| c.faceup)
            .filter_map(|c| c.kind.map(|k| k.title()))
            .collect::<Vec<_>>();
        if !crits.is_empty() {
            let line = (h - end).clamp(0., 19.);
            self.text(
                self.area(23., end, w - 46., line),
                &crits.join(" · "),
                13.,
                true,
                CORAL,
            );
            end += line;
        }
        if row
            .ship
            .card
            .as_ref()
            .is_some_and(|c| !c.upgrades.is_empty())
        {
            let gap = if h > 165. { 9. } else { 4. };
            let top = end + gap * 2.;
            self.box_color(
                self.area(23., end + gap, w - 46., 1.),
                MUTED.gamma_multiply(0.2),
            );
            self.upgrades(row, key, top, h - top - 3.);
        }
        if row.role == Role::Out {
            self.box_color(r, BASE.gamma_multiply(0.50));
            self.box_color(self.area(9., 0., 3., h), CORAL);
        }
        if available {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        } else {
            false
        }
    }

    fn history(&self, group: &[Row<'_>], recent: &[Cue], top: f32) {
        let width = self.width();
        let room = self.height() - top - 61.;
        let line_h = ((room - 34.) / 4.).clamp(46., 64.);
        let count = (((room - 34.) / line_h) as usize).min(4);
        if count == 0 {
            return;
        }
        let items: Vec<_> = recent
            .iter()
            .filter(|cue| group.iter().any(|r| Some(r.id) == cue.actor))
            .take(count)
            .collect();
        if items.is_empty() {
            return;
        }
        self.text(
            self.area(23., top, 170., 28.),
            "RECENT PLAYS",
            15.,
            true,
            self.tone,
        );
        self.band(
            self.area(164., top + 13., width - 188., 1.),
            self.tone.gamma_multiply(0.55),
            self.tone.gamma_multiply(0.08),
        );
        for (i, cue) in items.iter().enumerate() {
            let y = top + 33. + line_h * i as f32;
            let (label, color) = match cue.kind {
                Kind::Attack => ("ATTACK", CORAL),
                Kind::Damage => ("DAMAGE", CORAL),
                Kind::Ability => ("ABILITY", GOLD),
                Kind::Action => ("ACTION", theme::get().col.success),
                _ => ("MOVE", super::overlay::move_color(cue)),
            };
            let alpha = 1. - i as f32 * 0.095;
            let mark = self.area(20., y + (line_h - 30.) * 0.5, 73., 30.);
            self.p
                .rect_filled(mark, 4., anim::fade(color, 0.12 * alpha));
            if let Some(m) = cue.maneuver {
                self.center(
                    self.area(26., y, 24., line_h),
                    &m.speed.to_string(),
                    19.,
                    color,
                );
                w::paint_sym(
                    &self.p,
                    self.area(53., y + (line_h - 25.) * 0.5, 26., 25.),
                    Sym::maneuver(&m),
                    color,
                );
            } else {
                self.center(mark, label, 13., anim::fade(color, alpha));
            }
            let mid = y + line_h * 0.5;
            self.text(
                self.area(106., mid - 22., width - 128., 23.),
                &cue.title,
                17.5,
                true,
                anim::fade(WHITE, alpha),
            );
            self.text(
                self.area(106., mid, width - 128., 22.),
                &cue.detail,
                16.,
                false,
                anim::fade(TEXT, alpha),
            );
            if i > 0 {
                self.box_color(
                    self.area(20., y, width - 40., 1.),
                    MUTED.gamma_multiply(0.14),
                );
            }
        }
    }

    fn footer(&self, group: &[Row<'_>], floor: f32) {
        let w = self.width();
        let h = self.height();
        let y = h - 48.;
        let gap = y - floor;
        if gap > 86.
            && let Some(row) = group.first()
        {
            let water = self.area(0., floor, w, gap);
            self.silhouette(row.ship, water, self.tone.gamma_multiply(0.08));
        }
        let alive = group
            .iter()
            .filter(|r| !matches!(r.role, Role::Out | Role::Reserve));
        self.band(
            self.area(0., y, w, 1.5),
            self.tone.gamma_multiply(0.8),
            self.tone.gamma_multiply(0.15),
        );
        self.text(
            self.area(20., y + 6., w * 0.43, 35.),
            "ON TABLE",
            14.,
            true,
            MUTED,
        );
        self.text(
            self.area(104., y + 6., 50., 35.),
            &alive.clone().count().to_string(),
            19.,
            true,
            WHITE,
        );
        self.text(
            self.area(w - 224., y + 6., 68., 35.),
            "TOTAL",
            14.,
            true,
            MUTED,
        );
        for (x, unit, counter) in [
            (w - 159., Unit::Hull, Counter::Hull),
            (w - 86., Unit::Shield, Counter::Shields),
        ] {
            let total: u32 = alive
                .clone()
                .map(|r| u32::from(r.ship.counter(counter)))
                .sum();
            let rect = self.area(x, y + 12., 24., 24.);
            w::paint_unit(&self.p, rect, unit, unit.color(theme::get()));
            self.text(
                self.area(x + 27., y + 6., 42., 35.),
                &total.to_string(),
                19.,
                true,
                WHITE,
            );
        }
    }
}

fn side_player(right: bool, flipped: bool) -> PlayerId {
    if right ^ flipped {
        PlayerId::Guest
    } else {
        PlayerId::Host
    }
}

pub fn paint(
    ctx: &egui::Context,
    frame: &Frame,
    sides: [Rect; 2],
    focus: Option<ObjectId>,
    flipped: bool,
    recent: &[Cue],
) -> Option<ObjectId> {
    if !theme::fonts_ready(ctx) {
        return None;
    }
    let ships = ctx.fonts(|f| {
        f.definitions()
            .families
            .contains_key(&FontFamily::Name(SHIPS.into()))
    });
    let mut clicked = None;
    for (side, rect) in sides.into_iter().enumerate() {
        if !rect.is_positive() {
            continue;
        }
        let right = side == 1;
        let player = side_player(right, flipped);
        let group = rows(frame, player);
        let scale = (rect.width() / 412.).min(rect.height() / 1080.);
        let tone = if player == PlayerId::Host {
            CORAL
        } else {
            CYAN
        };
        egui::Area::new(Id::new(("broadcast_wing", side)))
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .movable(false)
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                let wing = Wing {
                    p: ui.painter().with_clip_rect(rect),
                    rect,
                    right,
                    scale,
                    tone,
                    ships,
                };
                wing.band(rect, BASE, BASE.lerp_to_gamma(tone, 0.025));
                wing.header(frame, player, &group);
                let upgrades = group
                    .iter()
                    .filter_map(|r| r.ship.card.as_ref())
                    .map(|c| c.upgrades.len())
                    .max()
                    .unwrap_or(0);
                let losses = rules::mission::lost_ships(&frame.state, player).collect::<Vec<_>>();
                let line = 33.;
                let layout = Layout::new(
                    wing.height() - line * losses.len() as f32,
                    group.len(),
                    upgrades,
                );
                for (i, row) in group.iter().enumerate() {
                    let card = wing.area(0., layout.y(i), wing.width(), layout.height);
                    let sub = Wing {
                        p: wing.p.with_clip_rect(card),
                        rect: card,
                        ..wing
                    };
                    if sub.card(ui, row, focus) {
                        clicked = Some(row.id);
                    }
                }
                if group.is_empty() && losses.is_empty() {
                    wing.center(
                        wing.area(20., layout.top + 44., wing.width() - 40., 40.),
                        "Waiting for squad",
                        20.,
                        MUTED,
                    );
                }
                let mut floor = layout.y(group.len());
                for (_, name, points) in losses {
                    wing.text(
                        wing.area(20., floor, wing.width() - 150., line),
                        name,
                        18.,
                        true,
                        MUTED,
                    );
                    wing.text(
                        wing.area(wing.width() - 120., floor, 104., line),
                        &format!("Lost · {points} pts"),
                        16.,
                        false,
                        MUTED,
                    );
                    floor += line;
                }
                wing.footer(&group, floor);
                wing.history(&group, recent, floor + 5.);
            });
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::public::{self, Combat};
    use icewing_core::{
        Action, GameState, apply,
        geometry::{BaseSize, Pose},
    };

    fn example() -> Frame {
        let mut st = GameState::new(Default::default());
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "Test".into(),
            },
        )
        .unwrap();
        let mut guest = st.ships[&1].clone();
        guest.owner = PlayerId::Guest;
        st.ships.insert(2, guest);
        let mut f = public::project(&st, &text::PlayerNames::default());
        f.state.ships = f.roster.clone();
        f.names = ["Test 1".into(), "Żółta eskadra".into()];
        f
    }

    #[test]
    fn enough_room_for_eight_pilots_at_every_output_size() {
        for (width, height) in [(960., 540.), (1280., 720.), (1920., 1080.), (3840., 2160.)] {
            for ratio in [0.22, 0.25] {
                let width: f32 = width * ratio;
                let h = height / (width / 412.).min(height / 1080.);
                for n in 1..=8 {
                    let l = Layout::new(h, n, 8);
                    assert!(l.height > 100.);
                    assert!(l.y(n - 1) + l.height <= h - 63.9);
                    if n <= 3 {
                        assert!(h - l.y(n) >= 230.);
                    }
                }
            }
        }
    }

    #[test]
    fn public_roles_do_not_depend_on_the_camera() {
        let mut frame = example();
        frame.attack = Some(Combat {
            attacker: 2,
            defender: 1,
            step: String::new(),
            range: 1,
            weapon: String::new(),
        });
        assert_eq!(rows(&frame, PlayerId::Host)[0].role, Role::Defense);
        assert_eq!(rows(&frame, PlayerId::Guest)[0].role, Role::Attack);
        frame.attack = None;
        frame.state.ships.remove(&1);
        assert_eq!(rows(&frame, PlayerId::Host)[0].role, Role::Reserve);
    }

    #[test]
    fn camera_click_selects_the_correct_ship_after_flipping() {
        let frame = example();
        for (flipped, expected) in [(false, 1), (true, 2)] {
            let ctx = egui::Context::default();
            ctx.set_fonts(theme::fonts(None));
            let draw = |events| {
                let mut selected = None;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let sides =
                            [0., 984.].map(|x| Rect::from_min_size(pos2(x, 0.), vec2(296., 720.)));
                        selected = paint(ui.ctx(), &frame, sides, None, flipped, &[]);
                    },
                );
                output.textures_delta.clear();
                selected
            };
            let pos = pos2(150., 120.);
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(vec![]);
            draw(vec![]);
            draw(vec![egui::Event::PointerMoved(pos), click(true)]);
            assert_eq!(draw(vec![click(false)]), Some(expected));
        }
    }
}
