//! Lista tylko po wybraniu ataku. Ten sam wybór broni i ta sama kontrola
//! deklaracji co przy kliknięciu celu na macie, także dla ataku dodatkowego.
use super::*;
use icewing_core::{Event, GameId};

pub(super) fn weapon(
    st: &GameState,
    pick: Pick,
    target: ObjectId,
    chosen: Option<Weapon>,
) -> Weapon {
    match pick {
        Pick::CardAttack { card, .. } => Weapon::Card { card },
        _ => crate::measure::pick_weapon(st, pick.ship(), target, chosen),
    }
}

#[derive(Debug)]
struct Shot {
    click: TargetClick,
    range: u8,
    bullseye: bool,
    obstacles: Vec<ObjectId>,
}

impl Shot {
    fn arc_label(&self) -> &'static str {
        if self.bullseye {
            "In bullseye"
        } else {
            "Outside bullseye"
        }
    }

    fn line(&self) -> &'static str {
        if self.obstacles.is_empty() {
            "Clear"
        } else {
            "Obstructed"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    game: GameId,
    revision: u64,
    me: PlayerId,
    live: bool,
    pick: Pick,
    chosen: Option<Weapon>,
}

#[derive(Debug)]
pub(super) struct List {
    key: Key,
    shots: Vec<Shot>,
}

impl Key {
    fn shot(self, st: &GameState, click: TargetClick, weapon: Weapon) -> Option<Shot> {
        let action = click.attack(self.pick.ship(), weapon);
        if self.live {
            rules::validate_live(st, self.me, &action).ok()?;
        }
        let events = rules::check_with_events(st, self.me, &action).ok()?;
        events.into_iter().find_map(|e| match e {
            Event::Engaged { dice: Some(d), .. } => Some(Shot {
                click,
                range: d.range,
                bullseye: d.bullseye,
                obstacles: d.obstructed_by,
            }),
            _ => None,
        })
    }

    fn build(self, st: &GameState) -> List {
        let remotes = st
            .devices
            .tokens
            .iter()
            .filter(|d| d.kind.is_remote())
            .map(|d| d.id);
        let mut shots = vec![];
        for target in st.ships.keys().copied().chain(remotes) {
            if st.unit_owner(target) == Some(self.me)
                && !rules::friendly_attack(st, self.pick.ship(), target)
            {
                continue;
            }
            let weapon = weapon(st, self.pick, target, self.chosen);
            let click = TargetClick {
                target,
                shift: false,
            };
            let Some(normal) = self.shot(st, click, weapon) else {
                continue;
            };
            let clear = normal.obstacles.is_empty();
            shots.push(normal);
            // Jeżeli dwie najkrótsze linie mają różne przesłonięcie, gracz
            // może jawnie wybrać każdą z nich, jak przez Shift na macie.
            if clear
                && let Some(other) = self.shot(
                    st,
                    TargetClick {
                        shift: true,
                        ..click
                    },
                    weapon,
                )
                && !other.obstacles.is_empty()
            {
                shots.push(other);
            }
        }
        List { key: self, shots }
    }
}

fn row(ui: &mut Ui, shot: &Shot, st: &GameState, names: &t::PlayerNames) -> egui::Response {
    let th = theme::of(ui);
    let id = shot.click.target;
    let label = t::ship_label(st, id);
    let line = shot.line();
    let ink = if shot.obstacles.is_empty() {
        th.col.success
    } else {
        th.col.warning
    };
    if crate::mobile::touch_ui() {
        // Show the existing tooltip information on the row, before the tap
        // commits the attack. Long pilot and obstacle names wrap in place.
        let mut job = egui::text::LayoutJob::default();
        let mut append = |text: &str, font_id, color| {
            job.append(
                text,
                0.,
                egui::TextFormat {
                    font_id,
                    color,
                    ..Default::default()
                },
            );
        };
        append(
            &format!("R{} · {}", shot.range, t::target_label(names, st, id)),
            th.body_strong(),
            th.col.text,
        );
        append(
            &format!("\n{} · ", shot.arc_label()),
            th.small_strong(),
            if shot.bullseye {
                th.col.accent
            } else {
                th.col.text_muted
            },
        );
        append(line, th.small_strong(), ink);
        for &object in &shot.obstacles {
            append(
                &format!("\n{}", t::target_label(names, st, object)),
                th.small(),
                th.col.text_muted,
            );
        }
        return ui.add(
            egui::Button::new(job)
                .wrap()
                .min_size(vec2(ui.available_width(), 52.)),
        );
    }
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 46.), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        th.control_radius(),
        if response.hovered() {
            th.col.hover
        } else {
            th.col.raised
        },
    );
    let title = w::fit_name(p, &label, th.body_strong(), th.col.text, r.width() - 48.);
    p.galley(
        r.left_top() + vec2(th.sp.sm, 14. - title.size().y * 0.5),
        title,
        th.col.text,
    );
    p.text(
        r.right_top() + vec2(-th.sp.sm, 14.),
        egui::Align2::RIGHT_CENTER,
        format!("R{}", shot.range),
        th.body_strong(),
        th.col.text,
    );
    p.text(
        r.left_bottom() + vec2(th.sp.sm, -13.),
        egui::Align2::LEFT_CENTER,
        shot.arc_label(),
        th.small_strong(),
        if shot.bullseye {
            th.col.accent
        } else {
            th.col.text_muted
        },
    );
    p.text(
        r.right_bottom() - vec2(th.sp.sm, 13.),
        egui::Align2::RIGHT_CENTER,
        line,
        th.small_strong(),
        ink,
    );
    response.on_hover_ui(|ui| {
        ui.label(t::target_label(names, st, id));
        ui.label(format!(
            "Range {} · {} · {line}",
            shot.range,
            shot.arc_label()
        ));
        for &object in &shot.obstacles {
            ui.label(t::target_label(names, st, object));
        }
    })
}

pub(super) fn show(ctx: &egui::Context, cx: &mut Ctx, center: egui::Rect) {
    let Some(pick) = cx.cs.pick.filter(|_| cx.cs.attacking()) else {
        cx.cs.targets = None;
        return;
    };
    let st = cx.s.state();
    if cx.cs.overlap_choices(st).is_some() {
        return;
    }
    let key = Key {
        game: st.game_id,
        revision: crate::game::table_revision(st),
        me: cx.s.me(),
        live: cx.s.is_live_game(),
        pick,
        chosen: cx.cs.weapon,
    };
    // Symulacja tylko przy zmianie planszy albo wyboru broni.
    let list = &mut cx.cs.targets;
    if list.as_ref().is_some_and(|list| list.key != key) {
        *list = None;
    }
    let shots = &list.get_or_insert_with(|| key.build(st)).shots;
    let th = theme::get();
    let mut selected = None;
    let mut cancel = false;
    // Po lewej są komunikaty. Tylko przy ataku dodatkowym prawa strona
    // jest zajęta przez pytanie karty. Obie listy można przesunąć.
    let bonus = rules::ability::attack_grant(st, pick.ship()).is_some();
    let touch = crate::mobile::touch_ui();
    let width = if touch {
        (center.width() - 2. * (th.sp.md + th.size.border) - th.sp.xs).clamp(140., 280.)
    } else {
        (center.width() - 36.).clamp(204., 278.)
    };
    let right = center.right() - width - 2. * (th.sp.md + th.size.border) - th.sp.xs;
    let x = if bonus {
        center.left()
    } else {
        right.max(center.left())
    };
    let area = egui::Area::new(Id::new(("attack_targets", bonus)))
        .default_pos(egui::pos2(x, center.top()))
        .movable(true)
        .order(egui::Order::Foreground);
    let area = if touch {
        area.constrain_to(center)
    } else {
        area
    };
    area.show(ctx, |ui| {
        w::floating(ui, w::panel_frame(th), |ui| {
            ui.set_width(width);
            ui.set_max_height(360.);
            ui.horizontal(|ui| {
                w::caption(
                    ui,
                    if touch && width < 206. {
                        "Targets"
                    } else {
                        "Attack targets"
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui
                        .add(w::button(w::Kind::Ghost, t::CANCEL).small())
                        .clicked();
                });
            });
            if shots.is_empty() {
                w::muted(ui, "No legal targets for this weapon.");
            }
            egui::ScrollArea::vertical()
                .id_salt((pick.ship(), key.revision))
                .max_height((center.height() - 80.).clamp(68., 300.))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = th.sp.xs;
                    for (i, shot) in shots.iter().enumerate() {
                        let response = row(ui, shot, st, cx.names);
                        if i == 0 {
                            mark(ui, Target::Defender, response.rect);
                        }
                        if response.clicked() {
                            selected = Some(shot.click);
                        }
                    }
                });
        });
    });
    if cancel {
        cx.cs.pick = None;
    } else if let Some(click) = selected {
        target_click(cx, click);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::{BaseSize, Pose, device::DeviceKind};
    use icewing_core::rules::devices::Device;
    use icewing_core::state::{Token, state_hash};

    fn setup() -> (GameState, Key) {
        let mut st = GameState::new(GameId([23; 16]));
        for (owner, y, initiative) in [(PlayerId::Host, -120., 5), (PlayerId::Guest, 120., 1)] {
            let size = BaseSize::Large;
            icewing_core::apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    name: "Pilot".into(),
                    owner,
                    size,
                    pose: Pose::from_mm(0., y, 0.),
                },
            )
            .unwrap();
            let mut card = testships::test_card("Pilot", initiative, &["Front Arc", "Rear Arc"]);
            card.size = size;
            st.ships.last_entry().unwrap().get_mut().card = Some(card);
        }
        st.phase = Phase::Engagement;
        st.round = 1;
        let key = Key {
            game: st.game_id,
            revision: crate::game::table_revision(&st),
            me: PlayerId::Host,
            live: true,
            pick: Pick::Attack(1),
            chosen: None,
        };
        (st, key)
    }

    #[test]
    fn each_commando_team_can_open_live_target_list_and_fire() {
        use icewing_core::geometry::device::Team;
        for team in [
            Team::ClanWren,
            Team::DeathWatch,
            Team::Imperial,
            Team::Mandalorian,
            Team::NiteOwl,
        ] {
            let (mut st, mut key) = setup();
            st.ships.get_mut(&1).unwrap().engaged = true;
            st.devices.tokens.push(Device {
                id: 3,
                owner: PlayerId::Host,
                ship: 1,
                kind: DeviceKind::Commando(team),
                pose: Pose::default(),
                damage: 0,
                charges: 2,
                engaged: false,
                fuses: 0,
            });
            key.pick = Pick::Attack(3);
            assert!(rules::is_current(&st, 3));
            assert!(crate::measure::pick_window(&st, key.me, key.pick));
            let list = key.build(&st);
            assert_eq!(list.shots.len(), 1, "{team:?}");
            let shot = list.shots[0].click.attack(3, Weapon::default());
            icewing_core::apply(&mut st, key.me, &shot).unwrap();
            assert_eq!(st.devices.remote(3).unwrap().charges, 1);
        }
    }

    #[test]
    fn legal_ships_and_remotes_follow_weapon_range_and_turn_without_changing_state() {
        let (mut st, key) = setup();
        let probe = Device {
            id: 3,
            owner: PlayerId::Guest,
            ship: 2,
            kind: DeviceKind::Drk1,
            pose: Pose::from_mm(0., -20., 0.),
            damage: 0,
            charges: 0,
            engaged: false,
            fuses: 0,
        };
        st.devices.tokens.extend([
            probe,
            Device {
                id: 4,
                owner: PlayerId::Host,
                ..probe
            },
            Device {
                id: 5,
                kind: DeviceKind::ProtonBomb,
                ..probe
            },
            Device {
                id: 6,
                pose: Pose::from_mm(0., 390., 0.),
                ..probe
            },
        ]);
        let before = state_hash(&st);
        let list = key.build(&st);
        assert_eq!(
            list.shots
                .iter()
                .map(|s| (s.click.target, s.range, s.line(), s.bullseye))
                .collect::<Vec<_>>(),
            [(2, 2, "Clear", true), (3, 1, "Clear", true)]
        );
        assert_eq!(before, state_hash(&st));
        let rear = Key {
            chosen: Some(Weapon::Primary { arc: 1 }),
            ..key
        };
        assert!(rear.build(&st).shots.is_empty());
        let special = Key {
            pick: Pick::CardAttack { ship: 1, card: 0 },
            ..key
        };
        assert!(special.build(&st).shots.is_empty());
        st.ships
            .get_mut(&1)
            .unwrap()
            .card
            .as_mut()
            .unwrap()
            .upgrades = ron::from_str(
            r#"[(card: (xws: "cannon", name: "Cannon"), slot: "Cannon", points: 0,
                 charges: 0, dual: false, attack: Some((arc: "Front Arc", value: 3,
                 min_range: 2, max_range: 3, ordnance: false)))]"#,
        )
        .unwrap();
        let cannon = special.build(&st);
        assert_eq!(cannon.shots.len(), 1);
        assert_eq!(cannon.shots[0].click.target, 2);
        assert_eq!(cannon.shots[0].arc_label(), "In bullseye");
        st.ships.get_mut(&1).unwrap().engaged = true;
        assert!(key.build(&st).shots.is_empty());
    }

    #[test]
    fn legal_front_arc_shot_can_be_outside_bullseye() {
        let (mut st, key) = setup();
        st.ships.get_mut(&2).unwrap().pose = Pose::from_mm(100., 120., 0.);
        let list = key.build(&st);
        assert_eq!(list.shots.len(), 1);
        let shot = &list.shots[0];
        assert_eq!(shot.arc_label(), "Outside bullseye");
        let weapon = weapon(&st, key.pick, shot.click.target, key.chosen);
        icewing_core::apply(&mut st, key.me, &shot.click.attack(1, weapon)).unwrap();
        assert_eq!(st.attack.unwrap().bullseye, shot.bullseye);
    }

    #[test]
    fn clicking_a_target_row_chooses_the_displayed_line() {
        let (st, _) = setup();
        let shot = Shot {
            click: TargetClick {
                target: 2,
                shift: true,
            },
            range: 2,
            bullseye: false,
            obstacles: vec![10_001],
        };
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let frame = |events| {
            let mut selected = None;
            let mut pos = egui::Pos2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(204.);
                    let response = row(ui, &shot, &st, &t::PlayerNames::default());
                    pos = response.rect.center();
                    selected = response.clicked().then_some(shot.click);
                },
            );
            output.textures_delta.clear();
            (pos, selected)
        };
        let (pos, initial) = frame(vec![]);
        assert!(initial.is_none());
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), event(true)]);
        let selected = frame(vec![event(false)]).1.unwrap();
        assert_eq!(selected.target, 2);
        assert!(selected.shift);
    }

    #[test]
    fn equal_lines_offer_both_choices_and_each_declares_the_displayed_shot() {
        let (mut st, key) = setup();
        st.obstacles.tokens.push(rules::obstacle::Token {
            id: 10_001,
            owner: PlayerId::Guest,
            placed_by: Some(PlayerId::Host.into()),
            pose: Some(Pose::default()),
            xws: "coreasteroid0".into(),
        });
        let list = key.build(&st);
        assert_eq!(list.shots.len(), 2);
        assert_eq!(list.shots[0].line(), "Clear");
        assert_eq!(list.shots[1].obstacles, [10_001]);
        for shot in list.shots {
            let mut game = st.clone();
            let weapon = weapon(&st, key.pick, shot.click.target, key.chosen);
            icewing_core::apply(&mut game, key.me, &shot.click.attack(1, weapon)).unwrap();
            let attack = game.attack.unwrap();
            assert_eq!(attack.obstructed, shot.click.shift);
            assert_eq!(attack.range, shot.range);
            assert!(shot.bullseye);
            assert_eq!(attack.bullseye, shot.bullseye);
        }
        icewing_core::apply(
            &mut st,
            key.me,
            &Action::AddToken {
                ship: 1,
                token: Token::Disarm,
            },
        )
        .unwrap();
        assert!(key.build(&st).shots.is_empty());
    }
}
