//! Pasek akcji statku w konsoli (krok UI.4; akcje z 12a, ruchy z akcji z `ship_moves`).
//!
//! W Actions widać tylko akcje, które można obecnie zadeklarować. Wpisy
//! łączone pojawiają się po pierwszej akcji. Koordynacja ma osobny
//! przycisk dla każdego koloru. Inne warianty mają wspólny symbol.
//! Cele akcji scenariusza poznajemy dopiero po zadeklarowaniu próby.
//!
//! Kierunek i wyrównanie ruchu wybiera gracz. Po wybraniu SLAM klika manewr na całej
//! tarczy, bez podglądu pozycji i bez podpowiedzi prędkości.

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};
use icewing_core::action::{Action, ActionError, ShipAction};
use icewing_core::geometry::{ActionMove, MoveKind, ObjectId, RollOffset};
use icewing_core::rules::mission::{self, Scenario};
use icewing_core::rules::{self, RuleError};
use icewing_core::squad::BarKind;
use icewing_core::squad::Difficulty;
use icewing_core::state::{ActionKind, GameState};

use super::console::{self, ConsoleState, Ctx, Detail, Pick, SectionCx};
use super::icons::Sym;
use super::theme;
use super::tutorial::{Target, mark};
use super::widgets::{self as w, Kind};
use crate::game::{Game, GameCmd};
use crate::move_preview::{AlignPreview, AlignedMove, preview_result};
use crate::ship_moves::{MoveGroup, MoveSet, move_groups};
use crate::text as t;
use crate::tokens_ui::{actions_for, reload_cards};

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
}

/// Karta zleca konkretny dopalacz, unik lub akcję z wyborem celu. Czytamy zapis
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
    let fixed = matches!(kinds.as_slice(), [ActionKind::Boost | ActionKind::Evade])
        || (!kinds.is_empty()
            && kinds
                .iter()
                .all(|k| matches!(k, ActionKind::Coordinate | ActionKind::Jam)));
    fixed.then_some((kinds, *color))
}

/// Zachowujemy wynik tylko dla jednego statku i wpisu w logu.
/// Zmiana kolejki, cofnięcie i wznowienie nie korzystają ze starej listy.
#[derive(Debug)]
pub(super) struct ActionMenu {
    key: (icewing_core::state::GameId, u64, ObjectId),
    items: Vec<BarItem>,
    groups: Vec<MoveGroup>,
    cards: Vec<(String, Action)>,
    scenario: bool,
    jettison: Option<u8>,
}

fn legal(state: &GameState, id: ObjectId, action: &Action) -> bool {
    state.ship(id).is_some_and(|s| {
        rules::validate_live(state, s.owner, action).is_ok()
            && rules::check(state, s.owner, action).is_ok()
    })
}

fn bar_items(state: &GameState, id: ObjectId, groups: &mut [MoveGroup]) -> Vec<BarItem> {
    let entries = rules::available_actions(state, id);
    let mut seen = Vec::new();
    for group in groups.iter_mut() {
        group.moves.retain(|(_, mv)| {
            if seen.contains(mv)
                || !BarKind::from_move(*mv)
                    .is_some_and(|kind| entries.iter().any(|e| e.kind == kind))
                || !rules::action_template_allowed(state, id, *mv)
            {
                return false;
            }
            seen.push(*mv);
            true
        });
    }
    let mut out = Vec::new();
    for entry in entries {
        let difficulty = entry.color;
        if matches!(entry.kind, BarKind::BarrelRoll | BarKind::Boost) {
            for group in groups.iter().filter(|g| {
                g.moves.first().is_some_and(|(_, mv)| {
                    BarKind::from_move(*mv) == Some(entry.kind)
                        && rules::action_template_for_color(state, id, *mv, difficulty)
                })
            }) {
                out.push(BarItem {
                    item: Item::Move(group.set),
                    difficulty,
                });
            }
        } else if let Some(kind) = entry.kind.action_kind() {
            out.push(BarItem {
                item: Item::Act(kind),
                difficulty,
            });
        }
    }
    out
}

fn menu(cx: &mut Ctx, id: ObjectId) -> std::sync::Arc<ActionMenu> {
    let state = cx.s.state();
    let key = (state.game_id, state.seq, id);
    if let Some(old) = &cx.cs.action_menu
        && old.key == key
    {
        return old.clone();
    }
    let ship = &state.ships[&id];
    let mut groups = move_groups(cx.pack, ship);
    let items = bar_items(state, id, &mut groups);
    let mut cards = Vec::new();
    for card in rules::ability::slots(ship) {
        let Some(p) = rules::ability::program(state, ship, card) else {
            continue;
        };
        for (i, a) in p.abilities.iter().enumerate() {
            let action = Action::UseCardAbility {
                ship: id,
                card,
                ability: i as u8,
            };
            if matches!(a.when, icewing_core::ability::When::Action(_))
                && a.mode == icewing_core::ability::Mode::May
                && legal(state, id, &action)
            {
                cards.push((a.label.clone(), action));
            }
        }
    }
    // Dobrowolny zrzut na koniec aktywacji nie jest próbą akcji Tow.
    let jettison = state.mission.towing(id).filter(|_| {
        action_step(state) == Some(id) && legal(state, id, &Action::Jettison { ship: id })
    });
    let result = std::sync::Arc::new(ActionMenu {
        key,
        items,
        groups,
        cards,
        scenario: mission::can_attempt_action(state, id),
        jettison,
    });
    cx.cs.action_menu = Some(result.clone());
    result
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

/// RR Coordinate. Po deklaracji gracz wybiera odbiorcę, a bez legalnego
/// celu wysyłamy od razu próbę, którą ponownie sprawdzi sekwencer.
pub fn arm_coordinate(
    s: &icewing_net::Session,
    cs: &mut ConsoleState,
    ship: ObjectId,
    difficulty: Difficulty,
) -> Result<Option<Action>, String> {
    let st = s.state();
    let attempt = Action::PerformAction {
        ship,
        action: ShipAction::CoordinateNoTarget,
        difficulty,
    };
    let policy = if s.is_live_game() {
        rules::validate_live(st, s.me(), &attempt)
    } else {
        Ok(())
    };
    match policy.and_then(|_| rules::check(st, s.me(), &attempt)) {
        Ok(()) => {
            cs.pick = None;
            Ok(Some(attempt))
        }
        Err(ActionError::CoordinateTargetRequired) => {
            cs.pick = Some(Pick::Action {
                ship,
                kind: ActionKind::Coordinate,
                difficulty,
            });
            Ok(None)
        }
        Err(e) => Err(t::rejected_action(st, &attempt, &e)),
    }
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
        Item::Act(ActionKind::Coordinate) => match arm_coordinate(s, cx.cs, ship, it.difficulty) {
            Ok(Some(a)) => cx.out.push(GameCmd::Propose(a)),
            Ok(None) => {}
            Err(message) => cx.toast(message),
        },
        Item::Act(ActionKind::RotateArc) => {
            if let Some(facing) = rules::TurretFacing::only_rotation(x) {
                if cx.propose(act(ShipAction::RotateArc(facing))) {
                    cx.cs.detail = None;
                }
            } else {
                toggle_detail(cx, ship, Detail::RotateArc(it.difficulty));
            }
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
    let previewing = rules::ability::pending_decloak(s.state()).is_none()
        && world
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
    let menu = menu(cx, id);
    // Ręczne ruchy z More i skryptów korzystają z pełnych grup szablonów.
    let manual = matches!(cx.cs.detail, Some((_, Detail::Move(_, None))))
        || cx.preview.0.is_some() && cx.cs.detail.is_none();
    if manual {
        if detail_ui(ui, cx, id, &move_groups(cx.pack, ship)) {
            return;
        }
    } else if detail_ui(ui, cx, id, &menu.groups) {
        return;
    }
    let skip = sc.own && rules::action_required(s.state()) == Some(id);
    if menu.items.is_empty()
        && menu.cards.is_empty()
        && !menu.scenario
        && menu.jettison.is_none()
        && !skip
    {
        if rules::coordinate_action(s.state()).is_some_and(|(_, target)| target == id) {
            ui.label(w::caption_text(ui, t::ACTIONS));
            w::muted(ui, "No coordinated action available.");
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(w::caption_text(ui, t::ACTIONS));
        if skip {
            let skip = w::button(Kind::Secondary, t::SKIP_ACTION);
            let response = if crate::mobile::touch_ui() {
                ui.add(skip.min_width(116.))
            } else {
                ui.add(skip.small())
            };
            mark(ui, Target::Skip, response.rect);
            if response.clicked() {
                cx.propose(Action::SkipAction { ship: id });
            }
        }
    });
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.sm, th.sp.xs + 2.0);
        clicked = action_buttons(ui, id, &menu.items, &menu.groups);
        for (label, action) in &menu.cards {
            if ui.add(w::button(Kind::Secondary, label).small()).clicked() {
                cx.propose(action.clone());
            }
        }
        if menu.scenario && scenario_button(ui) && s.pending_proposals() == 0 {
            match arm_scenario(s, cx.cs, id) {
                Ok(Some(failed)) => {
                    cx.propose(failed);
                }
                Ok(None) => {}
                Err(reason) => cx.toast(reason),
            }
        }
        if let Some(cache) = menu.jettison
            && ui
                .add(w::button(Kind::Secondary, &t::jettison(cache)).small())
                .clicked()
        {
            cx.propose(Action::Jettison { ship: id });
        }
    });
    if let Some(it) = clicked {
        click(cx, id, it, &menu.groups);
    }
}

fn action_buttons(
    ui: &mut Ui,
    id: ObjectId,
    items: &[BarItem],
    groups: &[MoveGroup],
) -> Option<BarItem> {
    let th = theme::of(ui);
    let side = if crate::mobile::touch_ui() {
        let gap = th.sp.sm;
        let count = items.len().max(1) as f32;
        ((ui.available_width() + gap) / count - gap)
            .floor()
            .clamp(42., 56.)
    } else {
        30.
    };
    let mut clicked = None;
    for (i, it) in items.iter().enumerate() {
        let sym = item_sym(it.item);
        // Tactical Officer dodaje białą koordynację obok czerwonej z paska statku.
        let same_button = |v: &BarItem| {
            item_sym(v.item) == sym && (sym != Sym::Coordinate || v.difficulty == it.difficulty)
        };
        if items[..i].iter().any(same_button) {
            continue;
        }
        let variants = || items.iter().filter(|v| same_button(v));
        let name = item_name(it.item, groups, it.difficulty);
        let response = w::token_button(
            Id::new(("ui2_bar", id, i)),
            sym,
            th.difficulty(it.difficulty),
            &name,
        )
        .side(side)
        .show(ui);
        if sym == Sym::Focus {
            mark(ui, Target::Focus, response.rect);
        }
        if variants().nth(1).is_some() {
            egui::Popup::menu(&response).show(|ui| {
                let mut options = |ui: &mut Ui| {
                    for v in variants() {
                        let name = item_name(v.item, groups, v.difficulty);
                        if ui.button(name).clicked() {
                            clicked = Some(*v);
                            ui.close();
                        }
                    }
                };
                if crate::mobile::touch_ui() {
                    ui.set_width((ui.ctx().content_rect().width() - 48.).clamp(128., 280.));
                    egui::ScrollArea::vertical()
                        .max_height((ui.ctx().content_rect().height() - 112.).max(80.))
                        .show(ui, options);
                } else {
                    options(ui);
                }
            });
        } else if response.clicked() {
            clicked = Some(*it);
        }
    }
    clicked
}

fn scenario_button(ui: &mut Ui) -> bool {
    ui.add(w::button(Kind::Secondary, "Scenario action").small())
        .on_hover_text("Commit to this action and check range 0–1. If there is no valid target, the action is spent.")
        .clicked()
}

/// Ten sam przebieg dla kliknięcia i skryptu. Bez celu wysyłamy od razu
/// próbę z numerem 0, gdyż rdzeń rozliczy ją jako nieudaną przy dowolnym
/// poprawnym numerze znacznika. Gdy cel istnieje, gracz musi go wskazać.
pub fn arm_scenario(
    s: &icewing_net::Session,
    cs: &mut ConsoleState,
    ship: ObjectId,
) -> Result<Option<Action>, String> {
    let st = s.state();
    if !mission::can_attempt_action(st, ship) || st.ships[&ship].owner != s.me() {
        return Err("No scenario action in this step".into());
    }
    if !(0..st.mission.satellites().len()).any(|i| st.mission.action_target(&st.ships[&ship], i)) {
        return Ok(Some(mission_action(st.mission.scenario, ship, 0).1));
    }
    cs.scenario = Some((st.game_id, st.round, ship));
    Ok(None)
}

fn mission_action(scenario: Scenario, ship: ObjectId, index: u8) -> (ActionKind, Action) {
    match scenario {
        Scenario::Scramble => (
            ActionKind::Scramble,
            Action::Scramble {
                ship,
                satellite: index,
            },
        ),
        Scenario::AncientKnowledge => (
            ActionKind::Transmit,
            Action::Transmit { ship, cache: index },
        ),
        Scenario::Salvage => (ActionKind::Tow, Action::Tow { ship, cache: index }),
        _ => unreachable!("checked by mission::can_attempt_action"),
    }
}

fn mission_buttons(
    ui: &mut Ui,
    scenario: Scenario,
    ship: ObjectId,
    targets: &[u8],
) -> Option<Action> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = theme::of(ui).sp.xs;
        for &index in targets {
            let (kind, a) = mission_action(scenario, ship, index);
            let label = format!("{} #{index}", t::action_kind(kind));
            if ui.add(w::button(Kind::Primary, &label)).clicked() {
                clicked = Some(a);
            }
        }
    });
    clicked
}

/// Wybór obowiązuje także po zmianie zaznaczenia i przy zwiniętej konsoli.
/// Zmiana kolejki, wznowienie innej partii lub cofnięcie manewru go unieważnia.
pub(super) fn scenario_choice(ctx: &egui::Context, cx: &mut Ctx) {
    let Some((game, round, ship)) = cx.cs.scenario else {
        return;
    };
    let st = cx.s.state();
    if st.game_id != game
        || st.round != round
        || !mission::can_attempt_action(st, ship)
        || st.ships[&ship].owner != cx.s.me()
    {
        cx.cs.scenario = None;
        return;
    }
    let m = &st.mission;
    let targets: Vec<_> = (0..m.satellites().len())
        .filter(|&i| m.action_target(&st.ships[&ship], i))
        .map(|i| i as u8)
        .collect();
    if targets.is_empty() {
        // Gdy żaden cel nie jest osiągalny, rdzeń rozlicza próbę jako
        // nieudaną przy dowolnym poprawnym numerze znacznika.
        let (_, failed) = mission_action(m.scenario, ship, 0);
        cx.propose(failed);
        cx.cs.scenario = None;
        return;
    }
    // Nie obsługujemy zamknięcia przez kliknięcie poza oknem ani Escape.
    let id = Id::new(("scenario_choice", ship));
    let touch = crate::mobile::touch_ui();
    let response = super::game_menu::modal(id, (!touch).then_some(72.)).show(ctx, |ui| {
        let th = theme::of(ui);
        let screen = ctx.content_rect();
        ui.set_width(if touch {
            (screen.width() - 48.).clamp(140., 320.)
        } else {
            320.
        });
        let contents = |ui: &mut Ui| {
            ui.label(RichText::new(t::ship_label(st, ship)).font(th.heading()));
            ui.label("Choose a scenario target at range 0–1");
            ui.add_space(th.sp.sm);
            mission_buttons(ui, m.scenario, ship, &targets)
        };
        if touch {
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 108.).max(80.))
                .show(ui, contents)
                .inner
        } else {
            contents(ui)
        }
    });
    if let Some(action) = response.inner
        && cx.propose(action)
    {
        cx.cs.scenario = None;
    }
}

/// Wiersz szczegółów pod paskiem (albo napis wyboru celu).
/// Nagłówek rozwiniętej akcji: symbol, nazwa i zamknięcie (gasi też podgląd i wybór celu).
fn detail_header(ui: &mut Ui, cx: &mut Ctx, sym: Sym, name: &str, color: Difficulty) {
    let th = theme::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.xs;
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        w::paint_sym(ui.painter(), r, sym, th.difficulty(color));
        let title = RichText::new(name)
            .font(th.body_strong())
            .color(th.col.text);
        if crate::mobile::touch_ui() {
            let width = (ui.available_width() - th.size.control_h - th.sp.xs).max(1.);
            ui.add_sized(
                vec2(width, th.size.control_h),
                egui::Label::new(title).wrap(),
            );
        } else {
            ui.label(title);
        }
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
                for &facing in rules::TurretFacing::for_ship(ship) {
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

pub(super) const ALIGNMENTS: [(RollOffset, w::Glyph, &str); 3] = [
    (RollOffset::Forward, w::Glyph::ChevronUp, t::ALIGN_FORWARD),
    (RollOffset::Center, w::Glyph::Dot, t::ALIGN_CENTER),
    (RollOffset::Backward, w::Glyph::ChevronDown, t::ALIGN_BACK),
];

/// Wiersz grupy ruchów: kierunki, a dla ruchu z wyrównaniem po wyborze kierunku podgląd,
/// `Forward / Center / Back`, `Execute` i `Cancel`. `label`: nazwa grupy przed przyciskami
/// (lista `All moves`).
pub fn group_row(ui: &mut Ui, cx: &mut Ctx, id: ObjectId, g: &MoveGroup, label: bool) {
    let s = cx.s;
    let st = s.state();
    if rules::ability::pending_decloak(st).is_some() {
        return;
    }
    let color = match cx.cs.detail {
        Some((ship, Detail::Move(set, d))) if !label && ship == id && set == g.set => d,
        _ => None,
    };
    let click = group_buttons(
        ui,
        st,
        id,
        cx.preview,
        &g.moves,
        label.then_some(g.label),
        t::CANCEL,
    );
    match click {
        Some(MoveClick::Align(aligned)) => {
            let command = move_command(id, aligned.with_offset(RollOffset::Center), color);
            if matches!(g.set, MoveSet::Decloak | MoveSet::EchoDecloak)
                && let Err(e) = rules::validate(st, s.me(), &command)
            {
                cx.toast(t::rejected_action(st, &command, &ActionError::Rule(e)));
            } else {
                cx.preview.0 = Some((id, aligned, RollOffset::Center));
            }
        }
        Some(MoveClick::Execute(mv)) if cx.propose(move_command(id, mv, color)) => {
            cx.preview.0 = None;
            cx.cs.detail = None;
        }
        _ => {}
    }
}

enum MoveClick {
    Align(AlignedMove),
    Execute(ActionMove),
}

/// Karta oczekuje indeksu opcji. Wyrównanie jest lokalne do kliknięcia
/// Execute, zaś ruch do przodu pozostaje bez podglądu.
pub(super) fn card_decloak(
    ui: &mut Ui,
    st: &GameState,
    id: ObjectId,
    preview: &mut AlignPreview,
    options: &[ActionMove],
) -> Option<u8> {
    let set = if rules::ability::bank_decloak(st, id) {
        MoveSet::EchoDecloak
    } else {
        MoveSet::Decloak
    };
    let moves = crate::ship_moves::set_moves(set);
    match group_buttons(ui, st, id, preview, &moves, None, t::BACK)? {
        MoveClick::Align(m) => {
            preview.0 = Some((id, m, RollOffset::Center));
            None
        }
        MoveClick::Execute(mv) => {
            let index = options.iter().position(|&m| m == mv)?;
            preview.0 = None;
            u8::try_from(index).ok()
        }
    }
}

fn group_buttons(
    ui: &mut Ui,
    st: &GameState,
    id: ObjectId,
    preview: &mut AlignPreview,
    moves: &[(String, ActionMove)],
    label: Option<&str>,
    cancel: &str,
) -> Option<MoveClick> {
    let th = theme::of(ui);
    let mut click = None;
    let active = preview.0.filter(|(ship, m, _)| {
        *ship == id
            && moves
                .iter()
                .any(|(_, mv)| AlignedMove::from_action(*mv).map(|(a, _)| a) == Some(*m))
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        if let Some(label) = label {
            ui.add_sized(
                vec2(96.0, th.size.control_h_small),
                egui::Label::new(
                    RichText::new(label)
                        .font(th.small_strong())
                        .color(th.col.text_muted),
                ),
            );
        }
        for (text, mv) in moves {
            match AlignedMove::from_action(*mv) {
                Some((aligned, _)) => {
                    let on = active.is_some_and(|(_, m, _)| m == aligned);
                    if ui
                        .add(w::button(Kind::Secondary, text).small().selected(on))
                        .clicked()
                    {
                        if on {
                            preview.0 = None;
                        } else {
                            click = Some(MoveClick::Align(aligned));
                        }
                    }
                }
                None => {
                    if ui.add(w::button(Kind::Secondary, text).small()).clicked() {
                        click = Some(MoveClick::Execute(*mv));
                    }
                }
            }
        }
    });
    let Some((_, aligned, offset)) = active else {
        return click;
    };
    // Wyrównanie glifami (nazwa w podpowiedzi), obok krótkie "Blocked" (pełny powód w
    // podpowiedzi), `Execute` i `Cancel` w osobnym wierszu: w wąskiej prawej kolumnie konsoli
    // (ok. 160 px) napisy `Forward Center Back` zawijały się i spychały `Cancel` i powód
    // blokady poza konsolę.
    let blocked = preview_result(st, id, aligned, offset)
        .filter(|r| r.kind == MoveKind::Blocked)
        .map(|r| t::align_blocked(st, &r.bumped));
    let touch = crate::mobile::touch_ui();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        for (o, glyph, text) in ALIGNMENTS {
            if ui
                .add(
                    w::button(Kind::Ghost, "")
                        .glyph(glyph)
                        .small()
                        .min_width(if touch { 44. } else { 0. })
                        .selected(offset == o),
                )
                .on_hover_text(text)
                .clicked()
            {
                preview.0 = Some((id, aligned, o));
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
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        if ui
            .add(w::button(Kind::Secondary, t::EXECUTE).small())
            .clicked()
        {
            click = Some(MoveClick::Execute(aligned.with_offset(offset)));
        }
        if ui.add(w::button(Kind::Ghost, cancel).small()).clicked() {
            preview.0 = None;
        }
    });
    click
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
                "Evade",
                Difficulty::White,
                vec![Item::Act(ActionKind::Evade)],
            ),
            (
                "Coordinate",
                Difficulty::White,
                vec![Item::Act(ActionKind::Coordinate)],
            ),
            (
                "Jam, Coordinate",
                Difficulty::Red,
                vec![Item::Act(ActionKind::Coordinate)],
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
            let mut groups = move_groups(&pack, &st.ships[&1]);
            let items = bar_items(&st, 1, &mut groups);
            assert_eq!(items.iter().map(|b| b.item).collect::<Vec<_>>(), expected);
            assert!(items.iter().all(|b| b.difficulty == color));
            assert!(fixed_grant(&st, 2).is_none());
            if kinds == "Boost" {
                let boost = groups.iter().find(|g| g.set == MoveSet::Boost).unwrap();
                assert_eq!(boost.moves, crate::ship_moves::boosts(1));
                assert_eq!(boost.moves.len(), 3);
            }
        }
    }

    #[test]
    fn card_decloak_aligns_only_sideways_and_executes_the_selected_option() {
        use icewing_core::action::AbilityInput;
        use icewing_core::signal::CardSlot;
        use icewing_core::state::Counter;

        for (set, extra, count) in [
            (MoveSet::Decloak, "", 7),
            (
                MoveSet::EchoDecloak,
                "Timed(hook:BankDecloak,value:1,who:This,until:EndOfPhase),",
                14,
            ),
        ] {
            let mut st = two_ships();
            st.phase = Phase::System;
            let mut card = crate::testships::test_card("Phantom", 3, &["Front Arc"]);
            card.ship_program = ron::from_str(&format!(
                r#"(abilities:[(label:"Decloak",when:Phase(System,During),
                    steps:[{extra}Reposition(Cloak)])])"#
            ))
            .unwrap();
            let s = st.ships.get_mut(&1).unwrap();
            s.counters.insert(Counter::Hull, 3);
            s.card = Some(card);
            run(
                &mut st,
                Action::AddToken {
                    ship: 1,
                    token: Token::Cloak,
                },
            );
            let pack = crate::pack::Pack::default();
            let buttons =
                crate::abilities_ui::dock_buttons(&st, &pack, &st.ships[&1], CardSlot::Pilot);
            let action = crate::abilities_ui::use_action(1, CardSlot::Pilot, &buttons[0]);
            run(&mut st, action);
            let options = rules::ability::decloak_options(&st).unwrap();
            assert_eq!(options.len(), count);

            let ctx = egui::Context::default();
            theme::apply(&ctx, true, None);
            let frame = |preview: &mut AlignPreview, events| {
                let mut answer = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(250.);
                        answer = card_decloak(ui, &st, 1, preview, &options);
                    },
                );
                out.textures_delta.clear();
                (answer, out.shapes)
            };
            let click = |preview: &mut AlignPreview, label: &str| {
                let pos = frame(preview, vec![])
                    .1
                    .into_iter()
                    .find_map(|s| match s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing button {label}"));
                let event = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(preview, vec![egui::Event::PointerMoved(pos), event(true)]);
                frame(preview, vec![event(false)]).0
            };
            let mut preview = AlignPreview::default();
            let mut seen = Vec::new();
            for (name, mv) in crate::ship_moves::set_moves(set) {
                let Some((aligned, _)) = AlignedMove::from_action(mv) else {
                    let index = click(&mut preview, &name).unwrap();
                    assert_eq!(options[usize::from(index)], mv);
                    assert_eq!(preview.0, None);
                    seen.push(index);
                    continue;
                };
                assert_eq!(click(&mut preview, &name), None);
                assert_eq!(preview.0, Some((1, aligned, RollOffset::Center)));
                assert_eq!(click(&mut preview, t::BACK), None);
                assert_eq!(preview.0, None);
                for (offset, ..) in ALIGNMENTS {
                    assert_eq!(click(&mut preview, &name), None);
                    preview.0 = Some((1, aligned, offset));
                    let pose = preview_result(&st, 1, aligned, offset).unwrap().pose;
                    let index = click(&mut preview, t::EXECUTE).unwrap();
                    assert_eq!(preview.0, None);
                    assert_eq!(options[usize::from(index)], aligned.with_offset(offset));
                    let mut after = st.clone();
                    run(
                        &mut after,
                        Action::AbilityInput {
                            input: AbilityInput::Option(index),
                        },
                    );
                    assert_eq!(after.ships[&1].pose, pose);
                    assert_eq!(rules::ability::pending_decloak(&after), None);
                    seen.push(index);
                }
            }
            seen.sort_unstable();
            assert_eq!(seen, (0..count as u8).collect::<Vec<_>>());
        }
    }

    fn opened_bar(bar: &str) -> GameState {
        let mut st = two_ships();
        commit(&mut st, 1);
        run(&mut st, reveal(1));
        run(&mut st, exec(1));
        let mut card = crate::testships::test_card("Pilot", 3, &["Single Turret Arc"]);
        card.bar = Some(ron::from_str(bar).unwrap());
        card.dial.push(icewing_core::squad::DialManeuver {
            maneuver: Maneuver::straight(2),
            difficulty: Difficulty::White,
        });
        let s = st.ships.get_mut(&1).unwrap();
        s.counters.insert(icewing_core::state::Counter::Hull, 3);
        s.card = Some(card);
        st
    }

    fn active_items(st: &GameState) -> Vec<BarItem> {
        let mut groups = move_groups(&crate::pack::Pack::default(), &st.ships[&1]);
        bar_items(st, 1, &mut groups)
    }

    #[test]
    fn both_coordinate_colors_are_visible_and_clicked_directly() {
        let st = opened_bar(
            "[(kind:Standard(Coordinate),color:Red),
              (kind:Standard(Coordinate),color:White),
              (kind:Standard(Coordinate),color:White)]",
        );
        let items = active_items(&st);
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let frame = |events| {
            let mut clicked = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        clicked = action_buttons(ui, 1, &items, &[]);
                    });
                },
            );
            output.textures_delta.clear();
            (clicked, output.shapes)
        };
        let (_, shapes) = frame(vec![]);
        let icons: Vec<_> = shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == Sym::Coordinate.glyph().1 => {
                    Some((t.pos + t.galley.size() * 0.5, t.fallback_color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(icons.len(), 2);
        for ((pos, color), difficulty) in
            icons.into_iter().zip([Difficulty::Red, Difficulty::White])
        {
            assert_eq!(color, theme::get().difficulty(difficulty));
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), event(true)]);
            assert_eq!(
                frame(vec![event(false)]).0,
                Some(BarItem {
                    item: Item::Act(ActionKind::Coordinate),
                    difficulty
                })
            );
        }
    }

    #[test]
    fn coordinate_target_pick_expires_with_its_color() {
        use Difficulty::{Red, White};
        let mut st = opened_bar(
            "[(kind:Standard(Coordinate),color:Red),(kind:Standard(Coordinate),color:White)]",
        );
        let check = |st: &GameState, colors: &[Difficulty]| {
            let items = active_items(st);
            for difficulty in [Red, White] {
                let pick = Pick::Action {
                    ship: 1,
                    kind: ActionKind::Coordinate,
                    difficulty,
                };
                let available = colors.contains(&difficulty);
                assert_eq!(
                    crate::measure::pick_window(st, PlayerId::Host, pick),
                    available
                );
                assert_eq!(
                    items.contains(&BarItem {
                        item: Item::Act(ActionKind::Coordinate),
                        difficulty,
                    }),
                    available
                );
            }
        };
        check(&st, &[Red, White]);
        run(
            &mut st,
            Action::AddToken {
                ship: 1,
                token: Token::Stress,
            },
        );
        check(&st, &[]);
        st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().program =
            ron::from_str("(passives:[(hook:WhiteWhileStressed)])").unwrap();
        check(&st, &[White]);
        run(&mut st, Action::Undo);
        check(&st, &[Red, White]);
        st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().program =
            ron::from_str("(passives:[(hook:ActionColorFrom(Coordinate,Red,White))])").unwrap();
        check(&st, &[White]);
    }

    #[test]
    fn coordinate_failure_and_cost_fit_the_two_line_toast_at_720p() {
        use crate::ui2::layout::{LayoutFlags, compute};
        let flags = LayoutFlags {
            dock: true,
            console: true,
            ..Default::default()
        };
        let width = compute(vec2(1280., 720.), flags).toasts.width();
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let th = theme::of(ui);
            let text_w = width - 2. * th.sp.md - 4.;
            for (color, cost) in [
                (Difficulty::Red, "+1 stress"),
                (Difficulty::Purple, "-1 Force"),
            ] {
                let text = t::coordinate_failed(color);
                assert!(text.contains(cost));
                let galley =
                    ui.painter()
                        .layout(text.into(), th.body_strong(), th.col.text, text_w);
                assert!(galley.rows.len() <= 2, "{text}");
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn front_rear_turret_rotates_directly_in_both_directions_including_a_red_link() {
        use rules::TurretFacing::{self, Front, Rear};

        for (start, end, linked) in [(Front, Rear, false), (Rear, Front, true)] {
            let mut st = opened_bar(if linked {
                "[(kind:Standard(Focus),color:White),(kind:RotateArc,color:Red,linked:true)]"
            } else {
                "[(kind:RotateArc,color:White)]"
            });
            let ship = st.ships.get_mut(&1).unwrap();
            assert_eq!(TurretFacing::only_rotation(ship), None);
            assert_eq!(TurretFacing::for_ship(ship), &TurretFacing::ALL);
            ship.card.as_mut().unwrap().turret_front_rear = true;
            ship.turret = start;
            if linked {
                run(
                    &mut st,
                    Action::PerformAction {
                        ship: 1,
                        action: ShipAction::Focus,
                        difficulty: Difficulty::White,
                    },
                );
            }
            let items = active_items(&st);
            let [item] = items.as_slice() else {
                panic!("expected only Rotate Arc, got {items:?}");
            };
            assert_eq!(item.item, Item::Act(ActionKind::RotateArc));
            let facing = TurretFacing::only_rotation(&st.ships[&1]).unwrap();
            assert_eq!(facing, end);
            let turn = Action::PerformAction {
                ship: 1,
                action: ShipAction::RotateArc(facing),
                difficulty: item.difficulty,
            };
            rules::validate_live(&st, PlayerId::Host, &turn).unwrap();
            run(&mut st, turn);
            assert_eq!(st.ships[&1].turret, end);
            assert_eq!(st.ships[&1].token_count(Token::Stress), u16::from(linked));
            run(&mut st, Action::Undo);
            assert_eq!(st.ships[&1].turret, start);
            assert_eq!(st.ships[&1].token_count(Token::Stress), 0);
        }
    }

    #[test]
    fn rotate_arc_follows_focus_only_and_keeps_link_color() {
        let mut st = opened_bar(
            "[(kind:Standard(Focus),color:White),(kind:RotateArc,color:Red,linked:true)]",
        );
        assert_eq!(
            active_items(&st),
            [BarItem {
                item: Item::Act(ActionKind::Focus),
                difficulty: Difficulty::White
            }]
        );
        run(
            &mut st,
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::White,
            },
        );
        assert_eq!(
            active_items(&st),
            [BarItem {
                item: Item::Act(ActionKind::RotateArc),
                difficulty: Difficulty::Red
            }]
        );
    }

    #[test]
    fn stressed_ship_has_no_slam_icon() {
        let mut st = opened_bar("[(kind:Slam,color:Red)]");
        assert_eq!(
            active_items(&st),
            [BarItem {
                item: Item::Act(ActionKind::Slam),
                difficulty: Difficulty::Red
            }]
        );
        run(
            &mut st,
            Action::AddToken {
                ship: 1,
                token: Token::Stress,
            },
        );
        assert!(active_items(&st).is_empty());
    }

    #[test]
    fn scenario_button_hides_targets_until_the_declaration() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(160.);
            assert!(!scenario_button(ui));
        });
        output.textures_delta.clear();
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Scenario action"]);
    }

    #[test]
    fn mission_clicks_use_only_the_selected_marker() {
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
                        let targets = if scenario == Scenario::Salvage {
                            &[0, 1, 2, 3, 4][..]
                        } else {
                            &[0, 1, 2][..]
                        };
                        action = mission_buttons(ui, scenario, 5, targets);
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
                click(Scenario::Salvage, format!("Tow #{cache}")),
                Some(Action::Tow { ship: 5, cache })
            );
            if cache < 3 {
                assert_eq!(
                    click(Scenario::Scramble, format!("Scramble #{cache}")),
                    Some(Action::Scramble {
                        ship: 5,
                        satellite: cache
                    })
                );
                assert_eq!(
                    click(Scenario::AncientKnowledge, format!("Transmit #{cache}")),
                    Some(Action::Transmit { ship: 5, cache })
                );
            }
        }
    }

    #[test]
    fn one_barrel_roll_then_only_red_focus_and_undo_restores_both_choices() {
        let mut st = opened_bar(
            "[
            (kind:BarrelRoll,color:White),
            (kind:Standard(Evade),color:White),
            (kind:BarrelRoll,color:White),
            (kind:Standard(Focus),color:Red,linked:true)
        ]",
        );
        let initial = active_items(&st);
        assert_eq!(
            initial,
            [
                BarItem {
                    item: Item::Move(MoveSet::BarrelRoll),
                    difficulty: Difficulty::White
                },
                BarItem {
                    item: Item::Act(ActionKind::Evade),
                    difficulty: Difficulty::White
                }
            ]
        );
        run(
            &mut st,
            move_command(
                1,
                ActionMove::BarrelRoll {
                    direction: icewing_core::geometry::Direction::Left,
                    length: 1,
                    offset: RollOffset::Center,
                },
                Some(Difficulty::White),
            ),
        );
        let linked = active_items(&st);
        assert_eq!(
            linked,
            [BarItem {
                item: Item::Act(ActionKind::Focus),
                difficulty: Difficulty::Red
            }]
        );
        run(
            &mut st,
            Action::PerformAction {
                ship: 1,
                action: ShipAction::Focus,
                difficulty: Difficulty::Red,
            },
        );
        assert!(active_items(&st).is_empty());
        assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
        run(&mut st, Action::Undo);
        assert_eq!(active_items(&st), linked);
        run(&mut st, Action::Undo);
        assert_eq!(active_items(&st), initial);
    }

    #[test]
    fn card_with_microthrusters_shows_only_curved_roll() {
        let mut st = opened_bar("[(kind:BarrelRoll,color:White)]");
        st.ships
            .get_mut(&1)
            .unwrap()
            .card
            .as_mut()
            .unwrap()
            .ship_program = ron::from_str("(passives:[(hook:BankBarrelRoll)])").unwrap();
        assert_eq!(
            active_items(&st),
            [BarItem {
                item: Item::Move(MoveSet::ViperRoll),
                difficulty: Difficulty::White
            }]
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
