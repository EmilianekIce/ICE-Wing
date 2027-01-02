//! Konsola obowiązkowego ataku. Źródłem kroku i wyników jest stan po zatwierdzeniu akcji.
use super::{
    anim,
    console::Takeover,
    icons::Sym,
    theme,
    tutorial::{Target, mark},
    widgets::{self as w, Kind, button},
};
use crate::{
    dice3d::{DiceTable, TrayId, TrayViews, VIEW_H, VIEW_W},
    game::{Game, GameCmd, GameInbox, Toast},
    text as t,
};
use bevy::prelude::*;
use bevy_egui::egui::{self, RichText, Ui, vec2};
use icewing_core::{
    action::Action,
    geometry::ObjectId,
    rules,
    state::{
        AttackStep, Counter, DieFace, GameState, ModSource, PlayerId, RollId, RollOutcome,
        RollSpec, Token,
    },
};

pub const PANEL: Takeover = Takeover {
    id: "combat",
    priority: 100,
    active: |world| {
        world
            .resource::<Game>()
            .state()
            .is_some_and(|s| !s.mission.finished() && s.attack.is_some())
    },
    ui: panel,
};

#[derive(Resource, Default)]
pub struct Selection {
    key: Option<(icewing_core::GameId, u64, AttackStep, u16, RollId)>,
    // Sprawdzenie przejścia wykonuje reducer na kopii. Wystarczy raz na wpis logu.
    checked: Option<(icewing_core::GameId, u64, PlayerId)>,
    reason: Option<String>,
    pub(crate) dice: Vec<u8>,
}
impl Selection {
    pub fn sync(&mut self, st: &GameState) {
        let key = st
            .attack
            .as_ref()
            .and_then(|a| Some((st.game_id, a.seq, a.step, a.mods, rules::dice_target(st)?.0)));
        if self.key != key {
            self.key = key;
            self.dice.clear();
        }
    }

    fn toggle(&mut self, die: u8) {
        match self.dice.binary_search(&die) {
            Ok(i) => {
                self.dice.remove(i);
            }
            Err(i) => self.dice.insert(i, die),
        }
    }
}

fn may_select(st: &GameState, me: PlayerId, roll: RollId) -> bool {
    use rules::ability::Wait;
    if !rules::dice_target(st).is_some_and(|(r, _)| r == roll) {
        return false;
    }
    match st.abilities.runs.last().and_then(|f| f.wait.as_ref()) {
        Some((who, Wait::Dice { .. } | Wait::Reroll { roll: None, .. })) => *who == me,
        Some((_, Wait::Attack { .. })) | None => {
            st.attack.as_ref().is_some_and(|a| a.step.is_modify())
                && rules::step_player(st) == Some(me)
        }
        _ => false,
    }
}

pub fn modification(
    st: &GameState,
    me: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> std::result::Result<GameCmd, &'static str> {
    match source {
        ModSource::Token(Token::Lock { .. }) | ModSource::Card { .. } => {
            let dice = rules::reroll_dice(st, me, source, dice).map_err(t::mod_denied)?;
            Ok(GameCmd::Roll(vec![RollSpec::ModReroll { source, dice }]))
        }
        ModSource::Token(Token::Evade | Token::Calculate)
        | ModSource::Force
        | ModSource::AncientKnowledge
        | ModSource::Commando
            if dice.len() != 1 =>
        {
            Err(t::mod_denied(rules::ModDenied::SelectOneDie))
        }
        _ => Ok(GameCmd::Propose(Action::ModifyDice {
            source,
            dice: dice.to_vec(),
        })),
    }
}

pub fn advance(st: &GameState) -> Option<GameCmd> {
    use AttackStep::*;
    if st.abilities.damage_review.is_some() {
        return None;
    }
    let a = st.attack.as_ref()?;
    let spec = match a.step {
        RollAttack | ExtraAttack(_) => RollSpec::Attack {
            count: rules::attack_dice(st),
        },
        RollDefense | ExtraDefense(_) => RollSpec::Defense {
            count: rules::defense_dice(st),
        },
        DefenderAfterNeutralize => {
            let r = rules::outcome(st)?;
            RollSpec::Damage {
                ship: a.defender,
                hits: r.hits,
                crits: r.crits,
            }
        }
        Damage => return None,
        _ => return Some(GameCmd::Propose(Action::EndDiceStep)),
    };
    if matches!(
        spec,
        RollSpec::Attack { count: 0 } | RollSpec::Defense { count: 0 }
    ) {
        return Some(GameCmd::Propose(Action::EndDiceStep));
    }
    Some(GameCmd::Roll(vec![spec]))
}

struct Panel<'a> {
    st: &'a GameState,
    names: &'a t::PlayerNames,
    me: PlayerId,
    table: &'a DiceTable,
    views: Option<&'a TrayViews>,
    ready: bool,
    selection: &'a mut Selection,
    cmd: Option<GameCmd>,
    error: Option<&'static str>,
}

const COLUMN_GAP: f32 = 8.;

fn combat_columns(available: f32) -> (f32, f32, f32) {
    let mid = 146.;
    let width = available.max(488.);
    (width, mid, (width - mid - COLUMN_GAP * 2.) / 2.)
}

/// Wskaźnik przedstawia bieżący etap ataku, także gdy pominięto rzut zerem kości.
fn phase_index(step: AttackStep) -> usize {
    use AttackStep::*;
    match step {
        RollAttack | ExtraAttack(_) | DefenderModifiesAttack | AttackerModifiesAttack => 0,
        RollDefense | ExtraDefense(_) | AttackerModifiesDefense | DefenderModifiesDefense => 1,
        AttackerBeforeNeutralize
        | DefenderBeforeNeutralize
        | DefenderNeutralizing
        | AttackerAfterNeutralize
        | DefenderAfterNeutralize
        | Damage => 2,
    }
}

fn panel(world: &mut World, ui: &mut Ui) {
    let (cmd, error) = world.resource_scope(|world, mut selection: Mut<Selection>| {
        let g = world.resource::<Game>();
        let Some(s) = g.session.as_ref() else {
            return (None, None);
        };
        let st = s.state();
        let Some(a) = st.attack.as_ref() else {
            return (None, None);
        };
        selection.sync(st);
        let table = world.resource::<DiceTable>();
        let ready = Game::can_roll(s)
            && g.dice_queue.is_empty()
            && st.rolls.is_empty()
            && [a.attack_roll, a.defense_roll]
                .into_iter()
                .flatten()
                .all(|id| table.settled(id));
        let mut p = Panel {
            st,
            names: &g.names,
            me: s.me(),
            table,
            views: world.get_resource::<TrayViews>(),
            ready,
            selection: &mut selection,
            cmd: None,
            error: None,
        };
        if crate::mobile::touch_ui() {
            egui::ScrollArea::vertical()
                .id_salt(("touch_combat", a.seq, a.step))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Keep the manual Roll / Done button beside the phase. Leave
                    // room for at least three 42 pt dice in each tray.
                    ui.spacing_mut().item_spacing = vec2(6., 3.);
                    ui.spacing_mut().interact_size.y = 20.;
                    ui.set_width((ui.available_width() - 8.).max(1.));
                    if ui.available_width() >= 304. {
                        ui.columns(2, |cols| {
                            if cols[0].vertical_centered(|ui| p.progress(ui)).inner {
                                cols[1].vertical_centered(|ui| p.controls(ui));
                            }
                        });
                        ui.columns(2, |cols| {
                            p.side(&mut cols[0], a.attacker, a.attack_roll, TrayId::Attack);
                            p.side(&mut cols[1], a.defender, a.defense_roll, TrayId::Defense);
                        });
                    } else {
                        ui.vertical_centered(|ui| p.center(ui));
                        p.side(ui, a.attacker, a.attack_roll, TrayId::Attack);
                        p.side(ui, a.defender, a.defense_roll, TrayId::Defense);
                    }
                });
            return (p.cmd, p.error);
        }
        let (width, mid, side) = combat_columns(ui.available_width());
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(COLUMN_GAP, 4.0);
                ui.set_width(width);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(side, 148.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(side);
                            p.side(ui, a.attacker, a.attack_roll, TrayId::Attack);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(mid, 148.),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.set_width(mid);
                            p.center(ui);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(side, 148.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(side);
                            p.side(ui, a.defender, a.defense_roll, TrayId::Defense);
                        },
                    );
                });
            });
        (p.cmd, p.error)
    });
    if let Some(cmd) = cmd {
        world.resource_mut::<GameInbox>().0.push(cmd);
    }
    if let Some(text) = error {
        world.resource_mut::<Game>().toasts.push(Toast {
            text: text.into(),
            left: 3.0,
        });
    }
}

impl Panel<'_> {
    fn center(&mut self, ui: &mut Ui) {
        if self.progress(ui) {
            self.controls(ui);
        }
    }

    fn progress(&self, ui: &mut Ui) -> bool {
        let a = self.st.attack.as_ref().unwrap();
        let th = theme::get();
        ui.add_space(5.0);
        let (rail, _) = ui.allocate_exact_size(vec2(122., 3.), egui::Sense::hover());
        let at = anim::tween(
            ui.ctx(),
            ui.id().with("combat_phase"),
            phase_index(a.step) as f32,
            th.dur.normal,
        );
        let segment = |i| egui::Rect::from_min_size(rail.min + vec2(42. * i, 0.), vec2(38., 3.));
        for i in 0..3 {
            ui.painter()
                .rect_filled(segment(i as f32), 2., th.col.border);
        }
        ui.painter().rect_filled(segment(at), 2., th.col.accent);
        w::caption(
            ui,
            &format!(
                "#{} → #{}  ·  {}",
                a.attacker,
                a.defender,
                t::combat_range(a.range)
            ),
        );
        ui.label(RichText::new(t::combat_step(a.step)).font(th.font_strong(14.)));
        if rules::ability::blocks_attack(self.st).is_some() {
            return false;
        }
        if self.ready
            && a.step.unpaired()
            && let Some(r) = a.result
        {
            ui.label(RichText::new(t::combat_unpaired(&r)).font(th.small_strong()));
        } else if self.ready
            && matches!(
                a.step,
                AttackStep::AttackerModifiesDefense
                    | AttackStep::DefenderModifiesDefense
                    | AttackStep::AttackerAfterNeutralize
                    | AttackStep::DefenderAfterNeutralize
            )
            && let Some(r) = a.result.or_else(|| rules::outcome(self.st))
        {
            ui.label(RichText::new(t::combat_result(&r)).font(th.small_strong()));
        }
        true
    }

    fn controls(&mut self, ui: &mut Ui) {
        let a = self.st.attack.as_ref().unwrap();
        let th = theme::get();
        if !crate::mobile::touch_ui() {
            ui.add_space(6.0);
        }
        // Zastąpienie karty obrażeń może należeć do innego gracza niż
        // bieżący krok ataku, np. do Kylo po Apply damage obrońcy.
        if let Some(review) = &self.st.abilities.damage_review {
            if review.player == Some(self.me) {
                ui.strong("Your decision");
            } else {
                w::muted(ui, t::WAITING_OPPONENT);
            }
            return;
        }
        let can_reopen = self.ready
            && self.st.player(self.me).undo.last().is_some_and(|entry| {
                entry.ops.iter().any(|op| {
                    let icewing_core::state::UndoOp::Attack {
                        before: Some(before),
                        after: Some(after),
                    } = op
                    else {
                        return false;
                    };
                    before.step.is_modify() && before.step != after.step && **after == *a
                })
            });
        if can_reopen
            && rules::validate_live(self.st, self.me, &Action::Undo).is_ok()
            && ui.small_button("Back to modifiers").clicked()
        {
            self.cmd = Some(GameCmd::Propose(Action::Undo));
            return;
        }
        if super::dice::required_roll(self.st).is_some() {
            return;
        }
        let Some(player) = rules::step_player(self.st) else {
            w::muted(ui, t::WAITING_OPPONENT);
            return;
        };
        if player != self.me {
            let waiting = format!("Waiting for {}", self.names.get(player));
            ui.add(
                egui::Label::new(
                    RichText::new(&waiting)
                        .font(th.body_strong())
                        .color(th.col.text_muted),
                )
                .truncate(),
            )
            .on_hover_text(waiting);
        } else if let Some(cmd) = advance(self.st) {
            let nick = self.names.get(player);
            ui.add(
                egui::Label::new(
                    RichText::new(nick)
                        .font(th.body_strong())
                        .color(th.player(player.index() + 1)),
                )
                .truncate(),
            )
            .on_hover_text(nick);
            let extra;
            let (label, target) = match (&cmd, a.step) {
                (GameCmd::Roll(_), AttackStep::ExtraAttack(n) | AttackStep::ExtraDefense(n)) => {
                    extra = format!("Roll +{n}");
                    (extra.as_str(), Target::Roll)
                }
                (GameCmd::Roll(_), AttackStep::RollAttack | AttackStep::RollDefense) => {
                    (t::ROLL, Target::Roll)
                }
                (GameCmd::Roll(_), AttackStep::DefenderAfterNeutralize) => {
                    (t::APPLY_DAMAGE, Target::Damage)
                }
                _ => (t::COMBAT_DONE, Target::Done),
            };
            let key = (self.st.game_id, self.st.seq, self.me);
            if self.ready && self.selection.checked != Some(key) {
                let roll;
                let action = match &cmd {
                    GameCmd::Roll(specs) => {
                        roll = Action::RollCommit {
                            spec: specs[0].clone(),
                            commit: [0; 32],
                        };
                        &roll
                    }
                    GameCmd::Propose(act) => act,
                    _ => unreachable!(),
                };
                self.selection.checked = Some(key);
                self.selection.reason = rules::check(self.st, self.me, action)
                    .err()
                    .map(|e| t::blocked_reason(self.st, &e));
            }
            let why = if self.ready {
                self.selection.reason.as_deref()
            } else {
                Some(t::DICE_BUSY)
            };
            let response = ui.add(button(Kind::Primary, label).min_width(124.0).disabled(why));
            if why.is_none() {
                mark(ui, target, response.rect);
                if response.clicked() {
                    self.cmd = Some(cmd);
                }
            }
        }
    }

    fn side(&mut self, ui: &mut Ui, id: ObjectId, roll: Option<RollId>, tray: TrayId) {
        let th = theme::get();
        let tone = if tray == TrayId::Attack {
            th.col.danger
        } else {
            th.col.success
        };
        let frame = egui::Frame::new()
            .fill(th.col.sunken)
            .corner_radius(th.panel_radius())
            .stroke(egui::Stroke::new(
                1.,
                th.col.border.lerp_to_gamma(tone, 0.44),
            ))
            .inner_margin(egui::Margin::same(7));
        let inner = ui.available_width() - frame.total_margin().sum().x;
        frame.show(ui, |ui| {
            ui.set_width(inner);
            if !crate::mobile::touch_ui() {
                ui.set_min_height(146.);
            }
            self.tray(ui, id, roll, tray);
        });
    }

    fn tray(&mut self, ui: &mut Ui, id: ObjectId, roll: Option<RollId>, tray: TrayId) {
        let Some(owner) = self.st.unit_owner(id) else {
            return;
        };
        let a = self.st.attack.as_ref().unwrap();
        let th = theme::get();
        let red = tray == TrayId::Attack;
        let color = if red { th.col.danger } else { th.col.success };
        let name = if red { t::TRAY_ATTACK } else { t::TRAY_DEFENSE };
        let faces = roll
            .and_then(|r| self.st.roll_results.get(&r))
            .and_then(|r| match &r.outcome {
                RollOutcome::Dice { faces, .. } => Some(faces),
                _ => None,
            });
        let count = faces.map_or_else(
            || {
                usize::from(if red {
                    rules::attack_dice(self.st)
                } else {
                    rules::defense_dice(self.st)
                })
            },
            Vec::len,
        );
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{name}  {count}"))
                    .font(th.body_strong())
                    .color(color),
            );
            ui.add(
                egui::Label::new(RichText::new(t::ship_label(self.st, id)).font(th.body_strong()))
                    .truncate(),
            )
            .on_hover_text(if red {
                t::weapon_label(self.st, id, a.weapon)
            } else {
                t::ship_label(self.st, id)
            });
        });
        let active = if a.step.defender_acts() {
            a.defender
        } else {
            a.attacker
        };
        let mine = owner == self.me;
        let modify = mine
            && self.ready
            && active == id
            && a.step.is_modify()
            && rules::ability::blocks_attack(self.st).is_none();
        ui.horizontal_top(|ui| {
            let tray_width = (ui.available_width() * 0.50).clamp(66.0, 138.0);
            let size = vec2(tray_width, tray_width * VIEW_H / VIEW_W);
            if let Some(v) = self.views
                && roll.is_some()
                && self.table.has_dice(tray)
            {
                ui.add(
                    egui::Image::new((v.texture(tray), size)).corner_radius(th.control_radius()),
                );
            } else if !crate::mobile::touch_ui() {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, th.control_radius(), color.gamma_multiply(0.12));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    count.to_string(),
                    th.number(),
                    color,
                );
            }
            if let (Some(roll), Some(faces)) = (roll, faces)
                && self.table.settled(roll)
            {
                let can_pick = self.ready && may_select(self.st, self.me, roll);
                let width = ui.available_width().max(58.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, &face) in faces.iter().enumerate() {
                            let die = i as u8;
                            let selected = can_pick && self.selection.dice.contains(&die);
                            let sense = if can_pick {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            };
                            let side = if crate::mobile::touch_ui() { 42. } else { 26. };
                            let (rect, r) = ui.allocate_exact_size(vec2(side, side), sense);
                            let r = if can_pick {
                                r.on_hover_cursor(egui::CursorIcon::PointingHand)
                            } else {
                                r
                            };
                            let ht = anim::open_for(
                                ui.ctx(),
                                r.id.with("focus"),
                                can_pick && r.hovered(),
                                th.dur.fast,
                            );
                            let chosen = anim::open_for(
                                ui.ctx(),
                                r.id.with("chosen"),
                                selected,
                                th.dur.normal,
                            );
                            let rect = rect.translate(vec2(0., -ht.max(chosen)));
                            ui.painter().rect_filled(
                                rect,
                                5,
                                color.gamma_multiply(0.2 + ht * 0.15 + chosen * 0.15),
                            );
                            if ht.max(chosen) > 0. {
                                ui.painter().rect_stroke(
                                    rect,
                                    5,
                                    egui::Stroke::new(
                                        1. + chosen,
                                        anim::fade(th.col.accent_hover, ht.max(chosen)),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let sym = match face {
                                DieFace::Hit => Some(Sym::Hit),
                                DieFace::Crit => Some(Sym::Crit),
                                DieFace::Focus => Some(Sym::Focus),
                                DieFace::Evade => Some(Sym::Evade),
                                DieFace::Blank => None,
                            };
                            if let Some(sym) = sym {
                                w::paint_sym(ui.painter(), rect.shrink(4.), sym, color);
                            } else {
                                ui.painter().circle_stroke(rect.center(), 5., (1.5, color));
                            }
                            if can_pick && r.clicked() {
                                self.selection.toggle(die);
                            }
                            let rerolled = i < 16 && a.rerolled[usize::from(!red)] & (1 << i) != 0;
                            if rerolled {
                                ui.painter().circle_filled(
                                    rect.right_bottom() - vec2(4., 4.),
                                    2.,
                                    th.col.text,
                                );
                            }
                            let status = if rerolled { " · rerolled" } else { "" };
                            r.on_hover_text(format!("#{} · {}{status}", i + 1, t::face(face)));
                        }
                    });
                    if can_pick {
                        let label = if self.selection.dice.is_empty() {
                            "Select dice".into()
                        } else {
                            format!("{} selected", self.selection.dice.len())
                        };
                        ui.label(RichText::new(label).font(th.small()).color(th.col.accent));
                    }
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3., 3.);
            let mut use_source = |source| {
                if modify {
                    match modification(self.st, self.me, source, &self.selection.dice) {
                        Ok(cmd) => self.cmd = Some(cmd),
                        Err(msg) => self.error = Some(msg),
                    }
                } else if mine {
                    self.error = Some(if self.ready {
                        t::mod_denied(rules::ModDenied::WrongStep)
                    } else {
                        t::DICE_BUSY
                    });
                }
            };
            let Some(ship) = self.st.ship(id) else {
                if red
                    && self.st.devices.remote(id).is_some_and(|d| d.kind.is_team())
                    && ui
                        .add(button(Kind::Ghost, "Commando team").small())
                        .clicked()
                {
                    use_source(ModSource::Commando);
                }
                return;
            };
            let mut resource = |source, sym, n: u16, label: String| {
                let color = if sym == Sym::Force {
                    th.difficulty(icewing_core::squad::Difficulty::Purple)
                } else {
                    w::token_color(th, sym)
                };
                let text = if n > 1 || source == ModSource::Force {
                    n.to_string()
                } else {
                    String::new()
                };
                let btn = if crate::mobile::touch_ui() {
                    button(Kind::Secondary, &text).min_width(44.)
                } else {
                    button(Kind::Ghost, &text).small()
                };
                if ui.add(btn.sym(sym, color)).on_hover_text(label).clicked() {
                    use_source(source);
                }
            };
            for (tok, &n) in &ship.tokens {
                resource(
                    ModSource::Token(*tok),
                    Sym::token(tok),
                    n,
                    t::token_tip(self.names, self.st, id, *tok),
                );
            }
            if crate::abilities_ui::has_force(ship) {
                resource(
                    ModSource::Force,
                    Sym::Force,
                    ship.counter(Counter::Force),
                    t::counter_name(Counter::Force).into(),
                );
            }
            // Stan karty widzą obie strony przez cały atak, bez wyróżniania okna.
            if self.st.mission.knows(id)
                && ui
                    .add(button(Kind::Ghost, t::ANCIENT_KNOWLEDGE).small())
                    .clicked()
            {
                use_source(ModSource::AncientKnowledge);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Script, Step};
    use icewing_core::state::AttackStep::*;
    use icewing_core::{GameId, apply};

    fn attack() -> GameState {
        let mut st = GameState::new(GameId([7; 16]));
        let script =
            Script::parse(include_str!("../../../../docs/scripts/e12b-no-pack.ron")).unwrap();
        for step in script.steps {
            let (who, step) = match step {
                Step::Guest(s) => (PlayerId::Guest, *s),
                s => (PlayerId::Host, s),
            };
            match step {
                Step::Act(a) => {
                    apply(&mut st, who, &a).unwrap();
                }
                Step::Engage { ship, target, .. } => {
                    apply(
                        &mut st,
                        who,
                        &Action::Engage {
                            ship,
                            target,
                            weapon: Default::default(),
                        },
                    )
                    .unwrap();
                    return st;
                }
                _ => {}
            }
        }
        panic!("no attack in fixture")
    }
    #[test]
    fn both_players_get_their_manual_steps() {
        let mut st = attack();
        assert!(matches!(advance(&st),Some(GameCmd::Roll(v)) if v==[RollSpec::Attack{count:3}]));
        for (step, owner) in [
            (DefenderModifiesAttack, PlayerId::Guest),
            (AttackerModifiesAttack, PlayerId::Host),
            (AttackerModifiesDefense, PlayerId::Host),
            (DefenderModifiesDefense, PlayerId::Guest),
            (AttackerBeforeNeutralize, PlayerId::Host),
            (DefenderBeforeNeutralize, PlayerId::Guest),
            (DefenderNeutralizing, PlayerId::Guest),
            (AttackerAfterNeutralize, PlayerId::Host),
        ] {
            st.attack.as_mut().unwrap().step = step;
            assert_eq!(rules::step_player(&st), Some(owner));
            assert!(matches!(
                advance(&st),
                Some(GameCmd::Propose(Action::EndDiceStep))
            ));
        }
        st.attack.as_mut().unwrap().step = ExtraAttack(1);
        assert!(matches!(advance(&st),Some(GameCmd::Roll(v)) if v==[RollSpec::Attack{count:1}]));
        st.attack.as_mut().unwrap().step = ExtraDefense(1);
        assert!(matches!(advance(&st),Some(GameCmd::Roll(v)) if v==[RollSpec::Defense{count:1}]));
        st.attack.as_mut().unwrap().step = RollDefense;
        assert!(matches!(advance(&st),Some(GameCmd::Roll(v)) if v==[RollSpec::Defense{count:2}]));
        let a = st.attack.as_mut().unwrap();
        a.step = DefenderAfterNeutralize;
        a.result = Some(Default::default());
        assert_eq!(rules::step_player(&st), Some(PlayerId::Guest));
        assert!(
            matches!(advance(&st),Some(GameCmd::Roll(v)) if v==[RollSpec::Damage{ship:2,hits:0,crits:0}])
        );
        st.attack.as_mut().unwrap().step = Damage;
        assert!(advance(&st).is_none());
    }
    #[test]
    fn combat_trays_share_the_available_width_even_on_small_screens() {
        for available in [488., 502., 554., 616., 711., 731.] {
            let (w, mid, side) = combat_columns(available);
            assert_eq!(w, available);
            assert_eq!(side * 2. + mid + 2. * COLUMN_GAP, w);
            assert!(mid >= 124.);
            let inner = side - 16.;
            let preview = (inner * 0.50).clamp(66., 138.);
            assert!(inner - preview - COLUMN_GAP >= 58.);
        }
        assert_eq!(phase_index(AttackerModifiesAttack), 0);
        assert_eq!(phase_index(DefenderModifiesDefense), 1);
        assert_eq!(phase_index(DefenderNeutralizing), 2);
    }

    #[test]
    fn selection_is_local_to_one_modification() {
        let mut st = attack();
        let a = st.attack.as_mut().unwrap();
        a.attack_roll = Some(1);
        a.step = DefenderModifiesAttack;
        let mut pick = Selection::default();
        pick.sync(&st);
        pick.dice.push(1);
        pick.sync(&st);
        assert_eq!(pick.dice, [1]);
        st.attack.as_mut().unwrap().step = AttackerModifiesAttack;
        pick.sync(&st);
        assert!(pick.dice.is_empty());
        pick.dice.push(2);
        st.attack.as_mut().unwrap().mods += 1;
        pick.sync(&st);
        assert!(pick.dice.is_empty());
    }
    #[test]
    fn single_die_modifiers_require_exactly_one_selection_and_keep_it() {
        let st = attack();
        for source in [
            ModSource::AncientKnowledge,
            ModSource::Force,
            ModSource::Commando,
            ModSource::Token(Token::Calculate),
            ModSource::Token(Token::Evade),
        ] {
            assert!(modification(&st, PlayerId::Host, source, &[]).is_err());
            assert!(modification(&st, PlayerId::Host, source, &[0, 1]).is_err());
            assert!(matches!(
                modification(&st, PlayerId::Host, source, &[2]),
                Ok(GameCmd::Propose(Action::ModifyDice {
                    source: got, dice,
                })) if got == source && dice == [2]
            ));
        }
        assert!(modification(&st, PlayerId::Host, ModSource::Token(Token::Focus), &[]).is_ok());
    }

    #[test]
    fn defense_card_reroll_uses_one_chosen_die_and_waits_for_confirmation() {
        use icewing_core::rules::ability::{AbilityRef, Frame, Wait};
        use icewing_core::signal::CardSlot;
        use icewing_core::state::{DieColor, RollResult};

        let mut st = attack();
        let me = PlayerId::Guest;
        let a = st.attack.as_mut().unwrap();
        a.attack_roll = Some(1);
        a.defense_roll = Some(2);
        a.step = DefenderModifiesDefense;
        st.roll_results.insert(
            2,
            RollResult {
                owner: me,
                outcome: RollOutcome::Dice {
                    color: DieColor::Green,
                    faces: vec![DieFace::Evade, DieFace::Blank],
                },
            },
        );
        let card = CardSlot::Upgrade(1);
        let wait = |roll| Wait::Reroll {
            min: 0,
            max: 1,
            faces: vec![],
            roll,
        };
        st.abilities.runs.push(Frame {
            src: AbilityRef {
                ship: 2,
                card,
                ability: 0,
            },
            owner: me,
            root: true,
            mode: Default::default(),
            ctx: Default::default(),
            targets: vec![],
            started: true,
            cost: vec![],
            steps: vec![],
            pc: 0,
            each: vec![],
            wait: Some((me, wait(None))),
        });
        assert!(may_select(&st, me, 2));
        assert!(!may_select(&st, me, 1));
        assert!(!may_select(&st, PlayerId::Host, 2));
        let mut pick = Selection::default();
        pick.sync(&st);
        assert!(super::super::ability::reroll(&st, me, &pick.dice).is_err());
        pick.toggle(0);
        pick.sync(&st);
        pick.toggle(1);
        assert_eq!(pick.dice, [0, 1]);
        assert!(super::super::ability::reroll(&st, me, &pick.dice).is_err());
        pick.toggle(0);
        assert_eq!(pick.dice, [1]);
        assert_eq!(
            super::super::ability::reroll(&st, me, &pick.dice).unwrap(),
            RollSpec::ModReroll {
                source: ModSource::Card { card, ability: 0 },
                dice: vec![1],
            }
        );
        pick.toggle(1);
        assert!(pick.dice.is_empty());
        st.abilities.runs.last_mut().unwrap().wait = Some((me, wait(Some(3))));
        assert!(!may_select(&st, me, 2));
        assert!(super::super::ability::reroll(&st, me, &[1]).is_err());
    }

    #[test]
    fn individual_dice_can_be_selected_in_any_order_and_deselected() {
        let mut pick = Selection::default();
        for die in [3, 0, 2, 1, 2] {
            pick.toggle(die);
        }
        assert_eq!(pick.dice, [0, 1, 3]);
    }

    #[test]
    fn force_click_only_modifies_for_active_ship() {
        let mut st = attack();
        st.attack.as_mut().unwrap().step = AttackerModifiesAttack;
        assert!(matches!(
            crate::abilities_ui::force_action(&st, 1, &[2]),
            Action::ModifyDice {
                source: ModSource::Force,
                dice,
            } if dice == [2]
        ));
        assert!(matches!(
            crate::abilities_ui::force_action(&st, 2, &[]),
            Action::UseAbility { ship: 2, .. }
        ));
    }
}
