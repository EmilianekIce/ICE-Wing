//! Komunikaty (D3, D7, krok UI.3) w regionie `Layout::toasts` (P-D4: lewy górny róg wolnego
//! stołu, pod eskadrą przeciwnika, przy kolejce; tam w widoku gry jest blat, nie mata).
//! Źródła: `Game::toasts` (odrzucenia zasad, kolizje, sieć; jak dawniej w `hud.rs::toasts`)
//! oraz, **gdy dziennik jest schowany**, akcje przeciwnika z dziennika jako krótkie zdarzenia,
//! żeby gracz bez dziennika widział, co zrobił
//! przeciwnik; rzut kośćmi skrócony do "<kto> rolls N <kolor>" (wynik jest w tacce). Najwyżej
//! [`MAX_SHOWN`] naraz, tekst zawijany do 2 linii, każdy [`LIFE_SECS`] s (dłużej, gdy źródło
//! tak chce). Nowy wjeżdża z góry, stare zjeżdżają w dół i gasną.
//!
//! Toasty nie przechwytują myszy (klik idzie do stołu).

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, pos2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::action::Action;
use icewing_core::state::{DieColor, GameId, GameState, PlayerId, RollOutcome};
use icewing_net::Session;

use super::UiPanels;
use super::anim;
use super::layout::Layout;
use super::theme;
use super::widgets::{self as w, ToastKind};
use crate::data_update::AppSettings;
use crate::game::{Game, JournalLine};
use crate::text::{self as t, LineKind};

/// Najwięcej komunikatów naraz (P-D4).
pub const MAX_SHOWN: usize = 3;
/// Czas życia komunikatu (s).
pub const LIFE_SECS: f32 = 4.0;
/// Najwęższy toast (px).
const MIN_W: f32 = 240.0;

pub struct ToastsPlugin;

impl Plugin for ToastsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ToastFeed>()
            .add_systems(EguiPrimaryContextPass, toasts.in_set(UiPanels));
    }
}

/// Komunikat w kolejce do pokazania.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    /// Czas egui pojawienia się (ustawiany przy pierwszym rysowaniu).
    born: Option<f64>,
    life: f32,
}

/// Komunikaty i miejsce w logu, do którego akcje przeciwnika są już przejrzane.
#[derive(Resource, Debug, Default)]
pub struct ToastFeed {
    pub items: Vec<ToastItem>,
    next: u64,
    /// Partia i ostatni przejrzany `seq` logu.
    cursor: Option<(GameId, u64)>,
}

impl ToastFeed {
    /// Dokłada komunikat (najnowszy na początku); nadmiar najstarszych wypada.
    pub fn push(&mut self, kind: ToastKind, title: String, body: String, life: f32) {
        self.next += 1;
        self.items.insert(
            0,
            ToastItem {
                id: self.next,
                kind,
                title,
                body,
                born: None,
                life: life.max(LIFE_SECS),
            },
        );
        self.items.truncate(MAX_SHOWN);
    }
}

/// Zdarzenie przeciwnika z wpisu logu do toastu (tytuł, treść).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opponent {
    Event(String, String),
    /// Rzut kośćmi: liczba i kolor (toast "<kto> rolls N <kolor>").
    Roll(usize, DieColor),
}

/// Toasty z wpisów logu przeciwnika o `seq` w `(from, to]`. Czat ma własny panel.
/// ujawnienie rzutu kośćmi: liczba i kolor kości (wynik z `st.roll_results`); pozostałe:
/// wiersze dziennika tego wpisu (akcje i alerty) bez przedrostka gracza, pierwszy jako tytuł,
/// drugi jako treść. Wpisy bez wierszy (kroki techniczne rzutu) i zapowiedź rzutu nic nie dają
/// (wynik rzutu ma własny wpis).
pub fn opponent_events(
    st: &GameState,
    log: &[(u64, PlayerId, &Action)],
    journal: &[JournalLine],
    peer_name: &str,
    me: PlayerId,
    from: u64,
    to: u64,
) -> Vec<Opponent> {
    let mut out = Vec::new();
    for &(seq, actor, action) in log {
        if seq <= from || seq > to || actor == me {
            continue;
        }
        match action {
            Action::Chat { .. } => continue,
            // Zapowiedź rzutu ("rolls 3 green dice..."): wynik przychodzi osobnym wpisem.
            Action::RollCommit { .. } => continue,
            Action::RollReveal { roll, .. } => {
                match st.roll_results.get(roll).map(|r| &r.outcome) {
                    // Wynik losowania misji dostają obaj gracze także przy otwartym dzienniku.
                    Some(RollOutcome::Mission { .. }) => continue,
                    Some(RollOutcome::Dice { color, faces }) => {
                        out.push(Opponent::Roll(faces.len(), *color));
                        continue;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let lines: Vec<&str> = journal
            .iter()
            .filter(|l| {
                l.seq == Some(seq)
                    && matches!(l.kind, LineKind::Action | LineKind::Alert | LineKind::Crit)
            })
            .map(|l| t::strip_player_prefix(&l.text, peer_name))
            .collect();
        if let Some(first) = lines.first() {
            let body = lines.get(1).copied().unwrap_or_default();
            out.push(Opponent::Event(first.to_string(), body.to_string()));
        }
    }
    out
}

/// Nowe wpisy przeciwnika od ostatniej klatki (przy schowanym dzienniku jako toasty).
fn collect_opponent(feed: &mut ToastFeed, s: &Session, game: &Game, journal_shown: bool) {
    let st = s.state();
    let key = (st.game_id, st.seq);
    let from = match feed.cursor {
        // Ta sama partia: wpisy od ostatniego przejrzanego.
        Some((g, seq)) if g == st.game_id && seq <= st.seq => seq,
        // Pierwsza klatka partii (albo wczytanie, migawka): bez zaległych toastów.
        _ => {
            feed.cursor = Some(key);
            return;
        }
    };
    feed.cursor = Some(key);
    if journal_shown || from == st.seq {
        return;
    }
    let log: Vec<(u64, PlayerId, &Action)> = s
        .log()
        .iter()
        .map(|e| (e.seq, e.actor, &e.action))
        .collect();
    let who = game
        .peer_name
        .clone()
        .unwrap_or_else(|| t::player(s.me().opponent()));
    for ev in opponent_events(st, &log, &game.journal, &who, s.me(), from, st.seq) {
        match ev {
            Opponent::Event(title, body) => feed.push(ToastKind::Event, title, body, LIFE_SECS),
            Opponent::Roll(n, color) => feed.push(
                ToastKind::Event,
                t::roll_toast(&who, n, color),
                String::new(),
                LIFE_SECS,
            ),
        }
    }
}

fn toasts(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    layout: Res<Layout>,
    overlays: Res<super::game_menu::Overlays>,
    settings: Res<AppSettings>,
    mut feed: ResMut<ToastFeed>,
) -> Result {
    // Komunikaty gry (odrzucenia, kolizje, sieć) przechodzą do kolejki toastów.
    for toast in std::mem::take(&mut game.toasts) {
        feed.push(ToastKind::Rule, toast.text, String::new(), toast.left);
    }
    match game.session.as_ref() {
        // W treningu ruch bota opisuje już instrukcja. Pełny przebieg zostaje w dzienniku.
        Some(s) => collect_opponent(&mut feed, s, &game, settings.show_journal || game.practice),
        None => {
            feed.cursor = None;
        }
    }
    if feed.items.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let now = anim::now(&ctx);
    let instant = anim::clock(&ctx).instant();
    let mut region = layout.toasts;
    if game.practice {
        region = region.translate(egui::vec2(super::tutorial::PANEL_W + th.sp.sm, 0.));
    }
    // Przy rozliczaniu rundy poprzednie wpisy dziennika nadal są widoczne.
    // Zmieść je obok podsumowania, na wąskim ekranie daj pierwszeństwo oknu.
    if overlays.stats
        && let Some(stats) = ctx.memory(|m| m.area_rect(super::topbar::luck::popup_id()))
        && region.intersects(stats)
    {
        let space = (layout.center.bottom() - region.bottom()).max(0.);
        let offset = (stats.bottom() + th.sp.sm - region.top()).min(space);
        region = region.translate(egui::vec2(0., offset));
    } else if overlays.mission
        && let Some(score) = ctx.memory(|m| m.area_rect(Id::new("mission_score")))
        && region.intersects(score)
    {
        let edge = score.left() - th.sp.sm;
        if edge - region.left() >= 160. {
            region.max.x = edge;
        }
    }
    // Wiek i wygasanie.
    for it in &mut feed.items {
        it.born.get_or_insert(now);
    }
    feed.items
        .retain(|it| now - it.born.unwrap_or(now) < f64::from(it.life));
    let fade_in = th.dur.normal;
    let fade_out = th.dur.slow;
    // Wspólna szerokość stosu (najszerszy komunikat), żeby krawędzie się zgadzały.
    let width = feed
        .items
        .iter()
        .map(|it| toast_width(&ctx, it, region.width()))
        .fold(0.0, f32::max);
    let mut y = region.min.y;
    for it in &feed.items {
        let age = (now - it.born.unwrap_or(now)) as f32;
        let (t_in, t_out) = if instant {
            (1.0, 1.0)
        } else {
            (
                (age / fade_in).clamp(0.0, 1.0),
                ((it.life - age) / fade_out).clamp(0.0, 1.0),
            )
        };
        let alpha = t_in.min(t_out);
        // Miejsce w stosie płynnie; nowy wjeżdża z góry.
        let id = Id::new(("ui2_toast", it.id));
        let target = y - region.min.y;
        let ty = anim::tween(&ctx, id.with("y"), target, th.dur.normal);
        let slide = (1.0 - (th.dur.easing)(t_in)) * -16.0;
        let pos = pos2(region.min.x, region.min.y + ty + slide);
        let resp = egui::Area::new(id)
            .fixed_pos(pos)
            .constrain(false)
            .interactable(false)
            .order(if overlays.mission || overlays.stats {
                egui::Order::Middle
            } else {
                egui::Order::Foreground
            })
            .show(&ctx, |ui| {
                w::toast(ui, it.kind, &it.title, &it.body, width, alpha)
            });
        y += resp.response.rect.height() + th.sp.sm;
        if y > region.max.y {
            break;
        }
    }
    if !instant {
        ctx.request_repaint();
    }
    Ok(())
}

/// Szerokość toastu: tekst w jednym wierszu, jeśli się mieści, najwyżej szerokość regionu.
fn toast_width(ctx: &egui::Context, it: &ToastItem, max_w: f32) -> f32 {
    let th = theme::get();
    let measure = |text: &str, font: egui::FontId| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
                .size()
                .x
        })
    };
    let text_w = measure(&it.title, th.body_strong()).max(measure(&it.body, th.body()));
    // Marginesy toastu (`widgets::toast`): lewy z paskiem koloru i prawy.
    let margins = th.sp.md * 2.0 + 4.0 + 2.0;
    (text_w + margins).clamp(MIN_W.min(max_w), max_w.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(seq: u64, kind: LineKind, text: &str) -> JournalLine {
        JournalLine {
            seq: Some(seq),
            kind,
            text: text.into(),
        }
    }

    #[test]
    fn only_opponent_entries_in_range_become_toasts() {
        let chat = Action::Chat {
            text: "gl hf".into(),
        };
        let next = Action::NextPhase;
        let undo = Action::Undo;
        let commit = Action::RollCommit {
            spec: icewing_core::state::RollSpec::FirstPlayer,
            commit: [0; 32],
        };
        let log = vec![
            (1, PlayerId::Guest, &next),
            (2, PlayerId::Host, &next),
            (3, PlayerId::Guest, &chat),
            (4, PlayerId::Guest, &undo),
            (5, PlayerId::Guest, &next),
            (6, PlayerId::Guest, &commit),
        ];
        let journal = vec![
            line(1, LineKind::Action, "P2: old"),
            line(2, LineKind::Action, "P1: mine"),
            line(3, LineKind::Chat, "P2: gl hf"),
            line(5, LineKind::Action, "P2: #5 Vader revealed 3 bank right"),
            line(
                5,
                LineKind::Alert,
                "#5 Vader: stressed: red maneuver replaced",
            ),
            line(5, LineKind::Local, "network"),
            line(6, LineKind::Action, "P2 rolls for the first player..."),
        ];
        let st = GameState::new(GameId([1; 16]));
        let out = opponent_events(&st, &log, &journal, "P2", PlayerId::Host, 1, 6);
        assert_eq!(
            out,
            vec![Opponent::Event(
                "#5 Vader revealed 3 bank right".into(),
                "#5 Vader: stressed: red maneuver replaced".into()
            ),]
        );
        // Gość widzi akcje hosta, nie swoje.
        let guest = opponent_events(&st, &log, &journal, "P1", PlayerId::Guest, 0, 5);
        assert_eq!(guest, vec![Opponent::Event("mine".into(), String::new())]);
    }

    #[test]
    fn opponent_dice_roll_is_a_short_toast() {
        use icewing_core::state::{DieFace, RollResult};
        let mut st = GameState::new(GameId([2; 16]));
        st.roll_results.insert(
            7,
            RollResult {
                owner: PlayerId::Guest,
                outcome: RollOutcome::Dice {
                    color: DieColor::Red,
                    faces: vec![DieFace::Hit, DieFace::Crit, DieFace::Blank],
                },
            },
        );
        let reveal = Action::RollReveal {
            roll: 7,
            seed_a: [0; 32],
        };
        // Ujawnienie bez wyniku kośćmi w stanie (np. losowanie): zwykły wiersz dziennika.
        let other = Action::RollReveal {
            roll: 8,
            seed_a: [0; 32],
        };
        let log = vec![(1, PlayerId::Guest, &reveal), (2, PlayerId::Guest, &other)];
        let journal = vec![
            line(1, LineKind::Action, "P2 rolled red: HIT, CRIT,  - "),
            line(2, LineKind::Action, "P2 drew 2 of 6"),
        ];
        let out = opponent_events(&st, &log, &journal, "P2", PlayerId::Host, 0, 2);
        assert_eq!(
            out,
            vec![
                Opponent::Roll(3, DieColor::Red),
                Opponent::Event("P2 drew 2 of 6".into(), String::new()),
            ]
        );
        assert_eq!(t::roll_toast("Anna", 3, DieColor::Red), "Anna rolls 3 red");
    }

    #[test]
    fn feed_keeps_the_newest_three() {
        let mut feed = ToastFeed::default();
        for i in 0..6 {
            feed.push(ToastKind::Rule, format!("t{i}"), String::new(), 1.0);
        }
        assert_eq!(feed.items.len(), MAX_SHOWN);
        assert_eq!(MAX_SHOWN, 3);
        assert_eq!(feed.items[0].title, "t5");
        assert_eq!(feed.items[2].title, "t3");
        // Krótszy czas niż standardowy nie skraca życia toastu.
        assert_eq!(feed.items[0].life, LIFE_SECS);
    }
}
