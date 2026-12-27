//! Pojedynczy rzut z karty. Tacki walki są w konsoli.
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
        app.add_systems(EguiPrimaryContextPass, ability_window.in_set(UiPanels));
    }
}
/// Obraz tacki w okienku: tekstura, kto rzucił, ścianki (opis po najechaniu).
struct TrayImage {
    texture: egui::TextureId,
    owner: Option<PlayerId>,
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
        if let Some(o) = v.owner {
            p.text(
                rect.min + vec2(6.0, 4.0),
                egui::Align2::LEFT_TOP,
                t::player(o),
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
    if let Some(p) = st.pending.iter().find(|p| {
        matches!(
            p.kind,
            PendingKind::Roll {
                reason: RollReason::FriendlyOverlap
            }
        )
    }) {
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
    let width = VIEW_W + frame.total_margin().sum().x;
    if let Some((who, title, spec)) = required {
        let id = Id::new("required_card_roll");
        let shift = if ability.current().is_some() {
            width + th.sp.xs
        } else {
            0.
        };
        egui::Area::new(id)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(at - vec2(shift, 0.))
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(VIEW_W);
                    ui.label(egui::RichText::new(title).font(th.body_strong()));
                    ui.label(t::roll_spec(&spec));
                    if who != s.me() {
                        w::muted(ui, t::WAITING_OPPONENT);
                    } else {
                        let label = if matches!(spec, RollSpec::Damage { .. }) {
                            t::APPLY_DAMAGE
                        } else {
                            t::ROLL
                        };
                        let rolling = busy || !table.all_settled() || !s.state().rolls.is_empty();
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
    egui::Area::new(Id::new("ui2_ability_dice"))
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(at)
        .order(egui::Order::Foreground)
        .show(&ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(VIEW_W);
                ui.spacing_mut().item_spacing = vec2(th.sp.xs, th.sp.xs);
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
                    owner: table.owner(TrayId::Ability),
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
