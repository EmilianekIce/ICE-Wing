//! Stałe tacki przy stole i okno rzutu z karty. Decyzje walki pozostają w konsoli.
use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Id, Rect, Ui, pos2, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::rules::ability::Wait;
use icewing_core::state::{DieColor, DieFace, GameState, PlayerId, RollSpec};

use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
use super::{UiPanels, layout::Layout};
use crate::dice3d::{AbilityDice, DiceTable, TrayId, TrayViews, VIEW_H, VIEW_W};
use crate::game::{Game, GameCmd, GameInbox};
use crate::text as t;

pub struct DicePlugin;
impl Plugin for DicePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            EguiPrimaryContextPass,
            (
                ability_window.run_if(|g: Res<crate::game::Game>| !crate::manual::active(&g)),
                side_trays,
            )
                .in_set(UiPanels),
        );
    }
}
/// Obraz tacki w okienku: tekstura, kto rzucił, ścianki (opis po najechaniu).
struct TrayImage {
    texture: egui::TextureId,
    owner: Option<(PlayerId, String)>,
    faces: Vec<DieFace>,
}
fn pool(
    ui: &mut Ui,
    th: &Theme,
    color: DieColor,
    n: u8,
    busy: bool,
    view: Option<TrayImage>,
) -> bool {
    let mut roll = false;
    ui.horizontal(|ui| {
        let (name, col) = match color {
            DieColor::Red => (t::TRAY_ATTACK, th.col.danger),
            DieColor::Green => (t::TRAY_DEFENSE, th.col.success),
        };
        ui.colored_label(col, format!("{name} × {n}"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            roll = ui
                .add(
                    button(Kind::Secondary, t::ROLL)
                        .small()
                        .disabled(busy.then_some(t::DICE_BUSY)),
                )
                .clicked();
        });
    });
    if let Some(v) = view {
        let (rect, resp) = ui.allocate_exact_size(vec2(VIEW_W, VIEW_H), egui::Sense::hover());
        let p = ui.painter();
        p.image(
            v.texture,
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if let Some((o, name)) = v.owner {
            p.text(
                rect.min + vec2(6.0, 4.0),
                egui::Align2::LEFT_TOP,
                name,
                th.small_strong(),
                th.player(o.index() + 1),
            );
        }
        if !v.faces.is_empty() {
            let list: Vec<&str> = v.faces.iter().map(|f| t::face_short(*f)).collect();
            resp.on_hover_text(list.join(", "));
        }
    }
    roll
}
/// Rzuty wynikające z kart, również z odkrytych uszkodzeń. Właściciel
/// obowiązku nie musi być właścicielem karty, która go wywołała.
pub fn required_roll(st: &GameState) -> Option<(PlayerId, String, RollSpec)> {
    use icewing_core::state::{PendingKind, RollReason};
    if st.abilities.damage_review.is_some() {
        return None;
    }
    if st.abilities.runs.is_empty()
        && let Some(p) = st.pending.iter().find(|p| {
            matches!(
                p.kind,
                PendingKind::Roll {
                    reason: RollReason::FriendlyOverlap
                }
            )
        })
    {
        return Some((
            p.owner,
            t::ship_label(st, p.ship),
            RollSpec::FriendlyOverlap { ship: p.ship },
        ));
    }
    let f = st.abilities.runs.last()?;
    let (who, wait) = f.wait.as_ref()?;
    let spec = match *wait {
        Wait::Roll { color, count, .. } => RollSpec::Ability { color, count },
        Wait::Damage {
            ship, hits, crits, ..
        } if st.attack.is_none() => RollSpec::Damage { ship, hits, crits },
        Wait::Expose { ship, .. } => RollSpec::ExposeDamage { ship },
        _ => return None,
    };
    Some((*who, t::ability_title(st, f.src.ship, f.src.card), spec))
}

/// Okno kości zdolności (otwierane z kodu, [`AbilityDice`]): tytuł, pula w kolorze kości
/// z własnym `Roll` i tacka z wynikiem. Obie części obok siebie z prawej
/// strony stołu, poza stosem powiadomień i paskiem przeciwnika.
fn ability_window(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    table: Res<DiceTable>,
    views: Option<Res<TrayViews>>,
    mut ability: ResMut<AbilityDice>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        return Ok(());
    };
    // Po ujawnieniu rzutu w tym samym miejscu pojawia się decyzja
    // o rozdaniu karty. Nie zasłaniaj jej wcześniejszym wynikiem.
    if s.state().abilities.damage_review.is_some() {
        return Ok(());
    }
    let required = required_roll(s.state());
    if required.is_none() && ability.current().is_none() {
        return Ok(());
    }
    if ability.current().is_some_and(|w| w.roll.is_some()) && ability.result(s.state()).is_none() {
        ability.close_any();
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let busy = !game.dice_queue.is_empty() || !Game::can_roll(s);
    let at = layout.center.right_top();
    let frame = w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8));
    let touch = crate::mobile::touch_ui();
    let margin = frame.total_margin().sum();
    let width = VIEW_W + margin.x;
    let stacked = touch
        && required.is_some()
        && ability.current().is_some()
        && layout.center.width() < 2. * width + th.sp.xs;
    let available = if stacked {
        (layout.center.height() - th.sp.xs) * 0.5
    } else {
        layout.center.height()
    };
    let height = (available - margin.y).clamp(48., 260.);
    let body_width = (layout.center.width() - margin.x).clamp(128., VIEW_W);
    if let Some((who, title, spec)) = required {
        let id = Id::new("required_card_roll");
        let shift = if !touch && ability.current().is_some() {
            width + th.sp.xs
        } else {
            0.
        };
        egui::Area::new(id)
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(at - vec2(shift, 0.))
            .movable(true)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                w::floating(ui, frame, |ui| {
                    let contents = |ui: &mut Ui| {
                        ui.label(egui::RichText::new(title).font(th.body_strong()));
                        if let RollSpec::FriendlyOverlap { ship } = &spec
                            && let Some((id, card)) =
                                icewing_core::rules::obstacle_choice(s.state())
                            && *ship == id
                        {
                            if who != s.me() {
                                w::muted(ui, t::WAITING_OPPONENT);
                                return;
                            }
                            ui.label(t::CHOOSE_ROLL);
                            let reason = (busy || !table.all_settled()).then_some(t::DICE_BUSY);
                            let obstacle = t::ability_title(s.state(), id, card);
                            let mut choose = |label: &str| {
                                if touch {
                                    ui.add_enabled(
                                        reason.is_none(),
                                        egui::Button::new(label).wrap(),
                                    )
                                    .clicked()
                                } else {
                                    ui.add(button(Kind::Secondary, label).disabled(reason))
                                        .clicked()
                                }
                            };
                            if choose(t::ROLL_OVERLAP) {
                                inbox.0.push(GameCmd::Roll(vec![spec]));
                            } else if choose(&obstacle) {
                                inbox.0.push(GameCmd::Propose(
                                    icewing_core::Action::ResolveObstacle { ship: id },
                                ));
                            }
                            return;
                        }
                        ui.label(t::roll_spec(&spec));
                        if who != s.me() {
                            w::muted(ui, t::WAITING_OPPONENT);
                        } else {
                            let label = if matches!(spec, RollSpec::Damage { .. }) {
                                t::APPLY_DAMAGE
                            } else {
                                t::ROLL
                            };
                            let rolling =
                                busy || !table.all_settled() || !s.state().rolls.is_empty();
                            if ui
                                .add(
                                    button(Kind::Primary, label)
                                        .disabled(rolling.then_some(t::DICE_BUSY)),
                                )
                                .clicked()
                                && !rolling
                            {
                                inbox.0.push(GameCmd::Roll(vec![spec]));
                            }
                        }
                    };
                    if touch {
                        ui.set_width(body_width);
                        ui.set_max_height(height);
                        egui::ScrollArea::vertical()
                            .id_salt(crate::game::table_revision(s.state()))
                            .min_scrolled_height(height)
                            .max_height(height)
                            .show(ui, contents);
                    } else {
                        ui.set_width(VIEW_W);
                        contents(ui);
                    }
                });
            });
        super::game_menu::raise(&ctx, id);
    }
    let Some(win) = ability.current().cloned() else {
        return Ok(());
    };
    let count = win.count;
    let mut roll = false;
    let mut close = false;
    let shown = table.has_dice(TrayId::Ability);
    let tray = egui::Area::new(Id::new("ui2_ability_dice")).order(egui::Order::Foreground);
    let tray = if touch {
        tray.pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(layout.center.left_bottom())
            .constrain_to(layout.center)
    } else {
        tray.pivot(egui::Align2::RIGHT_TOP)
            .default_pos(at)
            .movable(true)
    };
    tray.show(&ctx, |ui| {
        w::floating(ui, frame, |ui| {
            ui.set_width(if touch { body_width } else { VIEW_W });
            ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
            if touch {
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .id_salt(win.key)
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&win.title).font(th.body_strong()),
                                )
                                .wrap(),
                            );
                        });
                        let Some(id) = win.roll else {
                            roll = pool(ui, th, win.color, count, busy, None);
                            return;
                        };
                        let owner = s
                            .state()
                            .roll_results
                            .get(&id)
                            .map(|result| game.names.get(result.owner))
                            .unwrap_or_else(|| t::color(win.color));
                        let color = match win.color {
                            DieColor::Red => th.col.danger,
                            DieColor::Green => th.col.success,
                        };
                        let faces = ability.result(s.state()).unwrap_or_default();
                        let text = faces
                            .iter()
                            .copied()
                            .map(t::face_short)
                            .collect::<Vec<_>>()
                            .join(" · ");
                        ui.colored_label(color, format!("{owner} · {text}"));
                    });
                return;
            }
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&win.title)
                        .font(th.body_strong())
                        .color(th.col.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
                });
            });
            let view = views.as_ref().filter(|_| shown).map(|v| TrayImage {
                texture: v.texture(TrayId::Ability),
                owner: table
                    .owner(TrayId::Ability)
                    .map(|p| (p, game.names.get(p).to_owned())),
                faces: table.faces(TrayId::Ability).unwrap_or_default(),
            });
            // Po rzucie z okna `Roll` jest nieaktywny: zdolność rzuca raz.
            let rolled = win.roll.is_some();
            roll = pool(ui, th, win.color, count, busy || rolled, view);
        });
    });
    if roll {
        inbox.0.push(GameCmd::RollTo(
            RollSpec::Dice {
                color: win.color,
                count,
            },
            TrayId::Ability,
        ));
    }
    if close {
        ability.close(win.key);
    }
    Ok(())
}

/// Wynik jest publiczny. Źródłem jest bieżący stan, więc również po wznowieniu
/// i Undo widać właściwe ścianki. Nowy atak nigdy nie dziedziczy starego rzutu.
pub(crate) fn tray_result<'a>(
    st: &'a GameState,
    color: DieColor,
) -> Option<(u32, PlayerId, &'a [DieFace])> {
    use icewing_core::state::RollOutcome;
    let read = |(&id, r): (&u32, &'a icewing_core::state::RollResult)| match &r.outcome {
        RollOutcome::Dice { color: c, faces } if *c == color => {
            Some((id, r.owner, faces.as_slice()))
        }
        RollOutcome::ProtonShot { faces, .. } | RollOutcome::MissionStrike { faces, .. }
            if color == DieColor::Red =>
        {
            Some((id, r.owner, faces.as_slice()))
        }
        _ => None,
    };
    if let Some(a) = &st.attack {
        let id = match color {
            DieColor::Red => a.attack_roll,
            DieColor::Green => a.defense_roll,
        }?;
        return st.roll_results.get_key_value(&id).and_then(read);
    }
    st.roll_results.iter().rev().find_map(read)
}

/// Ośmiościan w spoczynku bez wyniku. Nie komunikuje domyślnej liczby kości.
fn idle_die(p: &egui::Painter, rect: Rect, ink: Color32, hover: f32) {
    let c = rect.center();
    let r = rect.height().min(rect.width()) * 0.48;
    let rotation = Quat::from_rotation_z(-0.14 + hover * 0.22)
        * Quat::from_rotation_x(0.55 + hover * 0.18)
        * Quat::from_rotation_y(0.76 + hover * 1.15);
    let [a, b, d] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| rotation * v);
    let light = Vec3::new(-0.42, 0.72, 0.55).normalize();
    let project = |v: Vec3| c + vec2(v.x, -v.y) * r;
    // Przy obrocie trójkąt może być prawie odcinkiem. Rysujemy krawędzie
    // osobno, żeby złączenie obrysu nie wystawało poza bryłę.
    let mut mesh = egui::Mesh::default();
    let mut edges = Vec::with_capacity(12);
    for x in [a, -a] {
        for y in [b, -b] {
            for z in [d, -d] {
                let normal = (x + y + z).normalize();
                if normal.z <= 0.0 {
                    continue;
                }
                let intensity = normal.dot(light).max(0.0);
                let shade = Color32::BLACK.lerp_to_gamma(ink, 0.4 + 0.6 * intensity);
                let fill = shade.lerp_to_gamma(Color32::WHITE, 0.22 * intensity.powi(6));
                let mut vertices = [x, y, z];
                if (y - x).cross(z - x).z > 0.0 {
                    vertices.swap(0, 1);
                }
                let points = vertices.map(project);
                let base = mesh.vertices.len() as u32;
                for pt in points {
                    mesh.colored_vertex(pt, fill);
                }
                mesh.add_triangle(base, base + 1, base + 2);
                let stroke =
                    egui::Stroke::new(0.8, ink.lerp_to_gamma(Color32::WHITE, 0.2 * intensity));
                for (i, pt) in points.iter().enumerate() {
                    edges.push(egui::Shape::line_segment(
                        [*pt, points[(i + 1) % 3]],
                        stroke,
                    ));
                }
            }
        }
    }
    p.add(mesh);
    p.extend(edges);
}

fn side_trays(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    table: Res<DiceTable>,
    views: Option<Res<TrayViews>>,
) -> Result {
    let Some(st) = game.state() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) || layout.dice.height() < 60. {
        return Ok(());
    }
    let th = theme::get();
    let touch = crate::mobile::touch_ui();
    let compact = !touch && layout.dice.width() < 150.;
    let frame = w::panel_frame(th).inner_margin(egui::Margin::same(if compact { 3 } else { 7 }));
    w::panel_at(&ctx, Id::new("match_dice"), layout.dice, frame, |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        let height = (ui.available_height() - 4.) * 0.5;
        for (tray, color, title, ink) in [
            (TrayId::Attack, DieColor::Red, t::TRAY_ATTACK, th.col.danger),
            (
                TrayId::Defense,
                DieColor::Green,
                t::TRAY_DEFENSE,
                th.col.success,
            ),
        ] {
            let (r, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
            let p = ui.painter().with_clip_rect(r);
            let result = tray_result(st, color);
            let faces = result.map(|(_, _, f)| f).unwrap_or_default();
            let rolling = result.is_some_and(|(id, _, _)| !table.settled(id));
            let hover = super::anim::open(ui.ctx(), resp.id.with("focus"), resp.hovered());
            p.rect_filled(
                r,
                5,
                th.col.sunken.lerp_to_gamma(th.col.hover, hover * 0.45),
            );
            let w = if touch {
                0.
            } else if compact {
                r.width()
            } else {
                80.
            };
            let art = Rect::from_center_size(
                pos2(r.left() + w / 2., r.center().y),
                vec2(w, (w * VIEW_H / VIEW_W).min(height)),
            );
            if let Some(v) = views.as_ref().filter(|_| {
                table.has_dice(tray)
                    && result.is_some_and(|(id, _, _)| table.current_roll(tray) == Some(id))
            }) {
                p.image(
                    v.texture(tray),
                    art,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else if !touch {
                idle_die(
                    &p,
                    art.shrink(if compact { 1. } else { 4. - 2. * hover }),
                    ink,
                    hover,
                );
            }
            let caption = if st.attack.is_some() || result.is_none() {
                title.to_owned()
            } else {
                format!("Last · {title}")
            };
            let details = if let Some((_, owner, _)) = result {
                let name = game.names.get(owner);
                if rolling {
                    format!("{name} · Rolling…")
                } else {
                    format!(
                        "{name} · {}",
                        faces
                            .iter()
                            .copied()
                            .map(t::face_short)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            } else {
                "No roll".to_string()
            };
            if compact {
                if !faces.is_empty() {
                    p.text(
                        r.center_bottom(),
                        egui::Align2::CENTER_BOTTOM,
                        faces.len().to_string(),
                        th.small_strong(),
                        ink,
                    );
                }
            } else {
                let x = art.right() + 7.;
                let right = r.right() - 6.;
                p.text(
                    pos2(x, r.top() + 7.),
                    egui::Align2::LEFT_TOP,
                    &caption,
                    th.small_strong(),
                    ink,
                );
                if !faces.is_empty() {
                    p.text(
                        pos2(right, r.top() + 7.),
                        egui::Align2::RIGHT_TOP,
                        format!("× {}", faces.len()),
                        th.small_strong(),
                        th.col.text_muted,
                    );
                }
                if rolling || result.is_none() {
                    p.text(
                        pos2(x, r.bottom() - 17.),
                        egui::Align2::LEFT_CENTER,
                        if rolling { "Rolling…" } else { "No roll" },
                        th.small(),
                        th.col.text_muted,
                    );
                } else {
                    let step = ((right - x) / faces.len().max(1) as f32).min(26.);
                    for (i, &f) in faces.iter().enumerate() {
                        let slot = Rect::from_center_size(
                            pos2(x + (i as f32 + 0.5) * step, r.bottom() - 18.),
                            egui::Vec2::splat(step - 2.),
                        );
                        face_icon(&p, slot, f, ink);
                    }
                }
            }
            resp.on_hover_text(format!("{caption}\n{details}"));
        }
    });
    Ok(())
}

pub(super) fn face_icon(p: &egui::Painter, slot: Rect, face: DieFace, ink: egui::Color32) {
    use super::icons::Sym;
    p.rect_filled(slot, 3, ink.gamma_multiply(0.19));
    let sym = match face {
        DieFace::Hit => Some(Sym::Hit),
        DieFace::Crit => Some(Sym::Crit),
        DieFace::Focus => Some(Sym::Focus),
        DieFace::Evade => Some(Sym::Evade),
        DieFace::Blank => None,
    };
    if let Some(sym) = sym {
        w::paint_sym(p, slot.shrink(2.), sym, ink);
    } else {
        p.circle_stroke(slot.center(), slot.width() * 0.22, (1.4, ink));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::state::{RollOutcome, RollResult};
    #[test]
    fn trays_follow_public_results_including_modifications_and_undo() {
        let mut st = GameState::new(Default::default());
        let red = DieColor::Red;
        for (id, face) in [(1, DieFace::Blank), (2, DieFace::Hit)] {
            st.roll_results.insert(
                id,
                RollResult {
                    owner: PlayerId::Guest,
                    outcome: RollOutcome::Dice {
                        color: red,
                        faces: vec![face],
                    },
                },
            );
        }
        assert_eq!(tray_result(&st, red).unwrap().2, [DieFace::Hit]);
        assert!(tray_result(&st, DieColor::Green).is_none());
        st.roll_results.remove(&2);
        assert_eq!(tray_result(&st, red).unwrap().2, [DieFace::Blank]);
    }
}
