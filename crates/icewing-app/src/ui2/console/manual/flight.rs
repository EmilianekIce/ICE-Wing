use super::*;
use crate::move_preview::AlignedMove;
use crate::ship_moves::{MoveGroup, MoveSet, dial_entries, move_groups};
use icewing_core::geometry::{
    BaseSize, Direction, Maneuver, ManeuverExtra, Move, RollOffset, allows_partial,
};
use icewing_core::rules::TurretFacing;
use icewing_core::squad::Difficulty;
use icewing_core::state::{ActionKind, DamageCard, DamageKind};

fn offsets(ui: &mut Ui) -> Option<RollOffset> {
    let mut selected = None;
    for (offset, label) in [
        (RollOffset::Forward, t::ALIGN_FORWARD),
        (RollOffset::Center, t::ALIGN_CENTER),
        (RollOffset::Backward, t::ALIGN_BACK),
    ] {
        if ui.button(label).clicked() {
            selected = Some(offset);
            ui.close();
        }
    }
    selected
}

fn other_maneuvers(size: BaseSize, extra: ManeuverExtra) -> Vec<(Maneuver, Difficulty)> {
    let mut out = Vec::new();
    for speed in 0..=5 {
        for template in [
            Maneuver::turn(Direction::Left, speed),
            Maneuver::bank(Direction::Left, speed),
            Maneuver::straight(speed),
            Maneuver::bank(Direction::Right, speed),
            Maneuver::turn(Direction::Right, speed),
        ] {
            let m = template.with_extra(extra);
            // Tests existence of a template only. Never compute an endpoint here.
            if allows_partial(m, size).is_ok() {
                out.push((m, Difficulty::White));
            }
        }
    }
    out
}

fn button(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    ui.add(w::button(w::Kind::Secondary, label).small().selected(on))
}

impl Editor<'_> {
    pub(super) fn fly(&mut self, ui: &mut Ui) {
        self.pending(ui);
        let own_dial = dial_entries(self.st, self.id).unwrap_or_default();
        let wide = !crate::mobile::touch_ui() && ui.available_width() >= 450.;
        if wide {
            let height = ui.clip_rect().height().clamp(124., 185.) - 24.;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.vertical(|ui| self.grid(ui, &own_dial, height));
                ui.separator();
                ui.vertical(|ui| self.actions(ui));
            });
        } else {
            self.grid(ui, &own_dial, 150.);
            self.actions(ui);
        }
    }

    fn grid(&mut self, ui: &mut Ui, entries: &[(Maneuver, Difficulty)], height: f32) {
        if entries.is_empty() {
            w::muted(ui, "No templates on this dial. See More → Other maneuver.");
            return;
        }
        let ship = self.id;
        let key = ui.id().with(("manual_grid", ship));
        let mut tallon = ui.data(|d| d.get_temp::<Maneuver>(key));
        if let Some((m, _)) = dial::grid(ui, key, entries, tallon, true, height) {
            if m.tallon_offset().is_some() {
                tallon = Some(m);
            } else {
                tallon = None;
                self.set(Op::MoveByTemplate {
                    ship,
                    movement: Move::Maneuver(m),
                });
            }
        }
        if let Some(m) = tallon {
            ui.horizontal_wrapped(|ui| {
                for (offset, label) in [
                    (RollOffset::Forward, t::ALIGN_FORWARD),
                    (RollOffset::Center, t::ALIGN_CENTER),
                    (RollOffset::Backward, t::ALIGN_BACK),
                ] {
                    if button(ui, label, false).clicked() {
                        self.set(Op::MoveByTemplate {
                            ship,
                            movement: m.with_tallon_offset(offset).into(),
                        });
                        tallon = None;
                    }
                }
            });
        }
        ui.data_mut(|d| {
            if let Some(m) = tallon {
                d.insert_temp(key, m);
            } else {
                d.remove::<Maneuver>(key);
            }
        });
    }

    fn actions(&mut self, ui: &mut Ui) {
        use ActionKind::*;
        let ship = self.id;
        let th = theme::of(ui);
        let touch = crate::mobile::touch_ui();
        if !touch {
            ui.spacing_mut().item_spacing = vec2(3., 3.);
            ui.spacing_mut().interact_size.y = 22.;
        }
        let mode = ui.id().with("mark_actions");
        let mut mark = ui.data(|d| d.get_temp::<bool>(mode)).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            if !touch {
                ui.spacing_mut().button_padding = vec2(6., 2.);
            }
            ui.selectable_value(&mut mark, false, "Effects")
                .on_hover_text("Apply an action effect");
            ui.selectable_value(&mut mark, true, "Used")
                .on_hover_text("Mark actions used this round");
        });
        ui.data_mut(|d| d.insert_temp(mode, mark));
        let items = crate::tokens_ui::ALL_KINDS
            .into_iter()
            .chain([BarrelRoll, Boost, Slam]);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = if touch { vec2(5., 4.) } else { vec2(2., 2.) };
            for kind in items {
                let sym = action_bar::item_sym(action_bar::Item::Act(kind));
                let used = self.ship.actions.contains(&kind);
                let name = if mark {
                    format!(
                        "{} · {}",
                        t::capitalize(t::action_kind(kind)),
                        if used { "clear" } else { "mark used" }
                    )
                } else {
                    match kind {
                        Coordinate => "Open the target’s action step".to_string(),
                        Jam => "Give the target a jam token".to_string(),
                        Slam => "Move by a dial template".to_string(),
                        _ => t::capitalize(t::action_kind(kind)),
                    }
                };
                let response = w::token_button(
                    ui.id().with(("effect", kind)),
                    sym,
                    if mark && used {
                        th.col.accent
                    } else {
                        th.col.text
                    },
                    &name,
                )
                .side(if touch { 42. } else { 26. })
                .show(ui);
                if mark {
                    if response.clicked() {
                        self.set(Op::SetAction {
                            ship,
                            kind,
                            value: !used,
                        });
                    }
                    continue;
                }
                if kind == RotateArc
                    && let Some(facing) = TurretFacing::only_rotation(self.ship)
                {
                    if response.clicked() {
                        self.set(Op::RotateTurret { ship, facing });
                    }
                    continue;
                }
                if matches!(
                    kind,
                    Reinforce | Reload | RotateArc | BarrelRoll | Boost | Slam
                ) {
                    egui::Popup::menu(&response).show(|ui| {
                        ui.set_width((ui.ctx().content_rect().width() - 52.).clamp(160., 332.));
                        egui::ScrollArea::vertical()
                            .max_height((ui.ctx().content_rect().height() - 130.).clamp(84., 350.))
                            .show(ui, |ui| {
                                match kind {
                                    RotateArc => self.turret(ui),
                                    Reinforce => {
                                        for (name, token) in [
                                            ("Fore", Token::ReinforceFore),
                                            ("Aft", Token::ReinforceAft),
                                        ] {
                                            if ui.button(name).clicked() {
                                                self.set(Op::ChangeToken {
                                                    ship,
                                                    token,
                                                    delta: 1,
                                                });
                                            }
                                        }
                                    }
                                    Reload => {
                                        let count =
                                            self.ship.card.as_ref().map_or(0, |c| c.upgrades.len());
                                        if count == 0 {
                                            w::muted(ui, "This ship has no upgrades.");
                                        }
                                        for i in 0..count {
                                            let counter = Counter::UpgradeCharges(i as u8);
                                            if ui
                                                .button(t::card_name(
                                                    self.st,
                                                    ship,
                                                    CardSlot::Upgrade(i as u8),
                                                ))
                                                .clicked()
                                                && let Some(value) =
                                                    self.ship.counter(counter).checked_add(1)
                                            {
                                                self.set(Op::SetCounter {
                                                    ship,
                                                    counter,
                                                    value,
                                                });
                                            }
                                        }
                                    }
                                    Slam => self.grid(
                                        ui,
                                        &dial_entries(self.st, ship).unwrap_or_default(),
                                        170.,
                                    ),
                                    _ => {
                                        for group in move_groups(self.pack, self.ship) {
                                            let is_roll = matches!(
                                                group.set,
                                                MoveSet::BarrelRoll
                                                    | MoveSet::BarrelRoll2
                                                    | MoveSet::ViperRoll
                                                    | MoveSet::TurnRoll
                                            );
                                            let is_boost = matches!(
                                                group.set,
                                                MoveSet::Boost
                                                    | MoveSet::Boost2
                                                    | MoveSet::BoostTurn
                                                    | MoveSet::BoostTurn2
                                            );
                                            if kind == Boost && is_boost
                                                || kind == BarrelRoll && is_roll
                                            {
                                                self.move_row(ui, &group);
                                            }
                                        }
                                    }
                                }
                                if !matches!(self.edit, Edit::None) {
                                    ui.close();
                                }
                            });
                    });
                } else if response.clicked() {
                    self.edit = match kind {
                        Lock => Edit::Pick(Pick::Lock(ship)),
                        Jam => Edit::Pick(Pick::Jam),
                        Coordinate => Edit::Pick(Pick::Coordinate),
                        _ => {
                            let token = match kind {
                                Focus => Token::Focus,
                                Evade => Token::Evade,
                                Calculate => Token::Calculate,
                                Cloak => Token::Cloak,
                                _ => continue,
                            };
                            Edit::Apply(Op::ChangeToken {
                                ship,
                                token,
                                delta: 1,
                            })
                        }
                    };
                }
            }
        });
        if mark {
            ui.horizontal_wrapped(|ui| {
                for kind in [Scramble, Transmit, Tow] {
                    let used = self.ship.actions.contains(&kind);
                    if button(ui, &t::capitalize(t::action_kind(kind)), used).clicked() {
                        self.set(Op::SetAction {
                            ship,
                            kind,
                            value: !used,
                        });
                    }
                }
            });
            w::muted(ui, "Toggle actions used this round. Effects are separate.");
        } else {
            ui.horizontal_wrapped(|ui| {
                if button(ui, "Place on table", false).clicked() {
                    self.edit = Edit::Place(ship);
                }
                self.activation(ui);
            });
        }
    }

    fn activation(&mut self, ui: &mut Ui) {
        let ship = self.id;
        if button(ui, "Activated", self.ship.activated).clicked() {
            self.set(Op::SetActivated {
                ship,
                value: !self.ship.activated,
            });
        }
        let open = icewing_core::manual::open_action_step(self.st) == Some(ship);
        if button(
            ui,
            if open {
                "Close action step"
            } else {
                "Open action step"
            },
            open,
        )
        .clicked()
        {
            self.set(Op::SetActionStep { ship, open: !open });
        }
    }

    pub(super) fn turret(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(t::TURRET);
            if self.ship.card.is_some() && !rules::has_turret(self.ship) {
                w::muted(ui, "This ship has no turret.");
                return;
            }
            for &facing in TurretFacing::for_ship(self.ship) {
                let current = self.ship.turret == facing;
                if button(ui, t::turret_name(facing), current).clicked() && !current {
                    self.set(Op::RotateTurret {
                        ship: self.id,
                        facing,
                    });
                }
            }
        });
    }

    fn move_row(&mut self, ui: &mut Ui, group: &MoveGroup) {
        ui.horizontal_wrapped(|ui| {
            ui.label(group.label);
            for (name, mv) in &group.moves {
                let mv = *mv;
                let response = button(ui, name, false);
                if let Some((aligned, _)) = AlignedMove::from_action(mv) {
                    egui::Popup::menu(&response).show(|ui| {
                        if let Some(offset) = offsets(ui) {
                            self.set(Op::MoveByTemplate {
                                ship: self.id,
                                movement: aligned.with_offset(offset).into(),
                            });
                        }
                    });
                } else if response.clicked() {
                    self.set(Op::MoveByTemplate {
                        ship: self.id,
                        movement: mv.into(),
                    });
                }
            }
        });
    }

    fn position(&mut self, ui: &mut Ui) {
        use icewing_core::geometry::Pose;
        // self.ship comes from ManualDraft.preview, which deliberately omits
        // template movement. Only explicitly placed poses are shown here.
        let pose = self.ship.pose;
        let key = ui
            .id()
            .with(("manual_pose", self.st.game_id, self.id, pose));
        let (mut x, mut y, mut angle) =
            ui.data(|d| d.get_temp(key))
                .unwrap_or((pose.x_mm(), pose.y_mm(), pose.heading_deg()));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut x)
                    .prefix("X ")
                    .suffix(" mm")
                    .speed(0.1)
                    .max_decimals(3),
            );
            ui.add(
                egui::DragValue::new(&mut y)
                    .prefix("Y ")
                    .suffix(" mm")
                    .speed(0.1)
                    .max_decimals(3),
            );
            ui.add(
                egui::DragValue::new(&mut angle)
                    .suffix("°")
                    .speed(1.)
                    .max_decimals(3),
            );
            let to = Pose::from_mm(x, y, angle);
            if button(ui, "Set position", false).clicked() && to != pose {
                self.set(Op::SetPose {
                    ship: self.id,
                    pose: to,
                });
            }
        });
        ui.data_mut(|d| d.insert_temp(key, (x, y, angle)));
    }

    pub(super) fn more(&mut self, ui: &mut Ui) {
        let ship = self.id;
        self.pending(ui);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Place on table", false).clicked() {
                self.edit = Edit::Place(ship);
            }
            self.activation(ui);
            if button(ui, "Engaged", self.ship.engaged).clicked() {
                self.set(Op::SetEngaged {
                    ship,
                    value: !self.ship.engaged,
                });
            }
            let half = self.st.mission.half_points(ship);
            if button(ui, "Half points", half).clicked() {
                self.set(Op::SetHalfPoints { ship, value: !half });
            }
        });
        w::section(
            ui,
            ui.id().with("manual_pose"),
            "Position and heading",
            false,
            |ui| self.position(ui),
        );
        w::section(
            ui,
            ui.id().with("manual_maneuver"),
            t::OTHER_MANEUVER,
            false,
            |ui| {
                use ManeuverExtra::*;
                for (label, extra) in [
                    ("Standard", None),
                    ("K-turn", Koiogran),
                    ("Reverse", Reverse),
                    ("Segnor’s loop", Segnor),
                    ("Tallon roll", Talon),
                    ("Sideslip", Sideslip),
                ] {
                    let entries = other_maneuvers(self.ship.size, extra);
                    if entries.is_empty() {
                        continue;
                    }
                    w::section(ui, ui.id().with(extra), label, extra == None, |ui| {
                        self.grid(ui, &entries, 160.);
                    });
                }
            },
        );
        w::section(
            ui,
            ui.id().with("manual_moves"),
            t::ALL_MOVES,
            false,
            |ui| {
                for group in move_groups(self.pack, self.ship) {
                    self.move_row(ui, &group);
                }
            },
        );
        w::section(
            ui,
            ui.id().with("manual_actions"),
            t::ALL_ACTIONS,
            false,
            |ui| self.actions(ui),
        );
        w::section(
            ui,
            ui.id().with("manual_damage"),
            "Damage cards",
            false,
            |ui| {
                if let Some(op) = damage(ui, self.st, ship) {
                    self.set(op);
                }
            },
        );
    }

    fn pending(&mut self, ui: &mut Ui) {
        if let Some(p) = self.st.pending.first() {
            let ship = p.ship;
            let what = match &p.kind {
                icewing_core::state::PendingKind::Roll { .. } => "roll",
                icewing_core::state::PendingKind::Choice { .. } => "jam choice",
            };
            if button(
                ui,
                &format!("Skip {what} · {}", t::ship_label(self.st, ship)),
                false,
            )
            .clicked()
            {
                self.set(Op::SkipPending { ship });
            }
        }
        if let Some((ship, _)) = self.st.abilities.waiting()
            && button(
                ui,
                &format!("Skip card decision · {}", t::ship_label(self.st, ship)),
                false,
            )
            .clicked()
        {
            self.set(Op::SkipAbility { ship });
        }
    }
}

pub(super) fn damage(ui: &mut Ui, st: &GameState, ship: ObjectId) -> Option<Op> {
    let data = st.ship(ship)?;
    let mut change = None;
    w::muted(ui, "Cards only. Adjust hull separately.");
    for (index, card) in data.damage.iter().enumerate() {
        let label = card
            .kind
            .filter(|_| card.faceup)
            .map_or("Facedown", DamageKind::title);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} · {label}", index + 1));
            if button(ui, "Remove", false).clicked() {
                change = Some(Op::RemoveDamage {
                    ship,
                    card: index as u8,
                });
            }
        });
        if card.faceup
            && let Some(op) = used_controls(ui, st, ship, CardSlot::Damage(index as u8))
        {
            change = Some(op);
        }
    }
    ui.horizontal_wrapped(|ui| {
        if button(ui, "+ Facedown", false).clicked() {
            change = Some(Op::AddDamage {
                ship,
                card: DamageCard {
                    kind: None,
                    faceup: false,
                },
            });
        }
        let response = button(ui, "+ Faceup", false);
        egui::Popup::menu(&response).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 120.).clamp(84., 360.))
                .show(ui, |ui| {
                    for kind in DamageKind::ALL {
                        if ui.button(kind.title()).clicked() {
                            change = Some(Op::AddDamage {
                                ship,
                                card: DamageCard {
                                    kind: Some(kind),
                                    faceup: true,
                                },
                            });
                            ui.close();
                        }
                    }
                });
        });
    });
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::Bearing;
    #[test]
    fn standard_templates_include_off_dial_moves_for_each_base() {
        for size in [BaseSize::Small, BaseSize::Medium, BaseSize::Large] {
            let entries = other_maneuvers(size, ManeuverExtra::None);
            assert!(entries.iter().any(|(m, _)| *m == Maneuver::straight(1)));
            assert!(entries.iter().any(|(m, _)| m.bearing == Bearing::Bank));
            assert!(
                entries
                    .iter()
                    .all(|(m, _)| allows_partial(*m, size).is_ok())
            );
        }
    }
}
