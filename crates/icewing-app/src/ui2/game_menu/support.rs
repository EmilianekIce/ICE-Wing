//! Both players edit the same roster, in the same order. Copying a proposal
//! is an edit. It never gives consent on behalf of either player.
use super::{Game, GameCmd, GameInbox, Kind, button, modal, raise, t, theme, w};
use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{self, Id, RichText, Ui},
};
use icewing_core::{GameState, PlayerId, signal::CardSlot};
use icewing_net::{SupportMay, SupportMode, SupportPlan, support_choices};

fn summary(plan: &SupportPlan) -> String {
    let mut label = match &plan.mode {
        SupportMode::None => String::from("None"),
        SupportMode::May(selected) => format!("May · {} selected", selected.len()),
        SupportMode::Queue(limit) => format!("Queue · {limit}"),
    };
    if plan.skip_empty {
        label.push_str(" + skip");
    }
    label
}

fn differences(plan: &SupportPlan, other: &SupportPlan) -> Option<String> {
    if plan == other {
        return None;
    }
    if plan.skip_empty != other.skip_empty {
        return Some("Match the skip setting.".into());
    }
    Some(match (&plan.mode, &other.mode) {
        (SupportMode::Queue(_), SupportMode::Queue(n)) => {
            format!("Match the queue limit. Your opponent chose {n}.")
        }
        (SupportMode::May(a), SupportMode::May(b)) => {
            let count =
                a.len() + b.len() - 2 * a.iter().filter(|c| b.binary_search(c).is_ok()).count();
            format!("Match the highlighted May choices ({count} different).")
        }
        _ => format!(
            "Choose the same mode. Your opponent chose {}.",
            summary(other)
        ),
    })
}

fn pilot_button(ui: &mut Ui, st: &GameState, id: u32) {
    let key = Id::new(("support_pilot", st.game_id));
    let active = ui.data(|d| d.get_temp::<u32>(key)) == Some(id);
    if ui.selectable_label(active, t::ship_label(st, id)).clicked() {
        ui.data_mut(|d| {
            if active {
                d.remove::<u32>(key);
            } else {
                d.insert_temp(key, id);
            }
        });
    }
}
fn previews(ui: &mut Ui, st: &GameState, me: PlayerId) {
    for owner in [me, me.opponent()] {
        ui.strong(if owner == me {
            "Your squad"
        } else {
            "Opponent's squad"
        });
        ui.horizontal_wrapped(|ui| {
            for (&id, ship) in &st.ships {
                if ship.owner == owner && ship.card.is_some() {
                    ui.push_id(id, |ui| pilot_button(ui, st, id));
                }
            }
        });
    }
}
pub(super) fn review(ui: &mut Ui, game: &Game) {
    let Some(s) = &game.session else { return };
    let Some(plan) = &game.triggers.plan else {
        return;
    };
    let SupportMode::May(selected) = &plan.mode else {
        return;
    };
    ui.collapsing("May / Card support", |ui| {
        w::muted(ui, "Edit in Manual > Card support.");
        let mut list = selected.clone();
        roster(
            ui,
            s.state(),
            s.me(),
            s.support_required(),
            &mut list,
            None,
            true,
        );
    });
}

fn roster(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    online: bool,
    selected: &mut Vec<SupportMay>,
    peer: Option<&[SupportMay]>,
    review: bool,
) {
    let th = theme::of(ui);
    let mut choices = support_choices(st);
    if !online {
        choices.retain(|c| st.unit_owner(c.src.ship) == Some(me));
    }
    if choices.is_empty() {
        w::muted(ui, "No optional card triggers in this squad.");
        return;
    }
    for player in [PlayerId::Host, PlayerId::Guest] {
        if !online && player != me {
            continue;
        }
        let squad = choices
            .iter()
            .copied()
            .filter(|c| st.unit_owner(c.src.ship) == Some(player));
        ui.add_space(th.sp.xs);
        ui.horizontal_wrapped(|ui| {
            let who = if player == me {
                "Your squad"
            } else {
                "Opponent’s squad"
            };
            ui.strong(who);
            if squad.clone().next().is_none() {
                w::muted(ui, "No May triggers");
                return;
            }
            if review {
                return;
            }
            if ui.add(button(Kind::Secondary, "All").small()).clicked() {
                selected.extend(squad.clone());
                selected.sort_unstable();
                selected.dedup();
            }
            if ui.add(button(Kind::Ghost, "Clear").small()).clicked() {
                selected.retain(|c| st.unit_owner(c.src.ship) != Some(player));
            }
        });
        let mut last = None;
        for choice in squad {
            let src = choice.src;
            let Some(spec) = choice.spec(st) else {
                continue;
            };
            if last != Some(src.ship) {
                if review {
                    ui.strong(t::ship_label(st, src.ship));
                } else {
                    pilot_button(ui, st, src.ship);
                }
                last = Some(src.ship);
            }
            let double = matches!(src.card, CardSlot::Upgrade(i) if st.ship(src.ship)
                .and_then(|s| s.card.as_ref())
                .and_then(|c| c.upgrades.get(usize::from(i))).is_some_and(|u| u.dual));
            let side = if choice.side_b {
                " (B)"
            } else if double {
                " (A)"
            } else {
                ""
            };
            let card = if src.card == CardSlot::Pilot {
                "Pilot".into()
            } else {
                t::card_name(st, src.ship, src.card)
            };
            let index = selected.binary_search(&choice);
            let mut on = index.is_ok();
            let different = peer.is_some_and(|other| other.binary_search(&choice).is_ok() != on);
            let detail = if !different {
                ""
            } else if on {
                " · Only you"
            } else {
                " · Only opponent"
            };
            let color = if different {
                th.col.warning
            } else {
                th.col.text
            };
            let label =
                RichText::new(format!("{card}{side} · {}{detail}", spec.label)).color(color);
            egui::Frame::new()
                .inner_margin(4)
                .corner_radius(th.control_radius())
                .fill(if different {
                    th.col.accent_soft
                } else {
                    th.col.sunken
                })
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if review {
                        if on {
                            ui.colored_label(th.col.success, "Automatic");
                        } else {
                            w::muted(ui, "Manual");
                        }
                        ui.label(label);
                    } else if ui.checkbox(&mut on, label).changed() {
                        match index {
                            Ok(i) => {
                                selected.remove(i);
                            }
                            Err(i) => selected.insert(i, choice),
                        }
                    }
                });
        }
    }
}

fn options(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    online: bool,
    plan: &mut SupportMode,
    peer: Option<&SupportMode>,
) {
    let th = theme::of(ui);
    match plan {
        SupportMode::None => {
            for (name, description) in [
                (
                    "None",
                    "Click each optional ability when you want to use it.",
                ),
                (
                    "May",
                    "Pick abilities to use automatically every time they become legal.",
                ),
                (
                    "Queue",
                    "Click a card to use it now or let it wait for its first legal opportunity.",
                ),
            ] {
                ui.strong(name);
                w::muted(ui, description);
                ui.add_space(th.sp.xs);
            }
        }
        SupportMode::Queue(n) => {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Queue limit");
                if ui
                    .add(button(Kind::Secondary, "−").min_width(34.))
                    .clicked()
                {
                    *n = n.saturating_sub(1).max(1);
                }
                ui.add(egui::DragValue::new(n).range(1..=99));
                if ui
                    .add(button(Kind::Secondary, "+").min_width(34.))
                    .clicked()
                {
                    *n = (*n + 1).min(99);
                }
                w::muted(ui, "1–99 per player");
            });
            ui.label("Click a card to use it. If the ability cannot fire yet, it joins your private queue.");
            w::muted(
                ui,
                "Each entry fires once, as soon as it is legal. Remove it with × in Cards to cancel.",
            );
        }
        SupportMode::May(selected) => {
            ui.label(
                "Always use checked abilities when legal. You still choose targets and roll dice.",
            );
            if online {
                w::muted(ui, "Agree on both squads. Unchecked abilities stay manual.");
            }
            let other = match peer {
                Some(SupportMode::May(p)) => Some(p.as_slice()),
                _ => None,
            };
            roster(ui, st, me, online, selected, other, false);
        }
    }
}

#[derive(Default)]
pub(super) struct Draft(Option<SupportPlan>);

fn setup_draft(
    ctx: &egui::Context,
    game: &mut Game,
    selected: Option<icewing_core::geometry::ObjectId>,
    console: &super::super::console::ConsoleState,
) {
    use icewing_core::{Action, rules, state::Phase};
    let Some(s) = game.session.as_mut() else {
        game.setup_drafts.clear();
        return;
    };
    let st = s.state();
    game.setup_drafts.retain(|&id, (gid, pose)| {
        if let Some(angle) = console.setup_heading(st, id) {
            pose.heading = angle;
        }
        *gid == st.game_id
            && st.phase == Phase::Setup
            && s.manual().is_none()
            && st.ship(id).is_some_and(|unit| unit.owner == s.me())
            && !rules::deployment::placed(st, id)
            && (!s.is_live_game() || rules::setup_window(st, s.me(), id))
    });
    let Some(ship) = selected else { return };
    let Some(&(_, pose)) = game.setup_drafts.get(&ship) else {
        return;
    };
    let place = Action::SetPose { object: ship, pose };
    let Some(unit) = st.ship(ship) else { return };
    let legal = rules::check(st, s.me(), &place).is_ok();
    let id = Id::new("setup_draft");
    let mut chosen = None;
    let mut cancel = false;
    let mut lock = false;
    egui::Window::new("Deployment")
        .id(id)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().center_top() + egui::vec2(-140., 95.))
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(190., 340.));
            if rules::has_turret(unit) {
                ui.heading("Choose turret direction");
            }
            ui.label(t::ship_label(st, ship));
            if !legal {
                w::muted(ui, "Move or rotate the base into a legal position.");
            }
            ui.horizontal_wrapped(|ui| {
                if !rules::has_turret(unit) {
                    return;
                }
                for &facing in rules::TurretFacing::for_ship(unit) {
                    let rotate = Action::RotateTurret { ship, facing };
                    if rules::validate(st, s.me(), &rotate).is_ok()
                        && ui
                            .add(
                                button(Kind::Secondary, t::turret_name(facing))
                                    .selected(unit.turret == facing),
                            )
                            .clicked()
                    {
                        chosen = Some(facing)
                    }
                }
            });
            ui.horizontal(|ui| {
                lock = ui
                    .add_enabled(
                        legal && s.pending_proposals() == 0,
                        button(Kind::Primary, "Lock ship"),
                    )
                    .clicked();
                cancel = ui.add(button(Kind::Ghost, "Cancel placement")).clicked();
            });
        });
    if let Some(facing) = chosen {
        // Set the indicator while this ship still owns the deployment turn.
        if facing != unit.turret {
            s.propose(Action::RotateTurret { ship, facing });
        }
    }
    if lock {
        s.propose(place);
    }
    if lock || cancel {
        game.setup_drafts.remove(&ship);
    }
}

pub(super) fn window(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    mut inbox: ResMut<GameInbox>,
    mut draft: Local<Draft>,
    (selected, console): (
        Res<super::super::selection::Selected>,
        Res<super::super::console::ConsoleState>,
    ),
    pack: Res<crate::pack::Pack>,
    images: Res<super::super::icons::UiImages>,
) -> Result {
    if !game.setup_drafts.is_empty() {
        setup_draft(contexts.ctx_mut()?, &mut game, selected.ship(), &console);
    }
    if contexts
        .ctx_mut()?
        .data_mut(|d| d.remove_temp::<bool>(Id::new("edit_support")))
        == Some(true)
        && let Some(s) = game.session.as_mut()
        && s.manual().is_some()
    {
        if s.support_required() {
            s.reopen_support();
        } else {
            draft.0 = game.triggers.plan.take();
        }
    }
    if !game.choosing_support() {
        draft.0 = None;
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx) {
        return Ok(());
    }
    let Game {
        session: Some(s),
        names,
        triggers,
        ..
    } = &mut *game
    else {
        return Ok(());
    };
    let me = s.me();
    let online = s.support_required();
    let mine = if online {
        s.support_plan(me)
    } else {
        draft.0.as_ref()
    };
    let mut plan = mine.cloned().unwrap_or_else(|| SupportMode::None.into());
    let peer = s.support_plan(me.opponent());
    let accepted = s.support_accepted(me);
    let peer_accepted = s.support_accepted(me.opponent());
    let mut confirm = false;
    let th = theme::get();
    let screen = ctx.content_rect().size();
    let width = (screen.x - 56.).clamp(212., 588.);
    let compact = width < 440.;
    let id = Id::new("card_support");
    let shown = modal(id, None).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(RichText::new("Card support").font(th.heading()));
        ui.horizontal_wrapped(|ui| {
            let tab_width = (width - 2. * ui.spacing().item_spacing.x) / 3. - 1.;
            for (label, mode) in [
                ("1  None", SupportMode::None),
                ("2  May", SupportMode::May(Vec::new())),
                ("3  Queue", SupportMode::Queue(3)),
            ] {
                let active = std::mem::discriminant(&mode) == std::mem::discriminant(&plan.mode);
                let tab = button(Kind::Secondary, label)
                    .min_width(tab_width)
                    .selected(active);
                if ui.add(if compact { tab.small() } else { tab }).clicked() && !active {
                    plan.mode = mode;
                }
            }
        });
        w::divider_h(ui);
        let short = screen.y < 430.;
        let footer = if online {
            if compact { 286. } else { 238. }
        } else {
            180.
        };
        let body = (screen.y - footer).clamp(
            46.,
            if matches!(plan.mode, SupportMode::May(_)) {
                378.
            } else {
                330.
            },
        );
        egui::ScrollArea::vertical()
            .id_salt(("support_options", std::mem::discriminant(&plan.mode)))
            .min_scrolled_height(body)
            .max_height(body)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.checkbox(&mut plan.skip_empty, "Skip empty dice steps");
                w::muted(ui, "Keep rolls and all steps with a legal response.");
                ui.collapsing("Preview cards", |ui| previews(ui, s.state(), me));
                options(
                    ui,
                    s.state(),
                    me,
                    online,
                    &mut plan.mode,
                    peer.map(|p| &p.mode),
                );
            });
        w::divider_h(ui);
        let diff = peer.and_then(|p| differences(&plan, p));
        if online {
            ui.horizontal_wrapped(|ui| {
                let mine = if accepted { "Confirmed" } else { "You" };
                let theirs = if peer_accepted {
                    "Opponent confirmed"
                } else {
                    "Opponent"
                };
                let theirs_plan = peer.map_or_else(|| "choosing…".into(), summary);
                ui.label(format!("{mine} · {}", summary(&plan)));
                ui.colored_label(
                    if diff.is_some() {
                        th.col.warning
                    } else {
                        th.col.text_muted
                    },
                    format!("{theirs} · {theirs_plan}"),
                );
            });
            if let Some(reason) = &diff {
                ui.colored_label(th.col.warning, reason);
            } else if accepted {
                ui.colored_label(th.col.success, "Waiting for your opponent to confirm.");
            } else if !short || peer_accepted {
                w::muted(ui, "Both players must confirm the same settings.");
            }
        }
        ui.horizontal_wrapped(|ui| {
            let label = if accepted { "Withdraw" } else { "Confirm" };
            let ok = button(
                if accepted {
                    Kind::Secondary
                } else {
                    Kind::Primary
                },
                label,
            )
            .min_width(if compact { 84. } else { 120. })
            .disabled(diff.as_deref());
            if ui.add(ok).clicked() && diff.is_none() {
                confirm = true;
            }
            if let Some(other) = peer
                && diff.is_some()
                && ui
                    .add(button(
                        Kind::Secondary,
                        if compact { "Copy" } else { "Copy opponent" },
                    ))
                    .clicked()
            {
                plan = other.clone();
            }
            // In Manual both players are revising a running game.
            if s.manual().is_none() && ui.add(button(Kind::Ghost, "Leave")).clicked() {
                inbox.0.push(GameCmd::Leave);
            }
        });
    });
    raise(ctx, id);
    let key = Id::new(("support_pilot", s.state().game_id));
    if let Some(ship) = ctx.data(|d| d.get_temp::<u32>(key))
        && let Some(unit) = s.state().ship(ship)
    {
        let cx = super::super::card_view::CardCx {
            hover: false,
            names,
            state: s.state(),
            lost: None,
            pack: &pack,
            images: &images,
            view: crate::data_update::CardView::Original,
            pulse: &[],
        };
        let mut room = ctx.content_rect().shrink(6.);
        let dialog = shown.response.rect;
        if room.right() - dialog.right() >= 245. {
            room.min.x = dialog.right() + 6.;
        } else if dialog.left() - room.left() >= 245. {
            room.max.x = dialog.left() - 6.;
        } else if ctx.input(|i| i.pointer.any_pressed()) {
            ctx.data_mut(|d| d.remove::<u32>(key));
            ctx.request_repaint();
        }
        let layout = super::super::layout::Layout {
            center: room,
            ..Default::default()
        };
        super::super::card_dock::ship_peek(ctx, &cx, &layout, ship, unit, None, unit.owner == me);
    }
    if online {
        // Publish the initial None draft too, so both clients can see and
        // copy the difference as soon as either of them changes mode.
        if confirm || mine != Some(&plan) {
            s.set_support(plan, confirm && !accepted);
        }
    } else if confirm {
        triggers.configure(s.state(), me, plan);
        draft.0 = None;
    } else {
        draft.0 = Some(plan);
    }
    Ok(())
}
