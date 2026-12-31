//! Odczytujemy stan sesji po przyjęciu poleceń, także po Undo. Osobno
//! pamiętamy obejrzenie karty i wypróbowanie zegara w tej partii.
use super::{ConsoleState, Marks, Selected, Target};
use crate::game::practice::{CardLesson, Lesson, card_lesson};
use crate::mobile::Page;
use crate::ui2::console::Tab;
use icewing_core::{
    GameId,
    geometry::Maneuver,
    rules,
    state::{AttackStep, Phase, Token},
};
use icewing_net::Session;

#[derive(Default)]
pub(in crate::ui2) struct Progress {
    table: Option<GameId>,
    pub(super) hidden: bool,
    read_card: bool,
    tried_clock: bool,
    furthest: f32,
    /// The reducer checks the practice card on a copy of the position.
    /// Panel visibility and selection can change without another action.
    card: Option<(u64, Option<CardLesson>)>,
}

pub(super) struct Hint {
    pub stage: &'static str,
    pub progress: f32,
    pub target: Option<Target>,
    pub title: &'static str,
    pub body: &'static str,
}

impl Hint {
    pub fn finished(&self) -> bool {
        self.progress >= 1.
    }
}

impl Progress {
    pub(super) fn guide(
        &mut self,
        s: &Session,
        selected: Selected,
        console: &ConsoleState,
        marks: &Marks,
        page: Option<Page>,
        zoom_cards_on_hover: bool,
    ) -> Hint {
        let id = s.state().game_id;
        if self.table != Some(id) {
            *self = Self {
                table: Some(id),
                ..Self::default()
            };
        }
        // Nie wymagaj wyłączonego powiększenia. Dotyk używa osobnego czytnika.
        if page.is_none() && !zoom_cards_on_hover {
            self.read_card = true;
        }
        let mut hint = self.step(s, selected, console, marks, page);
        // Kolejne decyzje bota przeplatają się z decyzjami gracza.
        // Samo czekanie lub zmiana zakładki nie cofa licznika.
        if Lesson::current(s.state()) != Lesson::Basics {
            return hint;
        }
        self.furthest = self.furthest.max(hint.progress);
        hint.progress = self.furthest;
        hint
    }

    fn step(
        &mut self,
        s: &Session,
        selected: Selected,
        console: &ConsoleState,
        marks: &Marks,
        page: Option<Page>,
    ) -> Hint {
        use Target::*;
        let st = s.state();
        let me = s.me();
        let stage = match st.phase {
            Phase::Setup | Phase::Planning => "PLANNING",
            Phase::System => "SYSTEM",
            Phase::Activation => "ACTIVATION",
            Phase::Engagement => "ENGAGEMENT",
            Phase::End => "END",
        };
        let hint = |progress, target, title, body| Hint {
            stage,
            progress,
            target,
            title,
            body,
        };
        let shown = |t| marks.get(t).is_some();
        let mobile = page.is_some();
        let text = |desktop, touch| if mobile { touch } else { desktop };
        let open_pilot = || {
            hint(
                0.,
                None,
                "Open Pilot",
                "Tap Pilot on the bottom bar to open the controls. Swipe inside the panel to scroll.",
            )
        };
        let waiting = || {
            hint(
                0.,
                None,
                "Watch the table",
                "The bot is taking its turn. The combat panel shows whose input is needed next.",
            )
        };
        let lesson = Lesson::current(st);
        if lesson != Lesson::Basics {
            use icewing_core::state::{ActionKind, Counter};
            let Some((&id, ship)) = st.ships.iter().find(|(_, s)| {
                s.owner == me
                    && (lesson != Lesson::Convergence
                        || s.card
                            .as_ref()
                            .is_some_and(|c| c.pilot.xws == "212thbattalionpilot"))
            }) else {
                return waiting();
            };
            let done = match lesson {
                Lesson::Gyros => {
                    ship.actions.contains(&ActionKind::Focus)
                        && (ship.actions.contains(&ActionKind::RotateArc)
                            || ship.actions.contains(&ActionKind::Boost))
                }
                Lesson::Throttle => ship.actions.contains(&ActionKind::Evade),
                Lesson::Convergence => {
                    ship.card
                        .as_ref()
                        .is_some_and(|c| ship.counter(Counter::Charges) < c.charges)
                        && st.abilities.runs.is_empty()
                }
                Lesson::Simulator => !st.devices.tokens.is_empty(),
                Lesson::Basics => false,
            };
            let title = lesson.title();
            if done {
                return hint(
                    1.,
                    None,
                    title,
                    "Lesson complete. Undo to try it again, or choose another lesson from the tutorial menu.",
                );
            }
            if st.phase == Phase::End
                || st.round > 1
                || (lesson == Lesson::Simulator && st.phase == Phase::Activation)
            {
                return hint(
                    0.9,
                    None,
                    title,
                    "The ability window has passed. Use Undo or restart the tutorial to try again.",
                );
            }
            if st.phase == Phase::Planning {
                let body = match lesson {
                    Lesson::Throttle => {
                        "Set Ric’s dial to 3 straight. Confirm Planning, then advance through System."
                    }
                    Lesson::Convergence => {
                        "Set both ships to 2 straight. Keep the LAAT/i turret facing front and rear. Confirm Planning."
                    }
                    Lesson::Simulator => {
                        "Set a 2 straight and confirm Planning. Stay in System to launch the bomb."
                    }
                    _ => {
                        "Set the A-wing to 2 straight. Confirm Planning, then advance through System."
                    }
                };
                return hint(0.1, None, title, body);
            }
            if lesson == Lesson::Simulator {
                return hint(
                    0.45,
                    None,
                    title,
                    "Select Nym and click Trajectory Simulator to launch Proton Bombs with the 5 straight template.",
                );
            }
            if st.phase == Phase::System {
                return hint(
                    0.25,
                    None,
                    title,
                    "Advance to Activation. Wait for the Defender if it moves first.",
                );
            }
            if st.phase == Phase::Activation {
                let body = match lesson {
                    Lesson::Gyros if ship.actions.contains(&ActionKind::Focus) => {
                        "Click the A-wing pilot card for Refined Gyrostabilizers. Use the red Rotate Arc to point behind you."
                    }
                    Lesson::Gyros => {
                        "Reveal and execute 2 straight, then take Focus. Stay in Activation."
                    }
                    Lesson::Throttle if st.dials.get(&id).is_some_and(|d| d.executed) => {
                        "Click Ric’s pilot card for Full Throttle. Take the white Evade before your regular action."
                    }
                    Lesson::Throttle => {
                        "Reveal Ric’s dial and fully execute 3 straight. Wait before taking your regular action."
                    }
                    _ => {
                        "Move both ships 2 straight and take Focus. Keep the turret forward. Advance to Engagement."
                    }
                };
                return hint(0.5, None, title, body);
            }
            if lesson == Lesson::Convergence {
                return hint(
                    0.8,
                    None,
                    title,
                    if st
                        .attack
                        .as_ref()
                        .is_some_and(|a| a.step == AttackStep::AttackerModifiesAttack)
                    {
                        "Select the LAAT/i and click its pilot card for Fire Convergence. Select one or two attack dice on the tray and reroll."
                    } else {
                        "Attack the Defender with Ric’s front primary weapon. Roll attack dice and wait for your attack modification step."
                    },
                );
            }
            return hint(
                0.9,
                None,
                title,
                "The activation window has passed. Undo to try again or restart the lesson.",
            );
        }
        if st.phase == Phase::End || st.round > 1 || st.mission.finished() {
            return hint(
                1.,
                None,
                "Practice complete",
                text(
                    "In a match, click cards for optional abilities without a reminder. Import squad accepts YASB links or XWS. History lists saved games. Press J for the log or F1 for controls.",
                    "In a match, tap cards for optional abilities without a reminder. Log shows the game journal and dice. Open History in the main menu for saved games.",
                ),
            );
        }
        let Some((&ship, _)) = st.ships.iter().find(|(_, u)| u.owner == me) else {
            return waiting();
        };
        if s.clock_paused() {
            self.tried_clock = true;
            return hint(
                0.,
                Some(Clock),
                "Resume the clock",
                text(
                    "Click the timer again to resume. In a match this affects both players. Opening a menu leaves the clock running.",
                    "Open the phase at the top and tap the timer to resume. In a match this affects both players.",
                ),
            );
        }
        // Luke's pilot ability comes before the other player's attack roll.
        // It must take precedence over the normal “watch the table” hint.
        if self.card.is_none_or(|(seq, _)| seq != st.seq) {
            self.card = Some((st.seq, card_lesson(st)));
        }
        if !s.phase_ready(me)
            && let Some((_, Some(lesson))) = self.card
        {
            return card_hint(lesson, selected.ship() == Some(ship), marks);
        }
        if let Some(a) = &st.attack {
            if rules::step_player(st) != Some(me) {
                return waiting();
            }
            if mobile && page != Some(Page::Pilot) && !shown(Roll) && !shown(Damage) && !shown(Done)
            {
                return hint(
                    0.,
                    None,
                    "Open Combat",
                    "Tap Combat on the bottom bar to return to the dice and combat controls.",
                );
            }
            if shown(Damage) {
                return hint(
                    0.91,
                    Some(Damage),
                    "Apply damage",
                    "Click Apply damage to resolve the results, even if they cancel out. Watch the shields and hull on your ship’s strip.",
                );
            }
            if shown(Roll) {
                return if a.step == AttackStep::RollDefense {
                    hint(
                        0.84,
                        Some(Roll),
                        "Roll your defense",
                        "You’re defending now. Click Roll for the green dice. The app sets the number of dice and shares the results.",
                    )
                } else {
                    hint(
                        0.71,
                        Some(Roll),
                        "Roll your attack",
                        "Click Roll for the red dice. Both players see the result. A completed roll can’t be undone.",
                    )
                };
            }
            if shown(Done) {
                return match a.step {
                    AttackStep::AttackerModifiesAttack | AttackStep::DefenderModifiesDefense => {
                        hint(
                            if a.step == AttackStep::AttackerModifiesAttack {
                                0.74
                            } else {
                                0.87
                            },
                            Some(Done),
                            "Check your dice",
                            "If you have a focus token and eye results, click the token to spend it. Click Done to close this step, even if you changed nothing.",
                        )
                    }
                    AttackStep::DefenderModifiesAttack | AttackStep::AttackerModifiesDefense => {
                        hint(
                            0.77,
                            Some(Done),
                            "Check the other roll",
                            "You get a turn to modify the other player’s dice. The app won’t suggest effects. Click Done to pass.",
                        )
                    }
                    _ => hint(
                        0.8,
                        Some(Done),
                        "Confirm each step",
                        "Look at the highlighted step in the combat panel. Each window needs its own Done, even with no effects to use.",
                    ),
                };
            }
            return hint(
                0.,
                None,
                "Follow the combat panel",
                "Let the dice settle. Watch the player name next to the button to see who acts next.",
            );
        }
        let select = || {
            hint(
                0.05,
                Some(Ship),
                "Select your ship",
                text(
                    "Scroll over the mat to zoom. Right-drag to rotate, middle-drag to pan. Click your pilot below or the ship on the mat to open its controls.",
                    "Use two fingers to zoom or pan. Tap Luke’s ship on the mat or select him in Ships. Hide this guide to see the table. The book opens it again.",
                ),
            )
        };
        let controls = |tab| {
            if selected.ship() != Some(ship) {
                Some(select())
            } else if mobile && page != Some(Page::Pilot) {
                Some(open_pilot())
            } else if console.collapsed && (!mobile || shown(Expand)) {
                Some(hint(
                    0.14,
                    Some(Expand),
                    "Open the controls",
                    "Click the arrow beside your pilot to expand the ship controls.",
                ))
            } else if console.tab != tab {
                Some(if tab == Tab::Attack {
                    hint(
                        0.6,
                        Some(AttackTab),
                        "Open Attack",
                        "Click the Attack tab below your ship to see its weapons.",
                    )
                } else {
                    hint(
                        0.19,
                        Some(Fly),
                        "Return to Fly",
                        "Click Fly below your ship. This tab holds the dial and action controls.",
                    )
                })
            } else {
                None
            }
        };
        if s.phase_ready(me) || !st.rolls.is_empty() {
            return hint(
                0.,
                None,
                "Waiting for the table",
                "Both players confirm each phase. Watch the top bar for the change.",
            );
        }
        match st.phase {
            Phase::Planning | Phase::Setup => {
                let dial = st.dials.get(&ship);
                let straight = dial
                    .and_then(|d| s.secrets().dials.get(&d.commit))
                    .is_some_and(|d| d.maneuver == Maneuver::straight(1));
                if straight || st.first_player.is_some() {
                    return hint(
                        0.26,
                        Some(NextPhase),
                        "Confirm your dial",
                        text(
                            "Click Next phase at the top or press Enter. Once both players confirm, the app rolls for first player. Your dial stays hidden.",
                            "Tap Next phase at the top. Once both players confirm, the app rolls for first player. Your dial stays hidden.",
                        ),
                    );
                }
                if mobile {
                    if selected.ship() != Some(ship) {
                        return select();
                    }
                } else if let Some(h) = controls(Tab::Fly) {
                    return h;
                }
                if shown(Read) {
                    self.read_card = true;
                }
                if dial.is_none() && !self.read_card {
                    if shown(CardHandle) || (mobile && page != Some(Page::Cards)) {
                        return hint(
                            0.1,
                            Some(CardHandle),
                            "Show the cards",
                            text(
                                "Click the card panel arrow or press C to open your pilot’s cards.",
                                "Tap Cards on the bottom bar to open your pilot’s cards.",
                            ),
                        );
                    }
                    return hint(
                        0.12,
                        Some(Card),
                        "Read your pilot card",
                        text(
                            "Right-click Luke’s card to read it. The word “may” means you choose. To use the ability, left-click the card at the right moment.",
                            "Tap Luke’s name to read his pilot card. The word “may” means you choose. Tap Use at the right moment to use his ability.",
                        ),
                    );
                }
                if mobile && let Some(h) = controls(Tab::Fly) {
                    return h;
                }
                if dial.is_some() {
                    return hint(
                        0.21,
                        Some(Straight),
                        "Change the dial",
                        "You picked a different move. Click the straight arrow on row 1 to line up this exercise. You can change a hidden dial before confirming.",
                    );
                }
                hint(
                    0.2,
                    Some(Straight),
                    "Set a hidden dial",
                    "In Fly, click the straight arrow on row 1. This sets your dial without moving the ship. The app won’t preview its final position.",
                )
            }
            Phase::System if !self.tried_clock && (shown(Clock) || mobile) => hint(
                0.3,
                Some(Clock),
                "Pause the clock",
                text(
                    "Click the timer at the top. It started when both players confirmed their dials. You can pause it while you check a card.",
                    "Open the phase at the top and tap the timer to pause the game. It started when both players confirmed their dials.",
                ),
            ),
            Phase::System => hint(
                0.34,
                Some(NextPhase),
                "Advance from System",
                "The app handles mandatory effects and asks for required choices. There’s nothing to do here. Click Next phase to continue.",
            ),
            Phase::Activation => {
                if shown(NextPhase) {
                    if shown(Tokens)
                        && console.tab != Tab::Tokens
                        && st.ships[&ship].token_count(Token::Focus) > 0
                    {
                        return hint(
                            0.53,
                            Some(Tokens),
                            "Find your token",
                            "Click Tokens to inspect your ship’s tokens. You can also see the green focus icon next to your ship and below its name.",
                        );
                    }
                    return hint(
                        0.56,
                        Some(NextPhase),
                        "Move on to combat",
                        text(
                            "Click Next phase. Before moving on, you can undo a reversible action with Ctrl+Z. Hover over disabled buttons to see why they’re blocked.",
                            "Tap Next phase to move on. Before you do, you can undo a reversible action from Tools.",
                        ),
                    );
                }
                let needs_action = rules::action_required(st) == Some(ship);
                if !rules::live_queue(st)
                    .iter()
                    .any(|q| q.current && q.ship == ship)
                {
                    return hint(
                        0.36,
                        None,
                        "Watch the queue",
                        text(
                            "The bot moves first. The queue shows the active ship. Your controls change when it’s your turn.",
                            "The bot moves first. Ships shows the queue. Your controls change when it’s your turn.",
                        ),
                    );
                }
                if let Some(h) = controls(Tab::Fly) {
                    return h;
                }
                if needs_action {
                    if shown(Focus) {
                        return hint(
                            0.5,
                            Some(Focus),
                            "Take an action",
                            "Click the eye icon for Focus. Your token appears on the ship strip. In a regular game you must pick an action or click Skip action.",
                        );
                    }
                    if shown(Skip) {
                        return hint(
                            0.5,
                            Some(Skip),
                            "Close the action step",
                            "Click Skip action to move on. The bar only shows actions you can attempt. The app checks the outcome after you choose.",
                        );
                    }
                    return hint(
                        0.5,
                        None,
                        "Finish or cancel",
                        text(
                            "Complete your choice or press Esc to return to the action bar. You can skip the action there.",
                            "Complete your choice or cancel it to return to the action bar. You can skip the action there.",
                        ),
                    );
                }
                if shown(Execute) {
                    hint(
                        0.44,
                        Some(Execute),
                        "Move the ship",
                        "Click Execute to carry out the revealed maneuver. The app moves the ship and checks for collisions.",
                    )
                } else {
                    hint(
                        0.4,
                        Some(Reveal),
                        "Reveal the dial",
                        "Click Reveal in your ship’s controls. Both players can now see your choice. Revealing and moving are separate clicks.",
                    )
                }
            }
            Phase::Engagement => {
                if shown(NextPhase) {
                    return hint(
                        0.96,
                        Some(NextPhase),
                        "End the exchange",
                        "Click Next phase to finish the exercise. In a regular game, the two players confirm the end of combat together.",
                    );
                }
                if !rules::is_current(st, ship) {
                    return waiting();
                }
                if shown(Defender) {
                    return hint(
                        0.67,
                        Some(Defender),
                        "Choose a target",
                        text(
                            "Only after you choose a weapon does the app list legal targets, range and obstruction. Click the target row or the enemy ship. Esc cancels.",
                            "Choosing a weapon shows legal targets, range and obstruction. Tap the target row or the enemy ship.",
                        ),
                    );
                }
                if let Some(h) = controls(Tab::Attack) {
                    return h;
                }
                if console.picking() && shown(Pass) {
                    return hint(
                        0.66,
                        Some(Pass),
                        "No target in arc",
                        "Click Pass if the target list is empty. To try the full exchange, open the top-left menu and choose Restart tutorial.",
                    );
                }
                hint(
                    0.61,
                    Some(Attack),
                    "Choose your weapon",
                    "Click Attack for the primary weapon. In a regular game, click a weapon upgrade to use it instead. Pass skips your attack.",
                )
            }
            Phase::End => unreachable!(),
        }
    }
}

pub(super) fn card_hint(lesson: CardLesson, selected: bool, marks: &Marks) -> Hint {
    let mobile = crate::mobile::touch_ui();
    let text = |desktop, touch| if mobile { touch } else { desktop };
    let (progress, stage, target, title, body) = match lesson {
        CardLesson::OpenFoils(i) => (
            0.38,
            "ACTIVATION",
            Target::Upgrade(i),
            "Click a card to use it",
            text(
                "Before revealing your dial, click Servomotor S-foils in the card panel. The card flips to Open and your primary attack gets its full dice back.",
                "Before revealing your dial, tap Servomotor S-foils in Cards. The card flips to Open and your primary attack gets its full dice back.",
            ),
        ),
        CardLesson::HeightenedPerception(i) => (
            0.58,
            "ENGAGEMENT",
            Target::Upgrade(i),
            "Spend Force with a card",
            text(
                "At the start of combat, click Heightened Perception. The card spends 1 Force for you. Look for initiative 7 in the queue.",
                "At the start of combat, tap Heightened Perception. The card spends 1 Force for you. Open Ships to see initiative 7 in the queue.",
            ),
        ),
        CardLesson::RecoverForce => (
            0.82,
            "ENGAGEMENT",
            Target::Card,
            "Use your pilot ability",
            "You’re the defender. Click Luke Skywalker’s pilot card to recover 1 Force before the attack roll. The bot is waiting for your click.",
        ),
    };
    let hint = |target, title, body| Hint {
        stage,
        progress,
        target,
        title,
        body,
    };
    if !selected {
        return hint(
            Some(Target::Ship),
            "Select Luke",
            text(
                "Click Luke’s ship strip below to get back to his cards.",
                "Open Ships and select Luke to get back to his cards.",
            ),
        );
    }
    if marks.get(Target::CardHandle).is_some() {
        return hint(
            Some(Target::CardHandle),
            "Show the cards",
            text(
                "Click the card panel arrow or press C to open Luke’s cards.",
                "Tap Cards on the bottom bar to open Luke’s cards.",
            ),
        );
    }
    if marks.get(target).is_none_or(|rect| rect.height() < 12.) {
        return hint(
            None,
            "Scroll through your cards",
            if mobile {
                match lesson {
                    CardLesson::RecoverForce => "Swipe down in Cards to find Luke’s pilot card.",
                    CardLesson::OpenFoils(_) => "Swipe up in Cards to find Servomotor S-foils.",
                    CardLesson::HeightenedPerception(_) => {
                        "Swipe up in Cards to find Heightened Perception."
                    }
                }
            } else {
                match lesson {
                    CardLesson::RecoverForce => {
                        "Scroll up in the card panel to find Luke’s pilot card."
                    }
                    CardLesson::OpenFoils(_) => {
                        "Scroll through the card panel to find Servomotor S-foils below Luke’s pilot card."
                    }
                    CardLesson::HeightenedPerception(_) => {
                        "Scroll through the card panel to find Heightened Perception below Luke’s pilot card."
                    }
                }
            },
        );
    }
    hint(Some(target), title, body)
}
