//! Both players edit the same roster, in the same order. Copying a proposal
//! is an edit. It never gives consent on behalf of either player.
use super::{Game, GameCmd, GameInbox, Kind, button, modal, raise, t, theme, w};
use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{self, Id, RichText, Ui},
};
use icewing_core::{GameState, PlayerId, signal::CardSlot};
use icewing_net::{SupportMay, SupportPlan, support_choices};

fn summary(plan: &SupportPlan) -> String {
    match plan {
        SupportPlan::None => "None".into(),
        SupportPlan::May(selected) => format!("May · {} selected", selected.len()),
        SupportPlan::Queue(limit) => format!("Queue · {limit}"),
    }
}

fn differences(plan: &SupportPlan, other: &SupportPlan) -> Option<String> {
    if plan == other {
        return None;
    }
    Some(match (plan, other) {
        (SupportPlan::Queue(_), SupportPlan::Queue(n)) => {
            format!("Match the queue limit. Your opponent chose {n}.")
        }
        (SupportPlan::May(a), SupportPlan::May(b)) => {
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

fn roster(
    ui: &mut Ui,
    st: &GameState,
    me: PlayerId,
    online: bool,
    selected: &mut Vec<SupportMay>,
    peer: Option<&[SupportMay]>,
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
                w::caption(ui, &t::ship_label(st, src.ship));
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
                    if ui.checkbox(&mut on, label).changed() {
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
    plan: &mut SupportPlan,
    peer: Option<&SupportPlan>,
) {
    let th = theme::of(ui);
    match plan {
        SupportPlan::None => {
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
        SupportPlan::Queue(n) => {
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
        SupportPlan::May(selected) => {
            ui.label(
                "Always use checked abilities when legal. You still choose targets and roll dice.",
            );
            if online {
                w::muted(ui, "Agree on both squads. Unchecked abilities stay manual.");
            }
            let other = match peer {
                Some(SupportPlan::May(p)) => Some(p.as_slice()),
                _ => None,
            };
            roster(ui, st, me, online, selected, other);
        }
    }
}

#[derive(Default)]
pub(super) struct Draft(Option<SupportPlan>);

pub(super) fn window(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    mut inbox: ResMut<GameInbox>,
    mut draft: Local<Draft>,
) -> Result {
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
    let mut plan = mine.cloned().unwrap_or(SupportPlan::None);
    let peer = s.support_plan(me.opponent());
    let accepted = s.support_accepted(me);
    let peer_accepted = s.support_accepted(me.opponent());
    let mut confirm = false;
    let th = theme::get();
    let screen = ctx.content_rect().size();
    let width = (screen.x - 56.).clamp(212., 588.);
    let compact = width < 440.;
    let id = Id::new("card_support");
    modal(id, None).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(RichText::new("Card support").font(th.heading()));
        ui.horizontal_wrapped(|ui| {
            let tab_width = (width - 2. * ui.spacing().item_spacing.x) / 3. - 1.;
            for (label, mode) in [
                ("1  None", SupportPlan::None),
                ("2  May", SupportPlan::May(Vec::new())),
                ("3  Queue", SupportPlan::Queue(3)),
            ] {
                let active = std::mem::discriminant(&mode) == std::mem::discriminant(&plan);
                let tab = button(Kind::Secondary, label)
                    .min_width(tab_width)
                    .selected(active);
                if ui.add(if compact { tab.small() } else { tab }).clicked() && !active {
                    plan = mode;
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
            if matches!(plan, SupportPlan::May(_)) {
                378.
            } else {
                184.
            },
        );
        egui::ScrollArea::vertical()
            .id_salt(("support_options", std::mem::discriminant(&plan)))
            .min_scrolled_height(body)
            .max_height(body)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                options(ui, s.state(), me, online, &mut plan, peer);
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
                w::muted(ui, "Both players must confirm the same settings to start.");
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
            if ui.add(button(Kind::Ghost, "Leave")).clicked() {
                inbox.0.push(GameCmd::Leave);
            }
        });
    });
    raise(ctx, id);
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
