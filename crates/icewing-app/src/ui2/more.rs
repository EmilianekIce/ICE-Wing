//! Zakładki `Attack` i `More` konsoli statku (krok UI.4).
//!
//! `Attack`: przyciski `Attack` (potem klik w cel na stole, klawisz `A`) i `Pass` tylko
//! w kolejce walki tego statku; poza nią lista broni do odczytu. Walka zastępuje konsolę jako
//! `Takeover`. `More` (D2: rzeczy rzadkie, zawsze dostępne): `Other maneuver` (manewry
//! zamienne z kart i manewr spoza tarczy w wybranym kolorze), `All moves`, `All actions`
//! i `Point at this ship`. Sekcje rozwija tylko gracz (albo krok skryptu `ExpandMenu`).

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};
use icewing_core::action::{Action, ActionError};
use icewing_core::geometry::{ObjectId, allows_partial};
use icewing_core::rules::{self, Weapon};
use icewing_core::squad::Difficulty;
use icewing_core::state::Phase;

use super::action_bar::{self, BarItem, Item};
use super::console::{self, Ctx, Pick, SectionCx};
use super::theme;
use super::widgets::{self as w, Kind};
use crate::abilities_ui;
use crate::game::GameCmd;
use crate::ship_moves::{dial_entries, move_groups};
use crate::text as t;
use crate::tokens_ui::ALL_KINDS;

// --- Attack -----------------------------------------------------------------------------------

/// Kolejka walki tego statku: własny, faza walki, na kolejce, jeszcze bez ataku i pasu.
fn engagement_step(cx: &Ctx, id: ObjectId) -> bool {
    let st = cx.s.state();
    st.phase == Phase::Engagement
        && st
            .ship(id)
            .is_some_and(|s| s.owner == cx.s.me() && !s.engaged)
        && rules::is_current(st, id)
}

/// `Attack` (przycisk albo `A`): uzbraja wybór celu na stole; drugi raz rozbraja. Gdy zasady
/// przebiegu nie pozwalają (faza, kolejka, rozbrojenie), toast.
pub fn arm_weapon(cx: &mut Ctx, pick: Pick) {
    let id = pick.ship();
    if cx.cs.pick == Some(pick) {
        cx.cs.pick = None;
        return;
    }
    let s = cx.s;
    let st = s.state();
    if st.ship(id).is_none_or(|x| x.owner != s.me()) {
        return;
    }
    let probe = Action::Engage {
        ship: id,
        target: id,
        weapon: match pick {
            Pick::CardAttack { card, .. } => Weapon::Card { card },
            _ => Weapon::default(),
        },
    };
    if s.is_live_game()
        && let Err(e) = rules::validate_live(st, s.me(), &probe)
    {
        cx.toast(t::rejected_action(st, &probe, &e));
        return;
    }
    match rules::validate(st, s.me(), &probe) {
        Ok(()) => cx.cs.pick = Some(pick),
        Err(e) => cx.toast(t::rejected_action(st, &probe, &ActionError::Rule(e))),
    }
}

pub fn attack_section(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| attack_ui(ui, cx, sc));
}

fn attack_ui(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    let s = cx.s;
    let st = s.state();
    let Some(ship) = st.ship(id) else {
        return;
    };
    let mut weapons = rules::weapons(ship);
    weapons.retain(|(weapon, _)| matches!(weapon, Weapon::Primary { .. }));
    let bonus = rules::ability::attack_grant(st, id).is_some();
    let step = bonus || engagement_step(cx, id);
    ui.spacing_mut().item_spacing.y = th.sp.sm;
    if step {
        let armed = cx.cs.pick == Some(Pick::Attack(id));
        let kind = if super::dice::required_roll(st).is_some() {
            Kind::Secondary
        } else {
            Kind::Primary
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.sm;
            if ui
                .add(w::button(kind, t::ATTACK).key("A").selected(armed))
                .clicked()
            {
                arm_weapon(cx, Pick::Attack(id));
            }
            if !bonus
                && ui.add(w::button(Kind::Secondary, t::PASS)).clicked()
                && cx.propose(Action::Pass { ship: id })
            {
                cx.cs.pick = None;
            }
        });
        if armed {
            ui.label(
                RichText::new(t::ATTACK_PICK)
                    .font(th.small())
                    .color(th.col.accent),
            );
        }
    }
    if weapons.is_empty() {
        return;
    }
    ui.label(w::caption_text(ui, t::WEAPONS));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        if step && weapons.len() > 1 {
            if ui
                .add(
                    w::button(Kind::Secondary, t::WEAPON_AUTO)
                        .small()
                        .selected(cx.cs.weapon.is_none()),
                )
                .on_hover_text(t::WEAPON_AUTO_HINT)
                .clicked()
            {
                cx.cs.weapon = None;
                if matches!(cx.cs.pick, Some(Pick::CardAttack { .. })) {
                    cx.cs.pick = Some(Pick::Attack(id));
                }
            }
            for (wp, _) in &weapons {
                let label = t::weapon_label(st, id, *wp);
                if ui
                    .add(
                        w::button(Kind::Secondary, &label)
                            .small()
                            .selected(cx.cs.weapon == Some(*wp)),
                    )
                    .clicked()
                {
                    cx.cs.weapon = Some(*wp);
                    if matches!(cx.cs.pick, Some(Pick::CardAttack { .. })) {
                        cx.cs.pick = Some(Pick::Attack(id));
                    }
                }
            }
        } else {
            for (wp, _) in &weapons {
                w::chip(ui, &t::weapon_label(st, id, *wp), None);
            }
        }
    });
}

// --- More -------------------------------------------------------------------------------------

fn sec_id(name: &str, ship: ObjectId) -> Id {
    Id::new(("ui2_more", name, ship))
}

/// Krok `ExpandMenu`: stan rozwinięcia sekcji `All moves` i `Other maneuver`.
fn apply_request(ctx: &egui::Context, ship: ObjectId, all_moves: bool, other: bool) {
    for (name, open) in [("all_moves", all_moves), ("other", other)] {
        let mut s = egui::collapsing_header::CollapsingState::load_with_default_open(
            ctx,
            sec_id(name, ship),
            false,
        );
        s.set_open(open);
        s.store(ctx);
    }
}

pub fn more_section(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| more_ui(ui, cx, sc));
}

fn more_ui(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    if let Some((all_moves, other)) = cx.cs.more_request.take() {
        apply_request(ui.ctx(), id, all_moves, other);
    }
    let h = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt(("ui2_more_scroll", id))
        .max_height(h)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = th.sp.xs;
            if sc.own && !cx.s.is_live_game() {
                w::section(ui, sec_id("manual", id), t::MANUAL_TOOLS, false, |ui| {
                    let key = ui.id().with(("damage", id));
                    let (mut hits, mut crits) =
                        ui.data(|d| d.get_temp::<(u8, u8)>(key)).unwrap_or_default();
                    let max = icewing_core::action::MAX_DICE;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(t::HITS);
                        ui.add(egui::DragValue::new(&mut hits).range(0..=max - crits));
                        ui.label(t::CRITS);
                        ui.add(egui::DragValue::new(&mut crits).range(0..=max - hits));
                        if ui
                            .add(w::button(Kind::Secondary, t::APPLY_DAMAGE).small())
                            .clicked()
                        {
                            let spec = icewing_core::state::RollSpec::Damage {
                                ship: id,
                                hits,
                                crits,
                            };
                            if cx.allowed(&Action::RollCommit {
                                spec: spec.clone(),
                                commit: [0; 32],
                            }) {
                                cx.out.push(GameCmd::Roll(vec![spec]));
                                hits = 0;
                                crits = 0;
                            }
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(key, (hits, crits)));
                });
                w::section(ui, sec_id("other", id), t::OTHER_MANEUVER, false, |ui| {
                    other_maneuver(ui, cx, id);
                });
                w::section(ui, sec_id("all_moves", id), t::ALL_MOVES, false, |ui| {
                    all_moves(ui, cx, id);
                });
                w::section(ui, sec_id("all_actions", id), t::ALL_ACTIONS, false, |ui| {
                    all_actions(ui, cx, id);
                });
            } else if sc.own && action_bar::fixed_grant(cx.s.state(), id).is_none() {
                let st = cx.s.state();
                if st.phase == Phase::System {
                    w::section(ui, sec_id("all_moves", id), "Decloak", false, |ui| {
                        for g in move_groups(cx.pack, &st.ships[&id]) {
                            use crate::ship_moves::MoveSet;
                            if matches!(g.set, MoveSet::Decloak | MoveSet::EchoDecloak) {
                                action_bar::group_row(ui, cx, id, &g, true);
                            }
                        }
                    });
                }
                // Karty mogą przyznawać działania spoza wydrukowanego paska.
                // Pokazujemy cały zestaw, bez sugerowania odpowiedzi.
                if matches!(st.abilities.runs.last().and_then(|f| f.wait.as_ref()),
                    Some((_, rules::ability::Wait::Action { ship, .. })) if *ship == id)
                {
                    w::section(ui, sec_id("all_actions", id), t::ALL_ACTIONS, false, |ui| {
                        all_actions(ui, cx, id);
                    });
                    w::section(ui, sec_id("all_moves", id), t::ALL_MOVES, false, |ui| {
                        all_moves(ui, cx, id);
                    });
                }
            }
            ui.add_space(th.sp.xs);
            if ui
                .add(w::button(Kind::Secondary, t::POINT_SHIP).small())
                .on_hover_text(t::POINT_SHIP_HINT)
                .clicked()
            {
                cx.out
                    .push(GameCmd::Signal(icewing_core::signal::Signal::Ship {
                        ship: id,
                    }));
            }
        });
}

/// Manewry zamienne z kart (dla manewru odsłoniętego, przed wykonaniem) i manewr spoza tarczy
/// w wybranym kolorze (`ExecuteManeuverAs`). Bez podglądu.
fn other_maneuver(ui: &mut Ui, cx: &mut Ctx, id: ObjectId) {
    let th = theme::of(ui);
    let s = cx.s;
    let st = s.state();
    let Some(ship) = st.ship(id) else {
        return;
    };
    w::muted(ui, t::OTHER_MANEUVER_HINT);
    let entries = dial_entries(st, id);
    if let Some(d) = st.dials.get(&id)
        && !d.executed
        && let Some(m) = d.revealed
    {
        let color = entries
            .as_deref()
            .and_then(|e| e.iter().find(|(x, _)| *x == m).map(|(_, c)| *c))
            .unwrap_or(Difficulty::White);
        let list = abilities_ui::maneuver_choices(cx.pack, ship, &m, color);
        if !list.is_empty() {
            ui.label(RichText::new(t::instead_of(&m)).font(th.small()))
                .on_hover_text(t::INSTEAD_OF_HINT);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
                for c in &list {
                    let a = Action::ExecuteManeuverAs {
                        ship: id,
                        maneuver: c.maneuver.maneuver,
                        difficulty: c.maneuver.difficulty,
                        keep_red: c.keep_red,
                    };
                    let block = allows_partial(c.maneuver.maneuver, ship.size)
                        .err()
                        .map(|e| t::blocked_reason(st, &ActionError::Move(e)));
                    if abilities_ui::choice_button(ui, c, block.as_deref()) {
                        cx.propose(a);
                    }
                }
            });
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
        w::muted(ui, t::COLOR);
        let sel = |cx: &Ctx, c: Option<Difficulty>| cx.cs.other_color == c;
        if ui
            .add(
                w::button(Kind::Ghost, t::COLOR_DIAL)
                    .small()
                    .selected(sel(cx, None)),
            )
            .clicked()
        {
            cx.cs.other_color = None;
        }
        for d in [
            Difficulty::Blue,
            Difficulty::White,
            Difficulty::Red,
            Difficulty::Purple,
        ] {
            if ui
                .add(
                    w::button(Kind::Ghost, t::difficulty_name(d))
                        .small()
                        .selected(sel(cx, Some(d))),
                )
                .clicked()
            {
                cx.cs.other_color = Some(d);
            }
        }
    });
    let Some(e) = entries else {
        w::muted(ui, t::NO_DIAL_DATA);
        return;
    };
    if let Some((m, d)) = super::dial::grid(ui, Id::new(("ui2_other", id)), &e, None, true, 200.0) {
        cx.propose(Action::ExecuteManeuverAs {
            ship: id,
            maneuver: m,
            difficulty: cx.cs.other_color.unwrap_or(d),
            keep_red: false,
        });
    }
}

/// Wszystkie ruchy z akcji dla tej bazy (także spoza paska akcji: karty mogą je dawać).
fn all_moves(ui: &mut Ui, cx: &mut Ctx, id: ObjectId) {
    let s = cx.s;
    let Some(ship) = s.state().ship(id) else {
        return;
    };
    w::muted(ui, t::ALL_MOVES_HINT);
    for g in move_groups(cx.pack, ship) {
        action_bar::group_row(ui, cx, id, &g, true);
    }
}

/// Wszystkie akcje (białe): dla zdolności kart, które dają akcję spoza paska.
fn all_actions(ui: &mut Ui, cx: &mut Ctx, id: ObjectId) {
    let th = theme::of(ui);
    let s = cx.s;
    let Some(ship) = s.state().ship(id) else {
        return;
    };
    w::muted(ui, t::ALL_ACTIONS_HINT);
    let groups = move_groups(cx.pack, ship);
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.sm, th.sp.sm);
        for k in ALL_KINDS {
            let it = BarItem {
                item: Item::Act(k),
                difficulty: Difficulty::White,
                linked: false,
            };
            let name = t::capitalize(t::action_kind(k));
            if w::token_button(
                Id::new(("ui2_all_actions", id, format!("{k:?}"))),
                action_bar::item_sym(it.item),
                th.difficulty(Difficulty::White),
                &name,
            )
            .side(28.0)
            .show(ui)
            .clicked()
            {
                clicked = Some(it);
            }
        }
    });
    if let Some(it) = clicked {
        action_bar::click(cx, id, it, &groups);
    }
    action_bar::detail_ui(ui, cx, id, &groups);
}
