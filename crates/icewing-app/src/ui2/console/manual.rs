//! W trybie ręcznym zakładki konsoli czytają ten sam publiczny szkic.
//! Klik nie jest intencją zwykłej akcji. Dodaje do szkicu konkretny skutek.

use super::{Ctx, SectionCx, Tab, status_tokens};
use crate::game::Game;
use crate::manual::{add, editing, state};
use crate::pack::Pack;
use crate::text as t;
use crate::ui2::{action_bar, dial, icons::Sym, theme, widgets as w};
use bevy::prelude::World;
use bevy_egui::egui::{self, RichText, Ui, vec2};
use icewing_core::geometry::ObjectId;
use icewing_core::manual::ManualOp as Op;
use icewing_core::rules::{self, Weapon};
use icewing_core::signal::CardSlot;
use icewing_core::state::{Counter, GameState, Ship, Token};

mod attacks;
mod flight;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Lock(ObjectId),
    Attack(ObjectId, Weapon),
    Jam,
    Coordinate,
}

impl Pick {
    fn choose(self, target: ObjectId) -> Op {
        match self {
            Self::Lock(ship) => Op::ChangeToken {
                ship,
                token: Token::Lock { target },
                delta: 1,
            },
            Self::Attack(ship, weapon) => Op::StartAttack {
                ship,
                weapon,
                target,
            },
            Self::Jam => Op::ChangeToken {
                ship: target,
                token: Token::Jam,
                delta: 1,
            },
            Self::Coordinate => Op::SetActionStep {
                ship: target,
                open: true,
            },
        }
    }
}

pub(crate) fn targeting(game: &Game) -> bool {
    editing(game) && game.manual_pick.is_some()
}

// Combat can own the entire console without a selected pilot.
pub(crate) fn attack_ship(game: &Game) -> Option<ObjectId> {
    let st = &game.session.as_ref()?.manual()?.preview;
    let attack = st.attack.as_ref()?;
    [attack.attacker, attack.defender]
        .into_iter()
        .find(|&id| st.ship(id).is_some())
}

pub(crate) fn cancel(game: &mut Game) -> bool {
    game.manual_pick.take().is_some()
}

pub(crate) fn target(game: &mut Game, id: ObjectId) -> bool {
    if !editing(game) {
        return false;
    }
    let Some(pick) = game.manual_pick.take() else {
        return false;
    };
    add(game, pick.choose(id));
    true
}

pub(super) fn prepare(
    cx: &mut Ctx,
    selected: Option<ObjectId>,
    pending: bool,
) -> Option<SectionCx> {
    cx.cs.keys.clear();
    cx.cs.pick = None;
    cx.cs.target_clicks.clear();
    cx.cs.target_overlap = None;
    cx.cs.arm_card = None;
    cx.cs.ability = Default::default();
    cx.preview.0 = None;
    let draft = cx.s.manual()?;
    if cx.cs.manual_id != Some(draft.id()) {
        cx.cs.manual_id = Some(draft.id());
        if cx.s.state().attack.is_some() {
            cx.cs.tab = Tab::Attack;
        }
    }
    let ship = selected?;
    let st = &draft.preview;
    let own = st.ship(ship)?.owner == cx.s.me();
    // Changing the selected ship or phase must not change the active tab.
    if !pending && let Some(tab) = cx.cs.tab_request.take() {
        cx.cs.tab = tab;
    }
    Some(SectionCx {
        ship,
        me: cx.s.me(),
        own,
    })
}

#[derive(Default)]
enum Edit {
    #[default]
    None,
    Apply(Op),
    Pick(Pick),
    Cancel,
    Place(ObjectId),
}

impl Edit {
    fn submit(self, world: &mut World) {
        if matches!(self, Edit::None) {
            return;
        }
        let mut game = world.resource_mut::<Game>();
        if !editing(&game) {
            return;
        }
        game.manual_pick = None;
        match self {
            Self::None => (),
            Self::Cancel => crate::manual::cancel(&mut game),
            Self::Apply(op) => add(&mut game, op),
            Self::Pick(pick) => {
                crate::manual::cancel(&mut game);
                game.manual_pick = Some(pick);
                game.toasts.push(crate::game::Toast {
                    text: "Choose a target on the table. Esc cancels.".into(),
                    left: crate::game::TOAST_SECONDS,
                });
            }
            Self::Place(id) => crate::manual::place(&mut game, id),
        }
    }
}

struct Editor<'a> {
    st: &'a GameState,
    base: &'a GameState,
    ship: &'a Ship,
    id: ObjectId,
    pack: &'a Pack,
    pick: Option<Pick>,
    edit: Edit,
}

impl<'a> Editor<'a> {
    fn new(game: &'a Game, pack: &'a Pack, id: ObjectId) -> Option<Self> {
        let st = state(game);
        Some(Self {
            base: game.session.as_ref()?.state(),
            st,
            ship: st.ship(id)?,
            id,
            pack,
            pick: game.manual_pick,
            edit: Edit::None,
        })
    }

    fn set(&mut self, op: Op) {
        self.edit = Edit::Apply(op);
    }
}

pub(super) fn body(world: &mut World, ui: &mut Ui, ship: ObjectId, tab: Tab) {
    let game = world.resource::<Game>();
    let Some(mut cx) = Editor::new(game, world.resource::<Pack>(), ship) else {
        return;
    };
    let mut draw = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.add_enabled_ui(editing(game), |ui| {
            if cx.pick.is_some() || game.manual_place.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if game.manual_place.is_some() {
                        "Choose a position on the table."
                    } else {
                        "Choose a target on the table."
                    });
                    if ui
                        .add(w::button(w::Kind::Ghost, t::CANCEL).small())
                        .clicked()
                    {
                        cx.edit = Edit::Cancel;
                    }
                });
            }
            match tab {
                Tab::Tokens => cx.tokens(ui),
                Tab::Fly => cx.fly(ui),
                Tab::More => cx.more(ui),
                Tab::Attack => cx.attack(ui),
                Tab::Measure => unreachable!(),
            }
        });
    };
    let draft_id = game
        .session
        .as_ref()
        .and_then(|s| s.manual())
        .map(|d| d.id());
    ui.push_id(("manual", draft_id, ship, tab), |ui| {
        if crate::mobile::touch_ui() {
            draw(ui);
        } else {
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height(ui.available_height())
                .show(ui, draw);
        }
    });
    cx.edit.submit(world);
}

pub(super) fn identity(world: &mut World, ui: &mut Ui, ship: ObjectId) {
    let game = world.resource::<Game>();
    let Some(mut cx) = Editor::new(game, world.resource::<Pack>(), ship) else {
        return;
    };
    ui.push_id(("manual_stats", ship), |ui| {
        let th = theme::of(ui);
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        ui.horizontal(|ui| {
            w::ship_badge(
                ui,
                rules::initiative(cx.st, ship),
                cx.ship.owner.index() + 1,
                26.,
            );
            ui.add(
                egui::Label::new(RichText::new(t::ship_label(cx.st, ship)).font(th.body_strong()))
                    .truncate(),
            );
        });
        status_tokens(ui, ship, cx.st, &game.names, game.session.as_ref());
        ui.add_enabled_ui(editing(game), |ui| {
            for counter in [
                Counter::Hull,
                Counter::Shields,
                Counter::Force,
                Counter::Charges,
            ] {
                if let Some(op) = counter_row(ui, cx.base, cx.st, ship, counter) {
                    cx.set(op);
                }
            }
        });
    });
    cx.edit.submit(world);
}

// The value in the middle is clickable. A typed number becomes exactly one row.
fn number(ui: &mut Ui, current: u16, original: u16, limit: u16) -> Option<u16> {
    let mut value = None;
    let touch = crate::mobile::touch_ui();
    let side = if touch { 40. } else { 21. };
    let middle = if touch { 40. } else { 17. };
    ui.spacing_mut().button_padding = vec2(2., 2.);
    ui.spacing_mut().interact_size = vec2(middle, side);
    let th = theme::of(ui);
    let delta = |ui: &mut Ui, sign: &str, enabled: bool| {
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(sign).strong())
                .fill(th.col.raised)
                .min_size(vec2(side, side)),
        )
        .clicked()
    };
    ui.spacing_mut().item_spacing.x = 2.;
    if delta(ui, "−", current != 0) {
        value = current.checked_sub(1);
    }
    let color = if current != original {
        th.col.accent
    } else if current == 0 {
        th.col.text_muted
    } else {
        th.col.text
    };
    let response = ui
        .add(
            egui::Button::new(
                RichText::new(current.to_string())
                    .font(th.body_strong())
                    .color(color),
            )
            .frame(current != original)
            .min_size(vec2(middle, side)),
        )
        .on_hover_text(format!("Before editing: {original}. Click to set a value."));
    egui::Popup::menu(&response).show(|ui| {
        let key = response.id.with(("number", current, original));
        let mut n = ui.data(|d| d.get_temp::<u16>(key)).unwrap_or(current);
        ui.label(format!("Before editing · {original}"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut n).range(0..=limit));
            if ui.button("Set").clicked() {
                value = (n != current).then_some(n);
                ui.close();
            }
        });
        ui.data_mut(|d| d.insert_temp(key, n));
    });
    if delta(ui, "+", current < limit) {
        value = current.checked_add(1);
    }
    value
}

pub(crate) fn counter_row(
    ui: &mut Ui,
    base: &GameState,
    st: &GameState,
    ship: ObjectId,
    counter: Counter,
) -> Option<Op> {
    let current = st.ship(ship)?.counter(counter);
    let old = base.ship(ship).map_or(0, |s| s.counter(counter));
    ui.push_id((ship, counter), |ui| {
        if !crate::mobile::touch_ui() {
            ui.spacing_mut().interact_size.y = 21.;
        }
        if counter == Counter::Hull && current <= 1 {
            ui.colored_label(theme::of(ui).col.warning, "Zero hull may remove this ship.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let label = RichText::new(t::counter_name(counter)).font(theme::of(ui).small_strong());
            ui.add_sized([50., 20.], egui::Label::new(label));
            number(ui, current, old, u16::MAX).map(|value| Op::SetCounter {
                ship,
                counter,
                value,
            })
        })
        .inner
    })
    .inner
}

// A lock has a source and a target. It is not a generic token count.
const TOKENS: [(Token, &str); 13] = {
    use Token::*;
    [
        (Focus, "Focus"),
        (Evade, "Evade"),
        (Calculate, "Calc."),
        (ReinforceFore, "Fore"),
        (ReinforceAft, "Aft"),
        (Cloak, "Cloak"),
        (Stress, "Stress"),
        (Strain, "Strain"),
        (Deplete, "Deplete"),
        (Ion, "Ion"),
        (Jam, "Jam"),
        (Tractor, "Tractor"),
        (Disarm, "Disarm"),
    ]
};

fn token_label(ui: &mut Ui, sym: Sym, name: &str, tip: &str) {
    let th = theme::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        let (rect, response) = ui.allocate_exact_size(vec2(19., 19.), egui::Sense::hover());
        w::paint_sym(ui.painter(), rect, sym, w::token_color(th, sym));
        response.on_hover_text(tip);
        ui.label(RichText::new(name).font(th.small_strong()))
            .on_hover_text(tip);
    });
}

impl Editor<'_> {
    fn tokens(&mut self, ui: &mut Ui) {
        let ship = self.id;
        let width = ui.available_width();
        // At 1280×720 with the card dock open the content area is ~495 pt.
        // Keep the 14 token types on two rows, then reflow on narrower screens.
        let min = if crate::mobile::touch_ui() { 136. } else { 68. };
        let columns = ((width / min) as usize).clamp(1, 7);
        let cell = (width / columns as f32).floor();
        for row in (0..14).step_by(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                for i in row..(row + columns).min(14) {
                    ui.push_id(i, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(cell);
                            ui.spacing_mut().item_spacing.y = 2.;
                            if i == 6 {
                                self.locks(ui);
                                return;
                            }
                            let (token, name) = TOKENS[i - usize::from(i > 6)];
                            token_label(ui, Sym::token(&token), name, &t::token_name(&token));
                            let n = self.ship.token_count(token);
                            let old = self.base.ship(ship).map_or(0, |s| s.token_count(token));
                            ui.horizontal(|ui| {
                                let limit = n.saturating_add(i16::MAX as u16);
                                if let Some(value) = number(ui, n, old, limit)
                                    && let Ok(delta) =
                                        i16::try_from(i32::from(value) - i32::from(n))
                                {
                                    self.set(Op::ChangeToken { ship, token, delta });
                                }
                            });
                        });
                    });
                }
            });
        }
    }

    fn locks(&mut self, ui: &mut Ui) {
        token_label(ui, Sym::Lock, "Lock", "Choose a target on the table");
        let locks: Vec<_> = self
            .ship
            .tokens
            .iter()
            .filter_map(|(&token, &n)| {
                if let Token::Lock { target } = token {
                    Some((target, n))
                } else {
                    None
                }
            })
            .collect();
        let ship = self.id;
        let side = if crate::mobile::touch_ui() { 40. } else { 21. };
        let middle = if crate::mobile::touch_ui() { 40. } else { 17. };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.spacing_mut().button_padding = vec2(2., 2.);
            ui.spacing_mut().interact_size = vec2(middle, side);
            let remove = ui.add_enabled(
                !locks.is_empty(),
                egui::Button::new("−").min_size(vec2(side, side)),
            );
            let mut drop = |target| {
                self.set(Op::ChangeToken {
                    ship,
                    token: Token::Lock { target },
                    delta: -1,
                })
            };
            if let [(target, _)] = locks.as_slice() {
                if remove.clicked() {
                    drop(*target);
                }
            } else if !locks.is_empty() {
                egui::Popup::menu(&remove).show(|ui| {
                    for &(target, n) in &locks {
                        if ui.button(format!("#{target} × {n}")).clicked() {
                            drop(target);
                            ui.close();
                        }
                    }
                });
            }
            let count: u32 = locks.iter().map(|(_, n)| u32::from(*n)).sum();
            ui.add_sized([middle, side], egui::Label::new(count.to_string()));
            if ui
                .add(egui::Button::new("+").min_size(vec2(side, side)))
                .clicked()
            {
                self.edit = Edit::Pick(Pick::Lock(ship));
            }
        });
    }
}

/// The same controls are attached to a pilot, upgrade or public condition in
/// the card dock. The slot identity always comes from the clicked card.
pub(crate) fn card_controls(
    ui: &mut Ui,
    base: &GameState,
    st: &GameState,
    ship: ObjectId,
    card: CardSlot,
) -> Option<Op> {
    let data = st.ship(ship)?;
    let mut op = None;
    ui.push_id(("manual_card", ship, card), |ui| {
        if card == CardSlot::Pilot {
            for counter in [
                Counter::Hull,
                Counter::Shields,
                Counter::Force,
                Counter::Charges,
            ] {
                if let Some(change) = counter_row(ui, base, st, ship, counter) {
                    op = Some(change);
                }
            }
        }
        if let CardSlot::Upgrade(index) = card {
            if let Some(change) = counter_row(ui, base, st, ship, Counter::UpgradeCharges(index)) {
                op = Some(change);
            }
            if data
                .card
                .as_ref()
                .and_then(|c| c.upgrades.get(usize::from(index)))
                .is_some_and(|c| c.dual)
            {
                let label = if data.flipped.contains(&index) {
                    "Flip B → A"
                } else {
                    "Flip A → B"
                };
                if ui
                    .add(w::button(w::Kind::Secondary, label).small())
                    .clicked()
                {
                    op = Some(Op::FlipCard { ship, card: index });
                }
            }
        }
        if rules::ability::program(st, data, card).is_none() {
            return;
        }
        let response = ui.add(w::button(w::Kind::Secondary, "Card tokens").small());
        egui::Popup::menu(&response).show(|ui| {
            let count = |state: &GameState, token: Token| {
                state
                    .ship(ship)
                    .and_then(|s| s.card_state.get(&card))
                    .and_then(|c| c.tokens.get(&token).copied())
                    .unwrap_or_default()
            };
            let name = t::card_name(st, ship, card);
            ui.set_width((ui.ctx().content_rect().width() - 66.).clamp(174., 240.));
            ui.label(name);
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 140.).clamp(84., 375.))
                .show(ui, |ui| {
                    for (token, name) in TOKENS {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_sized([64., 22.], egui::Label::new(name));
                            if let Some(value) =
                                number(ui, count(st, token), count(base, token), u16::MAX)
                            {
                                op = Some(Op::SetCardToken {
                                    ship,
                                    card,
                                    token,
                                    value,
                                });
                            }
                        });
                    }
                });
        });
        if let Some(change) = used_controls(ui, st, ship, card) {
            op = Some(change);
        }
        if card == CardSlot::Pilot
            && let Some(change) = used_controls(ui, st, ship, CardSlot::ShipAbility)
        {
            op = Some(change);
        }
    });
    op
}

fn used_controls(ui: &mut Ui, st: &GameState, ship: ObjectId, card: CardSlot) -> Option<Op> {
    let program = rules::ability::program(st, st.ship(ship)?, card)?;
    let mut op = None;
    for (index, ability) in program.abilities.iter().enumerate() {
        let Some(mut used) = icewing_core::manual::ability_used(st, ship, card, index as u8) else {
            continue;
        };
        if ui
            .checkbox(&mut used, format!("Used · {}", ability.label))
            .changed()
        {
            op = Some(Op::SetAbilityUsed {
                ship,
                card,
                ability: index as u8,
                value: used,
            });
        }
    }
    op
}

pub(crate) fn damage_controls(ui: &mut Ui, st: &GameState, id: ObjectId) -> Option<Op> {
    flight::damage(ui, st, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        Action, PlayerId,
        geometry::{BaseSize, Pose},
    };

    #[test]
    fn target_pick_preserves_the_original_ship_and_weapon() {
        let weapon = Weapon::Card { card: 2 };
        assert_eq!(
            Pick::Lock(8).choose(1),
            Op::ChangeToken {
                ship: 8,
                token: Token::Lock { target: 1 },
                delta: 1
            }
        );
        assert_eq!(
            Pick::Attack(8, weapon).choose(1),
            Op::StartAttack {
                ship: 8,
                weapon,
                target: 1
            }
        );
        assert_eq!(
            Pick::Jam.choose(1),
            Op::ChangeToken {
                ship: 1,
                token: Token::Jam,
                delta: 1
            }
        );
    }

    #[test]
    fn focus_plus_in_empty_opponent_tokens_tab_stages_one_token() {
        let mut st = GameState::new(Default::default());
        let guest = PlayerId::Guest;
        icewing_core::apply(
            &mut st,
            guest,
            &Action::SpawnTestShip {
                owner: guest,
                size: BaseSize::Small,
                pose: Pose::default(),
                name: "Test".into(),
            },
        )
        .unwrap();
        let pack = Pack::default();
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(500., 150.));
        let frame = |events| {
            let mut cx = Editor {
                st: &st,
                base: &st,
                ship: &st.ships[&1],
                id: 1,
                pack: &pack,
                pick: None,
                edit: Edit::None,
            };
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| cx.tokens(ui),
            );
            let plus: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                    (t.galley.text() == "+"
                        && rect.contains_rect(bounds)
                        && s.clip_rect.contains_rect(bounds))
                    .then_some(bounds.center())
                })
                .collect();
            output.drop_without_applying_deltas();
            (plus, cx.edit)
        };
        let _ = frame(vec![]);
        let (plus, pending) = frame(vec![]);
        assert!(matches!(pending, Edit::None));
        assert_eq!(plus.len(), 14, "missing or clipped token buttons");
        let pos = plus[0];
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(matches!(
            frame(vec![egui::Event::PointerMoved(pos), button(true)]).1,
            Edit::None
        ));
        assert!(matches!(
            frame(vec![button(false)]).1,
            Edit::Apply(Op::ChangeToken {
                ship: 1,
                token: Token::Focus,
                delta: 1,
            })
        ));
        assert!(st.ships[&1].tokens.is_empty());
    }
}
