//! Manual controls edit the peer-visible draft. Only Session can commit it.
use bevy_egui::egui::{self, Id, RichText, Ui};
use icewing_core::{
    Action, GameState, PlayerId,
    geometry::{ObjectId, Pose, device::DeviceKind},
    manual::{self, ManualOp, ManualRow},
};
use icewing_net::{ManualCommand as Cmd, ManualDraft, Session};

use crate::{
    game::{Game, GameCmd, TOAST_SECONDS, Toast},
    text as t,
    ui2::{
        console, game_menu, theme,
        widgets::{self as w, Kind, button},
    },
};

mod report;
pub use report::describe;

pub fn active(game: &Game) -> bool {
    game.session.as_ref().is_some_and(|s| s.manual().is_some())
}

pub fn editing(game: &Game) -> bool {
    game.session.as_ref().is_some_and(|s| {
        !s.manual_pending() && s.manual().is_some_and(|d| d.editor == s.me() && !d.review)
    })
}

/// Call only in the game view. This is the public draft (no projected maneuver).
pub fn state(game: &Game) -> &GameState {
    game.state().expect("manual controls require an open table")
}

pub fn send(game: &mut Game, command: Cmd) {
    if let Some(s) = &mut game.session
        && let Err(text) = s.manual_command(command)
    {
        game.toasts.push(Toast {
            text,
            left: TOAST_SECONDS,
        });
    }
}

pub fn add(game: &mut Game, op: ManualOp) {
    if editing(game) {
        game.manual_place = None;
        send(game, Cmd::Push(op));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Ship(ObjectId),
    Obstacle(ObjectId),
    Device(ObjectId),
    AddDevice {
        id: ObjectId,
        ship: ObjectId,
        kind: DeviceKind,
    },
    Objective(u8),
}

impl Placement {
    pub fn operation(self, pose: Pose) -> ManualOp {
        match self {
            Self::Ship(ship) => ManualOp::SetPose { ship, pose },
            Self::Obstacle(id) => ManualOp::SetObstaclePose { id, pose },
            Self::Device(id) => ManualOp::SetDevicePose { id, pose },
            Self::AddDevice { id, ship, kind } => ManualOp::AddDevice {
                id,
                ship,
                kind,
                pose,
            },
            Self::Objective(index) => ManualOp::SetObjectivePose { index, pose },
        }
    }

    pub fn pose(self, state: &GameState) -> Option<Pose> {
        match self {
            Self::Ship(id) => state.ship(id).map(|s| s.pose),
            Self::AddDevice { ship, .. } => state.ship(ship).map(|s| s.pose),
            Self::Obstacle(id) => state.obstacles.token(id)?.pose,
            Self::Device(id) => state
                .devices
                .tokens
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.pose),
            Self::Objective(index) => state.mission.objective_pose(index.into()),
        }
    }
}

pub fn place(game: &mut Game, ship: ObjectId) {
    begin_placement(game, Placement::Ship(ship));
}

pub fn begin_placement(game: &mut Game, object: Placement) {
    if !editing(game) {
        return;
    }
    console::manual::cancel(game);
    game.manual_place = Some(object);
    game.toasts.push(Toast {
        text: "Click the mat to place. Esc cancels.".into(),
        left: TOAST_SECONDS,
    });
}

fn changes() -> Id {
    Id::new("manual_changes")
}

pub fn score(ui: &mut Ui, game: &Game, d: &ManualDraft, out: &mut Vec<GameCmd>) {
    let st = &d.preview;
    let caption = format!("{} – {}", st.players[0].score, st.players[1].score);
    let response = ui
        .add(button(Kind::Secondary, &caption).small())
        .on_hover_text("First player and objective points");
    egui::Popup::menu(&response).show(|ui| {
        ui.add_enabled_ui(editing(game), |ui| {
            ui.label(w::caption_text(ui, "First player"));
            for player in PlayerId::ALL {
                if ui
                    .selectable_label(st.first_player == Some(player), game.names.get(player))
                    .clicked()
                {
                    out.push(GameCmd::Manual(Cmd::Push(ManualOp::SetFirstPlayer {
                        player,
                    })));
                    ui.close();
                }
            }
            ui.separator();
            ui.label(w::caption_text(ui, "Objective points this round"));
            let scoring = st.phase == icewing_core::state::Phase::End && st.round >= 2;
            if !scoring {
                ui.label("Set at End, from round 2.");
            }
            ui.add_enabled_ui(scoring, |ui| {
                for player in PlayerId::ALL {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(game.names.get(player));
                        for points in st.mission.scenario.objective_values() {
                            if ui
                                .selectable_label(
                                    st.mission.objectives(st.round, player) == points,
                                    points.to_string(),
                                )
                                .clicked()
                            {
                                out.push(GameCmd::Manual(Cmd::Push(ManualOp::SetObjectives {
                                    player,
                                    points,
                                })));
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
    });
}

pub fn cancel(game: &mut Game) {
    if game.manual_place.take().is_none() {
        console::manual::cancel(game);
    }
    if game
        .session
        .as_ref()
        .and_then(|s| s.manual())
        .is_some_and(|d| d.drag.is_some() && !d.review)
        && editing(game)
    {
        send(game, Cmd::Drag(None));
    }
}

pub fn start_button(ui: &mut Ui, game: &Game, out: &mut Vec<GameCmd>) -> bool {
    let Some(s) = &game.session else {
        return false;
    };
    if !s.is_live_game()
        || !s.is_live()
        || game.practice
        || !s.state().squads_ready()
        || s.manual().is_some()
    {
        return false;
    }
    let busy = s.manual_pending()
        || s.pending_proposals() > 0
        || !game.dice_queue.is_empty()
        || game.rolling_to.is_some();
    let click = ui
        .add(
            button(Kind::Secondary, "Manual")
                .disabled(busy.then_some("Waiting for the current action")),
        )
        .on_hover_text(if game.solo.is_some() {
            "Pause the bot and edit either squad. The bot accepts when you confirm."
        } else {
            "Edit both squads together. Both players must approve before changes take effect."
        })
        .clicked();
    if click {
        out.push(GameCmd::Manual(Cmd::Start));
    }
    if let Some((seq, _)) = manual::reversible(s.state())
        && ui
            .add(
                button(Kind::Ghost, "Reverse")
                    .disabled(busy.then_some("Waiting for the current action")),
            )
            .on_hover_text(format!("Review and reverse manual changes #{seq}"))
            .clicked()
    {
        out.push(GameCmd::Manual(Cmd::Revert(seq)));
        return true;
    }
    click
}

pub fn status(d: &ManualDraft, game: &Game) -> String {
    if d.review && game.solo.is_some() {
        return "Manual · Review".into();
    }
    if d.review {
        return format!(
            "Manual · Review · {}/2",
            d.accepted.iter().filter(|a| **a).count()
        );
    }
    let hint = if d.requested {
        " · control requested"
    } else if d.drag.is_some() {
        " · placing"
    } else if game.manual_place.is_some() {
        " · click the mat"
    } else {
        ""
    };
    format!("Manual · {} editing{hint}", game.names.get(d.editor))
}

pub fn controls(ui: &mut Ui, s: &Session, d: &ManualDraft, game: &Game, out: &mut Vec<GameCmd>) {
    if game.manual_place.is_some() {
        ui.label("Click the mat to place");
        if ui.add(button(Kind::Secondary, "Cancel")).clicked() {
            out.push(GameCmd::CancelManualPlace);
        }
        return;
    }
    let mine = d.editor == s.me();
    let waiting = s.manual_pending() || d.review || d.drag.is_some();
    if game.triggers.plan.is_some()
        && ui
            .add_enabled(!waiting, button(Kind::Secondary, "Card support"))
            .clicked()
    {
        ui.ctx()
            .data_mut(|data| data.insert_temp(Id::new("edit_support"), true));
    }
    let mut list = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(changes()).unwrap_or_default());
    let mut action = |ui: &mut Ui, label: &str, kind: Kind, cmd: Cmd, disabled: bool| {
        if ui
            .add_enabled(!waiting && !disabled, button(kind, label))
            .clicked()
        {
            out.push(GameCmd::Manual(cmd));
        }
    };
    if mine {
        action(
            ui,
            "Accept",
            Kind::Primary,
            Cmd::Review,
            d.rows.is_empty() || d.issue.is_some(),
        );
        action(
            ui,
            t::NEXT_PHASE,
            Kind::Secondary,
            Cmd::Push(ManualOp::AdvancePhase),
            false,
        );
        if game.solo.is_none() {
            action(
                ui,
                if d.requested {
                    "Pass control •"
                } else {
                    "Pass control"
                },
                Kind::Secondary,
                Cmd::Pass,
                false,
            );
        }
        action(ui, t::UNDO, Kind::Ghost, Cmd::Undo, !d.can_undo);
        if d.can_redo {
            action(ui, "Redo", Kind::Ghost, Cmd::Redo, false);
        }
    } else {
        action(
            ui,
            if d.requested {
                "Requested"
            } else {
                "Request control"
            },
            Kind::Secondary,
            Cmd::Request,
            d.requested,
        );
    }
    if ui
        .add(button(Kind::Secondary, &format!("Changes ({})", d.rows.len())).selected(list))
        .on_hover_text("Review, reorder, undo or discard the draft")
        .clicked()
    {
        list = !list;
        ui.ctx().data_mut(|data| data.insert_temp(changes(), list));
    }
    ui.menu_button("Objects", |ui| {
        ui.add_enabled_ui(mine && !waiting, |ui| objects(ui, &d.preview, out));
    });
}

fn objects(ui: &mut Ui, st: &GameState, out: &mut Vec<GameCmd>) {
    if let Some(id) = manual::next_device_id(st) {
        ui.menu_button("Add device", |ui| add_device(ui, st, id, out));
    }
    ui.label(w::caption_text(ui, "Place on the mat"));
    let mut entries = Vec::new();
    for token in &st.obstacles.tokens {
        if token.pose.is_some() {
            entries.push((
                format!("#{} {}", token.id, token.xws),
                Placement::Obstacle(token.id),
            ));
        }
    }
    for device in &st.devices.tokens {
        entries.push((
            format!("#{} {}", device.id, device.kind.name()),
            Placement::Device(device.id),
        ));
    }
    for index in 0..st.mission.satellites().len() {
        if st.mission.objective_pose(index).is_some() {
            entries.push((
                format!("Objective #{index}"),
                Placement::Objective(index as u8),
            ));
        }
    }
    if entries.is_empty() {
        ui.label("No obstacles, devices or objectives on the mat.");
    }
    egui::ScrollArea::vertical()
        .max_height(280.)
        .show(ui, |ui| {
            for (name, item) in entries {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(name).clicked() {
                        out.push(GameCmd::ManualPlace(item));
                        ui.close();
                    }
                    if !matches!(item, Placement::Objective(_))
                        && let Some(pose) = item.pose(st)
                    {
                        for (label, delta) in [("−15°", -15000), ("+15°", 15000)] {
                            if ui.small_button(label).clicked() {
                                let pose = Pose::new(pose.x, pose.y, pose.heading + delta);
                                out.push(GameCmd::Manual(Cmd::Push(item.operation(pose))));
                                ui.close();
                            }
                        }
                    }
                    if let Placement::Device(id) = item
                        && let Some(device) = st.devices.token(id)
                    {
                        ui.menu_button(format!("Fuses · {}", device.fuses), |ui| {
                            for (label, n) in [
                                ("Add fuse", device.fuses.checked_add(1)),
                                ("Remove fuse", device.fuses.checked_sub(1)),
                            ] {
                                if ui
                                    .add_enabled(n.is_some(), button(Kind::Secondary, label))
                                    .clicked()
                                    && let Some(value) = n
                                {
                                    out.push(GameCmd::Manual(Cmd::Push(
                                        ManualOp::SetDeviceFuses { id, value },
                                    )));
                                    ui.close();
                                }
                            }
                            if ui.add(button(Kind::Danger, "Remove device")).clicked() {
                                out.push(GameCmd::Manual(Cmd::Push(ManualOp::RemoveDevice { id })));
                                ui.close();
                            }
                        });
                    }
                });
            }
        });
}

fn add_device(ui: &mut Ui, st: &GameState, id: ObjectId, out: &mut Vec<GameCmd>) {
    use icewing_core::geometry::device::{DeviceKind::*, Team};
    let kinds = [
        ProtonBomb,
        IonBomb,
        SeismicCharge,
        Bomblet,
        ThermalDetonator,
        ElectroProtonBomb,
        ConcussionBomb,
        ProximityMine,
        ConnerNet,
        ClusterMine,
        ClusterMineSide,
        BlazerBomb,
        Blaze,
        ElectroChaff,
        LooseCargo,
        SpareParts,
        Drk1,
        BuzzSwarm,
        RedBuoy,
        BlueBuoy,
        Commando(Team::ClanWren),
        Commando(Team::DeathWatch),
        Commando(Team::Imperial),
        Commando(Team::Mandalorian),
        Commando(Team::NiteOwl),
    ];
    ui.label(w::caption_text(ui, "Choose the source ship"));
    egui::ScrollArea::vertical()
        .max_height(280.)
        .show(ui, |ui| {
            for &ship in st.ships.keys() {
                ui.menu_button(t::ship_label(st, ship), |ui| {
                    let mut available = false;
                    egui::ScrollArea::vertical()
                        .max_height(300.)
                        .show(ui, |ui| {
                            for kind in kinds
                                .into_iter()
                                .filter(|k| manual::device_supported(st, ship, *k))
                            {
                                available = true;
                                if ui.button(kind.name()).clicked() {
                                    out.push(GameCmd::ManualPlace(Placement::AddDevice {
                                        id,
                                        ship,
                                        kind,
                                    }));
                                    ui.close();
                                }
                            }
                        });
                    if !available {
                        ui.label("No compatible device for this ship.");
                    }
                });
            }
        });
}

pub fn show(ctx: &egui::Context, game: &Game, s: &Session, out: &mut Vec<GameCmd>) {
    let Some(d) = s.manual() else {
        ctx.data_mut(|data| data.remove::<bool>(changes()));
        return;
    };
    let mut open = ctx.data(|data| data.get_temp::<bool>(changes()).unwrap_or_default());
    if d.review {
        let id = Id::new(("manual_review", d.id(), d.revision));
        game_menu::modal(id, None).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 55.).clamp(210., 610.));
            report_ui(ui, game, s, d, out);
        });
        game_menu::raise(ctx, id);
        open = false;
    } else if open {
        egui::Window::new("Manual changes")
            .id(changes().with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(510.)
            .max_width((ctx.content_rect().width() - 42.).max(200.))
            .show(ctx, |ui| report_ui(ui, game, s, d, out));
    }
    ctx.data_mut(|data| data.insert_temp(changes(), open));
}

fn report_ui(ui: &mut Ui, game: &Game, s: &Session, d: &ManualDraft, out: &mut Vec<GameCmd>) {
    let th = theme::of(ui);
    let edit = editing(game) && d.drag.is_none();
    let n = d.rows.len();
    let changes = if n == 1 { "change" } else { "changes" };
    let title = match d.revert {
        Some(seq) => format!("Reverse {n} {changes} from #{seq}?"),
        None if d.review => format!("Review {n} manual {changes}"),
        None => status(d, game),
    };
    ui.label(RichText::new(title).font(th.heading()).color(th.col.text));
    let from = t::phase_round(s.state());
    let to = t::phase_round(&d.preview);
    if from == to {
        ui.label(to);
    } else {
        ui.label(format!("{from} → {to}"));
    }
    if d.revert.is_some() {
        ui.label("The following changes will be undone together.");
    } else if n == 0 {
        ui.label("Select a ship or object on the table and edit it. Each change appears here.");
    } else {
        ui.label("Only the listed changes apply. Costs, abilities and phase effects are manual.");
    }
    if let Some((i, reason)) = &d.issue {
        ui.colored_label(th.col.danger, format!("Change {} · {reason}", i + 1));
    }
    let height = (ui.ctx().content_rect().height() - 268.).clamp(72., 440.);
    egui::ScrollArea::vertical()
        .id_salt(("manual_rows", d.id(), d.review))
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let base = if d.revert.is_some() {
                &d.preview
            } else {
                s.state()
            };
            let (mut phase, mut round) = (base.phase, base.round);
            for (i, row) in d.rows.iter().enumerate() {
                ui.separator();
                ui.push_id(d.row_ids[i], |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{}.", i + 1));
                        ui.colored_label(
                            th.player(row.player.index() + 1),
                            game.names.get(row.player),
                        );
                        if d.edited_by[i] != row.player {
                            ui.weak(format!("edited by {}", game.names.get(d.edited_by[i])));
                        }
                        if row.op == ManualOp::AdvancePhase {
                            (phase, round) = icewing_core::rules::advance(phase, round);
                            ui.colored_label(
                                th.col.accent,
                                format!("Next phase → {} · Round {round}", t::phase_name(phase)),
                            );
                        } else {
                            ui.label(describe(&game.names, base, row.op));
                        }
                        if edit {
                            adjust_row(ui, i, row.op, out);
                            for (label, cmd, enabled) in [
                                ("↑", Cmd::Move(i, i.saturating_sub(1)), i > 0),
                                ("↓", Cmd::Move(i, i + 1), i + 1 < n),
                                ("Remove", Cmd::Remove(i), true),
                            ] {
                                if ui
                                    .add_enabled(enabled, button(Kind::Secondary, label).small())
                                    .clicked()
                                {
                                    out.push(GameCmd::Manual(cmd));
                                }
                            }
                        }
                    });
                });
            }
            if d.review {
                consequences(ui, s.state(), &d.preview);
            }
        });
    ui.separator();
    if d.review && game.solo.is_some() {
        ui.label("The bot will accept when you confirm.");
    } else if d.review {
        ui.horizontal_wrapped(|ui| {
            for p in PlayerId::ALL {
                let ready = d.accepted[usize::from(p.index())];
                ui.colored_label(
                    if ready {
                        th.col.accent
                    } else {
                        th.col.text_muted
                    },
                    format!(
                        "{} · {}",
                        game.names.get(p),
                        if ready { "Accepted" } else { "Reviewing" }
                    ),
                );
            }
        });
    }
    ui.add_enabled_ui(!s.manual_pending(), |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.add(button(Kind::Danger, "Discard all")).clicked() {
                out.push(GameCmd::Manual(Cmd::Discard));
            }
            if d.review
                && d.revert.is_none()
                && ui.add(button(Kind::Secondary, "Back to editing")).clicked()
            {
                out.push(GameCmd::Manual(Cmd::Back));
            }
            if d.review {
                let accepted = d.accepted[usize::from(s.me().index())];
                let label = if accepted {
                    "Waiting for opponent".into()
                } else {
                    format!("Accept all ({n})")
                };
                if ui
                    .add_enabled(!accepted, button(Kind::Primary, &label))
                    .clicked()
                {
                    out.push(GameCmd::Manual(Cmd::Accept));
                }
            } else if edit
                && ui
                    .add_enabled(
                        n > 0 && d.issue.is_none(),
                        button(Kind::Primary, "Review changes"),
                    )
                    .clicked()
            {
                out.push(GameCmd::Manual(Cmd::Review));
            }
        });
    });
}

fn consequences(ui: &mut Ui, before: &GameState, after: &GameState) {
    let th = theme::of(ui);
    for (&id, ship) in &before.ships {
        if !after.ships.contains_key(&id) {
            ui.colored_label(
                th.col.danger,
                format!("#{} {} · removed from play", id, ship.name),
            );
        }
    }
    for (&id, ship) in &after.ships {
        if !before.ships.contains_key(&id) {
            ui.label(format!("#{} {} · returned to play", id, ship.name));
        }
    }
    let scores = |st: &GameState| st.players.each_ref().map(|p| p.score);
    if scores(before) != scores(after) {
        let [a, b] = scores(before);
        let [c, d] = scores(after);
        ui.strong(format!("Score · {a} – {b} → {c} – {d}"));
    }
    if before.first_player != after.first_player {
        ui.label(format!(
            "First player · {}",
            after
                .first_player
                .map_or_else(|| "undecided".into(), t::player)
        ));
    }
    if let Some(a) = &after.attack {
        ui.label(format!(
            "Resume attack #{} → #{} · {}",
            a.attacker,
            a.defender,
            t::combat_step(a.step)
        ));
    } else if let Some(ship) = manual::open_action_step(after) {
        ui.label(format!("Open action step · {}", t::ship_label(after, ship)));
    }
}

fn adjust_row(ui: &mut Ui, i: usize, op: ManualOp, out: &mut Vec<GameCmd>) {
    use ManualOp::*;
    for (delta, label) in [(-1, "−"), (1, "+")] {
        let replacement = match op {
            ChangeToken {
                ship,
                token,
                delta: old,
            } => old
                .checked_add(delta)
                .filter(|v| *v != 0)
                .map(|delta| ChangeToken { ship, token, delta }),
            SetCounter {
                ship,
                counter,
                value,
            } => value.checked_add_signed(delta).map(|value| SetCounter {
                ship,
                counter,
                value,
            }),
            SetCardToken {
                ship,
                card,
                token,
                value,
            } => value.checked_add_signed(delta).map(|value| SetCardToken {
                ship,
                card,
                token,
                value,
            }),
            _ => return,
        };
        if ui
            .add_enabled(
                replacement.is_some(),
                button(Kind::Secondary, label).small(),
            )
            .clicked()
            && let Some(new) = replacement
        {
            out.push(GameCmd::Manual(Cmd::Replace(i, new)));
        }
    }
}

pub fn offered_history(ui: &mut Ui, s: &Session, game: &Game) {
    let offered = s.manual_history_offer();
    if offered.is_empty() {
        return;
    }
    ui.colored_label(
        theme::of(ui).col.accent,
        "This history includes unconfirmed manual changes.",
    );
    egui::ScrollArea::vertical()
        .id_salt("manual_history_offer")
        .max_height((ui.ctx().content_rect().height() - 270.).clamp(62., 280.))
        .show(ui, |ui| {
            for entry in offered {
                ui.separator();
                ui.strong(format!("Entry #{}", entry.seq));
                match &entry.action {
                    Action::ManualBatch { rows } => {
                        for ManualRow { player, op } in rows {
                            ui.label(format!(
                                "{} · {}",
                                game.names.get(*player),
                                describe(&game.names, s.state(), *op)
                            ));
                        }
                    }
                    Action::ManualRevert { of_seq } => {
                        ui.label(format!("Reverse manual changes #{of_seq}"));
                    }
                    _ => {}
                }
            }
        });
}
