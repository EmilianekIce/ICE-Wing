//! Pasek akcji statku w konsoli (krok UI.4; akcje z 12a, ruchy z akcji z `ship_moves`).
//!
//! Decyzje użytkownika (PLAN.md, "Po poprawkach UI.1", wiążące): pasek jest widoczny tylko
//! w kroku akcji tego statku (po jego ruchu w aktywacji, [`action_step`]); pokazuje **cały**
//! pasek akcji z karty (pilot, ulepszenia, dary kart) symbolami w kolorze trudności, bez
//! filtrowania legalności i bez podświetlania. Klik wykonuje akcję albo, gdy akcja wymaga
//! wyboru, otwiera wiersz szczegółów (kierunek ruchu, strona wzmocnienia, karta) lub wybór
//! celu na stole (namierzenie, zagłuszenie, koordynacja). Gdy zasady nie pozwalają (stres,
//! akcja już wykonana ...), krótki toast z powodem z `rules::check`.
//!
//! Kierunek i wyrównanie ruchu wybiera gracz. Po wybraniu SLAM klika manewr na całej
//! tarczy, bez podglądu pozycji i bez podpowiedzi prędkości.

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};
use icewing_core::action::{Action, ActionError, ShipAction};
use icewing_core::geometry::{ActionMove, MoveKind, ObjectId, RollOffset};
use icewing_core::rules::mission::Scenario;
use icewing_core::rules::{self, RuleError};
use icewing_core::squad::BarKind;
use icewing_core::squad::Difficulty;
use icewing_core::state::{ActionKind, GameState};

use super::console::{self, ConsoleState, Ctx, Detail, Pick, SectionCx};
use super::icons::Sym;
use super::theme;
use super::widgets::{self as w, Kind};
use crate::game::Game;
use crate::move_preview::{AlignPreview, AlignedMove, preview_result};
use crate::ship_moves::{MoveGroup, MoveSet, move_groups, set_for_action};
use crate::text as t;
use crate::tokens_ui::{ALL_KINDS, actions_for, reload_cards};

// --- Krok akcji ---------------------------------------------------------------------------------

/// Po manewrze pasek zostaje do początku kolejnej aktywacji lub zmiany fazy.
/// Rdzeń odtwarza tę samą aktywację przy cofaniu, wznowieniu i odtwarzaniu logu.
fn action_step(st: &GameState) -> Option<ObjectId> {
    st.activation.map(|a| a.ship)
}

// --- Pasek z danych ---------------------------------------------------------------------------

/// Pozycja paska: akcja rdzenia (`PerformAction`) albo grupa ruchów z akcji.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Act(ActionKind),
    Move(MoveSet),
}

/// Pozycja paska z kolorem z karty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarItem {
    pub item: Item,
    pub difficulty: Difficulty,
    /// Akcja łączona (po poprzedniej, zwykle czerwona).
    pub linked: bool,
}

/// Karta zleca konkretny dopalacz lub akcję z wyborem celu. Czytamy zapis
/// karty dopiero w trakcie jej wykonania. Nie badamy legalności kierunków
/// ani tego, czy daną akcję już wykonano. Inne rodzaje dopalacza, np.
/// TurnBoost i BoostAlong, mają osobne szablony.
pub(super) fn fixed_grant(st: &GameState, id: ObjectId) -> Option<(&[ActionKind], Difficulty)> {
    use icewing_core::ability::{ActionFilter, Step};
    use rules::ability::Wait;

    let frame = st.abilities.runs.last()?;
    let (
        _,
        Wait::Action {
            ship,
            color: Some(color),
            ..
        },
    ) = frame.wait.as_ref()?
    else {
        return None;
    };
    if *ship != id {
        return None;
    }
    let index = usize::from(frame.pc).checked_sub(frame.cost.len())?;
    let Step::GrantAction {
        filter: ActionFilter::Kinds(kinds),
        ..
    } = frame.steps.get(index)?
    else {
        return None;
    };
    let fixed = matches!(kinds.as_slice(), [ActionKind::Boost])
        || (!kinds.is_empty()
            && kinds
                .iter()
                .all(|k| matches!(k, ActionKind::Coordinate | ActionKind::Jam)));
    fixed.then_some((kinds, *color))
}

/// Cały pasek akcji statku: akcje z kart w ich kolejności i kolorze, potem grupy ruchów
/// dozwolone tylko przez menu modu (np. Echo). Statek bez danych kart: wszystkie akcje
/// i ruchy, białe.
fn bar_items(state: &GameState, id: ObjectId, groups: &[MoveGroup]) -> Vec<BarItem> {
    let Some(ship) = state.ship(id) else {
        return Vec::new();
    };
    if let Some((kinds, color)) = fixed_grant(state, id) {
        return kinds
            .iter()
            .map(|&kind| BarItem {
                item: if kind == ActionKind::Boost {
                    Item::Move(MoveSet::Boost)
                } else {
                    Item::Act(kind)
                },
                difficulty: rules::action_difficulty(state, id, kind, color),
                linked: false,
            })
            .collect();
    }
    let mut out: Vec<BarItem> = Vec::new();
    let push =
        |item: Item, difficulty: Difficulty, linked: bool, paired: bool, out: &mut Vec<BarItem>| {
            if paired
                || linked
                || !out
                    .iter()
                    .any(|b| b.item == item && b.difficulty == difficulty && !b.linked)
            {
                out.push(BarItem {
                    item,
                    difficulty,
                    linked,
                });
            }
        };
    let entries = rules::action_bar(state, id);
    if !entries.is_empty() || ship.card.as_ref().is_some_and(|c| c.bar.is_some()) {
        for (i, entry) in entries.iter().enumerate() {
            // Początek sekwencji musi zostać przy własnej strzałce, także gdy
            // ten sam symbol wcześniej wystąpił sam lub z inną akcją łączoną.
            let paired = entries.get(i + 1).is_some_and(|e| e.linked);
            if let Some(kind) = entry.kind.action_kind()
                && !matches!(entry.kind, BarKind::BarrelRoll | BarKind::Boost)
            {
                push(Item::Act(kind), entry.color, entry.linked, paired, &mut out);
            } else if let Some(set) = set_for_action(entry.kind)
                && groups.iter().any(|g| g.set == set)
            {
                push(Item::Move(set), entry.color, entry.linked, paired, &mut out);
            }
        }
        // Niektóre karty dają obrót bez drukowanej pozycji na pasku.
        if let Some((Some(color), _)) =
            rules::ability::grant_for(state, id, Some(BarKind::RotateArc))
        {
            let d = rules::action_difficulty(state, id, ActionKind::RotateArc, color);
            push(Item::Act(ActionKind::RotateArc), d, false, false, &mut out);
        }
        for g in groups.iter().filter(|g| g.allowed) {
            if !out.iter().any(|b| b.item == Item::Move(g.set)) {
                push(Item::Move(g.set), Difficulty::White, false, false, &mut out);
            }
        }
    } else {
        for k in ALL_KINDS {
            push(Item::Act(k), Difficulty::White, false, false, &mut out);
        }
        for g in groups {
            push(Item::Move(g.set), Difficulty::White, false, false, &mut out);
        }
    }
    // Odsłonięcie gracz wybiera w More → All moves. Na pasku w aktywacji
    // pozostaje akcja Cloak, bez dodatkowych identycznych symboli odsłonięcia.
    out.retain(|b| !matches!(b.item, Item::Move(MoveSet::Decloak | MoveSet::EchoDecloak)));
    out
}

/// Symbol akcji albo grupy ruchów (jak na kartach).
pub fn item_sym(item: Item) -> Sym {
    match item {
        Item::Act(k) => match k {
            ActionKind::Focus => Sym::Focus,
            ActionKind::Evade => Sym::Evade,
            ActionKind::Calculate => Sym::Calculate,
            ActionKind::Lock => Sym::Lock,
            ActionKind::Jam => Sym::Jam,
            ActionKind::Reinforce => Sym::Reinforce,
            ActionKind::Cloak => Sym::Cloak,
            ActionKind::Reload => Sym::Reload,
            ActionKind::Coordinate => Sym::Coordinate,
            ActionKind::BarrelRoll => Sym::BarrelRoll,
            ActionKind::Boost => Sym::Boost,
            ActionKind::Slam => Sym::Slam,
            ActionKind::RotateArc => Sym::RotateArc,
            // Akcje scenariusza i kart mają własne przyciski tekstowe.
            ActionKind::Card { .. }
            | ActionKind::Scramble
            | ActionKind::Transmit
            | ActionKind::Tow => Sym::Charge,
        },
        Item::Move(s) => match s {
            MoveSet::BarrelRoll | MoveSet::BarrelRoll2 | MoveSet::ViperRoll | MoveSet::TurnRoll => {
                Sym::BarrelRoll
            }
            MoveSet::Decloak | MoveSet::EchoDecloak => Sym::Cloak,
            MoveSet::Boost
            | MoveSet::Boost2
            | MoveSet::BoostTurn
            | MoveSet::BoostTurn2
            | MoveSet::BoostStraight
            | MoveSet::Adjust => Sym::Boost,
        },
    }
}

/// Nazwa pozycji (podpowiedź).
fn item_name(item: Item, groups: &[MoveGroup], d: Difficulty) -> String {
    let base = match item {
        Item::Act(k) => t::capitalize(t::action_kind(k)),
        Item::Move(s) => groups
            .iter()
            .find(|g| g.set == s)
            .map_or_else(String::new, |g| g.label.to_string()),
    };
    match d {
        Difficulty::White => base,
        d => format!("{base} ({})", t::difficulty_name(d).to_lowercase()),
    }
}

// --- Klik -------------------------------------------------------------------------------------

/// Błąd zależny tylko od celu (zasięg, rodzaj celu): przy próbie bez wybranego celu nie blokuje
/// wyboru celu na stole.
fn target_only(e: &ActionError) -> bool {
    matches!(
        e,
        ActionError::Rule(RuleError::ActionOutOfRange { .. } | RuleError::GasCloud)
            | ActionError::InvalidActionTarget(_)
            | ActionError::InvalidLockTarget(_)
            | ActionError::InvalidTarget(_)
    )
}

/// Klik w pozycję paska (także `All actions` w `More`).
pub fn click(cx: &mut Ctx, ship: ObjectId, it: BarItem, groups: &[MoveGroup]) {
    let s = cx.s;
    let st = s.state();
    let Some(x) = st.ship(ship) else {
        return;
    };
    let act = |a: ShipAction| Action::PerformAction {
        ship,
        action: a,
        difficulty: it.difficulty,
    };
    match it.item {
        Item::Act(
            k @ (ActionKind::Focus | ActionKind::Evade | ActionKind::Calculate | ActionKind::Cloak),
        ) => {
            if let Some(a) = actions_for(k, None, x).into_iter().next() {
                cx.propose(act(a));
            }
        }
        Item::Act(ActionKind::Slam) => arm_slam(cx.cs, cx.preview, ship, it.difficulty),
        Item::Act(ActionKind::RotateArc) => {
            toggle_detail(cx, ship, Detail::RotateArc(it.difficulty))
        }
        Item::Act(ActionKind::Reinforce) => {
            if cx.allowed(&act(ShipAction::Reinforce { aft: false })) {
                toggle_detail(cx, ship, Detail::Reinforce(it.difficulty));
            }
        }
        Item::Act(ActionKind::Reload) => {
            let cards = reload_cards(x);
            match cards.as_slice() {
                [] => cx.toast(t::NO_RELOAD_CARD),
                [(card, _)] => {
                    cx.propose(act(ShipAction::Reload { card: *card }));
                }
                _ => toggle_detail(cx, ship, Detail::Reload(it.difficulty)),
            }
        }
        Item::Act(k) => {
            // Wystarcza jeden obiekt na stole. Legalność celu sprawdzamy po kliknięciu.
            let probe = st
                .ships
                .iter()
                .filter(|(id, _)| **id != ship)
                .map(|(id, _)| *id)
                .chain(
                    st.obstacles
                        .tokens
                        .iter()
                        .filter(|t| k == ActionKind::Lock && t.pose.is_some())
                        .map(|t| t.id),
                )
                .chain(
                    st.devices
                        .tokens
                        .iter()
                        .filter(|_| k == ActionKind::Lock)
                        .map(|d| d.id),
                )
                .find_map(|target| actions_for(k, Some(target), x).into_iter().next());
            let Some(a) = probe else {
                cx.toast(t::NO_TARGET_SHIP);
                return;
            };
            let policy = if s.is_live_game() {
                rules::validate_live(st, s.me(), &act(a))
            } else {
                Ok(())
            };
            match policy.and_then(|_| rules::check(st, s.me(), &act(a))) {
                Err(e) if !target_only(&e) => cx.toast(t::rejected_action(st, &act(a), &e)),
                _ => {
                    cx.cs.pick = Some(Pick::Action {
                        ship,
                        kind: k,
                        difficulty: it.difficulty,
                    });
                }
            }
        }
        Item::Move(set) => {
            let Some(g) = groups.iter().find(|g| g.set == set) else {
                return;
            };
            if cx.cs.detail == Some((ship, Detail::Move(set, Some(it.difficulty)))) {
                cx.cs.detail = None;
                cx.preview.0 = None;
                return;
            }
            let probe = g
                .moves
                .first()
                .map(|(_, m)| move_command(ship, *m, Some(it.difficulty)));
            if let Some(a) = probe {
                let policy = if s.is_live_game() {
                    rules::validate_live(st, s.me(), &a)
                } else {
                    Ok(())
                };
                if let Err(e) =
                    policy.and_then(|_| rules::validate(st, s.me(), &a).map_err(ActionError::Rule))
                {
                    cx.toast(t::rejected_action(st, &a, &e));
                    return;
                }
            }
            cx.preview.0 = None;
            cx.cs.detail = Some((ship, Detail::Move(set, Some(it.difficulty))));
        }
    }
}

pub fn arm_slam(
    cs: &mut ConsoleState,
    preview: &mut AlignPreview,
    ship: ObjectId,
    color: Difficulty,
) {
    preview.0 = None;
    cs.pick = None;
    cs.detail = Some((ship, Detail::Slam(color)));
}

fn toggle_detail(cx: &mut Ctx, ship: ObjectId, d: Detail) {
    cx.cs.detail = if cx.cs.detail == Some((ship, d)) {
        None
    } else {
        Some((ship, d))
    };
}

// --- Rysowanie --------------------------------------------------------------------------------

/// Sekcja widoczna: własny statek w swoim kroku akcji (albo z trwającym podglądem lub wyborem
/// celu z tego paska).
pub fn visible(world: &World, sc: &SectionCx) -> bool {
    if !sc.own {
        return false;
    }
    let Some(s) = world.resource::<Game>().session.as_ref() else {
        return false;
    };
    let previewing = world
        .resource::<AlignPreview>()
        .0
        .is_some_and(|(id, ..)| id == sc.ship);
    let picking = matches!(
        world.resource::<ConsoleState>().pick,
        Some(Pick::Action { ship, .. }) if ship == sc.ship
    );
    previewing || picking || action_window(s, sc.ship)
}

/// Wybór z paska trwa tylko w kroku akcji lub podczas akcji przyznanej kartą.
pub fn action_window(s: &icewing_net::Session, id: ObjectId) -> bool {
    rules::action_window(s.state(), id)
}

pub fn section(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| bar_ui(ui, cx, sc));
}

fn bar_ui(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    let s = cx.s;
    let Some(ship) = s.state().ship(id) else {
        return;
    };
    let groups = move_groups(cx.pack, ship);
    // Rozwinięta akcja (kierunek, wyrównanie, cel) zastępuje pasek, aż gracz ją wykona albo
    // zamknie (konsola ma 200 px wysokości, wiersze szczegółów pod paskiem by się nie mieściły).
    if detail_ui(ui, cx, id, &groups) {
        return;
    }
    let items = bar_items(s.state(), id, &groups);
    let fixed = fixed_grant(s.state(), id).is_some();
    ui.horizontal(|ui| {
        ui.label(w::caption_text(ui, t::ACTIONS));
        if sc.own
            && rules::action_required(s.state()) == Some(id)
            && ui
                .add(w::button(Kind::Secondary, t::SKIP_ACTION).small())
                .clicked()
        {
            cx.propose(Action::SkipAction { ship: id });
        }
    });
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.sm, th.sp.xs + 2.0);
        for (i, it) in items.iter().enumerate() {
            let button = |ui: &mut Ui| {
                let name = item_name(it.item, &groups, it.difficulty);
                w::token_button(
                    Id::new(("ui2_bar", id, i)),
                    item_sym(it.item),
                    th.difficulty(it.difficulty),
                    &name,
                )
                .side(30.0)
                .show(ui)
            };
            // Akcja łączona razem ze strzałką: przy zawijaniu przechodzą do wiersza razem.
            let r = if it.linked {
                // Rozmiar z góry: `allocate_ui` zawija całą grupę (zwykłe `horizontal` nie).
                let size = vec2(8.0 + ui.spacing().item_spacing.x + 30.0, 30.0);
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 30.0), egui::Sense::hover());
                        w::paint_glyph(
                            ui.painter(),
                            r.shrink2(vec2(0.0, 10.0)),
                            w::Glyph::ChevronRight,
                            th.col.text_faint,
                        );
                        button(ui)
                    },
                )
                .inner
            } else {
                button(ui)
            };
            if r.clicked() {
                clicked = Some(*it);
            }
        }
        if fixed {
            return;
        }
        // Akcje wydrukowane na kartach, bez filtrowania po aktualnej legalności.
        for card in rules::ability::slots(ship) {
            let Some(p) = rules::ability::program(s.state(), ship, card) else {
                continue;
            };
            for (i, a) in p.abilities.iter().enumerate() {
                if matches!(a.when, icewing_core::ability::When::Action(_))
                    && a.mode == icewing_core::ability::Mode::May
                    && ui
                        .add(w::button(Kind::Secondary, &a.label).small())
                        .clicked()
                {
                    cx.propose(Action::UseCardAbility {
                        ship: id,
                        card,
                        ability: i as u8,
                    });
                }
            }
        }
    });
    if let Some(it) = clicked {
        click(cx, id, it, &groups);
    }
    if !fixed
        && sc.own
        && action_step(s.state()) == Some(id)
        && let Some(a) = mission_buttons(
            ui,
            id,
            s.state().mission.scenario,
            s.state().mission.towing(id),
        )
    {
        cx.propose(a);
    }
}

/// Stałe numery znaczników. Runda, zasięg, stres, ładunki i bieżąca kontrola
/// nie wpływają na widoczność żadnego z przycisków.
fn mission_buttons(
    ui: &mut Ui,
    ship: ObjectId,
    scenario: Scenario,
    towing: Option<u8>,
) -> Option<Action> {
    let (kind, count) = match scenario {
        Scenario::Scramble => (ActionKind::Scramble, 3),
        Scenario::AncientKnowledge => (ActionKind::Transmit, 3),
        Scenario::Salvage => (ActionKind::Tow, 5),
        _ => return None,
    };
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = theme::of(ui).sp.xs;
        ui.label(w::caption_text(ui, t::action_kind(kind)));
        for cache in 0..count {
            if ui
                .add(w::button(Kind::Secondary, &format!("#{cache}")).small())
                .clicked()
            {
                clicked = Some(match scenario {
                    Scenario::Scramble => Action::Scramble {
                        ship,
                        satellite: cache,
                    },
                    Scenario::AncientKnowledge => Action::Transmit { ship, cache },
                    Scenario::Salvage => Action::Tow { ship, cache },
                    _ => unreachable!(),
                });
            }
        }
        if let Some(cache) = towing
            && ui
                .add(w::button(Kind::Secondary, &t::jettison(cache)).small())
                .clicked()
        {
            clicked = Some(Action::Jettison { ship });
        }
    });
    clicked
}

/// Wiersz szczegółów pod paskiem (albo napis wyboru celu).
/// Nagłówek rozwiniętej akcji: symbol, nazwa i zamknięcie (gasi też podgląd i wybór celu).
fn detail_header(ui: &mut Ui, cx: &mut Ctx, sym: Sym, name: &str, color: Difficulty) {
    let th = theme::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.xs;
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        w::paint_sym(ui.painter(), r, sym, th.difficulty(color));
        ui.label(
            RichText::new(name)
                .font(th.body_strong())
                .color(th.col.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w::icon_button(ui, w::Glyph::Close, t::CANCEL).clicked() {
                cx.cs.detail = None;
                cx.cs.pick = None;
                cx.preview.0 = None;
            }
        });
    });
}

/// Rozwinięta akcja statku `id` (wiersz szczegółów albo wybór celu); `false`, gdy żadnej nie ma.
pub fn detail_ui(ui: &mut Ui, cx: &mut Ctx, id: ObjectId, groups: &[MoveGroup]) -> bool {
    let th = theme::of(ui);
    if let Some(Pick::Action {
        ship,
        kind,
        difficulty,
    }) = cx.cs.pick
        && ship == id
    {
        detail_header(
            ui,
            cx,
            item_sym(Item::Act(kind)),
            &t::capitalize(t::action_kind(kind)),
            difficulty,
        );
        ui.label(
            RichText::new(if kind == ActionKind::Lock {
                t::PICK_LOCK_TARGET
            } else {
                t::PICK_SHIP_TARGET
            })
            .font(th.small())
            .color(th.col.accent),
        );
        return true;
    }
    // Podgląd ze skryptu albo z `More` też pokazuje swoją grupę.
    let detail = cx
        .cs
        .detail
        .filter(|(s, _)| *s == id)
        .map(|(_, d)| d)
        .or_else(|| {
            let (_, m, _) = cx.preview.0.filter(|(s, ..)| *s == id)?;
            groups
                .iter()
                .find(|g| {
                    g.moves
                        .iter()
                        .any(|(_, mv)| AlignedMove::from_action(*mv).map(|(a, _)| a) == Some(m))
                })
                .map(|g| Detail::Move(g.set, None))
        });
    let Some(detail) = detail else {
        return false;
    };
    let s = cx.s;
    let Some(ship) = s.state().ship(id) else {
        return false;
    };
    match detail {
        Detail::Slam(d) => {
            detail_header(ui, cx, Sym::Slam, t::action_kind(ActionKind::Slam), d);
            w::muted(ui, t::SLAM_DIAL);
        }
        Detail::Move(set, d) => {
            if let Some(g) = groups.iter().find(|g| g.set == set) {
                detail_header(
                    ui,
                    cx,
                    item_sym(Item::Move(set)),
                    g.label,
                    d.unwrap_or(Difficulty::White),
                );
                group_row(ui, cx, id, g, false);
            }
        }
        Detail::RotateArc(d) => {
            detail_header(ui, cx, Sym::RotateArc, t::TURRET, d);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
                for facing in rules::TurretFacing::ALL {
                    if ui
                        .add(
                            w::button(Kind::Secondary, t::turret_name(facing))
                                .small()
                                .selected(ship.turret == facing),
                        )
                        .clicked()
                        && cx.propose(Action::PerformAction {
                            ship: id,
                            action: ShipAction::RotateArc(facing),
                            difficulty: d,
                        })
                    {
                        cx.cs.detail = None;
                    }
                }
            });
        }
        Detail::Reinforce(d) => {
            let name = t::capitalize(t::action_kind(ActionKind::Reinforce));
            detail_header(ui, cx, Sym::Reinforce, &name, d);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
                for (aft, label) in [(false, t::REINFORCE_FORE), (true, t::REINFORCE_AFT)] {
                    if ui.add(w::button(Kind::Secondary, label).small()).clicked()
                        && cx.propose(Action::PerformAction {
                            ship: id,
                            action: ShipAction::Reinforce { aft },
                            difficulty: d,
                        })
                    {
                        cx.cs.detail = None;
                    }
                }
            });
        }
        Detail::Reload(d) => {
            let name = t::capitalize(t::action_kind(ActionKind::Reload));
            detail_header(ui, cx, Sym::Reload, &name, d);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
                for (card, name) in reload_cards(ship) {
                    if ui.add(w::button(Kind::Secondary, &name).small()).clicked()
                        && cx.propose(Action::PerformAction {
                            ship: id,
                            action: ShipAction::Reload { card },
                            difficulty: d,
                        })
                    {
                        cx.cs.detail = None;
                    }
                }
            });
        }
    }
    true
}

/// W menu ręcznym i przy odsłonięciu wykonujemy wyłącznie ruch.
fn move_command(ship: ObjectId, action_move: ActionMove, color: Option<Difficulty>) -> Action {
    match color {
        Some(difficulty) if BarKind::from_move(action_move).is_some() => Action::PerformAction {
            ship,
            action: ShipAction::Reposition(action_move),
            difficulty,
        },
        _ => Action::ExecuteActionMove { ship, action_move },
    }
}

/// Wiersz grupy ruchów: kierunki, a dla ruchu z wyrównaniem po wyborze kierunku podgląd,
/// `Forward / Center / Back`, `Execute` i `Cancel`. `label`: nazwa grupy przed przyciskami
/// (lista `All moves`).
pub fn group_row(ui: &mut Ui, cx: &mut Ctx, id: ObjectId, g: &MoveGroup, label: bool) {
    let th = theme::of(ui);
    let s = cx.s;
    let st = s.state();
    let color = match cx.cs.detail {
        Some((ship, Detail::Move(set, d))) if !label && ship == id && set == g.set => d,
        _ => None,
    };
    let active = cx.preview.0.filter(|(ship, m, _)| {
        *ship == id
            && g.moves
                .iter()
                .any(|(_, mv)| AlignedMove::from_action(*mv).map(|(a, _)| a) == Some(*m))
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        if label {
            ui.add_sized(
                vec2(96.0, th.size.control_h_small),
                egui::Label::new(
                    RichText::new(g.label)
                        .font(th.small_strong())
                        .color(th.col.text_muted),
                ),
            );
        }
        for (text, mv) in &g.moves {
            match AlignedMove::from_action(*mv) {
                Some((aligned, _)) => {
                    let on = active.is_some_and(|(_, m, _)| m == aligned);
                    if ui
                        .add(w::button(Kind::Secondary, text).small().selected(on))
                        .clicked()
                    {
                        if on {
                            cx.preview.0 = None;
                        } else {
                            let command = move_command(id, *mv, color);
                            if matches!(g.set, MoveSet::Decloak | MoveSet::EchoDecloak)
                                && let Err(e) = rules::validate(st, s.me(), &command)
                            {
                                cx.toast(t::rejected_action(st, &command, &ActionError::Rule(e)));
                            } else {
                                cx.preview.0 = Some((id, aligned, RollOffset::Center));
                            }
                        }
                    }
                }
                None => {
                    if ui.add(w::button(Kind::Secondary, text).small()).clicked()
                        && cx.propose(move_command(id, *mv, color))
                    {
                        cx.preview.0 = None;
                        cx.cs.detail = None;
                    }
                }
            }
        }
    });
    let Some((_, aligned, offset)) = active else {
        return;
    };
    // Wyrównanie glifami (nazwa w podpowiedzi), obok krótkie "Blocked" (pełny powód w
    // podpowiedzi), `Execute` i `Cancel` w osobnym wierszu: w wąskiej prawej kolumnie konsoli
    // (ok. 160 px) napisy `Forward Center Back` zawijały się i spychały `Cancel` i powód
    // blokady poza konsolę.
    let blocked = preview_result(st, id, aligned, offset)
        .filter(|r| r.kind == MoveKind::Blocked)
        .map(|r| t::align_blocked(st, &r.bumped));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        for (o, glyph, text) in [
            (RollOffset::Forward, w::Glyph::ChevronUp, t::ALIGN_FORWARD),
            (RollOffset::Center, w::Glyph::Dot, t::ALIGN_CENTER),
            (RollOffset::Backward, w::Glyph::ChevronDown, t::ALIGN_BACK),
        ] {
            if ui
                .add(
                    w::button(Kind::Ghost, "")
                        .glyph(glyph)
                        .small()
                        .selected(offset == o),
                )
                .on_hover_text(text)
                .clicked()
            {
                cx.preview.0 = Some((id, aligned, o));
            }
        }
        if let Some(why) = &blocked {
            ui.add_space(th.sp.xs);
            ui.add(
                egui::Label::new(
                    RichText::new(t::ALIGN_BLOCKED)
                        .font(th.small_strong())
                        .color(th.col.danger),
                )
                .truncate(),
            )
            .on_hover_text(why);
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        if ui
            .add(w::button(Kind::Secondary, t::EXECUTE).small())
            .clicked()
            && cx.propose(move_command(id, aligned.with_offset(offset), color))
        {
            cx.preview.0 = None;
            cx.cs.detail = None;
        }
        if ui.add(w::button(Kind::Ghost, t::CANCEL).small()).clicked() {
            cx.preview.0 = None;
        }
    });
}

#[cfg(test)]
mod tests {
    use icewing_core::geometry::{BaseSize, Maneuver, Pose};
    use icewing_core::reducer::apply;
    use icewing_core::state::{GameId, Phase, PlayerId, Token};

    use super::*;

    fn run(st: &mut GameState, action: Action) {
        apply(st, PlayerId::Host, &action).unwrap();
    }

    fn two_ships() -> GameState {
        let mut st = GameState::new(GameId([4; 16]));
        for x in [-100_000, 100_000] {
            apply(
                &mut st,
                PlayerId::Host,
                &Action::SpawnTestShip {
                    owner: PlayerId::Host,
                    size: BaseSize::Small,
                    pose: Pose::new(x, -200_000, 0),
                    name: "Kestrel".into(),
                },
            )
            .unwrap();
        }
        st.phase = Phase::Activation;
        st
    }

    fn reveal(ship: ObjectId) -> Action {
        Action::DialReveal {
            ship,
            maneuver: Maneuver::straight(2),
            nonce: [0; 32],
        }
    }

    fn exec(ship: ObjectId) -> Action {
        Action::ExecuteManeuver {
            ship,
            maneuver: Maneuver::straight(2),
        }
    }

    fn commit(st: &mut GameState, ship: ObjectId) {
        run(
            st,
            Action::DialCommit {
                ship,
                commit: icewing_core::fair::dial_commit(&Maneuver::straight(2), &[0; 32]),
            },
        );
    }

    #[test]
    fn action_step_lasts_until_next_ship_starts() {
        let mut st = two_ships();
        commit(&mut st, 1);
        commit(&mut st, 2);
        run(&mut st, reveal(1));
        assert_eq!(action_step(&st), None);
        run(&mut st, exec(1));
        assert_eq!(action_step(&st), Some(1));
        // Akcja statku 1 nie kończy kroku.
        run(
            &mut st,
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            },
        );
        assert_eq!(action_step(&st), Some(1));
        // Odsłonięcie lub pas kolejnego statku zamyka krok, cofnięcie go przywraca.
        for start in [reveal(2), Action::Pass { ship: 2 }] {
            run(&mut st, start);
            assert_eq!(action_step(&st), None);
            run(&mut st, Action::Undo);
            assert_eq!(action_step(&st), Some(1));
        }
        run(&mut st, Action::Undo); // skupienie
        assert_eq!(action_step(&st), Some(1));
        run(&mut st, Action::Undo); // manewr
        assert_eq!(action_step(&st), None);
        run(&mut st, exec(1));
        run(&mut st, Action::Pass { ship: 2 });
        run(&mut st, Action::NextPhase);
        assert_eq!(st.phase, Phase::Engagement);
        assert_eq!(action_step(&st), None);
    }

    /// Ostatni statek w kroku akcji, `Enter` (Engagement), `Ctrl+Z`: krok akcji wraca.
    #[test]
    fn action_step_survives_undone_phase_change() {
        let mut st = two_ships();
        commit(&mut st, 1);
        run(&mut st, Action::Pass { ship: 2 });
        run(&mut st, reveal(1));
        run(&mut st, exec(1));
        assert_eq!(action_step(&st), Some(1));
        run(&mut st, Action::NextPhase);
        assert_eq!(st.phase, Phase::Engagement);
        assert_eq!(action_step(&st), None);
        run(&mut st, Action::Undo);
        assert_eq!(st.phase, Phase::Activation);
        assert!(st.ships[&1].activated);
        assert_eq!(action_step(&st), Some(1));
        // Cofnięcie innego kroku nie anuluje zmiany fazy.
        run(&mut st, Action::NextPhase);
        run(
            &mut st,
            Action::AddToken {
                ship: 1,
                token: Token::Stress,
            },
        );
        run(&mut st, Action::Undo);
        assert_eq!(st.phase, Phase::Engagement);
        assert_eq!(action_step(&st), None);
    }

    #[test]
    fn fixed_grant_uses_the_card_color_and_templates_only_for_its_ship() {
        use icewing_core::signal::CardSlot;
        use icewing_core::state::Counter;

        for (kinds, color, expected) in [
            ("Boost", Difficulty::White, vec![Item::Move(MoveSet::Boost)]),
            (
                "Coordinate",
                Difficulty::White,
                vec![Item::Act(ActionKind::Coordinate)],
            ),
            (
                "Jam, Coordinate",
                Difficulty::Red,
                vec![
                    Item::Act(ActionKind::Jam),
                    Item::Act(ActionKind::Coordinate),
                ],
            ),
        ] {
            let mut st = two_ships();
            st.phase = Phase::System;
            let mut card = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
            card.bar = Some(
                ron::from_str("[(kind:Standard(Focus),color:White),(kind:Boost,color:Red)]")
                    .unwrap(),
            );
            card.ship_program = ron::from_str(&format!(
                r#"(abilities:[(
                label:"Card action", when:Phase(System,During),
                steps:[GrantAction(who:This,filter:Kinds([{kinds}]),color:Some({color:?}))],
            )])"#
            ))
            .unwrap();
            let s = st.ships.get_mut(&1).unwrap();
            s.counters.insert(Counter::Hull, 3);
            s.card = Some(card);
            let pack = crate::pack::Pack::default();
            let button =
                crate::abilities_ui::dock_buttons(&st, &pack, &st.ships[&1], CardSlot::Pilot);
            assert_eq!(button.len(), 1);
            let click = crate::abilities_ui::use_action(1, CardSlot::Pilot, &button[0]);
            run(&mut st, click);
            let groups = move_groups(&pack, &st.ships[&1]);
            let items = bar_items(&st, 1, &groups);
            assert_eq!(items.iter().map(|b| b.item).collect::<Vec<_>>(), expected);
            assert!(items.iter().all(|b| !b.linked && b.difficulty == color));
            assert!(fixed_grant(&st, 2).is_none());
            if kinds == "Boost" {
                let boost = groups.iter().find(|g| g.set == MoveSet::Boost).unwrap();
                assert_eq!(boost.moves, crate::ship_moves::boosts(1));
                assert_eq!(boost.moves.len(), 3);
            }
        }
    }

    #[test]
    fn rotate_arc_keeps_link_and_printed_difficulty() {
        let mut st = two_ships();
        let mut card = crate::testships::test_card("Pilot", 3, &["Single Turret Arc"]);
        card.bar = Some(
            ron::from_str(
                "[(kind:Standard(Focus),color:White),(kind:RotateArc,color:Red,linked:true)]",
            )
            .unwrap(),
        );
        st.ships.get_mut(&1).unwrap().card = Some(card);
        let items = bar_items(&st, 1, &[]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].item, Item::Act(ActionKind::RotateArc));
        assert_eq!(items[1].difficulty, Difficulty::Red);
        assert!(items[1].linked);
        assert_eq!(item_sym(items[1].item), Sym::RotateArc);
    }

    #[test]
    fn slam_keeps_its_color_and_icon_even_while_stressed() {
        let mut st = two_ships();
        let mut card = crate::testships::test_card("Pilot", 3, &["Double Turret Arc"]);
        card.bar = Some(ron::from_str("[(kind:Slam,color:Red)]").unwrap());
        st.ships
            .get_mut(&1)
            .unwrap()
            .counters
            .insert(icewing_core::state::Counter::Hull, 3);
        st.ships.get_mut(&1).unwrap().card = Some(card);
        run(
            &mut st,
            Action::AddToken {
                ship: 1,
                token: Token::Stress,
            },
        );
        let items = bar_items(&st, 1, &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].item, Item::Act(ActionKind::Slam));
        assert_eq!(items[0].difficulty, Difficulty::Red);
        assert_eq!(item_sym(items[0].item), Sym::Slam);
    }

    #[test]
    fn mission_clicks_use_the_selected_marker_or_jettison() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let click = |scenario, text: String| {
            let frame = |events| {
                let mut action = None;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(160.);
                        let towing = (scenario == Scenario::Salvage).then_some(4);
                        action = mission_buttons(ui, 5, scenario, towing);
                    },
                );
                output.textures_delta.clear();
                (action, output.shapes)
            };
            let (_, shapes) = frame(vec![]);
            let pos = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {text} in {scenario:?}"));
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), event(true)]);
            frame(vec![event(false)]).0
        };
        for cache in 0..5 {
            assert_eq!(
                click(Scenario::Salvage, format!("#{cache}")),
                Some(Action::Tow { ship: 5, cache })
            );
            if cache < 3 {
                assert_eq!(
                    click(Scenario::Scramble, format!("#{cache}")),
                    Some(Action::Scramble {
                        ship: 5,
                        satellite: cache
                    })
                );
                assert_eq!(
                    click(Scenario::AncientKnowledge, format!("#{cache}")),
                    Some(Action::Transmit { ship: 5, cache })
                );
            }
        }
        assert_eq!(
            click(Scenario::Salvage, t::jettison(4)),
            Some(Action::Jettison { ship: 5 })
        );
    }

    #[test]
    fn test_ship_bar_has_everything() {
        let st = two_ships();
        let ship = &st.ships[&1];
        let groups = crate::ship_moves::move_groups(&crate::pack::Pack::default(), ship);
        let items = bar_items(&st, 1, &groups);
        for k in ALL_KINDS {
            assert!(items.iter().any(|b| b.item == Item::Act(k)), "{k:?}");
        }
        for set in [MoveSet::Decloak, MoveSet::EchoDecloak] {
            assert!(groups.iter().any(|g| g.set == set));
            assert!(!items.iter().any(|b| b.item == Item::Move(set)));
        }
        assert!(
            items
                .iter()
                .any(|b| b.item == Item::Move(MoveSet::BarrelRoll))
        );
    }

    #[test]
    fn bar_keeps_colors_and_linked_pairs() {
        let mut st = two_ships();
        let mut card = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
        card.bar = Some(
            ron::from_str(
                "[
            (kind:Standard(Reinforce),color:White),
            (kind:Standard(Reinforce),color:Red),
            (kind:Standard(Reinforce),color:Red),
            (kind:Standard(Reinforce),color:White),
            (kind:Standard(Reload),color:Red,linked:true),
            (kind:Standard(Reload),color:Purple)
        ]",
            )
            .unwrap(),
        );
        st.ships.get_mut(&1).unwrap().card = Some(card);
        let items = bar_items(&st, 1, &[]);
        assert_eq!(
            items
                .iter()
                .map(|b| (b.difficulty, b.linked))
                .collect::<Vec<_>>(),
            [
                (Difficulty::White, false),
                (Difficulty::Red, false),
                (Difficulty::White, false),
                (Difficulty::Red, true),
                (Difficulty::Purple, false)
            ]
        );
    }

    #[test]
    fn selected_color_reaches_the_move_but_manual_template_stays_free() {
        let m = ActionMove::BarrelRoll {
            direction: icewing_core::geometry::Direction::Right,
            length: 1,
            offset: RollOffset::Forward,
        };
        assert_eq!(
            move_command(1, m, Some(Difficulty::Purple)),
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Reposition(m),
                difficulty: Difficulty::Purple
            }
        );
        assert_eq!(
            move_command(1, m, None),
            Action::ExecuteActionMove {
                ship: 1,
                action_move: m
            }
        );
    }
}
