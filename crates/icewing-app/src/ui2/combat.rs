//! Konsola obowiązkowego ataku. Źródłem kroku i wyników jest stan po zatwierdzeniu akcji.
use super::{
    console::Takeover,
    icons::Sym,
    theme,
    widgets::{self as w, Kind, button},
};
use crate::{
    data_update::AppSettings,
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
            .is_some_and(|s| s.attack.is_some())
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
}

pub fn modification(
    st: &GameState,
    me: PlayerId,
    source: ModSource,
    dice: &[u8],
) -> std::result::Result<GameCmd, &'static str> {
    if matches!(
        source,
        ModSource::Token(Token::Lock { .. }) | ModSource::Card { .. }
    ) {
        let dice = rules::reroll_dice(st, me, source, dice).map_err(t::mod_denied)?;
        Ok(GameCmd::Roll(vec![RollSpec::ModReroll { source, dice }]))
    } else {
        Ok(GameCmd::Propose(Action::ModifyDice {
            source,
            dice: dice.to_vec(),
        }))
    }
}

pub fn advance(st: &GameState) -> Option<GameCmd> {
    use AttackStep::*;
    let a = st.attack.as_ref()?;
    let spec = match a.step {
        RollAttack => RollSpec::Attack {
            count: rules::attack_dice(st),
        },
        RollDefense => RollSpec::Defense {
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
    me: PlayerId,
    table: &'a DiceTable,
    views: Option<&'a TrayViews>,
    advanced: bool,
    ready: bool,
    selection: &'a mut Selection,
    cmd: Option<GameCmd>,
    error: Option<&'static str>,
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
            me: s.me(),
            table,
            views: world.get_resource::<TrayViews>(),
            advanced: world.resource::<AppSettings>().advanced,
            ready,
            selection: &mut selection,
            cmd: None,
            error: None,
        };
        let width = ui.available_width().max(540.0);
        let mid = 146.0;
        let side = (width - mid - 24.0) * 0.5;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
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
        let a = self.st.attack.as_ref().unwrap();
        let th = theme::get();
        ui.add_space(4.0);
        w::caption(ui, &t::combat_range(a.range));
        ui.label(RichText::new(t::combat_step(a.step)).font(th.body_strong()));
        if rules::ability::blocks_attack(self.st).is_some() {
            return;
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
        ui.add_space(6.0);
        if super::dice::required_roll(self.st).is_some() {
            return;
        }
        if rules::step_player(self.st) != Some(self.me) {
            w::muted(ui, t::WAITING_OPPONENT);
        } else if let Some(cmd) = advance(self.st) {
            let label = match a.step {
                _ if matches!(cmd, GameCmd::Propose(_)) => t::COMBAT_DONE,
                AttackStep::RollAttack | AttackStep::RollDefense => t::ROLL,
                AttackStep::DefenderAfterNeutralize => t::APPLY_DAMAGE,
                _ => t::COMBAT_DONE,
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
            if ui
                .add(button(Kind::Primary, label).min_width(124.0).disabled(why))
                .clicked()
                && why.is_none()
            {
                self.cmd = Some(cmd);
            }
        }
    }

    fn side(&mut self, ui: &mut Ui, id: ObjectId, roll: Option<RollId>, tray: TrayId) {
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
                    .font(th.small_strong())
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
        let modify = mine && self.ready && active == id && a.step.is_modify();
        ui.horizontal_top(|ui| {
            let tray_width = (ui.available_width() * 0.55).clamp(90.0, 144.0);
            let size = vec2(tray_width, tray_width * VIEW_H / VIEW_W);
            if let Some(v) = self.views
                && roll.is_some()
                && self.table.has_dice(tray)
            {
                ui.image((v.texture(tray), size));
            } else {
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
                let can_pick = self.ready
                    && a.step.is_modify()
                    && rules::step_player(self.st) == Some(self.me)
                    && rules::dice_target(self.st).is_some_and(|(r, _)| r == roll);
                let width = ui.available_width().max(58.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, &face) in faces.iter().enumerate() {
                            let die = i as u8;
                            let selected = can_pick && self.selection.dice.contains(&die);
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(26., 26.), egui::Sense::click());
                            ui.painter()
                                .rect_filled(rect, 5, color.gamma_multiply(0.22));
                            if selected || (can_pick && r.hovered()) {
                                ui.painter().rect_stroke(
                                    rect,
                                    5,
                                    egui::Stroke::new(2., th.col.accent),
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
                                if selected {
                                    self.selection.dice.retain(|d| *d != die);
                                } else {
                                    self.selection.dice.push(die);
                                }
                            }
                            if self.advanced && mine && self.ready && a.result.is_none() {
                                r.context_menu(|ui| {
                                    let choices: &[_] = if red {
                                        &[
                                            DieFace::Hit,
                                            DieFace::Crit,
                                            DieFace::Focus,
                                            DieFace::Blank,
                                        ]
                                    } else {
                                        &[DieFace::Evade, DieFace::Focus, DieFace::Blank]
                                    };
                                    for &face in choices {
                                        if ui.button(t::face_short(face)).clicked() {
                                            self.cmd = Some(GameCmd::Propose(Action::SetDieFace {
                                                roll,
                                                die,
                                                face,
                                            }));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            r.on_hover_text(t::face_short(face));
                        }
                    });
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
                if ui
                    .add(button(Kind::Ghost, &text).small().sym(sym, color))
                    .on_hover_text(label)
                    .clicked()
                {
                    use_source(source);
                }
            };
            for (tok, &n) in &ship.tokens {
                resource(
                    ModSource::Token(*tok),
                    Sym::token(tok),
                    n,
                    match tok {
                        Token::Lock { target } => t::lock_on(self.st, *target),
                        _ => t::token_name(tok),
                    },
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
    fn knowledge_click_keeps_the_players_selection() {
        let st = attack();
        let source = ModSource::AncientKnowledge;
        for dice in [&[][..], &[2][..], &[0, 1][..]] {
            assert!(matches!(
                modification(&st, PlayerId::Host, source, dice),
                Ok(GameCmd::Propose(Action::ModifyDice {
                    source: ModSource::AncientKnowledge,
                    dice: selected,
                })) if selected == dice
            ));
        }
    }

    #[test]
    fn force_click_only_modifies_for_active_ship() {
        let mut st = attack();
        st.attack.as_mut().unwrap().step = AttackerModifiesAttack;
        assert!(matches!(
            crate::abilities_ui::force_action(&st, 1),
            Action::ModifyDice {
                source: ModSource::Force,
                ..
            }
        ));
        assert!(matches!(
            crate::abilities_ui::force_action(&st, 2),
            Action::UseAbility { ship: 2, .. }
        ));
    }
}
