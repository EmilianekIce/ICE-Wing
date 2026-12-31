//! Tarcza statku w konsoli (krok UI.4): siatka manewrów (sekcja `Fly`) oraz stan tarczy
//! i przycisk główny (`Reveal` / `Execute <manewr>` / napis `Executed`) po prawej stronie
//! paska zakładek, jak w makiecie UI.1 (konsola ma 720 px: obok siatki zostaje miejsce na
//! pasek akcji).
//!
//! Decyzje użytkownika (PLAN.md, wiążące): manewr wybiera się kliknięciem komórki (zakryty
//! `DialCommit`), bez żadnej symulacji ani podglądu ruchu, także po najechaniu. Siatka jest
//! klikalna w planowaniu i po wyborze SLAM (własny statek); poza tym widać ją do odczytu z wyróżnionym
//! wyborem. Przycisk główny jest tylko w kroku aktywacji tego statku (bramka UI.1: przyciski
//! manewru, akcji i ataku tylko w kroku, w którym statek ich używa). Klik niczego nie
//! sprawdza z góry: zasady odpowiadają po kliknięciu (toast z powodem).

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};
use icewing_core::action::{Action, ShipAction};
use icewing_core::geometry::{Bearing, Direction, Maneuver, ManeuverExtra, ObjectId, RollOffset};
use icewing_core::rules;
use icewing_core::squad::Difficulty;
use icewing_core::state::{GameId, GameState, Phase, PlayerId};
use icewing_net::Session;

use super::console::{self, ConsoleState, Ctx, Detail, SectionCx};
use super::icons::Sym;
use super::theme;
use super::tutorial::{Target, mark};
use super::widgets::{self as w, DialCell, Kind};
use crate::game::GameCmd;
use crate::ship_moves::dial_entries;
use crate::text as t;

/// Odstęp komórek siatki.
const GAP: f32 = 3.0;
/// Kolumna z prędkością na początku wiersza.
const SPEED_W: f32 = 10.0;
/// Najniższa komórka (siatka o 6 prędkościach w konsoli 200 px).
const MIN_CELL_H: f32 = 18.0;

/// Kolumna siatki: szablon, kierunek i odmiana (prędkość jest w wierszu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Column {
    bearing: Bearing,
    direction: Option<Direction>,
    extra: ManeuverExtra,
}

impl Column {
    fn of(m: &Maneuver) -> Self {
        Column {
            bearing: m.bearing,
            direction: m.direction,
            extra: m.extra,
        }
    }
}

/// Stałe kolumny: skręt w lewo, łuk w lewo, prosto, łuk w prawo, skręt w prawo.
const BASE_COLUMNS: [Column; 5] = [
    Column {
        bearing: Bearing::Turn,
        direction: Some(Direction::Left),
        extra: ManeuverExtra::None,
    },
    Column {
        bearing: Bearing::Bank,
        direction: Some(Direction::Left),
        extra: ManeuverExtra::None,
    },
    Column {
        bearing: Bearing::Straight,
        direction: None,
        extra: ManeuverExtra::None,
    },
    Column {
        bearing: Bearing::Bank,
        direction: Some(Direction::Right),
        extra: ManeuverExtra::None,
    },
    Column {
        bearing: Bearing::Turn,
        direction: Some(Direction::Right),
        extra: ManeuverExtra::None,
    },
];

/// Kolumny siatki: pięć stałych, potem odmiany (`ManeuverExtra`) w kolejności z danych.
fn columns(entries: &[(Maneuver, Difficulty)]) -> Vec<Column> {
    let mut cols = BASE_COLUMNS.to_vec();
    for (m, _) in entries {
        let c = Column::of(m);
        if !cols.contains(&c) {
            cols.push(c);
        }
    }
    cols
}

/// Prędkości od największej.
fn speeds(entries: &[(Maneuver, Difficulty)]) -> Vec<u8> {
    let set: BTreeSet<u8> = entries.iter().map(|(m, _)| m.speed).collect();
    set.into_iter().rev().collect()
}

/// Wysokość komórki, przy której `rows` wierszy mieści się w `avail` (najwyżej z motywu).
pub fn cell_height(avail: f32, rows: usize) -> f32 {
    let full = theme::get().size.dial_cell.y;
    if crate::mobile::touch_ui() || rows == 0 {
        return full;
    }
    let n = rows as f32;
    ((avail - (n - 1.0) * GAP) / n)
        .floor()
        .clamp(MIN_CELL_H, full)
}

/// Siatka tarczy; zwraca kliknięty manewr z kolorem. `selected`: wyróżniony manewr;
/// `interactive = false`: do odczytu (przygaszona, bez klikania). `max_h`: wysokość na siatkę.
pub fn grid(
    ui: &mut Ui,
    id: Id,
    entries: &[(Maneuver, Difficulty)],
    selected: Option<Maneuver>,
    interactive: bool,
    max_h: f32,
) -> Option<(Maneuver, Difficulty)> {
    let th = theme::of(ui);
    let cols = columns(entries);
    let rows = speeds(entries);
    // Keep speed and direction aligned on narrow phones. Rare, very wide
    // custom dials can still be scrolled instead of shrinking below 28 pt.
    let touch = crate::mobile::touch_ui();
    let gap = if touch { 2. } else { GAP };
    let width = if touch {
        let available = ui.available_width().min(ui.clip_rect().width());
        ((available - SPEED_W) / cols.len() as f32 - gap)
            .floor()
            .clamp(28., 56.)
    } else {
        th.size.dial_cell.x
    };
    let size = vec2(width, cell_height(max_h, rows.len()));
    let mut clicked = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, GAP);
        // Wiersz `horizontal` ma co najmniej `interact_size.y` (28 w motywie): tu wysokość
        // komórki, żeby 5-6 prędkości zmieściło się w konsoli.
        ui.spacing_mut().interact_size.y = size.y;
        for sp in rows {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(SPEED_W, size.y), egui::Sense::hover());
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    sp.to_string(),
                    th.small_strong(),
                    th.col.text_faint,
                );
                for (ci, c) in cols.iter().enumerate() {
                    let entry = entries
                        .iter()
                        .find(|(m, _)| m.speed == sp && Column::of(m) == *c);
                    match entry {
                        Some((m, d)) => {
                            let cell = DialCell {
                                sym: Sym::maneuver(m),
                                color: th.difficulty(*d),
                                selected: selected == Some(*m),
                                enabled: interactive,
                                demo: None,
                            };
                            let r = w::dial_cell_sized(ui, id.with((sp, ci)), cell, size)
                                .on_hover_text(t::maneuver(m));
                            if interactive && *m == Maneuver::straight(1) {
                                mark(ui, Target::Straight, r.rect);
                            }
                            if interactive && r.clicked() {
                                clicked = Some((*m, *d));
                            }
                        }
                        None => {
                            ui.allocate_exact_size(size, egui::Sense::hover());
                        }
                    }
                }
            });
        }
    });
    clicked
}

/// Wybrany manewr własnej tarczy: z sekretu bieżącego commitu (także po restarcie), a zanim
/// host potwierdzi nowy wybór, z ostatniego kliknięcia.
pub fn own_pick(s: &Session, cs: &ConsoleState, id: ObjectId) -> Option<Maneuver> {
    if s.pending_proposals() > 0
        && let Some((ship, m)) = cs.picked
        && ship == id
    {
        return Some(m);
    }
    let d = s.state().dials.get(&id)?;
    if let Some(m) = d.revealed {
        return Some(m);
    }
    s.secrets().dials.get(&d.commit).map(|sec| sec.maneuver)
}

/// Krok aktywacji statku: własny, faza aktywacji, statek na kolejce i jeszcze bez aktywacji.
pub fn activation_step(st: &GameState, me: PlayerId, id: ObjectId) -> bool {
    st.phase == Phase::Activation
        && st.ship(id).is_some_and(|s| s.owner == me && !s.activated)
        && rules::live_queue(st)
            .iter()
            .any(|q| q.current && q.ship == id)
}

/// Przycisk główny statku w tej chwili (`Reveal` albo `Execute`); `None` poza krokiem
/// aktywacji albo po wykonaniu.
pub fn primary(s: &Session, id: ObjectId) -> Option<(String, Action)> {
    let st = s.state();
    if !activation_step(st, s.me(), id) {
        return None;
    }
    let d = st.dials.get(&id)?;
    match d.revealed {
        None => {
            let a = s.secrets().reveal_dial(st, id)?;
            Some((t::REVEAL.to_string(), a))
        }
        Some(m) if !d.executed => Some((
            t::execute_label(&m),
            Action::ExecuteManeuver {
                ship: id,
                maneuver: m,
            },
        )),
        Some(_) => None,
    }
}

/// Wykonanie przycisku głównego (klik albo skrót): odsłonięcie idzie przez sekret sesji.
pub fn run_primary(cx: &mut Ctx, id: ObjectId) {
    let Some((_, a)) = primary(cx.s, id) else {
        return;
    };
    match a {
        Action::DialReveal { .. } => {
            if cx.allowed(&a) {
                cx.out.push(GameCmd::Reveal(id));
            }
        }
        a => {
            submit_maneuver(cx, a);
        }
    }
}

/// Wyrównanie wybiera się przy wykonaniu, nigdy w Planning. To lokalny
/// wybór bez rysowania położenia statku i bez sprawdzania kolizji na zapas.
#[derive(Debug)]
pub(super) struct TallonChoice {
    game: GameId,
    revision: u64,
    ship: ObjectId,
    maneuver: Maneuver,
    offset: RollOffset,
    source: TallonSource,
}

#[derive(Debug)]
enum TallonSource {
    Dial,
    Slam(Difficulty),
    Manual(Difficulty, bool),
}

impl TallonChoice {
    fn new(st: &GameState, action: &Action) -> Option<Self> {
        let (ship, maneuver, source) = match *action {
            Action::ExecuteManeuver { ship, .. } => (
                ship,
                rules::tallon_run(st, ship)?.maneuver,
                TallonSource::Dial,
            ),
            Action::PerformAction {
                ship,
                action: ShipAction::Slam(m),
                difficulty,
            } => (ship, m, TallonSource::Slam(difficulty)),
            Action::ExecuteManeuverAs {
                ship,
                maneuver,
                difficulty,
                keep_red,
            } => (ship, maneuver, TallonSource::Manual(difficulty, keep_red)),
            _ => return None,
        };
        Some(Self {
            game: st.game_id,
            revision: crate::game::table_revision(st),
            ship,
            maneuver,
            offset: maneuver.tallon_offset()?,
            source,
        })
    }

    fn action(&self) -> Action {
        let ship = self.ship;
        let maneuver = self.maneuver.with_tallon_offset(self.offset);
        match self.source {
            TallonSource::Dial => Action::ExecuteTallon {
                ship,
                offset: self.offset,
            },
            TallonSource::Slam(difficulty) => Action::PerformAction {
                ship,
                action: ShipAction::Slam(maneuver),
                difficulty,
            },
            TallonSource::Manual(difficulty, keep_red) => Action::ExecuteManeuverAs {
                ship,
                maneuver,
                difficulty,
                keep_red,
            },
        }
    }
}

pub(super) fn submit_maneuver(cx: &mut Ctx, action: Action) -> bool {
    if let Some(choice) = TallonChoice::new(cx.s.state(), &action) {
        cx.preview.0 = None;
        cx.cs.tallon = Some(choice);
        return false;
    }
    cx.propose(action)
}

pub(super) fn tallon_choice(ctx: &egui::Context, cx: &mut Ctx) {
    let Some(mut choice) = cx.cs.tallon.take() else {
        return;
    };
    let st = cx.s.state();
    if st.game_id != choice.game || crate::game::table_revision(st) != choice.revision {
        return;
    }
    let id = Id::new(("tallon_alignment", choice.ship));
    let response = super::game_menu::modal(id, None).show(ctx, |ui| {
        let th = theme::of(ui);
        ui.label(RichText::new(t::ship_label(st, choice.ship)).font(th.heading()));
        ui.label(format!(
            "{} · Choose the final position",
            t::maneuver_name(&choice.maneuver.on_dial())
        ));
        tallon_controls(ui, &mut choice)
    });
    let (execute, cancel) = response.inner;
    if cancel || response.should_close() {
        return;
    }
    if execute && cx.propose(choice.action()) {
        cx.cs.detail = None;
    } else {
        cx.cs.tallon = Some(choice);
    }
}

fn tallon_controls(ui: &mut Ui, choice: &mut TallonChoice) -> (bool, bool) {
    let th = theme::of(ui);
    ui.add_space(th.sp.sm);
    ui.horizontal_wrapped(|ui| {
        for (offset, glyph, label) in super::action_bar::ALIGNMENTS {
            if ui
                .add(
                    w::button(Kind::Secondary, label)
                        .glyph(glyph)
                        .selected(choice.offset == offset),
                )
                .clicked()
            {
                choice.offset = offset;
            }
        }
    });
    ui.add_space(th.sp.sm);
    ui.horizontal(|ui| {
        let execute = ui.add(w::button(Kind::Primary, t::EXECUTE)).clicked();
        let cancel = ui.add(w::button(Kind::Ghost, t::CANCEL)).clicked();
        (execute, cancel)
    })
    .inner
}

/// Sekcja `Fly` (lewa kolumna): siatka tarczy, obok stan i przycisk główny.
pub fn fly_section(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    super::more::template_button(world, ui, sc.ship);
    console::with_ctx(world, |cx| fly_ui(ui, cx, sc));
}

/// Wybór na tarczy: własny (z sekretu albo ostatniego kliknięcia) albo odsłonięty manewr
/// przeciwnika; drugi element: sekretu wyboru nie ma na tym komputerze.
fn pick_of(s: &Session, cs: &ConsoleState, sc: &SectionCx) -> (Option<Maneuver>, bool) {
    let dial = s.state().dials.get(&sc.ship);
    if !sc.own {
        return (dial.and_then(|d| d.revealed.or(d.shown)), false);
    }
    let missing = dial
        .is_some_and(|d| d.revealed.is_none() && !s.secrets().dials.contains_key(&d.commit))
        && cs.picked.is_none();
    (own_pick(s, cs, sc.ship), missing)
}

/// SLAM korzysta z całej tarczy. Kolor akcji bierze z paska, a kolor manewru
/// odczytuje osobno rdzeń na podstawie tarczy statku.
fn slam_grid(
    ui: &mut Ui,
    ship: ObjectId,
    entries: &[(Maneuver, Difficulty)],
    difficulty: Difficulty,
    max_h: f32,
) -> Option<Action> {
    let (m, _) = grid(ui, Id::new(("slam_dial", ship)), entries, None, true, max_h)?;
    Some(Action::PerformAction {
        ship,
        action: ShipAction::Slam(m),
        difficulty,
    })
}

fn fly_ui(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let id = sc.ship;
    let s = cx.s;
    let st = s.state();
    let Some(_) = st.ship(id) else {
        return;
    };
    let dial = st.dials.get(&id);
    let max_h = ui.available_height();
    let (pick, secret_missing) = pick_of(s, cx.cs, sc);
    match dial_entries(st, id) {
        Some(e) => {
            // Cała tarcza, bez zaznaczenia poprzedniego manewru i bez filtrowania
            // prędkości. SLAM nie składa nowego zobowiązania planowania.
            if let Some((ship, Detail::Slam(d))) = cx.cs.detail
                && sc.own
                && ship == id
            {
                if let Some(action) = slam_grid(ui, id, &e, d, max_h)
                    && submit_maneuver(cx, action)
                {
                    cx.cs.detail = None;
                }
                return;
            }
            let interactive = sc.own
                && st.phase == Phase::Planning
                && st.first_player.is_none()
                && st.rolls.is_empty();
            let gid = Id::new(("console_dial", id));
            // Klik w manewr już wybrany na zakrytej tarczy nic nie zmienia (bez wpisu w logu);
            // każdy inny klik to nowy zakryty wybór.
            let same_hidden = dial.is_some_and(|d| d.revealed.is_none()) && !secret_missing;
            if let Some((m, _)) = grid(ui, gid, &e, pick, interactive, max_h)
                && !(same_hidden && pick == Some(m))
            {
                cx.cs.picked = Some((id, m));
                cx.out.push(GameCmd::CommitDial(id, m));
            }
        }
        None => {
            w::muted(ui, t::NO_DIAL_DATA);
        }
    }
}

/// Prawa strona paska zakładek (jak w makiecie): przycisk główny w kroku aktywacji statku
/// (`Reveal`, potem `Execute <manewr>`; obok `Pass` przed odsłonięciem), poza nim stan tarczy.
/// Rysowane od prawej (`right_to_left`).
pub fn status_and_primary(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    let s = cx.s;
    let dial = s.state().dials.get(&id);
    if sc.own
        && let Some((label, a)) = primary(s, id)
    {
        // `Execute 3` + symbol manewru (pełna nazwa w podpowiedzi): długie nazwy, np.
        // "3 Segnor's loop (turn) left", nachodziłyby na zakładki.
        let key = super::hotkeys::hint(cx.controls, super::hotkeys::UiCmd::Primary);
        let (resp, target) = match &a {
            Action::ExecuteManeuver { maneuver, .. } => (
                ui.add(
                    w::button(Kind::Primary, &label)
                        .sym_after(Sym::maneuver(maneuver), th.col.on_accent)
                        .key(key),
                )
                .on_hover_text(t::execute_tip(maneuver)),
                Target::Execute,
            ),
            _ => (
                ui.add(w::button(Kind::Primary, &label).key(key)),
                Target::Reveal,
            ),
        };
        mark(ui, target, resp.rect);
        if resp.clicked() {
            run_primary(cx, id);
        }
        return;
    }
    let (pick, secret_missing) = pick_of(s, cx.cs, sc);
    let status = if sc.own {
        t::own_dial_status(dial, pick, secret_missing)
    } else {
        t::opp_dial_status(dial)
    };
    ui.label(
        RichText::new(status)
            .font(th.small())
            .color(th.col.text_muted),
    );
    // Odsłonięty manewr także symbolem w kolorze trudności (UI.7; jak w kolejce).
    if let Some(m) = dial.and_then(|d| d.revealed) {
        let color = dial_entries(s.state(), id)
            .and_then(|e| e.into_iter().find(|(x, _)| *x == m))
            .map_or(th.col.text, |(_, d)| th.difficulty(d));
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
        w::paint_sym(ui.painter(), r, Sym::maneuver(&m), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testships;

    #[test]
    fn tallon_position_buttons_do_not_execute_until_confirmed() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let m = Maneuver::turn(Direction::Left, 3).with_extra(ManeuverExtra::Talon);
        let mut choice = TallonChoice {
            game: GameId([3; 16]),
            revision: 1,
            ship: 2,
            maneuver: m,
            offset: RollOffset::Center,
            source: TallonSource::Dial,
        };
        let frame = |choice: &mut TallonChoice, events| {
            let mut answer = (false, false);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(338.);
                    answer = tallon_controls(ui, choice);
                },
            );
            output.textures_delta.clear();
            (answer, output.shapes)
        };
        let click = |choice: &mut TallonChoice, text: &str| {
            let pos = frame(choice, vec![])
                .1
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing button {text}"));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(choice, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(choice, vec![button(false)]).0
        };
        for (offset, _, name) in super::super::action_bar::ALIGNMENTS {
            assert_eq!(click(&mut choice, name), (false, false));
            assert_eq!(choice.action(), Action::ExecuteTallon { ship: 2, offset });
        }
        assert_eq!(click(&mut choice, t::CANCEL), (false, true));
        assert_eq!(click(&mut choice, t::EXECUTE), (true, false));
        choice.source = TallonSource::Slam(Difficulty::Purple);
        assert_eq!(
            choice.action(),
            Action::PerformAction {
                ship: 2,
                action: ShipAction::Slam(m.with_extra(ManeuverExtra::TalonBackward)),
                difficulty: Difficulty::Purple,
            }
        );
    }

    #[test]
    fn grid_columns_are_fixed_then_extras_in_data_order() {
        let e: Vec<(Maneuver, Difficulty)> = ["k4", "s2", "tr1", "bl3s", "s3"]
            .iter()
            .map(|c| (testships::maneuver(c).unwrap(), Difficulty::White))
            .collect();
        let cols = columns(&e);
        assert_eq!(&cols[..5], &BASE_COLUMNS);
        assert_eq!(cols.len(), 7);
        assert_eq!(cols[5].extra, ManeuverExtra::Koiogran);
        assert_eq!(cols[6].extra, ManeuverExtra::Segnor);
        assert_eq!(speeds(&e), vec![4, 3, 2, 1]);
    }

    #[test]
    fn slam_accepts_clicks_on_each_speed_and_keeps_action_color() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let entries = [
            (Maneuver::straight(3), Difficulty::Red),
            (Maneuver::straight(1), Difficulty::Blue),
        ];
        for (row, (m, _)) in entries.iter().enumerate() {
            let frame = |events| {
                let mut selected = None;
                let mut pos = egui::Pos2::ZERO;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let cell = theme::of(ui).size.dial_cell;
                        pos = ui.cursor().min
                            + vec2(
                                SPEED_W + GAP + 2. * (cell.x + GAP) + cell.x / 2.,
                                row as f32 * (cell.y + GAP) + cell.y / 2.,
                            );
                        selected = slam_grid(ui, 3, &entries, Difficulty::White, 138.);
                    },
                );
                output.textures_delta.clear();
                (pos, selected)
            };
            let pos = frame(vec![]).0;
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let (_, down) = frame(vec![egui::Event::PointerMoved(pos), button(true)]);
            assert_eq!(down, None);
            assert_eq!(
                frame(vec![button(false)]).1,
                Some(Action::PerformAction {
                    ship: 3,
                    action: ShipAction::Slam(*m),
                    difficulty: Difficulty::White,
                })
            );
        }
    }

    #[test]
    fn six_speed_dial_fits_console_height() {
        // Konsola 200 px: na siatkę zostaje ok. 138 px.
        let full = theme::get().size.dial_cell.y;
        assert_eq!(cell_height(138.0, 4), full);
        for rows in [5, 6] {
            let h = cell_height(138.0, rows);
            assert!(h >= MIN_CELL_H);
            assert!(rows as f32 * h + (rows as f32 - 1.0) * GAP <= 138.0);
        }
    }
}
