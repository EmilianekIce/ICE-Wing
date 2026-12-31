use super::*;
use icewing_core::state::{AttackStep, DieColor, DieFace, RollId, RollOutcome};

fn step_name(step: AttackStep) -> String {
    let actor = if step.defender_acts() {
        "Defender"
    } else {
        "Attacker"
    };
    format!("{actor} · {}", t::combat_step(step))
}

const STEPS: [AttackStep; 11] = {
    use AttackStep::*;
    [
        RollAttack,
        DefenderModifiesAttack,
        AttackerModifiesAttack,
        RollDefense,
        AttackerModifiesDefense,
        DefenderModifiesDefense,
        AttackerBeforeNeutralize,
        DefenderBeforeNeutralize,
        DefenderNeutralizing,
        AttackerAfterNeutralize,
        DefenderAfterNeutralize,
    ]
};

fn die_button(ui: &mut Ui, color: DieColor, face: DieFace) -> egui::Response {
    let th = theme::of(ui);
    let ink = if color == DieColor::Red {
        th.col.danger
    } else {
        th.col.success
    };
    let side = if crate::mobile::touch_ui() { 42. } else { 30. };
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
    ui.painter().rect_filled(
        rect,
        5,
        ink.gamma_multiply(if r.hovered() { 0.4 } else { 0.2 }),
    );
    let sym = match face {
        DieFace::Hit => Some(Sym::Hit),
        DieFace::Crit => Some(Sym::Crit),
        DieFace::Focus => Some(Sym::Focus),
        DieFace::Evade => Some(Sym::Evade),
        DieFace::Blank => None,
    };
    if let Some(sym) = sym {
        w::paint_sym(ui.painter(), rect.shrink(4.), sym, ink);
    } else {
        ui.painter().circle_stroke(rect.center(), 5., (1.5, ink));
    }
    r.on_hover_text(t::face(face))
}

fn choose_die(
    ui: &mut Ui,
    roll: RollId,
    color: DieColor,
    selected: Option<(u8, DieFace)>,
) -> Option<Op> {
    use DieFace::*;
    let mut op = None;
    ui.horizontal_wrapped(|ui| {
        for face in [Hit, Crit, Evade, Focus, Blank] {
            if color.has_face(face) && die_button(ui, color, face).clicked() {
                op = match selected {
                    Some((die, previous)) if previous != face => {
                        Some(Op::SetDieFace { roll, die, face })
                    }
                    Some(_) => None,
                    None => Some(Op::AddDie { roll, face }),
                };
                ui.close();
            }
        }
        if let Some((die, _)) = selected
            && ui.button("Remove").clicked()
        {
            op = Some(Op::RemoveDie { roll, die });
            ui.close();
        }
    });
    op
}

impl Editor<'_> {
    pub(super) fn attack(&mut self, ui: &mut Ui) {
        let ship = self.id;
        let st = self.st;
        if let Some(a) = &st.attack {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} → {}",
                    t::ship_label(st, a.attacker),
                    t::ship_label(st, a.defender)
                ));
                ui.label(t::weapon_label(st, a.attacker, a.weapon));
                if ui
                    .add(w::button(w::Kind::Secondary, "End attack").small())
                    .clicked()
                {
                    self.set(Op::ClearAttack);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Step");
                egui::ComboBox::from_id_salt(("manual_attack", a.seq))
                    .selected_text(step_name(a.step))
                    .show_ui(ui, |ui| {
                        for step in STEPS {
                            if ui
                                .selectable_label(a.step == step, step_name(step))
                                .clicked()
                                && a.step != step
                            {
                                self.set(Op::SetAttackStep { step });
                            }
                        }
                    });
            });
            self.tray(ui, "Attack", a.attack_roll);
            self.tray(ui, "Defense", a.defense_roll);
        } else {
            let weapons = rules::weapons(self.ship);
            if weapons.is_empty() {
                w::muted(ui, "No weapons on this ship.");
            } else {
                w::caption(ui, "Choose a weapon, then a target on the table");
                ui.horizontal_wrapped(|ui| {
                    for (weapon, _) in weapons {
                        let pick = Pick::Attack(ship, weapon);
                        let name = t::weapon_label(st, ship, weapon);
                        if ui
                            .add(
                                w::button(w::Kind::Secondary, &name)
                                    .small()
                                    .selected(self.pick == Some(pick)),
                            )
                            .clicked()
                        {
                            self.edit = Edit::Pick(pick);
                        }
                    }
                });
            }
        }
        if ui
            .add(
                w::button(w::Kind::Secondary, "Engaged")
                    .small()
                    .selected(self.ship.engaged),
            )
            .clicked()
        {
            self.set(Op::SetEngaged {
                ship,
                value: !self.ship.engaged,
            });
        }
        self.turret(ui);
    }

    fn tray(&mut self, ui: &mut Ui, label: &str, roll: Option<RollId>) {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            let Some((roll, RollOutcome::Dice { color, faces })) =
                roll.and_then(|id| self.st.roll_results.get(&id).map(|r| (id, &r.outcome)))
            else {
                w::muted(ui, "No revealed dice.");
                return;
            };
            for (i, face) in faces.iter().copied().enumerate() {
                let button = die_button(ui, *color, face);
                egui::Popup::menu(&button).show(|ui| {
                    if let Some(op) = choose_die(ui, roll, *color, Some((i as u8, face))) {
                        self.set(op);
                    }
                });
            }
            let add = ui.button("+").on_hover_text("Add a result");
            egui::Popup::menu(&add).show(|ui| {
                if let Some(op) = choose_die(ui, roll, *color, None) {
                    self.set(op);
                }
            });
        });
    }
}
