//! Decyzja z wierzchu stosu. Legalność odpowiedzi sprawdza silnik.
use super::card_view::{self, CardSlotLocal};
use super::{
    console::{Ctx, TargetClick},
    hotkeys::UiCmd,
    theme,
    widgets::{self as w, Kind, button},
};
use crate::{
    game::{GameCmd, table_revision},
    text as t,
};
use bevy_egui::egui;
use icewing_core::ability::{LockOp, RepairSel, ShipRef, Step};
use icewing_core::action::{AbilityInput as Input, Action};
use icewing_core::geometry::ObjectId;
use icewing_core::rules::TurretFacing;
use icewing_core::rules::ability::{Grant, Wait};
use icewing_core::signal::CardSlot;
use icewing_core::state::{GameState, ModSource, PlayerId, RollSpec};

/// Przebieg karty należy do strzelca. W pętli XX-23 pytanie dotyczy
/// bieżącego sojusznika, również gdy ma taką samą nazwę jak poprzedni.
pub(crate) fn lock_offer(st: &GameState, me: PlayerId) -> Option<(ObjectId, ObjectId)> {
    let frame = st.abilities.runs.last()?;
    let (player, Wait::YesNo(steps)) = frame.wait.as_ref()? else {
        return None;
    };
    if *player != me
        || !matches!(
            steps.as_slice(),
            [Step::Lock(LockOp::Acquire {
                who: ShipRef::Each,
                on: ShipRef::Defender
            })]
        )
    {
        return None;
    }
    let target = frame
        .ctx
        .attack
        .map(|(_, defender)| defender)
        .or_else(|| st.attack.as_ref().map(|attack| attack.defender))?;
    Some((frame.ctx.each?, target))
}

#[derive(Default, Debug)]
pub(crate) struct Picking {
    pub active: bool,
    pub objects: bool,
    armed: bool,
    skipped_controls: bool,
    revision: u64,
    ships: Vec<ObjectId>,
    number: u8,
    placing: bool,
    position: Option<(f64, f64)>,
    heading: f64,
}

impl Picking {
    fn sync(&mut self, st: &GameState, clicks: &mut Vec<TargetClick>) {
        let revision = table_revision(st);
        if self.revision != revision {
            clicks.clear();
            *self = Self {
                revision,
                ..Default::default()
            };
        }
    }

    pub(crate) fn device_click(&mut self, x: f64, y: f64) -> bool {
        if !self.active || !self.placing {
            return false;
        }
        self.position = Some((x, y));
        true
    }

    pub(crate) fn selection(&self) -> Input {
        Input::Ships(self.ships.clone())
    }

    fn targets(
        &mut self,
        ui: &mut egui::Ui,
        st: &GameState,
        clicks: Vec<TargetClick>,
        min: u8,
        max: u8,
    ) -> Option<Input> {
        ui.label(if self.objects {
            t::CARD_PICK_OBJECT.into()
        } else {
            t::card_pick(min, max)
        });
        if let Some(answer) = clicks
            .into_iter()
            .find_map(|click| self.select(click.target, max))
        {
            return Some(answer);
        }
        if max == 1 && min > 0 {
            return None;
        }
        if max > 1 {
            w::muted(ui, &t::selected_ships(self.ships.len(), max));
        }
        self.ships.retain(|&id| {
            ui.horizontal(|ui| {
                let remove = w::icon_button(ui, w::Glyph::Close, t::REMOVE_TARGET).clicked();
                ui.add(egui::Label::new(t::ship_label(st, id)).wrap());
                !remove
            })
            .inner
        });
        None
    }

    fn select(&mut self, ship: ObjectId, max: u8) -> Option<Input> {
        if max == 1 {
            return Some(Input::Ships(vec![ship]));
        }
        if let Some(i) = self.ships.iter().position(|&id| id == ship) {
            self.ships.remove(i);
        } else {
            self.ships.push(ship);
        }
        None
    }
}

fn repair_buttons(
    ui: &mut egui::Ui,
    st: &GameState,
    ship: ObjectId,
    what: RepairSel,
    busy: bool,
) -> Option<GameCmd> {
    let cards = icewing_core::rules::ability::repair_choices(st, ship, what);
    ui.label(t::REPAIR_CHOOSE);
    w::muted(ui, &t::ship_label(st, ship));
    let mut answer = None;
    let mut choose = |i, label: &str| {
        if answer_button(ui, Kind::Secondary, label).clicked() {
            answer = Some(GameCmd::Propose(Action::AbilityInput {
                input: Input::Card(CardSlot::Damage(i)),
            }));
        }
    };
    for i in cards.faceup {
        let name = t::card_name(st, ship, CardSlot::Damage(i));
        choose(i, &format!("{} · {name}", u16::from(i) + 1));
    }
    match &cards.facedown[..] {
        [] => {}
        [i] => choose(*i, t::REPAIR_FACEDOWN),
        c => {
            let n = c.len() as u32;
            if ui
                .add(
                    button(Kind::Secondary, &t::repair_random(n))
                        .disabled(busy.then_some(t::DICE_BUSY)),
                )
                .clicked()
                && !busy
            {
                answer = Some(GameCmd::Roll(vec![RollSpec::Index { n }]));
            }
        }
    }
    answer
}

/// Jednolite przyciski odpowiedzi, z pełną treścią długich nazw po najechaniu.
fn choice_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    if crate::mobile::touch_ui() {
        return answer_button(ui, Kind::Secondary, label);
    }
    let th = theme::of(ui);
    let width = ui.available_width();
    let fitted = w::fit_name(
        ui.painter(),
        label,
        th.body_strong(),
        th.col.text,
        width - 2. * th.sp.md,
    );
    let r = ui.add(button(Kind::Secondary, fitted.text()).min_width(width));
    if fitted.text() != label {
        r.on_hover_text(label)
    } else {
        r
    }
}

/// Touch has no hover to disambiguate truncated names. Keep each complete
/// answer visible, even for long upgrades and conditions.
fn answer_button(ui: &mut egui::Ui, kind: Kind, label: &str) -> egui::Response {
    if !crate::mobile::touch_ui() {
        return ui.add(button(kind, label));
    }
    let th = theme::of(ui);
    let text = egui::RichText::new(label).font(th.body_strong());
    let b = if kind == Kind::Primary {
        egui::Button::new(text.color(th.col.on_accent)).fill(th.col.accent)
    } else {
        egui::Button::new(text)
    };
    ui.add(
        b.wrap()
            .min_size(egui::vec2(ui.available_width(), th.size.control_h)),
    )
}

fn decision_area(id: &'static str, center: egui::Rect) -> egui::Area {
    let th = theme::get();
    let area = egui::Area::new(id.into()).order(egui::Order::Foreground);
    if crate::mobile::touch_ui() {
        area.pivot(egui::Align2::RIGHT_TOP)
            .default_pos(center.right_top())
            .movable(true)
            .constrain_to(center)
    } else {
        area.pivot(egui::Align2::RIGHT_TOP)
            .default_pos(center.right_top() - egui::vec2(th.sp.md, 0.))
            .movable(true)
    }
}

/// One scroll surface on phones includes the title and confirmation. A tall
/// question must not make the bottom navigation or the final answer unreachable.
fn decision_frame(
    ui: &mut egui::Ui,
    center: egui::Rect,
    revision: u64,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let frame = w::panel_frame(theme::get());
    let available = center.size() - frame.total_margin().sum();
    w::floating(ui, frame, |ui| {
        if crate::mobile::touch_ui() {
            let height = available.y.clamp(48., 300.);
            ui.set_width(available.x.clamp(128., 264.));
            ui.set_max_height(height);
            egui::ScrollArea::vertical()
                .id_salt(("decision", revision))
                .min_scrolled_height(height)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, contents);
        } else {
            contents(ui);
        }
    });
}

fn decision_options(
    ui: &mut egui::Ui,
    list: egui::ScrollArea,
    contents: impl FnOnce(&mut egui::Ui),
) {
    if crate::mobile::touch_ui() {
        contents(ui);
    } else {
        list.show(ui, contents);
    }
}

fn can_cancel_click(
    st: &GameState,
    log: &[icewing_core::log::LogEntry],
    who: PlayerId,
    click: &Action,
) -> bool {
    log.iter()
        .rev()
        .find(|e| !matches!(e.action, Action::Chat { .. }))
        .is_some_and(|e| {
            e.actor == who
                && &e.action == click
                && st.player(who).undo.last().is_some_and(|u| u.seq == e.seq)
        })
}

pub fn show(ctx: &egui::Context, cx: &mut Ctx, dice: &[u8], center: egui::Rect) {
    let st = cx.s.state();
    let pick = &mut cx.cs.ability;
    pick.placing = false;
    let mut clicks = if std::mem::take(&mut pick.active) {
        std::mem::take(&mut cx.cs.target_clicks)
    } else {
        Vec::new()
    };
    if let Some(review) = &st.abilities.damage_review {
        cx.cs.pick = None;
        let mut answer = None;
        decision_area("resolve_damage", center).show(ctx, |ui| {
            decision_frame(ui, center, table_revision(st), |ui| {
                ui.strong(format!(
                    "Resolve damage · {}",
                    t::ship_label(st, review.ship)
                ));
                if review.player != Some(cx.s.me()) {
                    w::muted(ui, t::WAITING_OPPONENT);
                } else if cx.s.pending_proposals() == 0 {
                    if review.draw.is_empty() {
                        ui.label("Use a card or choose Done to pass.");
                        if ui.add(button(Kind::Secondary, "Done")).clicked() {
                            answer = Some(Input::Done);
                        }
                    } else {
                        for (i, k) in review.draw.iter().enumerate() {
                            if answer_button(ui, Kind::Secondary, k.title()).clicked() {
                                answer = Some(Input::Option(i as u8));
                            }
                        }
                    }
                }
            });
        });
        if let Some(input) = answer {
            cx.propose(Action::AbilityInput { input });
        }
        return;
    }
    // Potwierdzenie rozstrzygnięcia zniszczenia. Karta pozostaje klikalna,
    // a ten panel nie ujawnia żadnych dostępnych opcji ani kosztów.
    if let Some(id) = icewing_core::rules::tel::pending(st) {
        cx.cs.pick = None;
        let mut done = false;
        decision_area("resolve_destruction", center).show(ctx, |ui| {
            decision_frame(ui, center, table_revision(st), |ui| {
                ui.strong(format!("Resolve destruction · {}", t::ship_label(st, id)));
                if st.ship(id).is_some_and(|s| s.owner == cx.s.me())
                    && cx.s.pending_proposals() == 0
                {
                    done = ui.add(button(Kind::Secondary, "Done")).clicked();
                }
            });
        });
        if done {
            cx.propose(Action::AbilityInput { input: Input::Done });
        }
        return;
    }
    // Obowiązkowy wybór pod miną lub dla Seismic Charge. Bez podpowiadania
    // celów i bez odpowiedzi przeniesionej z poprzedniego kroku.
    if let Some(choice) = &st.devices.choice
        && !st.abilities.busy()
        && st.pending.is_empty()
    {
        cx.cs.pick = None;
        if choice.owner == cx.s.me() && cx.s.pending_proposals() == 0 {
            if st.devices.between_devices() {
                let mut selected = None;
                decision_area("device_order", center).show(ctx, |ui| {
                    decision_frame(ui, center, table_revision(st), |ui| {
                        if !crate::mobile::touch_ui() {
                            ui.set_width(245.);
                        }
                        if !st.devices.ordering() {
                            if answer_button(
                                ui,
                                Kind::Secondary,
                                t::device_choice(true, choice.prompt),
                            )
                            .clicked()
                            {
                                selected = choice.targets.first().copied();
                            }
                            return;
                        }
                        ui.strong(t::device_choice(true, choice.prompt));
                        decision_options(ui, egui::ScrollArea::vertical().max_height(200.), |ui| {
                            for d in choice.targets.iter().filter_map(|&id| st.devices.token(id)) {
                                let name = t::device_label(cx.names, d);
                                if answer_button(ui, Kind::Secondary, &name).clicked() {
                                    selected = Some(d.id);
                                }
                            }
                        });
                    });
                });
                if let Some(target) = selected {
                    cx.propose(Action::ResolveDevice { target });
                }
                return;
            }
            if pick.revision != table_revision(st) {
                clicks.clear();
            }
            *pick = Picking {
                active: true,
                revision: table_revision(st),
                ..Default::default()
            };
            if let Some(click) = clicks.first() {
                cx.propose(Action::ResolveDevice {
                    target: click.target,
                });
            }
        }
        return;
    }
    let Some(f) = st.abilities.runs.last() else {
        return;
    };
    let Some((who, wait)) = &f.wait else { return };
    if *who != cx.s.me() || cx.s.pending_proposals() > 0 {
        return;
    }
    let own_click = Action::UseCardAbility {
        ship: f.src.ship,
        card: f.src.card,
        ability: f.src.ability,
    };
    let can_cancel = can_cancel_click(st, cx.s.log(), *who, &own_click);
    if can_cancel && cx.cs.keys.contains(&UiCmd::Cancel) {
        cx.cs.keys.clear();
        cx.out.push(GameCmd::Propose(Action::Undo));
        return;
    }
    let touch = crate::mobile::touch_ui();
    pick.sync(st, &mut clicks);
    if let Wait::Attack {
        ship,
        started: None,
        target: Some(target),
        ..
    } = wait
        && !pick.armed
        && let weapon @ super::console::Pick::CardAttack { .. } =
            super::more::attack_pick(st, *ship)
    {
        pick.armed = true;
        if super::console::legal_bonus_target(cx.s, weapon, *target) {
            cx.cs.pick = Some(weapon);
        }
    }
    // On a narrow board the attack target list occupies the same space as the
    // card. Cancelling targeting restores this decision without advancing it.
    if touch
        && center.width() < 590.
        && matches!(wait, Wait::Attack { started: None, .. })
        && matches!(
            cx.cs.pick,
            Some(super::console::Pick::Attack(_) | super::console::Pick::CardAttack { .. })
        )
    {
        return;
    }
    if matches!(
        wait,
        Wait::Roll { .. }
            | Wait::Damage { .. }
            | Wait::Expose { .. }
            | Wait::Inspect { roll: Some(_), .. }
            | Wait::DealFaceup { roll: Some(_), .. }
            | Wait::Repair { roll: Some(_), .. }
            | Wait::Attack {
                started: Some(_),
                ..
            }
            | Wait::Reroll { roll: Some(_), .. }
    ) {
        return;
    }
    let mut answer = None;
    let mut dice_error = None;
    let mut grant_action = None;
    let mut confirm_targets = false;
    let th = theme::get();
    let max_height = if matches!(wait, Wait::Illicit { .. }) {
        260.
    } else {
        200.
    };
    let visible_h = (center.height() - 105.).clamp(72., max_height);
    // Poza rzędem statków i dokiem kart. Okno można odsunąć z linii strzału.
    let width = 250.;
    let right = center.right() - width - 2. * (th.sp.md + th.size.border);
    let source = ctx.data(|data| {
        data.get_temp::<egui::Pos2>(egui::Id::new((
            "source_card",
            st.game_id,
            f.src.ship,
            f.src.card,
        )))
    });
    let area = if touch {
        decision_area("card_choice", center)
    } else if let Some(pos) = source
        && !matches!(wait, Wait::MoveReview { .. })
    {
        egui::Area::new(egui::Id::new(("card_choice", f.src.ship, f.src.card)))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(pos)
            .movable(true)
            .constrain_to(ctx.content_rect())
            .order(egui::Order::Foreground)
    } else {
        egui::Area::new("card_review".into())
            .default_pos(egui::pos2(right.max(center.left()), center.top()))
            .movable(true)
            .order(egui::Order::Foreground)
    };
    area.show(ctx, |ui| {
        decision_frame(ui, center, pick.revision, |ui| {
            if !touch {
                ui.set_width(width);
                // Area zapamiętuje wysokość poprzedniego pytania. Lista musi móc urosnąć.
                ui.set_max_height(300.);
            }
            ui.horizontal(|ui| {
                if can_cancel
                    && ui
                        .add(button(Kind::Ghost, t::CANCEL).small().key("Esc"))
                        .clicked()
                {
                    cx.out.push(GameCmd::Propose(Action::Undo));
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(match wait {
                            Wait::MoveReview {
                                ship,
                                obstacle: None,
                            } => t::ship_label(st, *ship),
                            _ => t::ability_title(st, f.src.ship, f.src.card),
                        })
                        .font(th.body_strong())
                        .color(th.col.accent_hover),
                    )
                    .wrap(),
                );
            });
            if let Some(target) = icewing_core::rules::ability::choice_target(st, *who) {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Target · {}", t::ship_label(st, target)))
                            .font(th.body_strong())
                            .color(th.col.accent),
                    )
                    .wrap(),
                );
            }
            w::divider_h(ui);
            let list = egui::ScrollArea::vertical()
                .id_salt(("ability_input", pick.revision))
                .auto_shrink([false, true])
                .min_scrolled_height(visible_h)
                .max_height(visible_h);
            decision_options(ui, list, |ui| {
                let mut choose = |ui: &mut egui::Ui, label: &str, value: Input| {
                    if choice_button(ui, label).clicked() {
                        answer = Some(value)
                    }
                };
                match wait {
                    Wait::Targets | Wait::Ships(_) => {
                        if !pick.skipped_controls
                            && let Some(src) = icewing_core::rules::ability::before_erratic(st)
                        {
                            let action = Action::UseCardAbility {
                                ship: src.ship,
                                card: src.card,
                                ability: src.ability,
                            };
                            if icewing_core::rules::check(st, cx.s.me(), &action).is_ok() {
                                // Target picking also drives the range overlay. Keep it
                                // inactive until the maneuver decision is complete.
                                if choice_button(ui, "Use Fine-Tuned Controls").clicked() {
                                    cx.out.push(GameCmd::Propose(action));
                                }
                                if choice_button(ui, "Skip Fine-Tuned Controls").clicked() {
                                    pick.skipped_controls = true;
                                }
                                return;
                            }
                        }
                        let set = match wait {
                            Wait::Ships(s) => s,
                            _ => {
                                let Some(set) = f.targets.first() else { return };
                                set
                            }
                        };
                        pick.active = true;
                        pick.objects = set.objects;
                        cx.cs.pick = None;
                        let (mut min, max) = set.count;
                        if matches!(wait, Wait::Targets) {
                            min = min.max(1);
                        }
                        confirm_targets = max != 1 || min == 0;
                        answer = pick.targets(ui, st, clicks, min, max);
                    }
                    Wait::DevicePosition(kind) => {
                        pick.active = true;
                        pick.placing = true;
                        cx.cs.pick = None;
                        let bomb = kind.is_bomb();
                        ui.label(match (touch, bomb) {
                            (true, true) => "Tap the table in the direction of contact.",
                            (true, false) => "Tap the probe center on the table.",
                            (false, true) => "Click the table in the direction of contact.",
                            (false, false) => "Click the probe center on the table.",
                        });
                        ui.add(egui::Slider::new(&mut pick.heading, 0.0..=360.0).suffix("°"));
                        if let Some((mut x, mut y)) = pick.position {
                            ui.label(format!("{x:.1}, {y:.1} mm"));
                            if bomb && let Some(s) = st.ship(f.src.ship) {
                                x -= s.pose.x_mm();
                                y -= s.pose.y_mm();
                            }
                            choose(
                                ui,
                                t::CARD_CONFIRM,
                                Input::DevicePosition(icewing_core::geometry::Pose::from_mm(
                                    x,
                                    y,
                                    pick.heading,
                                )),
                            );
                        }
                    }
                    Wait::MoveReview { obstacle, .. } => {
                        choose(
                            ui,
                            if obstacle.is_some() {
                                "Resolve obstacle"
                            } else {
                                "Check difficulty"
                            },
                            Input::Done,
                        );
                    }
                    Wait::StartingDamage { .. } => {
                        choose(ui, "Deal facedown damage", Input::Done);
                    }
                    Wait::DiceReview { .. } => {
                        ui.label(
                            f.ctx
                                .rolled
                                .iter()
                                .map(|&face| t::face_short(face))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        );
                        choose(ui, t::COMBAT_DONE, Input::Done);
                    }
                    Wait::Inspect { n, roll: None, .. } => {
                        if answer_button(ui, Kind::Primary, "Examine facedown cards").clicked() {
                            cx.out.push(GameCmd::Roll(vec![RollSpec::Index { n: *n }]));
                        }
                    }
                    Wait::DealFaceup { n, roll: None, .. } => {
                        if answer_button(ui, Kind::Primary, "Deal faceup damage card").clicked() {
                            cx.out.push(GameCmd::Roll(vec![RollSpec::Index { n: *n }]));
                        }
                    }
                    Wait::GuessDial { ship } | Wait::Recommit { ship } => {
                        let reset = matches!(f.wait, Some((_, Wait::Recommit { .. })));
                        ui.label(if reset {
                            "Choose a new maneuver"
                        } else {
                            "Declare bearing and speed"
                        });
                        if let Some(c) = st.ship(*ship).and_then(|s| s.card.as_ref()) {
                            ui.horizontal_wrapped(|ui| {
                                for (i, d) in c.dial.iter().enumerate() {
                                    let m = d.maneuver;
                                    if ui.button(t::maneuver_name(&m)).clicked() {
                                        if reset {
                                            cx.out.push(GameCmd::CommitDial(*ship, m));
                                        } else {
                                            cx.out.push(GameCmd::Propose(
                                                icewing_core::Action::AbilityInput {
                                                    input: Input::Option(i as u8),
                                                },
                                            ));
                                        }
                                    }
                                }
                            });
                        }
                        if reset {
                            choose(ui, "Keep current dial", Input::Done);
                        }
                    }
                    Wait::ShowDial { ship } => {
                        ui.label(t::ship_label(st, *ship));
                        if ui.add(button(Kind::Primary, "Show dial")).clicked() {
                            cx.out.push(GameCmd::Reveal(*ship));
                        }
                    }
                    Wait::Option(_)
                        if let Some(options) =
                            icewing_core::rules::ability::decloak_options(st) =>
                    {
                        ui.label(format!("Decloak · {}", t::ship_label(st, f.src.ship)));
                        if let Some(index) = super::action_bar::card_decloak(
                            ui, st, f.src.ship, cx.preview, &options,
                        ) {
                            answer = Some(Input::Option(index));
                        }
                    }
                    Wait::Option(opts) if f.tractor_move() => {
                        ui.label("Tractor move");
                        for (row, pair) in opts.chunks(2).enumerate() {
                            if row == 1 {
                                ui.label("Barrel roll");
                            }
                            ui.columns(2, |cols| {
                                for (i, o) in pair.iter().enumerate() {
                                    choose(
                                        &mut cols[i],
                                        &o.label,
                                        Input::Option((2 * row + i) as u8),
                                    );
                                }
                            });
                        }
                    }
                    Wait::Option(opts) => {
                        if f.src.card == CardSlot::Tractor {
                            ui.label("Rotate after the tractor move?");
                        }
                        for (i, o) in opts.iter().enumerate() {
                            choose(ui, &o.label, Input::Option(i as u8));
                        }
                    }
                    Wait::YesNo(_) => {
                        let offer = lock_offer(st, cx.s.me());
                        if let Some((ship, target)) = offer {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(t::ship_label(st, ship))
                                        .font(th.body_strong())
                                        .color(th.col.accent),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(format!(
                                    "Acquire a lock on {}?",
                                    t::ship_label(st, target)
                                ))
                                .wrap(),
                            );
                        } else if let Some(ship) = f.ctx.each {
                            ui.strong(t::ship_label(st, ship));
                        }
                        ui.push_id((f.ctx.each, offer), |ui| {
                            choose(ui, t::CARD_YES, Input::Yes);
                            choose(ui, t::CARD_NO, Input::No);
                        });
                    }
                    Wait::Number(n) => {
                        ui.add(egui::Slider::new(&mut pick.number, 0..=*n));
                        choose(ui, t::CARD_CONFIRM, Input::Number(pick.number));
                    }
                    Wait::Repair { ship, what, .. } => {
                        if let Some(cmd) =
                            repair_buttons(ui, st, *ship, *what, !st.rolls.is_empty())
                        {
                            cx.out.push(cmd);
                        }
                    }
                    Wait::Card { ship, cards } | Wait::PayCard { ship, cards, .. } => {
                        if let Wait::PayCard { n, .. } = wait {
                            ui.label(t::pay_charges(*n));
                        }
                        if f.src.ship != *ship || f.src.card != CardSlot::Pilot {
                            w::muted(ui, &t::ship_label(st, *ship));
                        }
                        for &card in cards {
                            if let CardSlot::Upgrade(i) = card
                                && let Some(s) = st.ship(*ship)
                            {
                                let slot = CardSlotLocal::Upgrade(i);
                                choose(ui, card_view::caption(cx.pack, s, slot), Input::Card(card));
                                if let Some((_, n, max)) = super::card_dock::charges(s, slot) {
                                    w::unit_pips(
                                        ui,
                                        w::Unit::Charge,
                                        i32::from(n.max(max)),
                                        i32::from(n),
                                    );
                                }
                            } else {
                                choose(ui, &t::card_name(st, *ship, card), Input::Card(card));
                            }
                        }
                    }
                    Wait::Token {
                        ship, left, pay, ..
                    } => {
                        ui.label(format!(
                            "{} · {} × {left}",
                            t::ship_label(st, *ship),
                            if *pay { t::CARD_PAY } else { t::CARD_TOKEN }
                        ));
                        if *pay {
                            for (holder, token) in
                                icewing_core::rules::ability::shared_tokens(st, *ship)
                            {
                                let label = format!(
                                    "{} · {}",
                                    t::ship_label(st, holder),
                                    t::token_name(&token)
                                );
                                choose(ui, &label, Input::SharedToken(holder, token));
                            }
                        }
                        if let Some(s) = st.ship(*ship) {
                            for &token in s.tokens.keys() {
                                choose(ui, &t::token_name(&token), Input::Token(token));
                            }
                        }
                    }
                    Wait::Action { ship, .. }
                        if let Some(([icewing_core::state::ActionKind::Evade], difficulty)) =
                            super::action_bar::fixed_grant(st, *ship) =>
                    {
                        ui.label(t::ship_label(st, *ship));
                        if ui
                            .add(
                                button(Kind::Primary, "Perform Evade")
                                    .sym(super::icons::Sym::Evade, th.difficulty(difficulty)),
                            )
                            .clicked()
                        {
                            grant_action = Some(Action::PerformAction {
                                ship: *ship,
                                action: icewing_core::action::ShipAction::Evade,
                                difficulty,
                            });
                        }
                        choose(ui, "Skip Evade", Input::Done);
                    }
                    Wait::Action {
                        ship,
                        grant: Grant::Pinpoint { .. },
                        ..
                    } => {
                        ui.label("Tractor token gained. Rotate your turret.");
                        for facing in [TurretFacing::Left, TurretFacing::Front, TurretFacing::Right]
                        {
                            if st.ship(*ship).is_some_and(|s| s.turret != facing)
                                && choice_button(ui, &t::capitalize(t::turret_name(facing)))
                                    .clicked()
                            {
                                grant_action = Some(Action::PerformAction {
                                    ship: *ship,
                                    action: icewing_core::action::ShipAction::RotateArc(facing),
                                    difficulty: icewing_core::squad::Difficulty::White,
                                });
                            }
                        }
                    }
                    Wait::Attack { ship, .. } => {
                        ui.label(t::ship_label(st, *ship));
                        if let weapon @ super::console::Pick::CardAttack { card, .. } =
                            super::more::attack_pick(st, *ship)
                        {
                            let name = t::card_name(st, *ship, CardSlot::Upgrade(card));
                            if cx.cs.pick == Some(weapon) {
                                ui.label(format!("Choose a target for {name}."));
                            } else {
                                let verb = if touch { "Tap" } else { "Click" };
                                ui.label(format!(
                                    "{verb} {name} or use Attack, then choose a target."
                                ));
                            }
                        } else {
                            ui.label(t::CARD_ATTACK);
                        }
                        choose(ui, "Skip bonus attack", Input::Done);
                    }
                    Wait::Action { ship, kinds, .. }
                        if icewing_core::rules::coordinate_action(st).is_some() =>
                    {
                        ui.label(t::ship_label(st, *ship));
                        if kinds.as_ref().is_some_and(Vec::is_empty) {
                            ui.label("The ships have no actions in common.");
                        } else {
                            ui.label("Choose a coordinated action under Fly → Actions.");
                        }
                        choose(ui, "Skip coordinated action", Input::Done);
                    }
                    Wait::Action { ship, .. } => {
                        ui.label(t::ship_label(st, *ship));
                        if let Some(([icewing_core::state::ActionKind::Boost], difficulty)) =
                            super::action_bar::fixed_grant(st, *ship)
                        {
                            ui.label(t::MOVE_BOOST);
                            ui.horizontal_wrapped(|ui| {
                                for (label, mv) in crate::ship_moves::boosts(1) {
                                    if ui.add(button(Kind::Secondary, &label).small()).clicked() {
                                        grant_action = Some(Action::PerformAction {
                                            ship: *ship,
                                            action: icewing_core::action::ShipAction::Reposition(
                                                mv,
                                            ),
                                            difficulty,
                                        });
                                    }
                                }
                            });
                        } else {
                            ui.label(t::CARD_ACTION);
                        }
                        choose(ui, t::COMBAT_DONE, Input::Done);
                    }
                    Wait::Dice { face, count } => {
                        ui.label(format!(
                            "Select {count} × {} in the dice tray.",
                            t::face(*face)
                        ));
                        let label = format!("Confirm ({} / {count})", dice.len());
                        if ui.add(button(Kind::Primary, &label)).clicked() {
                            if dice.len() == usize::from(*count) {
                                answer = Some(Input::Dice(dice.to_vec()));
                            } else {
                                dice_error = Some("Select the indicated number of dice.");
                            }
                        }
                    }
                    Wait::Reroll { min, max, .. } => {
                        if answer_button(ui, Kind::Primary, &t::card_reroll(*min, *max)).clicked() {
                            match reroll(st, *who, dice) {
                                Ok(spec) => cx.out.push(GameCmd::Roll(vec![spec])),
                                Err(msg) => dice_error = Some(msg),
                            }
                        }
                        if *min == 0 {
                            choose(ui, t::COMBAT_DONE, Input::Done);
                        }
                    }
                    Wait::Illicit { reveal: false } => {
                        ui.label(t::CARD_HIDE_ILLICIT);
                        for option in icewing_core::rules::ability::illicit_options(st, f.src.ship)
                        {
                            if answer_button(ui, Kind::Secondary, &option.card.name).clicked() {
                                cx.out
                                    .push(GameCmd::CommitCondition(option.card.xws.clone()));
                            }
                        }
                    }
                    Wait::Illicit { reveal: true } => {
                        if let Some(input) = reveal_input(cx.s) {
                            if let Input::Reveal { xws, .. } = &input
                                && let Some(u) =
                                    icewing_core::rules::ability::illicit_options(st, f.src.ship)
                                        .find(|u| u.card.xws == *xws)
                            {
                                ui.label(&u.card.name);
                            }
                            choose(ui, t::CARD_REVEAL_ILLICIT, input);
                        } else {
                            ui.label(t::CARD_SECRET_MISSING);
                        }
                        choose(ui, t::COMBAT_DONE, Input::Done);
                    }
                    Wait::Special { id, .. } => {
                        use icewing_core::rules::cards::{SpecialId, ZAM_WESELL_SECRETS};
                        ui.label(t::CARD_SECRET);
                        if *id == SpecialId::ZamWesellSecretCondition {
                            for key in ZAM_WESELL_SECRETS {
                                if answer_button(ui, Kind::Secondary, t::condition_name(key))
                                    .clicked()
                                {
                                    cx.out.push(GameCmd::CommitCondition(key.into()));
                                }
                            }
                        } else if let Some(input) = reveal_input(cx.s) {
                            choose(ui, t::CARD_REVEAL, input);
                        } else {
                            ui.label(t::CARD_SECRET_MISSING);
                        }
                        if f.mode == icewing_core::ability::Mode::May {
                            choose(ui, t::COMBAT_DONE, Input::Done);
                        }
                    }
                    _ => {}
                }
            });
            if confirm_targets && ui.add(button(Kind::Primary, t::CARD_CONFIRM)).clicked() {
                answer = Some(pick.selection());
            }
        });
    });
    if let Some(msg) = dice_error {
        cx.toast(msg);
    } else if let Some(action) = grant_action {
        cx.propose(action);
    } else if let Some(input) = answer {
        cx.out
            .push(GameCmd::Propose(Action::AbilityInput { input }));
    }
}

pub fn reveal_input(s: &icewing_net::Session) -> Option<Input> {
    s.reveal_card_input()
}

pub fn reroll(
    st: &icewing_core::state::GameState,
    me: icewing_core::state::PlayerId,
    dice: &[u8],
) -> std::result::Result<RollSpec, &'static str> {
    let f = st.abilities.runs.last().ok_or("no card reroll")?;
    let source = ModSource::Card {
        card: f.src.card,
        ability: f.src.ability,
    };
    Ok(RollSpec::ModReroll {
        source,
        dice: icewing_core::rules::reroll_dice(st, me, source, dice).map_err(t::mod_denied)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "wymaga ICEWING_TEST_PACK z kartami XWA"]
    fn triple_zero_and_asajj_identify_the_selected_scout() {
        use icewing_core::geometry::Pose;
        use icewing_core::rules::ability::choice_target;
        use icewing_core::state::{Phase, Token};
        use icewing_core::{GameId, apply};
        let dir = std::path::PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap());
        let pack = crate::pack::Pack::new(None, icewing_update::Store::from_bundle(&dir).unwrap());
        let spawn = |player, list| {
            let (_, resolved) =
                icewing_data::squad::import(list, pack.data().unwrap(), None).unwrap();
            Action::SpawnSquad {
                player,
                squad: resolved.squad,
            }
        };
        let host = PlayerId::Host;
        let guest = PlayerId::Guest;
        let scouts = include_str!("../../../../docs/scripts/uip-thread-tracers.json");
        let asajj = include_str!("../../../../docs/scripts/uip-ability-asajj.json");
        let place = |object, pose| Action::SetPose { object, pose };
        let mut st = GameState::new(GameId([7; 16]));
        for (actor, action) in [
            (host, spawn(host, scouts)),
            (guest, spawn(guest, asajj)),
            (host, place(1, Pose::new(-90000, -65000, 0))),
            (host, place(2, Pose::new(90000, -65000, 0))),
            (host, place(3, Pose::new(0, -105000, 0))),
            (guest, place(4, Pose::new(0, 60000, 180000))),
            (
                host,
                Action::SetPhase {
                    phase: Phase::Engagement,
                    round: 1,
                },
            ),
            (
                host,
                Action::AddToken {
                    ship: 3,
                    token: Token::Focus,
                },
            ),
        ] {
            apply(&mut st, actor, &action).unwrap();
        }
        for (card, name, id, answer) in [
            (CardSlot::Upgrade(0), "0-0-0", 2, 1),
            (CardSlot::Pilot, "Asajj Ventress", 3, 0),
        ] {
            let click = Action::UseCardAbility {
                ship: 4,
                card,
                ability: 0,
            };
            apply(&mut st, guest, &click).unwrap();
            assert_eq!(choice_target(&st, host), None);
            if card == CardSlot::Pilot {
                let mut automatic = st.clone();
                let pick = Action::AbilityInput {
                    input: Input::Ships(vec![2]),
                };
                let events = apply(&mut automatic, guest, &pick).unwrap();
                assert_eq!(choice_target(&automatic, host), None);
                let lines = t::describe(
                    &t::PlayerNames::default(),
                    &automatic,
                    guest,
                    &pick,
                    &events,
                );
                assert_eq!(
                    lines[1].1,
                    "Asajj Ventress · +stress (1) → #2 Onyx Squadron Scout 2"
                );
            }
            let select = Action::AbilityInput {
                input: Input::Ships(vec![id]),
            };
            let events = apply(&mut st, guest, &select).unwrap();
            assert_eq!(choice_target(&st, host), Some(id));
            assert_eq!(choice_target(&st, guest), None);
            let lines = t::describe(&t::PlayerNames::default(), &st, guest, &select, &events);
            let label = format!("#{id} Onyx Squadron Scout {id}");
            assert!(lines.contains(&(t::LineKind::Action, format!("{name} targets {label}"))));
            assert_eq!(
                t::rule_reason(&st, &icewing_core::rules::RuleError::Pending { ship: 4 }),
                format!("{label} · decision pending")
            );
            apply(
                &mut st,
                host,
                &Action::AbilityInput {
                    input: Input::Option(answer),
                },
            )
            .unwrap();
            assert_eq!(choice_target(&st, host), None);
            st.validate().unwrap();
        }
        assert_eq!(st.ships[&4].token_count(Token::Calculate), 1);
        assert_eq!(st.ships[&3].token_count(Token::Focus), 0);
    }

    #[test]
    fn chat_keeps_cancel_for_the_same_undoable_click_only() {
        use icewing_core::{log::LogEntry, state::UndoEntry};
        let mut st = GameState::new(icewing_core::GameId([1; 16]));
        let me = PlayerId::Host;
        let click = Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        };
        let mut log = vec![LogEntry {
            seq: 1,
            actor: me,
            action: click.clone(),
            hash_after: [0; 32],
        }];
        st.seq = 1;
        st.players[0].undo.push(UndoEntry {
            seq: 1,
            ops: vec![],
        });
        for actor in PlayerId::ALL {
            log.push(
                icewing_core::log::execute(&mut st, actor, Action::Chat { text: "OK".into() })
                    .unwrap()
                    .0,
            );
            assert!(can_cancel_click(&st, &log, me, &click));
        }
        assert!(!can_cancel_click(&st, &log, PlayerId::Guest, &click));
        log.push(LogEntry {
            seq: 4,
            actor: me,
            action: Action::Undo,
            hash_after: [0; 32],
        });
        assert!(!can_cancel_click(&st, &log, me, &click));
    }

    #[test]
    fn chat_preserves_card_input_until_the_table_changes() {
        let mut st = GameState::new(icewing_core::GameId([2; 16]));
        let mut pick = Picking::default();
        pick.select(3, 2);
        pick.placing = true;
        pick.position = Some((1., 2.));
        let mut clicks = vec![TargetClick {
            target: 4,
            shift: false,
        }];
        for actor in PlayerId::ALL {
            icewing_core::apply(&mut st, actor, &Action::Chat { text: "OK".into() }).unwrap();
            pick.sync(&st, &mut clicks);
            assert_eq!(pick.ships, [3]);
            assert_eq!(pick.position, Some((1., 2.)));
            assert_eq!(clicks.len(), 1);
        }
        st.seq += 1;
        pick.sync(&st, &mut clicks);
        assert!(pick.ships.is_empty() && pick.position.is_none() && clicks.is_empty());
    }

    #[test]
    fn tracers_identifies_each_ship_separately_and_keeps_the_defender() {
        use icewing_core::rules::ability::{AbilityRef, Frame, RunCtx};
        use icewing_core::state::GameId;
        let mut st = GameState::new(GameId([7; 16]));
        let me = PlayerId::Guest;
        let mut ctx = RunCtx::default();
        ctx.attack = Some((1, 9));
        ctx.each = Some(1);
        st.abilities.runs.push(Frame {
            src: AbilityRef {
                ship: 1,
                card: CardSlot::Upgrade(0),
                ability: 0,
            },
            owner: me,
            root: false,
            mode: Default::default(),
            ctx,
            targets: vec![],
            started: true,
            cost: vec![],
            steps: vec![],
            pc: 0,
            each: vec![2],
            wait: Some((
                me,
                Wait::YesNo(vec![Step::Lock(LockOp::Acquire {
                    who: ShipRef::Each,
                    on: ShipRef::Defender,
                })]),
            )),
        });
        assert_eq!(lock_offer(&st, me), Some((1, 9)));
        assert_eq!(lock_offer(&st, me.opponent()), None);
        st.abilities.runs[0].ctx.each = Some(2);
        assert_eq!(lock_offer(&st, me), Some((2, 9)));
        assert_eq!(
            t::rule_reason(&st, &icewing_core::rules::RuleError::Pending { ship: 1 }),
            "#2 · decision pending"
        );
        st.abilities.runs[0].wait = Some((me, Wait::YesNo(vec![])));
        assert_eq!(lock_offer(&st, me), None);
    }

    #[test]
    fn repair_buttons_submit_damage_index_or_draw_the_hidden_group() {
        use icewing_core::geometry::{BaseSize, Pose};
        use icewing_core::state::{DamageCard, DamageKind, GameId, PlayerId};
        let mut st = GameState::new(GameId([3; 16]));
        icewing_core::apply(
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
        let up = DamageCard {
            kind: Some(DamageKind::ConsoleFire),
            faceup: true,
        };
        let down = DamageCard {
            kind: Some(DamageKind::DisabledPowerRegulator),
            faceup: false,
        };
        st.ships.get_mut(&1).unwrap().damage = vec![up, down, up, down];
        assert_eq!(t::card_name(&st, 1, CardSlot::Damage(1)), "damage card");
        let click_last = |what, busy| {
            let ctx = egui::Context::default();
            ctx.set_fonts(theme::fonts(None));
            let frame = |events| {
                let mut last = egui::Pos2::ZERO;
                let mut answer = None;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(250.);
                        answer = repair_buttons(ui, &st, 1, what, busy);
                        last = ui.min_rect().left_bottom() + egui::vec2(12., -12.);
                    },
                );
                output.textures_delta.clear();
                (last, answer)
            };
            let pos = frame(vec![]).0;
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), event(true)]);
            frame(vec![event(false)]).1
        };
        assert!(matches!(
            click_last(RepairSel::Faceup, false),
            Some(GameCmd::Propose(Action::AbilityInput {
                input: Input::Card(CardSlot::Damage(2))
            }))
        ));
        assert!(matches!(click_last(RepairSel::Any, false),
            Some(GameCmd::Roll(v)) if v == [RollSpec::Index{n:2}]));
        assert!(click_last(RepairSel::Facedown, true).is_none());
    }

    #[test]
    fn remove_last_target_without_changing_the_order() {
        let st = GameState::new(icewing_core::GameId([0; 16]));
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let mut pick = Picking {
            ships: vec![3, 1, 2],
            ..Default::default()
        };
        let mut frame = |events| {
            let mut last = egui::Pos2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(250.);
                    assert_eq!(pick.targets(ui, &st, vec![], 1, 3), None);
                    let half = theme::of(ui).size.control_h * 0.5;
                    last = ui.min_rect().left_bottom() + egui::vec2(half, -half);
                },
            );
            output.textures_delta.clear();
            last
        };
        let pos = frame(vec![]);
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), event(true)]);
        frame(vec![event(false)]);
        assert_eq!(pick.selection(), Input::Ships(vec![3, 1]));
    }

    #[test]
    fn single_target_is_immediate_and_multiple_targets_keep_click_order() {
        let mut pick = Picking::default();
        assert_eq!(pick.select(4, 1), Some(Input::Ships(vec![4])));
        for id in [3, 1, 2, 1] {
            assert_eq!(pick.select(id, 3), None);
        }
        assert_eq!(pick.ships, [3, 2]);
    }
}
