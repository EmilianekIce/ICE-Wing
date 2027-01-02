//! Reducer: jedyne miejsce, które zmienia [`GameState`].
//!
//! Reducer sprawdza poprawność formalną (istnienie obiektów, zakresy, wykonalność ruchu)
//! oraz protokoły uczciwości z [`crate::fair`]: kolejność kroków, zgodność z commitami i to,
//! kto może wykonać który krok (tarcza: właściciel statku; rzut: commit i reveal rzucający,
//! wkład jego przeciwnik). Przed każdą akcją woła [`rules::validate`] (przebieg rundy, krok
//! 10c.1); odrzucenie przez zasady to `ActionError::Rule`. Skutki uboczne akcji (znaczniki
//! rundy, nowa runda, pierwszy gracz) liczy reducer w tym samym wpisie logu i dopisuje do tego
//! samego wpisu cofania, więc jedno `Undo` cofa akcję razem z nimi.
//!
//! Cofanie (krok 10b.1, decyzja użytkownika 2026-11-29: "cofanie zawsze, druga osoba
//! kontroluje"): akcja, która coś zmieniła, dopisuje na stos cofania swojego autora
//! (`PlayerState::undo`) wpis [`UndoOp`] z tym, co trzeba odwrócić. Barier nie ma: cofnąć da
//! się też odsłonięcie tarczy (wraca zakryta z tym samym commitem) i cały rzut (`RollCommit`
//! razem z `RollReveal`); dziennik pokazuje jawnie, co cofnięto. Wyjątek: rzutu w toku po
//! wkładzie przeciwnika nie da się cofnąć (rzucający zna już wynik i mógłby rzucić od nowa
//! po cichu); taki wpis jest nieaktualny, a rzut trzeba ujawnić. Rzut kości ataku i obrony
//! zmienia przy commicie atak (`UndoOp::Attack`), więc pod rzutem w toku nie da się też cofnąć
//! `Engage` ani kroku ataku; w oknie ujawnienia rzutu obrażeń (po wkładzie) reducer przyjmuje
//! tylko ujawnienie, wkład i czat (`rules::damage_reveal_window`). `Action::Undo` zdejmuje
//! ostatni wpis autora; wpis nieaktualny (skutek główny zmieniony od tamtej pory) jest
//! zdejmowany bez zmiany reszty stanu. Stos jest częścią stanu i `state_hash`, więc oba peery
//! liczą go tak samo.

use std::collections::{BTreeMap, BTreeSet};

use crate::action::{
    AbilityOp, Action, ActionError, Event, MAX_ABILITY_OPS, MAX_CHAT_LEN, MAX_DICE, MAX_NAME_LEN,
    MAX_UNDO, MAX_UNDO_OPS,
};
use crate::fair::{self, Drawn, RollStream};
use crate::geometry::{FULL_TURN, Maneuver, Move, ObjectId, Pose};
use crate::rules::{self, ManeuverRun};
use crate::rules::{activation, devices, mission, obstacle, reserve};
use crate::signal::CardSlot;
use crate::squad::{Difficulty, Squad, ship_labels};
use crate::state::{
    AttackStep, ChatLine, Counter, Dial, DieColor, DieFace, GameState, MAX_PENDING, PendingKind,
    PendingRoll, Phase, PlayerId, RollId, RollOutcome, RollReason, RollResult, RollSpec, Secret32,
    Ship, Token, UndoEntry, UndoOp,
};

/// Stosuje akcję gracza `actor`. Przy błędzie stan zostaje bez zmian.
///
/// Przy powodzeniu `state.seq` rośnie o 1 (numer wpisu logu tej akcji).
pub fn apply(
    state: &mut GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<Vec<Event>, ActionError> {
    // Praca na kopii daje gwarancję "błąd = brak zmian" niezależnie od kolejności kroków
    // w poszczególnych akcjach (stan jest mały, kopia jest tania przy tempie gry planszowej).
    let mut next = state.clone();
    let events = reduce(&mut next, actor, action)?;
    *state = next;
    Ok(events)
}

/// Co akcja robi ze stosem cofania autora.
enum Stack {
    /// Nic: akcja nic nie zmieniła albo nie ma własnego wpisu (czat, wkład do cudzego rzutu,
    /// `RollReveal` uzupełniający wpis swojego `RollCommit`, samo `Undo`).
    Keep,
    /// Nowy wpis na wierzchu: skutek główny i skutki uboczne.
    Push(Vec<UndoOp>),
}

impl Stack {
    fn one(op: UndoOp) -> Self {
        Stack::Push(vec![op])
    }
}

/// Wpis tylko wtedy, gdy akcja coś zmieniła.
fn push_if(changed: bool, op: UndoOp) -> Stack {
    if changed { Stack::one(op) } else { Stack::Keep }
}

/// Stosuje akcję w miejscu. Przy błędzie stan może być częściowo zmieniony, więc wywołujący
/// musi go odrzucić (kopia w [`apply`], przerwany replay).
pub(crate) fn reduce(
    state: &mut GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<Vec<Event>, ActionError> {
    reduce_action(state, actor, action, Source::Intent)
}

/// Zapisane ruchy sprzed wyboru pozycji Tallona mogły kończyć się
/// częściowym skrętem przy wolnym boku. Ich wyniku nie wolno już zmieniać.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Intent,
    Log { legacy: bool },
}

pub(crate) fn reduce_with_rules(
    state: &mut GameState,
    actor: PlayerId,
    action: &Action,
    legacy: bool,
) -> Result<Vec<Event>, ActionError> {
    reduce_action(state, actor, action, Source::Log { legacy })
}

fn reduce_action(
    state: &mut GameState,
    actor: PlayerId,
    action: &Action,
    source: Source,
) -> Result<Vec<Event>, ActionError> {
    if mission::conceded(state).is_some() && !matches!(action, Action::Chat { .. }) {
        return Err(rules::RuleError::GameOver.into());
    }
    if matches!(action, Action::Concede) {
        rules::validate(state, actor, action)?;
        if let Some(&roll) = state.rolls.keys().next() {
            return Err(ActionError::RollPending(roll));
        }
        // Freeze the table exactly as it stands. Do not resolve a pending
        // attack or fire any new card triggers on the way out.
        state.seq += 1;
        let event = mission::concede(state, actor);
        push_undo(state, actor, vec![UndoOp::Conceded])?;
        return Ok(vec![event]);
    }
    let timed = matches!(action, Action::FinishTimedRound);
    let action = if timed {
        if mission::timed_result(state).is_none() {
            return Err(rules::RuleError::UseNextPhase.into());
        }
        &Action::NextPhase
    } else {
        action
    };
    let legacy = matches!(source, Source::Log { legacy: true });
    // Ręczne korekty nie są kliknięciami kart. Nie zamykają okien, nie
    // wywołują automatów i w całości odpowiadają za swoje stosy oraz seq.
    match action {
        Action::ManualBatch { rows } => return crate::manual::apply(state, actor, rows),
        Action::ManualRevert { of_seq } => return crate::manual::revert(state, *of_seq),
        Action::Undo if crate::manual::blocked(state, actor) => {
            return Err(crate::manual::blocked_error());
        }
        _ => {}
    }
    // Podczas losowania nie zmieniamy puli scenariuszy ani warunków strzału.
    if let Some((&roll, _)) = state.rolls.iter().find(|(_, r)| {
        matches!(
            r.spec,
            RollSpec::Mission | RollSpec::ProtonShot { .. } | RollSpec::MissionStrike { .. }
        )
    }) && !matches!(
        action,
        Action::RollContribute { .. } | Action::RollReveal { .. } | Action::Chat { .. }
    ) {
        return Err(ActionError::RollPending(roll));
    }
    // Po zakończeniu partii nie można już wnieść wkładu ani ujawnić wyniku.
    // Nawet przed wkładem obrażenia mogą jeszcze zmienić zwycięzcę.
    if state.phase == Phase::End
        && matches!(action, Action::NextPhase)
        && let Some(&roll) = state.rolls.keys().next()
    {
        return Err(ActionError::RollPending(roll));
    }
    // Okno ujawnienia rzutu obrażeń: stan zmienia tylko ujawnienie (`rules::damage_reveal_window`).
    if let Some(id) = rules::damage_reveal_window(state)
        && !matches!(
            action,
            Action::RollReveal { .. } | Action::RollContribute { .. } | Action::Chat { .. }
        )
    {
        return Err(ActionError::RollPending(id));
    }
    // Losowanie naprawy zamraża pulę. Przed wkładem można jeszcze cofnąć commit.
    if let Some(roll) = state.abilities.repair_roll()
        && !matches!(
            action,
            Action::RollContribute { .. } | Action::RollReveal { .. } | Action::Chat { .. }
        )
        && !(matches!(action, Action::Undo)
            && state
                .rolls
                .get(&roll)
                .is_some_and(|p| p.owner == actor && p.contribution.is_none()))
    {
        return Err(ActionError::RollPending(roll));
    }
    // Od rozpoczęcia rzutu za kolizję nie może zniknąć ani statek, ani zobowiązanie.
    if let Some((&roll, _)) = state
        .rolls
        .iter()
        .find(|(_, p)| matches!(p.spec, RollSpec::FriendlyOverlap { .. }))
        && !matches!(
            action,
            Action::RollContribute { .. } | Action::RollReveal { .. } | Action::Chat { .. }
        )
    {
        return Err(ActionError::RollPending(roll));
    }
    let granted = rules::granted_move(state, action);
    let action = granted.as_ref().unwrap_or(action);
    rules::validate(state, actor, action)?;
    state.seq += 1;
    // Silnik zdolności (krok P.13.1): migawka przed akcją, zamknięcie momentów krokiem gry.
    let abilities_before = state.abilities.clone();
    let linked = if legacy {
        None
    } else {
        activation::linked_action(state, action)
    };
    let closing = linked.is_none()
        && rules::ability::active(state)
        && rules::ability::moments::closes_with_rules(state, action, legacy);
    if closing {
        rules::ability::moments::close(state);
    }
    let (phase_from, round_from) = (state.phase, state.round);
    // Ogień jednoczesny może zatrzymać na stole statek już zniszczony.
    // Nie wolno ponownie uruchomić jego zdolności w kolejnej akcji.
    let destroyed_before: Vec<_> = state
        .ships
        .iter()
        .filter(|(_, s)| state.phase != Phase::Setup && rules::destroyed(s))
        .map(|(&id, _)| id)
        .collect();
    let activation_before = state.activation;
    let reserve_before = state.reserve.clone();
    let devices_before = state.devices.clone();
    // Poza fazą systemową zmiana sposobu zrzutu dotyczy tylko
    // bieżącego zdarzenia (np. zrzut po wykonaniu ataku).
    if closing && state.phase != Phase::System {
        state.devices.clear_adjustments();
    }
    let granted_action = linked.is_some()
        || matches!(action, Action::PerformAction {ship, action, ..}
        if rules::ability::grant_for(state, *ship, Some(action.kind().into())).is_some()
            && !rules::ability::run::replaces_regular(state))
        || rules::ability::run::granted_card_action(state, action);
    // Po SLAM lub zagraniu karty krok akcji może już być zamknięty.
    // Stres przed rozpoczęciem akcji może zniknąć w trakcie niebieskiego SLAM.
    // Sam czerwony koszt akcji nie czyni z niej akcji wykonanej pod stresem.
    let stressed: Vec<_> = state
        .ships
        .iter()
        .filter_map(|(&id, ship)| (ship.token_count(Token::Stress) > 0).then_some(id))
        .collect();
    let action_step = activation_before
        .filter(|a| !granted_action && activation::open(state, a.ship))
        .map(|a| a.ship);
    let carrying: Vec<_> = state
        .ships
        .iter()
        .filter(|&(&id, _)| state.mission.knows(id) || state.mission.towing(id).is_some())
        .map(|(&id, s)| (id, s.owner, s.pose, s.size))
        .collect();
    // Krok P.13.3: atak sprzed akcji (fakty ataku zakończonego akcją, okna ataku).
    let fight_before = state.attack.clone();
    let (events, stack) = match action {
        Action::UseCardAbility { .. } | Action::AbilityInput { .. }
            if state.abilities.damage_review.is_some() =>
        {
            let mut fx = rules::Effects {
                events: vec![],
                ops: vec![],
            };
            rules::review::answer(state, actor, action, &mut fx)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::ShareShields { carrier, count } => {
            state.reserve.share(*carrier, *count);
            (
                vec![Event::ShieldsShared {
                    carrier: *carrier,
                    count: *count,
                }],
                Stack::Keep,
            )
        }
        Action::PlaceReserve { ship, pose } => {
            let fx = reserve::place(state, *ship, *pose);
            (fx.events, push_ops(fx.ops))
        }
        Action::Dock { ship, carrier } => {
            let fx = reserve::dock(state, *ship, *carrier);
            (fx.events, push_ops(fx.ops))
        }
        Action::Deploy {
            ship,
            rear,
            maneuver,
        } => {
            let fx = reserve::deploy(state, *ship, *rear, *maneuver, source == Source::Intent)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::Abandon { ship } => {
            let fx = reserve::abandon(state, *ship);
            (fx.events, push_ops(fx.ops))
        }
        Action::PlaceBuoy {
            ship,
            center,
            heading,
        } => {
            let device = devices::place_buoy(state, actor, *ship, *center, *heading)?;
            (
                vec![Event::DevicePlaced {
                    ship: *ship,
                    device,
                    launch: false,
                }],
                Stack::Keep,
            )
        }
        Action::RelocateTeam { device, template } => {
            let fx = devices::relocate_team(state, actor, *device, *template)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::RelocateProbe {
            device,
            guide,
            bank,
        } => {
            let fx = devices::relocate(state, actor, *device, *guide, *bank)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::ResolveDevice { target } => {
            let mut fx = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            devices::resolve(state, *target, &mut fx)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::SelectObstacles { xws } => {
            let op = state.obstacles.select(actor, xws);
            (
                vec![Event::ObstaclesSelected {
                    player: actor,
                    xws: xws.clone(),
                }],
                op.map_or(Stack::Keep, Stack::one),
            )
        }
        Action::PlaceObstacle { id, pose } | Action::PlaceObstacleFlipped { id, pose } => {
            let flipped = matches!(action, Action::PlaceObstacleFlipped { .. });
            let op = rules::obstacle::place(state, actor, *id, *pose, flipped);
            (
                vec![Event::ObstaclePlaced {
                    player: actor,
                    id: *id,
                    pose: *pose,
                }],
                op.map_or(Stack::Keep, Stack::one),
            )
        }
        Action::SetScenario { scenario } => {
            let stack = if state.mission.scenario != *scenario {
                let mut ops = vec![state.mission.select(*scenario)];
                if let Some(roll) = mission::retire_draw(state) {
                    ops.push(UndoOp::MissionOverride { roll });
                }
                Stack::Push(ops)
            } else {
                Stack::Keep
            };
            (
                vec![Event::ScenarioSet {
                    scenario: *scenario,
                }],
                stack,
            )
        }
        Action::PlaceSatellite { center, heading } => {
            if !(0..FULL_TURN).contains(heading) {
                return Err(ActionError::PoseOutOfRange);
            }
            let (ev, op) = mission::place(state, *center, *heading, actor);
            (vec![ev], Stack::one(op))
        }
        Action::Scramble { ship, satellite } => {
            let fx = mission::scramble(state, *ship, *satellite, actor);
            (fx.events, Stack::Push(fx.ops))
        }
        Action::Transmit { ship, cache } | Action::Tow { ship, cache } => {
            let fx = mission::cache_action(
                state,
                *ship,
                *cache,
                matches!(action, Action::Transmit { .. }),
            );
            (fx.events, Stack::Push(fx.ops))
        }
        Action::ForgetKnowledge { ship } => {
            let (ev, op) = mission::forget_knowledge(state, *ship);
            (vec![ev], Stack::one(op))
        }
        Action::Jettison { ship } => {
            let (ev, op) = mission::jettison(state, *ship);
            (vec![ev], Stack::one(op))
        }
        Action::DropCache { center } => {
            let (ev, op) = mission::drop_cache(state, *center);
            (vec![ev], Stack::one(op))
        }
        Action::SetObjectives { points } => {
            let (ev, op) = mission::award(state, actor, *points);
            (vec![ev], Stack::one(op))
        }
        Action::ManualBatch { .. }
        | Action::ManualRevert { .. }
        | Action::FinishTimedRound
        | Action::Concede => {
            unreachable!()
        }
        Action::Chat { text } => {
            check_text(text, MAX_CHAT_LEN, false)?;
            state.chat.push(ChatLine {
                seq: state.seq,
                from: actor,
                text: text.clone(),
            });
            let ev = Event::ChatPosted {
                from: actor,
                seq: state.seq,
            };
            // Wpis ręczny nie może dopiero przy następnej wiadomości wykonać
            // dodatkowych skutków. Starsze logi nie zawierają tej granicy.
            if PlayerId::ALL
                .into_iter()
                .any(|p| crate::manual::blocked(state, p))
            {
                return Ok(vec![ev]);
            }
            (vec![ev], Stack::Keep)
        }
        Action::SpawnTestShip {
            owner,
            size,
            pose,
            name,
        } => {
            check_text(name, MAX_NAME_LEN, true)?;
            check_pose(*pose)?;
            let id = new_object_id(state)?;
            state.ships.insert(
                id,
                Ship {
                    owner: *owner,
                    name: name.clone(),
                    size: *size,
                    pose: *pose,
                    counters: Default::default(),
                    tokens: Default::default(),
                    card: None,
                    flipped: Default::default(),
                    activated: false,
                    engaged: false,
                    turret: Default::default(),
                    actions: Default::default(),
                    ion_maneuver: false,
                    damage: Vec::new(),
                    card_state: BTreeMap::new(),
                    conditions: Vec::new(),
                    attacks_round: Vec::new(),
                },
            );
            let ev = Event::ShipSpawned {
                ship: id,
                owner: *owner,
            };
            let op = UndoOp::Spawned {
                ships: vec![id],
                squad: false,
            };
            (vec![ev], Stack::one(op))
        }
        Action::SpawnSquad { player, squad } => {
            let (events, ships) = spawn_squad(state, actor, *player, squad)?;
            (events, Stack::one(UndoOp::Spawned { ships, squad: true }))
        }
        Action::FlipCard { ship: id, card } => {
            let ship = ship_mut(state, *id)?;
            let upgrade = ship
                .card
                .as_ref()
                .and_then(|c| c.upgrades.get(usize::from(*card)))
                .ok_or(ActionError::UnknownCard {
                    ship: *id,
                    card: *card,
                })?;
            if !upgrade.dual {
                return Err(ActionError::NotDual {
                    ship: *id,
                    card: *card,
                });
            }
            let (mut events, mut ops) = (Vec::new(), Vec::new());
            flip_card(ship, *id, *card, &mut events, &mut ops);
            (events, Stack::Push(ops))
        }
        Action::SetPose { object, pose } => {
            check_pose(*pose)?;
            let deploying = rules::deployment::active(state);
            let ship = ship_mut(state, *object)?;
            let from = ship.pose;
            ship.pose = *pose;
            let ev = Event::PoseSet {
                object: *object,
                from,
                to: *pose,
            };
            let (changed, op) = if deploying && ship.card.is_some() {
                let new = !state.deployed.contains(object);
                if new {
                    state.deployed.push(*object);
                }
                (
                    new || from != *pose,
                    UndoOp::Deployed {
                        ship: *object,
                        from,
                        to: *pose,
                        new,
                    },
                )
            } else {
                (
                    from != *pose,
                    UndoOp::Pose {
                        ship: *object,
                        from,
                        to: *pose,
                        dial_executed: None,
                    },
                )
            };
            (vec![ev], push_if(changed, op))
        }
        Action::ExecuteTallon { ship, offset } => {
            if state.unit_owner(*ship) != Some(actor) {
                return Err(ActionError::NotOwner(*ship));
            }
            let mut run = rules::tallon_run(state, *ship).ok_or(rules::RuleError::DialRequired)?;
            run.maneuver = run.maneuver.with_tallon_offset(*offset);
            rules::check_tallon(state, *ship, run.maneuver)?;
            let (events, ops) = execute_run(state, *ship, run)?;
            (events, push_ops(ops))
        }
        Action::ExecuteManeuver { ship, maneuver } => {
            let (events, ops) = execute_maneuver(state, *ship, *maneuver, None, false, source)?;
            (events, push_ops(ops))
        }
        Action::ExecuteManeuverAs {
            ship,
            maneuver,
            difficulty,
            keep_red,
        } => {
            let (events, ops) = execute_maneuver(
                state,
                *ship,
                *maneuver,
                Some(*difficulty),
                *keep_red,
                source,
            )?;
            (events, push_ops(ops))
        }
        Action::ExecuteActionMove { ship, action_move } => {
            let (events, ops) = execute_move(state, *ship, (*action_move).into(), None, false)?;
            (events, push_ops(ops))
        }
        Action::UseAbility { ship, card, ops } => {
            let (events, ops) = use_ability(state, actor, *ship, *card, ops)?;
            (events, Stack::Push(ops))
        }
        Action::Undo => (vec![undo(state, actor)?], Stack::Keep),
        Action::UseCardAbility {
            ship,
            card,
            ability,
        } => {
            let mut fx = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            rules::ability::moments::before_click(
                state,
                rules::ability::AbilityRef {
                    ship: *ship,
                    card: *card,
                    ability: *ability,
                },
                &mut fx,
            );
            rules::ability::use_card(state, actor, *ship, *card, *ability, &mut fx)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::AbilityInput { input } => {
            let mut fx = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            rules::ability::input(state, actor, input, &mut fx)?;
            (fx.events, push_ops(fx.ops))
        }
        Action::SetCounter {
            ship: id,
            counter,
            value,
        } => {
            let ship = ship_mut(state, *id)?;
            let from = ship.counter(*counter);
            set_counter(ship, *counter, *value);
            let ev = Event::CounterChanged {
                ship: *id,
                counter: *counter,
                from,
                to: *value,
            };
            let op = UndoOp::Counter {
                ship: *id,
                counter: *counter,
                from,
                to: *value,
            };
            (vec![ev], push_if(from != *value, op))
        }
        Action::AddToken { ship: id, token } => {
            if let Token::Lock { target } = *token
                && (target == *id || !state.lock_target(target))
            {
                return Err(ActionError::InvalidLockTarget(target));
            }
            let ship = ship_mut(state, *id)?;
            let count = add_token(ship, *token).ok_or(ActionError::TooManyTokens {
                ship: *id,
                token: *token,
            })?;
            let ev = Event::TokenAdded {
                ship: *id,
                token: *token,
                count,
            };
            let op = UndoOp::TokenAdded {
                ship: *id,
                token: *token,
            };
            // Skutki żetonu przy nałożeniu (zagłuszenie, jonizacja; krok 12a).
            let mut fx = rules::Effects {
                events: vec![ev],
                ops: vec![op],
            };
            rules::token_gained(state, actor, *id, *token, &mut fx);
            (fx.events, push_ops(fx.ops))
        }
        Action::PerformAction {
            ship,
            action,
            difficulty,
        } => {
            let extend =
                rules::ability::steps_move::overdrive(state, *ship, action.kind(), *difficulty);
            let (mut events, mut ops) =
                rules::perform_action(state, actor, *ship, *action, *difficulty)?;
            if let crate::action::ShipAction::Slam(m) = action {
                let mut fx = rules::Effects { events, ops };
                let d = rules::maneuver_difficulty(state, *ship, m.on_dial());
                let mut run = rules::maneuver_run(state, *ship, &state.ships[ship], *m, d, false);
                if extend {
                    rules::ability::steps_move::longer_slam(&mut run.maneuver);
                }
                if source == Source::Intent {
                    rules::check_tallon(state, *ship, run.maneuver)?;
                }
                let (moved, undo) =
                    execute_move(state, *ship, run.maneuver.into(), Some(run), true)?;
                let failed = matches!(moved.first(), Some(Event::Moved { maneuver: None, .. }));
                fx.events.extend(moved);
                fx.ops.extend(undo);
                if failed {
                    failed_action(&mut fx.events);
                } else {
                    rules::check_after_moving(state, *ship, &run, &mut fx);
                    activation::moved(state, *ship, run.maneuver.speed, true, &mut fx);
                    rules::damage_after_maneuver(state, *ship, &run, &mut fx);
                    rules::give_token(state, actor, *ship, Token::Disarm, &mut fx)?;
                }
                (events, ops) = (fx.events, fx.ops);
            }
            if let crate::action::ShipAction::Reposition(m) = action {
                let mv = if extend {
                    rules::ability::steps_move::longer_move(*m)
                } else {
                    *m
                };
                let (moved, undo) = execute_move(state, *ship, mv.into(), None, false)?;
                // Nieudana próba zużywa akcję i koszt, ale nie wyzwala „po wykonaniu”.
                if matches!(
                    moved.first(),
                    Some(Event::Moved {
                        kind: crate::geometry::MoveKind::Blocked,
                        ..
                    })
                ) {
                    failed_action(&mut events);
                }
                events.extend(moved);
                ops.extend(undo);
            }
            // Krok P.13.2: akcja z uprawnienia przebiegu (`GrantAction`) wznawia przebieg.
            let mut fx = rules::Effects { events, ops };
            rules::ability::action_done(state, *ship, action.kind().into(), &mut fx);
            (fx.events, Stack::Push(fx.ops))
        }
        Action::ResolveJam { ship, token } => {
            let (events, ops) = rules::resolve_jam(state, actor, *ship, *token)?;
            (events, Stack::Push(ops))
        }
        Action::RemoveToken { ship: id, token } => {
            let ship = ship_mut(state, *id)?;
            let count = remove_token(ship, *token).ok_or(ActionError::TokenMissing {
                ship: *id,
                token: *token,
            })?;
            let ev = Event::TokenRemoved {
                ship: *id,
                token: *token,
                count,
            };
            let op = UndoOp::TokenRemoved {
                ship: *id,
                token: *token,
            };
            (vec![ev], Stack::one(op))
        }
        Action::SetPhase { phase, round } => {
            // Krok P.13.2 (recenzja): wyjście z rozstawienia przez `SetPhase` uruchamia
            // obowiązki "Setup:" jak `NextPhase`; obowiązek czekający na gracza wstrzymuje zmianę.
            let mut pre = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            if state.phase == Phase::Setup
                && *phase != Phase::Setup
                && rules::ability::active(state)
            {
                rules::ability::moments::phase_end(state, Phase::Setup, &mut pre);
            }
            if state.abilities.busy() || state.devices.choice.is_some() {
                (pre.events, push_ops(pre.ops))
            } else {
                let from = (state.phase, state.round);
                let to = (*phase, *round);
                state.phase = *phase;
                state.round = *round;
                let mut events = pre.events;
                events.push(Event::PhaseChanged {
                    phase: *phase,
                    round: *round,
                });
                let mut ops = Vec::new();
                if from != to {
                    ops.push(UndoOp::Phase { from, to });
                }
                ops.extend(pre.ops);
                let mut fx = rules::Effects { events, ops };
                if *phase == Phase::End {
                    mission::start_end(state, &mut fx);
                }
                (fx.events, push_ops(fx.ops))
            }
        }
        Action::DialCommit { ship, commit } => {
            check_ship_owner(state, *ship, actor)?;
            let dial = Dial {
                owner: actor,
                commit: *commit,
                revealed: None,
                shown: None,
                executed: false,
            };
            let old = state.dials.insert(*ship, dial);
            let ev = Event::DialCommitted {
                ship: *ship,
                owner: actor,
                replaced_revealed: old.is_some_and(|d| d.revealed.is_some() && !d.executed),
            };
            if state.abilities.resetting_dial(*ship) {
                let before = old.ok_or(ActionError::NoDial(*ship))?;
                let mut fx = rules::Effects {
                    events: vec![ev],
                    ops: vec![UndoOp::DialChanged {
                        ship: *ship,
                        before,
                        after: dial,
                    }],
                };
                if let Some(frame) = state.abilities.runs.last_mut() {
                    frame.wait = None;
                    frame.pc += 1;
                }
                rules::ability::run::drive(state, &mut fx);
                (fx.events, Stack::Push(fx.ops))
            } else {
                // Zakryta poprzednia tarcza nie wraca przy cofnięciu: jej sekret mógł już zniknąć
                // (`Secrets::prune`), a bez sekretu nie da się jej odsłonić.
                let op = UndoOp::Dial {
                    ship: *ship,
                    commit: *commit,
                    prev: old.filter(|d| d.revealed.is_some()),
                };
                (vec![ev], push_if(old != Some(dial), op))
            }
        }
        Action::DialReveal {
            ship,
            maneuver,
            nonce,
        } => {
            check_ship_owner(state, *ship, actor)?;
            let dial = state
                .dials
                .get_mut(ship)
                .ok_or(ActionError::NoDial(*ship))?;
            if dial.revealed.is_some() {
                return Err(ActionError::DialAlreadyRevealed(*ship));
            }
            if fair::dial_commit(maneuver, nonce) != dial.commit {
                return Err(ActionError::DialMismatch(*ship));
            }
            if state.phase == Phase::System && state.abilities.showing_dial(*ship) {
                let before = *dial;
                dial.shown = Some(*maneuver);
                let mut fx = rules::Effects {
                    events: Vec::new(),
                    ops: vec![UndoOp::DialChanged {
                        ship: *ship,
                        before,
                        after: *dial,
                    }],
                };
                if let Some(frame) = state.abilities.runs.last_mut() {
                    frame.wait = None;
                    frame.pc += 1;
                }
                rules::ability::run::drive(state, &mut fx);
                (fx.events, Stack::Push(fx.ops))
            } else {
                dial.revealed = Some(*maneuver);
                let op = UndoOp::DialRevealed {
                    ship: *ship,
                    commit: dial.commit,
                };
                let ev = Event::DialRevealed {
                    ship: *ship,
                    maneuver: *maneuver,
                };
                (vec![ev], Stack::one(op))
            }
        }
        Action::RollCommit { spec, commit } => {
            if let Some((id, _)) = state.rolls.iter().find(|(_, p)| p.owner == actor) {
                return Err(ActionError::RollPending(*id));
            }
            check_roll_spec(state, actor, spec)?;
            // "Apply damage" obrońcy czeka na ujawnienie przerzutu w toku (krok 12b.3).
            if let RollSpec::Damage { ship, .. } = spec
                && state.attack.as_ref().is_some_and(|a| a.defender == *ship)
                && let Some(id) = rules::dice_roll_pending(state)
            {
                return Err(ActionError::RollPending(id));
            }
            let roll = state.next_roll;
            state.next_roll = roll.checked_add(1).ok_or(ActionError::IdsExhausted)?;
            state.rolls.insert(
                roll,
                PendingRoll {
                    owner: actor,
                    spec: spec.clone(),
                    commit: *commit,
                    contribution: None,
                },
            );
            let ev = Event::RollCommitted {
                roll,
                owner: actor,
                spec: spec.clone(),
            };
            let target = roll_target(state, spec, roll);
            let mut fx = rules::Effects {
                events: vec![ev],
                ops: vec![UndoOp::Roll {
                    roll,
                    target,
                    before: None,
                    after: None,
                }],
            };
            // Skutki dla ataku w tym samym wpisie (`UndoOp::Attack`): rzut kości ataku / obrony
            // zapamiętany w ataku, "Apply damage" obrońcy zamraża wynik porównania (R5),
            // przerzut w ataku: maska, licznik modyfikacji i koszt (krok 12b.3).
            rules::attack_roll_committed(state, spec, roll, &mut fx);
            // Krok P.13.2: rzut podpięty pod przebieg zdolności, który na niego czeka.
            rules::ability::roll_committed(state, actor, spec, roll);
            (fx.events, Stack::Push(fx.ops))
        }
        Action::RollContribute { roll, seed_b } => {
            let missing = missing_roll(state, *roll);
            let p = state.rolls.get_mut(roll).ok_or(missing)?;
            if p.owner == actor {
                return Err(ActionError::WrongRollPlayer(*roll));
            }
            if p.contribution.is_some() {
                return Err(ActionError::RollOutOfOrder(*roll));
            }
            p.contribution = Some(*seed_b);
            (vec![Event::RollContributed { roll: *roll }], Stack::Keep)
        }
        Action::RollReveal { roll, seed_a } => {
            let spec = state.rolls.get(roll).map(|p| p.spec.clone());
            let target = spec
                .as_ref()
                .map_or(*roll, |s| roll_target(state, s, *roll));
            let before = state.roll_results.get(&target).cloned();
            let mut fx = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            let ev = reveal_roll(state, actor, *roll, seed_a, &mut fx)?;
            // Przebieg ataku (krok 12b.2): kroki po rzutach ataku i obrony, koniec ataku po
            // obrażeniach obrońcy (przed zdjęciem zniszczonych, R10).
            if let Some(spec) = &spec
                && !matches!(ev, Event::ReviewingDamage { .. })
            {
                rules::attack_roll_revealed(state, *roll, spec, &mut fx);
            }
            // Krok P.13.2: przebieg zdolności czekający na ten rzut idzie dalej; po ujawnieniu
            // rzutu z karty wpis rzutu jest zamknięty dla `Undo` (decyzja 2026-12-04).
            if !matches!(ev, Event::ReviewingDamage { .. })
                && rules::ability::roll_revealed(state, *roll, &ev, &mut fx)
            {
                fx.ops.push(UndoOp::Sealed);
            }
            // Rzut o pierwszego gracza ustawia go od razu (skutek w tym samym wpisie cofania).
            if let Event::FirstPlayerRolled { winner, .. } = &ev {
                let winner = *winner;
                let from = state.first_player;
                state.first_player = Some(winner);
                fx.ops.push(UndoOp::FirstPlayer {
                    from,
                    to: Some(winner),
                });
            }
            let after = state.roll_results.get(&target).cloned();
            // Uzupełnienie wpisu z `RollCommit` (jeśli nie wypadł ze stosu): cofnięcie rzutu
            // ujawnionego zdejmuje wynik i skutki ujawnienia, a nie tylko ujawnienie.
            let stack = &mut state.players[usize::from(actor.index())].undo;
            complete_roll_entry(stack, *roll, before, after, fx.ops)?;
            let mut events = vec![ev];
            events.extend(fx.events);
            (events, Stack::Keep)
        }
        Action::RepairDamage { ship, card } => {
            check_ship_owner(state, *ship, actor)?;
            let (events, ops) = rules::repair_damage(state, *ship, *card)?;
            (events, Stack::Push(ops))
        }
        Action::SetDieFace { roll, die, face } => {
            let missing = missing_roll(state, *roll);
            let result = state.roll_results.get_mut(roll).ok_or(missing)?;
            let invalid = ActionError::InvalidDie {
                roll: *roll,
                die: *die,
            };
            let RollOutcome::Dice { color, faces } = &mut result.outcome else {
                return Err(invalid);
            };
            if !color.has_face(*face) {
                return Err(ActionError::FaceNotOnDie {
                    roll: *roll,
                    face: *face,
                });
            }
            let slot = faces.get_mut(usize::from(*die)).ok_or(invalid)?;
            let from = *slot;
            *slot = *face;
            let ev = Event::DieFaceSet {
                roll: *roll,
                die: *die,
                from,
                to: *face,
            };
            let op = UndoOp::DieFace {
                roll: *roll,
                die: *die,
                from,
                to: *face,
            };
            if from == *face {
                (vec![ev], Stack::Keep)
            } else {
                // Kości bieżącego ataku: +1 do `mods` (`UndoOp::Attack`), żeby wpisy sprzed
                // ręcznej zmiany były nieaktualne jak po modyfikacji z żetonu.
                let mut fx = rules::Effects {
                    events: vec![ev],
                    ops: vec![op],
                };
                rules::attack_die_face_set(state, *roll, &mut fx);
                (fx.events, Stack::Push(fx.ops))
            }
        }
        Action::NextPhase => {
            // Krok P.13.1 (recenzja): obowiązki końca fazy (i "Setup:") przed skutkami
            // przejścia; obowiązek czekający na gracza wstrzymuje zmianę fazy.
            let mut pre = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            if rules::ability::active(state) {
                rules::ability::moments::phase_end(state, state.phase, &mut pre);
            }
            // Skutek końca aktywacji może wymagać zdjęcia statku
            // i rozpatrzenia wybuchu przed rozpoczęciem fazy walki.
            if state.abilities.busy()
                || state.devices.choice.is_some()
                || (state.phase == Phase::Activation && !rules::removable(state).is_empty())
            {
                (pre.events, push_ops(pre.ops))
            } else if let Some(result) = if timed {
                mission::timed_result(state)
            } else {
                mission::result(state)
            } {
                let fx = mission::end(state, result, pre);
                (fx.events, Stack::Push(fx.ops))
            } else {
                next_phase(state, pre)
            }
        }
        Action::Engage {
            ship,
            target,
            weapon,
        }
        | Action::EngageObstructed {
            ship,
            target,
            weapon,
        } => {
            if !state
                .devices
                .remote(*ship)
                .is_some_and(|d| d.kind.is_team() && d.owner == actor)
            {
                check_ship_owner(state, *ship, actor)?;
            }
            let owner = state
                .unit_owner(*target)
                .ok_or(ActionError::UnknownObject(*target))?;
            if owner != actor.opponent() && !rules::friendly_attack(state, *ship, *target) {
                return Err(ActionError::InvalidTarget(*target));
            }
            // Krok P.13.3: atak dodatkowy z uprawnienia przebiegu (`Wait::Attack`): broń, cel,
            // łuk i `fresh` zgodne z kartą; nie ustawia `engaged`.
            let bonus = rules::ability::attack_grant(state, *ship).is_some();
            if bonus
                && let Some(reason) =
                    rules::ability::steps_dice::bonus_mismatch(state, *ship, *target, *weapon)
            {
                return Err(ActionError::AbilityDenied { reason });
            }
            // Legalność sprawdził `rules::validate`; tu liczba kości do dziennika (etap 11).
            let mut fx = rules::Effects {
                events: Vec::new(),
                ops: Vec::new(),
            };
            rules::ability::hooks::before_declare(state, *ship, *weapon, &mut fx)?;
            let dice = rules::declare_line(
                state,
                *ship,
                *target,
                *weapon,
                matches!(action, Action::EngageObstructed { .. }),
            )?;
            fx.events.push(Event::Engaged {
                ship: *ship,
                target: *target,
                dice: dice.clone(),
            });
            // Statek z kartą otwiera atak krok po kroku (krok 12b.2); statek testowy bez karty
            // (`dice == None`) tylko deklaruje, jak w etapie 11.
            if let Some(d) = &dice {
                rules::open_attack(state, *ship, *target, d, bonus, &mut fx);
                rules::record_attack(state, *ship, *target, d, bonus, &mut fx);
            }
            if bonus {
                let seq = state.seq;
                rules::ability::bonus_engaged(state, *ship, seq, &mut fx);
            } else if !devices::team_engaged(state, *ship, actor, true)? {
                fx.ops.extend(set_round(state, *ship, None, Some(true)));
            }
            (fx.events, push_ops(fx.ops))
        }
        Action::EndDiceStep => {
            if let Some(id) = rules::dice_roll_pending(state) {
                return Err(ActionError::RollPending(id));
            }
            let fx = rules::end_dice_step(state)?;
            (fx.events, Stack::Push(fx.ops))
        }
        Action::ModifyDice { source, dice } => {
            if let Some(id) = rules::dice_roll_pending(state) {
                return Err(ActionError::RollPending(id));
            }
            let fx = rules::modify_dice(state, actor, *source, dice)?;
            (fx.events, Stack::Push(fx.ops))
        }
        Action::RotateTurret { ship: id, facing } => {
            check_ship_owner(state, *id, actor)?;
            let ship = ship_mut(state, *id)?;
            let from = ship.turret;
            ship.turret = *facing;
            let ev = Event::TurretRotated {
                ship: *id,
                from,
                to: *facing,
            };
            let op = UndoOp::Turret {
                ship: *id,
                from,
                to: *facing,
            };
            (vec![ev], push_if(from != *facing, op))
        }
        Action::SkipAction { ship } => {
            check_ship_owner(state, *ship, actor)?;
            activation::skip(state);
            (vec![Event::ActionSkipped { ship: *ship }], Stack::Keep)
        }
        Action::ResolveObstacle { ship } => {
            check_ship_owner(state, *ship, actor)?;
            let mut fx = rules::Effects {
                events: vec![],
                ops: vec![],
            };
            rules::ability::run::obstacle_first(state, &mut fx);
            (fx.events, Stack::Push(fx.ops))
        }
        Action::Pass { ship } => {
            let team = devices::team_engaged(state, *ship, actor, false)?;
            if !team {
                check_ship_owner(state, *ship, actor)?;
            }
            // Faza sprawdzona w `rules::validate` (aktywacja albo walka).
            let op = match state.phase {
                Phase::Activation => set_round(state, *ship, Some(true), None),
                Phase::Engagement if !team => set_round(state, *ship, None, Some(true)),
                _ => None,
            };
            let ev = Event::Passed {
                ship: *ship,
                phase: state.phase,
            };
            (vec![ev], push_ops(op.into_iter().collect()))
        }
    };
    let mut fx = rules::Effects {
        events,
        ops: Vec::new(),
    };
    // Atak bez atakującego albo obrońcy (np. cofnięte wystawienie eskadry)
    // zamykamy przed rozliczeniem skutków akcji.
    if !matches!(action, Action::Undo) {
        if closing {
            reserve::close_flight(state, &reserve_before, &mut fx);
        }
        rules::drop_orphan_attack(state, &mut fx);
    }
    // Silnik zdolności (krok P.13.1, P-D14 pkt 5-6, 9): momenty ze zdarzeń akcji, obowiązki
    // `Must` w tym samym wpisie, migawka stanu silnika (dla klików i wejść skutek główny).
    let phase_changed = matches!(action, Action::NextPhase | Action::SetPhase { .. })
        && (state.phase, state.round) != (phase_from, round_from);
    // A decisive hit ends the mission immediately. Do not start mandatory
    // before-engagement abilities for the next ship after a winning shot.
    let campaign_over = state.mission.scenario.is_campaign() && state.mission.finished();
    if !campaign_over
        && !matches!(action, Action::Undo | Action::Chat { .. })
        && rules::ability::active(state)
    {
        let new_phase = phase_changed.then_some(state.phase);
        let timing = activation::timing(
            state,
            action,
            granted_action,
            &fx.events,
            action_step,
            legacy,
            linked,
        );
        rules::ability::moments::after(
            state,
            new_phase,
            &mut fx,
            destroyed_before,
            fight_before.as_ref(),
            timing,
            &stressed,
        );
    }
    reserve::assign(state, &mut fx)?;
    // Zniszczenie może nastąpić również w obowiązkowym skutku karty.
    // Zdjęcie po nim (z uwzględnieniem ognia jednoczesnego) trafia do tego
    // samego wpisu cofania, przy RollReveal do odpowiedniego RollCommit.
    if !matches!(action, Action::Undo) {
        remove_destroyed(state, &mut fx);
        devices::finish_teams(state, &mut fx);
    }
    if let Some(ship) = state.abilities.repair_target()
        && !state.abilities.repair_valid(state)
    {
        return Err(ActionError::Rule(rules::RuleError::Pending { ship }));
    }
    let (mut events, mut extra) = (fx.events, fx.ops);
    // Po efektach obowiązkowych, również przy ujawnieniu rzutu. Punkty po cofnięciu
    // wynikają z odtworzonego stołu, bez dopisywania nowej akcji na stos.
    if !matches!(action, Action::Undo) {
        mission::settle(state, &carrying, &mut events, &mut extra);
    }
    activation::after(
        state,
        action,
        activation_before,
        granted_action,
        &events,
        &mut extra,
    );
    mission::update(state, &mut extra);
    reserve::after(state);
    if state.reserve != reserve_before && !matches!(action, Action::Undo) {
        extra.push(UndoOp::Reserve {
            before: Box::new(reserve_before),
            after: Box::new(state.reserve.clone()),
        });
    }
    if state.devices != devices_before && !matches!(action, Action::Undo) {
        extra.push(UndoOp::Devices {
            before: Box::new(devices_before),
            after: Box::new(state.devices.clone()),
        });
    }
    if matches!(action, Action::Undo) {
        extra.clear();
    }
    let ab_op = (state.abilities != abilities_before).then(|| UndoOp::Abilities {
        before: Box::new(abilities_before),
        after: Box::new(state.abilities.clone()),
    });
    let primary = matches!(
        action,
        Action::UseCardAbility { .. } | Action::AbilityInput { .. }
    ) || (matches!(action, Action::NextPhase | Action::SetPhase { .. })
        && !phase_changed);
    let stack = match (stack, action) {
        (Stack::Push(mut v), _) => {
            v.extend(extra);
            match ab_op {
                Some(op) if primary => v.insert(0, op),
                Some(op) => v.push(op),
                None => {}
            }
            Stack::Push(v)
        }
        // Ujawnienie rzutu nie ma własnego wpisu: skutki zdolności idą do wpisu `RollCommit`
        // (jedno `Undo` cofa rzut z nimi; recenzja P.13.1).
        (Stack::Keep, Action::RollReveal { roll, .. }) => {
            extra.extend(ab_op);
            let stack = &mut state.players[usize::from(actor.index())].undo;
            complete_roll_entry_extra(stack, *roll, extra)?;
            Stack::Keep
        }
        // Klik i wejście: migawka silnika to skutek główny wpisu.
        (Stack::Keep, _) if primary => {
            let mut v: Vec<UndoOp> = ab_op.into_iter().collect();
            v.extend(extra);
            push_ops(v)
        }
        // Sama migawka silnika (np. nowy moment) nie zakłada osobnego wpisu.
        (Stack::Keep, _) if extra.is_empty() => Stack::Keep,
        (Stack::Keep, _) => {
            extra.extend(ab_op);
            Stack::Push(extra)
        }
    };
    // Dotyczy też wyborów utworzonych przez karty i walkę w tej samej akcji.
    if state.pending.len() > MAX_PENDING {
        return Err(ActionError::TooManyChanges);
    }
    if let Stack::Push(ops) = stack {
        push_undo(state, actor, ops)?;
    }
    Ok(events)
}

fn push_undo(state: &mut GameState, actor: PlayerId, ops: Vec<UndoOp>) -> Result<(), ActionError> {
    if ops.len() > MAX_UNDO_OPS {
        return Err(ActionError::TooManyChanges);
    }
    let undo = &mut state.players[usize::from(actor.index())].undo;
    if undo.len() >= MAX_UNDO {
        undo.remove(0);
    }
    undo.push(UndoEntry {
        seq: state.seq,
        ops,
    });
    Ok(())
}

/// Zdejmuje ze stołu statki zniszczone (`rules::removable`) razem z tarczami, namierzeniami
/// na nie i ich zobowiązaniami (inaczej gra stałaby na zawsze).
fn remove_destroyed(state: &mut GameState, fx: &mut rules::Effects) {
    for id in rules::removable(state) {
        // Obowiązek statku może czekać za innym skutkiem (np. bombą).
        if state
            .abilities
            .queue
            .iter()
            .any(|q| q.src.ship == id && q.ctx.ev == Some(id))
            || state
                .abilities
                .runs
                .iter()
                .any(|f| f.src.ship == id && f.ctx.ev == Some(id))
        {
            continue;
        }
        if reserve::postpone(state, id) {
            continue;
        }
        rules::ability::moments::before_removal(state, id, fx);
        if rules::tel::before_removal(state, id) {
            continue;
        }
        if state
            .abilities
            .runs
            .iter()
            .any(|f| f.src.ship == id && f.ctx.ev == Some(id))
            || state
                .abilities
                .queue
                .iter()
                .any(|q| q.src.ship == id && q.ctx.ev == Some(id))
        {
            continue;
        }
        remove_ship(state, id, false, &mut fx.events, &mut fx.ops);
    }
}

pub(crate) fn remove_ship(
    state: &mut GameState,
    id: ObjectId,
    fled: bool,
    events: &mut Vec<Event>,
    ops: &mut Vec<UndoOp>,
) {
    let Some(data) = state.ships.remove(&id) else {
        return;
    };
    state.reserve.forget_locks(id);
    if fled {
        let mut fx = rules::Effects {
            events: Vec::new(),
            ops: Vec::new(),
        };
        reserve::lost(state, id, &mut fx);
        events.extend(fx.events);
        ops.extend(fx.ops);
    }
    // Zobowiązania statku: każde z indeksem w liście w chwili zdjęcia, więc cofanie od
    // końca wstawia je na te same miejsca.
    while let Some(i) = state.pending.iter().position(|p| p.ship == id) {
        let item = state.pending.remove(i);
        ops.push(UndoOp::Pending {
            item,
            index: u16::try_from(i).unwrap_or(u16::MAX),
            added: false,
        });
    }
    let dial = state.dials.remove(&id);
    let lock = Token::Lock { target: id };
    let mut locks = Vec::new();
    for (&other, s) in &mut state.ships {
        if let Some(n) = s.tokens.remove(&lock) {
            locks.push((other, n));
        }
    }
    events.push(if fled {
        Event::ShipFled {
            ship: id,
            owner: data.owner,
            name: data.name.clone(),
        }
    } else {
        Event::ShipDestroyed {
            ship: id,
            owner: data.owner,
            name: data.name.clone(),
        }
    });
    ops.push(UndoOp::ShipRemoved {
        ship: id,
        data: Box::new(data),
        dial,
        locks,
    });
}

/// Uzupełnia wpis `RollCommit` rzutu `roll` na stosie autora: wynik przed i po ujawnieniu oraz
/// skutki uboczne ujawnienia (pierwszy gracz, obrażenia, karty, zdjęte statki; krok 12b.1).
/// Wpis, który wypadł ze stosu, nic nie dostaje.
fn complete_roll_entry(
    stack: &mut [UndoEntry],
    roll: RollId,
    before: Option<RollResult>,
    after: Option<RollResult>,
    extra: Vec<UndoOp>,
) -> Result<(), ActionError> {
    for e in stack.iter_mut().rev() {
        let len = e.ops.len();
        if let Some(UndoOp::Roll {
            roll: r,
            before: b,
            after: a,
            ..
        }) = e.ops.first_mut()
            && *r == roll
        {
            if len + extra.len() > MAX_UNDO_OPS {
                return Err(ActionError::TooManyChanges);
            }
            *b = before;
            *a = after;
            e.ops.extend(extra);
            return Ok(());
        }
    }
    Ok(())
}

/// Wpis z listy odwróceń, jeśli akcja coś zmieniła.
fn push_ops(ops: Vec<UndoOp>) -> Stack {
    if ops.is_empty() {
        Stack::Keep
    } else {
        Stack::Push(ops)
    }
}

/// Ustawia znaczniki rundy statku (`None` = bez zmiany). Zwraca odwrócenie z poprzednimi
/// wartościami tylko tych znaczników, które się zmieniły (`None`, gdy nic się nie zmieniło).
pub(crate) fn set_round(
    state: &mut GameState,
    id: ObjectId,
    activated: Option<bool>,
    engaged: Option<bool>,
) -> Option<UndoOp> {
    let ship = state.ships.get_mut(&id)?;
    let prev_a = activated
        .filter(|v| *v != ship.activated)
        .map(|_| ship.activated);
    let prev_e = engaged.filter(|v| *v != ship.engaged).map(|_| ship.engaged);
    if prev_a.is_none() && prev_e.is_none() {
        return None;
    }
    ship.activated = activated.unwrap_or(ship.activated);
    ship.engaged = engaged.unwrap_or(ship.engaged);
    Some(UndoOp::ShipRound {
        ship: id,
        activated: prev_a,
        engaged: prev_e,
    })
}

/// `NextPhase`: warunki sprawdził `rules::validate`; tu przejście, potem skutki końca fazy
/// opuszczanej i początku nowej (`rules::on_phase_end`, `rules::on_phase_start`).
fn next_phase(state: &mut GameState, pre: rules::Effects) -> (Vec<Event>, Stack) {
    let from = (state.phase, state.round);
    let to = rules::advance(state.phase, state.round);
    (state.phase, state.round) = to;
    let mut events = pre.events;
    events.push(Event::PhaseChanged {
        phase: to.0,
        round: to.1,
    });
    let mut ops = vec![UndoOp::Phase { from, to }];
    ops.extend(pre.ops);
    let mut fx = rules::Effects { events, ops };
    rules::on_phase_end(state, from.0, &mut fx);
    if to.0 == Phase::End {
        mission::start_end(state, &mut fx);
    }
    // Krok P.13.1: z programami kart sprzątanie początku fazy końcowej czeka na obowiązki
    // "at the start of the End Phase" (RR END PHASE; robi je `ability::moments::after`).
    if to.0 == Phase::End && rules::ability::active(state) {
        state.abilities.deferred_end = true;
    } else {
        rules::on_phase_start(state, to.0, &mut fx);
    }
    (fx.events, Stack::Push(fx.ops))
}

/// Dokłada odwrócenia do wpisu `RollCommit` rzutu `roll` (skutki zdolności po ujawnieniu).
fn complete_roll_entry_extra(
    stack: &mut [UndoEntry],
    roll: RollId,
    extra: Vec<UndoOp>,
) -> Result<(), ActionError> {
    if extra.is_empty() {
        return Ok(());
    }
    for e in stack.iter_mut().rev() {
        if matches!(e.ops.first(), Some(UndoOp::Roll { roll: r, .. }) if *r == roll) {
            if e.ops.len() + extra.len() > MAX_UNDO_OPS {
                return Err(ActionError::TooManyChanges);
            }
            e.ops.extend(extra);
            return Ok(());
        }
    }
    Ok(())
}

/// `Undo`: zdejmuje ostatni wpis stosu autora i odwraca go, jeśli jest aktualny.
fn undo(state: &mut GameState, actor: PlayerId) -> Result<Event, ActionError> {
    // Cofnięcie przejścia przez drugiego gracza nie może przenieść rzutu
    // do poprzedniej fazy. Wpis pozostaje dostępny po zakończeniu rzutu.
    if let Some(roll) = state.first_player_roll()
        && let Some(UndoOp::Phase { to, .. }) =
            state.player(actor).undo.last().and_then(|e| e.ops.first())
        && *to == (state.phase, state.round)
    {
        return Err(ActionError::RollPending(roll));
    }
    let UndoEntry { seq, ops } = state.players[usize::from(actor.index())]
        .undo
        .pop()
        .ok_or(ActionError::NothingToUndo(actor))?;
    // R11 (krok 12b.2): wpis, który zmienił atak, jest aktualny tylko wtedy, gdy atak jest
    // nadal taki, jak po tym wpisie (ostatnia pozycja `UndoOp::Attack`), niezależnie od
    // `ops[0]`: nie da się cofnąć kroku, po którym atak poszedł dalej.
    let attack_after = ops.iter().rev().find_map(|op| match op {
        UndoOp::Attack { after, .. } => Some(after.as_deref()),
        _ => None,
    });
    // Krok P.13.1: to samo dla stanu silnika zdolności (momenty, przebiegi, limity).
    let abilities_after = ops.iter().rev().find_map(|op| match op {
        UndoOp::Abilities { after, .. } => Some(after.as_ref()),
        _ => None,
    });
    // Po wystawieniu przeszkody lub satelity poza środkiem rozstawienie
    // zależy od wyniku rzutu. Nie cofamy ani wyniku, ani kolejności graczy.
    let changes_order = ops
        .iter()
        .any(|op| matches!(op, UndoOp::FirstPlayer { .. }));
    let order_used = state.phase == Phase::Setup
        && (state.mission.satellites().len() > 1 || state.obstacles.started())
        && changes_order;
    // Wynik z planowania nie może wrócić z fazą do rozstawienia ani do poprzedniej
    // rundy. Najpierw gracz, który rzucił, musi cofnąć swój rzut.
    let order_rolled = changes_order
        && state.first_player.is_some()
        && matches!(ops.first(), Some(UndoOp::Phase { .. }));
    let caches_after = ops.iter().rev().find_map(|op| match op {
        UndoOp::Caches { after, .. } => Some(after.as_ref()),
        _ => None,
    });
    let mut transferred = true;
    if attack_after.is_some_and(|after| state.attack.as_ref() != after)
        || ops
            .iter()
            .any(|op| matches!(op, UndoOp::Devices { after, .. } if state.devices != **after))
        || ops
            .iter()
            .any(|op| matches!(op,UndoOp::Reserve{after,..} if state.reserve != **after))
        || caches_after.is_some_and(|after| !state.mission.caches_match(after))
        || abilities_after.is_some_and(|after| state.abilities != *after)
        || order_used
        || order_rolled
        || ops.iter().any(|op| matches!(op, UndoOp::Sealed))
    {
        return Ok(Event::Undone {
            of_seq: seq,
            ops,
            applied: false,
            moved: None,
        });
    }
    // Od końca listy; skutek główny (`ops[0]`) decyduje o całym wpisie: gdy jest nieaktualny,
    // stan zostaje bez zmian. Nieaktualny skutek uboczny jest pomijany.
    let mut next = state.clone();
    let mut primary = None;
    for (i, op) in ops.iter().enumerate().rev() {
        let r = revert(&mut next, actor, op);
        if matches!(op, UndoOp::BoardChange { .. } | UndoOp::Reserve { .. }) && r.is_none() {
            transferred = false;
        }
        if i == 0 {
            primary = r;
        }
    }
    if !transferred
        || !next.reserve.valid(&next)
        || !next.mission.caches_valid(&next)
        || !next.abilities.repair_valid(&next)
        || !next.devices.valid(&next)
        || (ops.iter().any(|op| matches!(op, UndoOp::Devices { .. }))
            && next.ships.values().any(|s| {
                s.tokens
                    .keys()
                    .any(|t| matches!(t,Token::Lock { target } if !next.lock_target(*target)))
            }))
        || !next.obstacles.valid(&next)
        || !obstacle::undo_consistent(&next, &ops)
        || !rules::deployment::valid(&next)
    {
        primary = None;
    }
    let (applied, moved) = match primary {
        Some(moved) => {
            *state = next;
            (true, moved)
        }
        None => (false, None),
    };
    Ok(Event::Undone {
        of_seq: seq,
        ops,
        applied,
        moved,
    })
}

/// Odwraca wpis cofania autora `author`. `None` = wpis nieaktualny: stan bez zmian (każda
/// gałąź najpierw sprawdza, potem zmienia). `Some(moved)`: odwrócono; `moved` = (statek, poza
/// przed, poza po), gdy statek się przesunął.
fn revert(
    state: &mut GameState,
    author: PlayerId,
    op: &UndoOp,
) -> Option<Option<(ObjectId, Pose, Pose)>> {
    match op {
        UndoOp::Reserve { before, after } => {
            if state.reserve != **after {
                return None;
            }
            state.reserve = (**before).clone();
            Some(None)
        }
        UndoOp::BoardChange {
            ship,
            before,
            after,
        } => {
            if state.ship(*ship) != after.as_deref() {
                return None;
            }
            match before {
                Some(s) => {
                    state.ships.insert(*ship, (**s).clone());
                }
                None => {
                    state.ships.remove(ship);
                }
            }
            Some(None)
        }
        UndoOp::Deployed {
            ship,
            from,
            to,
            new,
        } => {
            if !rules::deployment::active(state)
                || state.ship(*ship)?.pose != *to
                || state.ship(*ship)?.owner != author
            {
                return None;
            }
            if *new {
                if state.deployed.last() != Some(ship) {
                    return None;
                }
                state.deployed.pop();
            } else {
                rules::deployment::check(state, author, *ship, *from).ok()?;
            }
            state.ships.get_mut(ship)?.pose = *from;
            Some(Some((*ship, *to, *from)))
        }
        UndoOp::Pose {
            ship,
            from,
            to,
            dial_executed,
        } => {
            let s = state.ships.get_mut(ship)?;
            if s.pose != *to {
                return None;
            }
            s.pose = *from;
            if let Some(commit) = dial_executed
                && let Some(d) = state.dials.get_mut(ship)
                && d.commit == *commit
            {
                d.executed = false;
            }
            Some((from != to).then_some((*ship, *to, *from)))
        }
        UndoOp::Counter {
            ship,
            counter,
            from,
            to,
        } => {
            let s = state.ships.get_mut(ship)?;
            let v = i64::from(s.counter(*counter)) + i64::from(*from) - i64::from(*to);
            let v = u16::try_from(v.clamp(0, i64::from(u16::MAX))).unwrap_or(u16::MAX);
            set_counter(s, *counter, v);
            Some(None)
        }
        UndoOp::TokenAdded { ship, token } => {
            remove_token(state.ships.get_mut(ship)?, *token)?;
            Some(None)
        }
        UndoOp::TokenRemoved { ship, token } => {
            if let Token::Lock { target } = *token
                && (target == *ship || !state.lock_target(target))
            {
                return None;
            }
            add_token(state.ships.get_mut(ship)?, *token)?;
            Some(None)
        }
        UndoOp::CardFlipped { ship, card } => {
            let s = state.ships.get_mut(ship)?;
            let dual = s
                .card
                .as_ref()
                .and_then(|c| c.upgrades.get(usize::from(*card)))
                .is_some_and(|u| u.dual);
            if !dual {
                return None;
            }
            flip(s, *card);
            Some(None)
        }
        UndoOp::Phase { from, to } => {
            if (state.phase, state.round) != *to {
                return None;
            }
            if state.phase == Phase::End {
                // Drugi gracz mógł już wpisać swoje punkty. Po ponownym wejściu
                // do fazy końcowej ta runda ma być rozliczona od zera.
                mission::clear_round(state);
            }
            (state.phase, state.round) = *from;
            Some(None)
        }
        UndoOp::Devices { before, .. } => {
            state.devices.clone_from(before);
            Some(None)
        }
        UndoOp::ObstacleRemoved { id, pose } => {
            let t = state
                .obstacles
                .tokens
                .iter_mut()
                .find(|t| t.id == *id && t.pose.is_none())?;
            t.pose = Some(*pose);
            Some(None)
        }
        UndoOp::ObstacleSelection { .. }
        | UndoOp::ObstaclePose { .. }
        | UndoOp::ObstacleFlipped { .. } => obstacle::undo(state, author, op).map(|()| None),
        UndoOp::Scenario { .. }
        | UndoOp::MissionOverride { .. }
        | UndoOp::Caches { .. }
        | UndoOp::HalfPoints { .. }
        | UndoOp::MissionPoint { .. }
        | UndoOp::Objectives { .. }
        | UndoOp::SatellitePlaced { .. }
        | UndoOp::Scrambled { .. }
        | UndoOp::GameEnded { .. } => mission::undo(state, op).map(|()| None),
        UndoOp::Activation { before, after } => {
            if state.activation != *after {
                return None;
            }
            state.activation = *before;
            Some(None)
        }
        UndoOp::Dial { ship, commit, prev } => {
            let d = state.dials.get(ship)?;
            if d.commit != *commit || d.revealed.is_some() {
                return None;
            }
            match prev {
                Some(p) => {
                    state.dials.insert(*ship, *p);
                }
                None => {
                    state.dials.remove(ship);
                }
            }
            Some(None)
        }
        UndoOp::DieFace {
            roll,
            die,
            from,
            to,
        } => {
            let RollOutcome::Dice { faces, .. } = &mut state.roll_results.get_mut(roll)?.outcome
            else {
                return None;
            };
            let slot = faces.get_mut(usize::from(*die))?;
            if *slot != *to {
                return None;
            }
            *slot = *from;
            Some(None)
        }
        UndoOp::Spawned { ships, squad } => {
            let gone: BTreeSet<ObjectId> = ships
                .iter()
                .copied()
                .filter(|id| state.ships.contains_key(id))
                .collect();
            if gone.is_empty() {
                return None;
            }
            for id in &gone {
                state.ships.remove(id);
                state.dials.remove(id);
            }
            // Przeciwnik mógł już zagłuszyć cofany statek. Bez celu nie da się
            // rozwiązać wyboru, a pozostawiony wybór blokowałby NextPhase.
            state.pending.retain(|p| !gone.contains(&p.ship));
            for s in state.ships.values_mut() {
                s.tokens
                    .retain(|t, _| !matches!(t, Token::Lock { target } if gone.contains(target)));
            }
            if *squad {
                state.mission.forget(ships);
                state.players[usize::from(author.index())].squad = None;
                state.players[usize::from(author.index())].extras.clear();
            }
            Some(None)
        }
        UndoOp::DialChanged {
            ship,
            before,
            after,
        } => {
            let dial = state.dials.get_mut(ship)?;
            if dial != after {
                return None;
            }
            *dial = *before;
            Some(None)
        }
        UndoOp::DialRevealed { ship, commit } => {
            let d = state.dials.get_mut(ship)?;
            // Wykonana albo zastąpiona tarcza: nieaktualne (manewr cofa się osobnym wpisem).
            if d.commit != *commit || d.revealed.is_none() || d.executed {
                return None;
            }
            d.revealed = None;
            Some(None)
        }
        UndoOp::Roll {
            roll,
            target,
            before,
            after,
        } => {
            if let Some(p) = state.rolls.get(roll) {
                // Po wkładzie przeciwnika rzucający zna wynik: cofnięcie pozwoliłoby rzucić od
                // nowa bez ujawnienia, więc wpis jest nieaktualny i rzut czeka na ujawnienie.
                if p.contribution.is_some() {
                    return None;
                }
                // Przed wkładem nic nie wiadomo: rzut w toku po prostu znika.
                state.rolls.remove(roll);
                return Some(None);
            }
            let after = after.as_ref()?;
            // Wynik zmieniony później (`SetDieFace`, przerzut) ma ostatnie słowo.
            if state.roll_results.get(target) != Some(after) {
                return None;
            }
            // Wynik, na który czeka przerzut w toku, zostaje (przerzut cofa się pierwszy).
            let rerolled = state
                .rolls
                .values()
                .any(|p| matches!(p.spec, RollSpec::Reroll { of, .. } if of == *target));
            if before.is_none() && rerolled {
                return None;
            }
            match before {
                Some(b) => state.roll_results.insert(*target, b.clone()),
                None => state.roll_results.remove(target),
            };
            Some(None)
        }
        UndoOp::ShipRound {
            ship,
            activated,
            engaged,
        } => {
            // Znacznik wraca tylko wtedy, gdy ma nadal wartość ustawioną przez akcję (zapisane są
            // tylko znaczniki zmienione); inaczej zmienił go ktoś później (np. atak statkiem po
            // cofanym manewrze) i zostaje. Żaden nie pasuje: wpis nieaktualny.
            let s = state.ships.get_mut(ship)?;
            let a = activated.filter(|p| s.activated != *p);
            let e = engaged.filter(|p| s.engaged != *p);
            if a.is_none() && e.is_none() {
                return None;
            }
            s.activated = a.unwrap_or(s.activated);
            s.engaged = e.unwrap_or(s.engaged);
            Some(None)
        }
        UndoOp::FirstPlayer { from, to } => {
            if state.first_player != *to {
                return None;
            }
            state.first_player = *from;
            Some(None)
        }
        UndoOp::ShipRemoved {
            ship,
            data,
            dial,
            locks,
        } => {
            if state.ships.contains_key(ship)
                || (data.card.is_some() && !state.mission.registered(*ship))
            {
                return None;
            }
            // Cel namierzenia mógł zejść ze stołu po zniszczeniu tego statku.
            // Przy wspólnym zdjęciu kilku statków później odtwarzane cele
            // przywracają namierzenia z własnego pola locks.
            let mut restored = (**data).clone();
            restored
                .tokens
                .retain(|t, _| !matches!(t, Token::Lock { target } if !state.lock_target(*target)));
            state.ships.insert(*ship, restored);
            if let Some(d) = dial {
                state.dials.entry(*ship).or_insert(*d);
            }
            let lock = Token::Lock { target: *ship };
            for (other, n) in locks {
                if let Some(s) = state.ships.get_mut(other) {
                    let c = s.tokens.entry(lock).or_insert(0);
                    *c = c.saturating_add(*n);
                }
            }
            Some(None)
        }
        UndoOp::Pending { item, index, added } => {
            let i = usize::from(*index);
            // Obaj gracze mogą najechać na swoje statki przy tej samej
            // inicjatywie. Rozliczenie pierwszej kolizji przesuwa drugą.
            let overlap = matches!(
                item.kind,
                PendingKind::Roll {
                    reason: RollReason::FriendlyOverlap
                }
            );
            if *added {
                let i = if state.pending.get(i) == Some(item) {
                    i
                } else if overlap {
                    state.pending.iter().position(|p| p == item)?
                } else {
                    return None;
                };
                state.pending.remove(i);
            } else {
                let i = if overlap {
                    i.min(state.pending.len())
                } else {
                    i
                };
                if i > state.pending.len()
                    || state.pending.len() >= MAX_PENDING
                    || !state.ships.contains_key(&item.ship)
                {
                    return None;
                }
                state.pending.insert(i, item.clone());
            }
            Some(None)
        }
        UndoOp::TokensCleared { ship, tokens } => {
            let s = state.ships.get_mut(ship)?;
            for (t, n) in tokens {
                let c = s.tokens.entry(*t).or_insert(0);
                *c = c.saturating_add(*n);
            }
            Some(None)
        }
        UndoOp::Ability { ship, .. } => state.ships.contains_key(ship).then_some(None),
        UndoOp::Turret { ship, from, to } => {
            let s = state.ships.get_mut(ship)?;
            if s.turret != *to {
                return None;
            }
            s.turret = *from;
            Some(None)
        }
        UndoOp::ActionPerformed { ship, kind } => {
            let s = state.ships.get_mut(ship)?;
            if !s.actions.remove(kind) {
                return None;
            }
            Some(None)
        }
        UndoOp::IonManeuver { ship } => {
            let s = state.ships.get_mut(ship)?;
            if !s.ion_maneuver {
                return None;
            }
            s.ion_maneuver = false;
            Some(None)
        }
        UndoOp::RoundActionsCleared {
            ship,
            kinds,
            ion_maneuver,
        } => {
            let s = state.ships.get_mut(ship)?;
            s.actions.extend(kinds.iter().copied());
            s.ion_maneuver |= *ion_maneuver;
            Some(None)
        }
        UndoOp::DamageCards {
            ship,
            before,
            after,
        } => {
            let s = state.ships.get_mut(ship)?;
            if s.damage != *after {
                return None;
            }
            s.damage = before.clone();
            Some(None)
        }
        UndoOp::Dice {
            roll,
            before,
            after,
        } => {
            let RollOutcome::Dice { faces, .. } = &mut state.roll_results.get_mut(roll)?.outcome
            else {
                return None;
            };
            if faces != after {
                return None;
            }
            faces.clone_from(before);
            Some(None)
        }
        UndoOp::Attack { before, after } => {
            if state.attack.as_ref() != after.as_deref() {
                return None;
            }
            state.attack = before.as_deref().cloned();
            Some(None)
        }
        UndoOp::Abilities { before, after } => {
            if state.abilities != **after {
                return None;
            }
            state.abilities = (**before).clone();
            Some(None)
        }
        UndoOp::Conceded | UndoOp::Sealed | UndoOp::ManualBatch { .. } | UndoOp::ManualBoundary => {
            None
        }
        UndoOp::AttackHistory {
            ship,
            before,
            after,
        } => {
            let s = state.ships.get_mut(ship)?;
            if s.attacks_round != *after {
                return None;
            }
            s.attacks_round.clone_from(before);
            Some(None)
        }
        UndoOp::Conditions {
            ship,
            before,
            after,
        } => {
            let s = state.ships.get_mut(ship)?;
            if s.conditions != *after {
                return None;
            }
            s.conditions.clone_from(before);
            Some(None)
        }
        UndoOp::CardTokens {
            ship,
            card,
            before,
            after,
        } => {
            let s = state.ships.get_mut(ship)?;
            if s.card_state.get(card).cloned().unwrap_or_default() != *after {
                return None;
            }
            if before.tokens.is_empty() && before.fuses == 0 {
                s.card_state.remove(card);
            } else {
                s.card_state.insert(*card, before.clone());
            }
            Some(None)
        }
        UndoOp::DialRemoved { ship, dial } => {
            // Statek zniknął albo ma już nowszą tarczę: nowsza zostaje.
            let s = state.ships.get(ship)?;
            if s.owner != dial.owner || state.dials.contains_key(ship) {
                return None;
            }
            state.dials.insert(*ship, *dial);
            Some(None)
        }
    }
}

pub(crate) fn set_counter(ship: &mut Ship, counter: Counter, value: u16) {
    if value == 0 {
        ship.counters.remove(&counter);
    } else {
        ship.counters.insert(counter, value);
    }
}

/// Dokłada żeton; `None` (bez zmiany) przy przepełnieniu. Zwraca liczbę po zmianie.
pub(crate) fn add_token(ship: &mut Ship, token: Token) -> Option<u16> {
    let count = ship.token_count(token).checked_add(1)?;
    ship.tokens.insert(token, count);
    Some(count)
}

/// Zdejmuje żeton; `None` (bez zmiany), gdy go nie ma. Zwraca liczbę po zmianie.
pub(crate) fn remove_token(ship: &mut Ship, token: Token) -> Option<u16> {
    let count = ship.token_count(token).checked_sub(1)?;
    if count == 0 {
        ship.tokens.remove(&token);
    } else {
        ship.tokens.insert(token, count);
    }
    Some(count)
}

/// Obraca kartę; zwraca `true`, gdy jest teraz na stronie B.
/// Obrót karty z wpisem cofania i zdarzeniem. `SpawnSquad` zakłada licznik ładunków ze strony
/// A, więc przy pierwszym obróceniu na stronę B karty, która ma ładunki tylko na stronie B,
/// pusty licznik dostaje wartość startową strony B (osobny `UndoOp::Counter`, cofany przed
/// obrotem).
pub(crate) fn flip_card(
    ship: &mut Ship,
    id: ObjectId,
    card: u8,
    events: &mut Vec<Event>,
    ops: &mut Vec<UndoOp>,
) {
    let side_b = flip(ship, card);
    ops.push(UndoOp::CardFlipped { ship: id, card });
    events.push(Event::CardFlipped {
        ship: id,
        card,
        side_b,
    });
    let start_b = ship
        .card
        .as_ref()
        .and_then(|c| c.upgrades.get(usize::from(card)))
        .filter(|u| side_b && u.charges == 0)
        .map_or(0, |u| u.charges_b);
    let counter = Counter::UpgradeCharges(card);
    if start_b > 0 && ship.counter(counter) == 0 {
        set_counter(ship, counter, start_b);
        ops.push(UndoOp::Counter {
            ship: id,
            counter,
            from: 0,
            to: start_b,
        });
        events.push(Event::CounterChanged {
            ship: id,
            counter,
            from: 0,
            to: start_b,
        });
    }
}

fn flip(ship: &mut Ship, card: u8) -> bool {
    let side_b = ship.flipped.insert(card);
    if !side_b {
        ship.flipped.remove(&card);
    }
    side_b
}

/// Odległość środka pierwszego rzędu statków eskadry od krawędzi maty (µm): baza 80 mm
/// mieści się z zapasem 30 mm.
const SQUAD_ROW_GAP: i32 = 70_000;
/// Rozstaw statków eskadry w rzędzie i rzędów (µm).
const SQUAD_SPACING: i32 = 100_000;
/// Statków w jednym rzędzie.
const SQUAD_ROW_LEN: usize = 8;
/// Pół boku maty (914,4 mm) w µm.
const MAT_HALF: i32 = 457_200;

/// Poza `slot`-ego statku eskadry z `count` statków: rzędy po 8 poza matą, za krawędzią gracza
/// (host przy -Y, przodem do maty; gość naprzeciw, obrócony o 180 stopni).
pub fn squad_pose(player: PlayerId, slot: usize, count: usize) -> Pose {
    let row = slot / SQUAD_ROW_LEN;
    let col = slot % SQUAD_ROW_LEN;
    let in_row = count
        .saturating_sub(row * SQUAD_ROW_LEN)
        .clamp(1, SQUAD_ROW_LEN);
    let as_i32 = |v: usize| i32::try_from(v).unwrap_or(0);
    let x = as_i32(col) * SQUAD_SPACING - (as_i32(in_row) - 1) * SQUAD_SPACING / 2;
    let y = MAT_HALF + SQUAD_ROW_GAP + as_i32(row) * SQUAD_SPACING;
    match player {
        PlayerId::Host => Pose::new(x, -y, 0),
        PlayerId::Guest => Pose::new(-x, y, FULL_TURN / 2),
    }
}

pub(crate) fn next_object_id(state: &GameState) -> Option<ObjectId> {
    let mut id = state.next_id;
    while obstacle::reserved(id) {
        id = id.checked_add(1)?;
    }
    id.checked_add(1).map(|_| id)
}

pub(crate) fn new_object_id(state: &mut GameState) -> Result<ObjectId, ActionError> {
    let id = next_object_id(state).ok_or(ActionError::IdsExhausted)?;
    state.next_id = id + 1;
    Ok(id)
}

/// `SpawnSquad`: kontrola, statki z pełnymi licznikami z kart, nagłówek eskadry gracza.
/// Zwraca zdarzenia i identyfikatory nowych statków.
fn spawn_squad(
    state: &mut GameState,
    actor: PlayerId,
    player: PlayerId,
    squad: &Squad,
) -> Result<(Vec<Event>, Vec<ObjectId>), ActionError> {
    if actor != player {
        return Err(ActionError::NotYourSquad(player));
    }
    if state.player(player).squad.is_some() {
        return Err(ActionError::SquadAlreadyPlaced(player));
    }
    squad.check().map_err(|_| ActionError::InvalidSquad)?;
    let labels = ship_labels(squad, MAX_NAME_LEN);
    let mut events = Vec::new();
    let mut ids = Vec::new();
    for (slot, (card, name)) in squad.ships.iter().zip(labels).enumerate() {
        let id = new_object_id(state)?;
        state.mission.register(id, player, card.points, &name);
        let mut counters = BTreeMap::new();
        for (c, v) in [
            (Counter::Hull, card.hull),
            (Counter::Shields, card.shields),
            (Counter::Charges, card.charges),
            (Counter::Force, card.force),
        ] {
            if v > 0 {
                counters.insert(c, v);
            }
        }
        for (i, u) in card.upgrades.iter().enumerate() {
            if u.charges > 0 {
                let i = u8::try_from(i).map_err(|_| ActionError::InvalidSquad)?;
                counters.insert(Counter::UpgradeCharges(i), u.charges);
            }
        }
        state.ships.insert(
            id,
            Ship {
                owner: player,
                name,
                size: card.size,
                pose: squad_pose(player, slot, squad.ships.len()),
                counters,
                tokens: BTreeMap::new(),
                card: Some(card.clone()),
                flipped: BTreeSet::new(),
                activated: false,
                engaged: false,
                turret: Default::default(),
                actions: BTreeSet::new(),
                ion_maneuver: false,
                damage: Vec::new(),
                card_state: BTreeMap::new(),
                conditions: Vec::new(),
                attacks_round: Vec::new(),
            },
        );
        events.push(Event::ShipSpawned {
            ship: id,
            owner: player,
        });
        ids.push(id);
    }
    rules::ability::link_ig(state, &ids)?;
    state.players[usize::from(player.index())].squad = Some(squad.info());
    state.players[usize::from(player.index())].extras = squad.extras.clone();
    events.push(Event::SquadSpawned {
        player,
        ships: ids.clone(),
    });
    Ok((events, ids))
}

/// `UseAbility`: właściciel statku, karta istnieje; najpierw wszystkie koszty (delty ujemne,
/// w kolejności z listy; brak pokrycia którejkolwiek = `CannotPay`, a stan odrzuca
/// [`apply`]), potem skutki (liczniki do wartości startowej z karty, żetony bez granicy,
/// obrót karty). Wpis cofania: znacznik `UndoOp::Ability` i odwrócenia skutków.
fn use_ability(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    slot: CardSlot,
    ops: &[AbilityOp],
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    check_ship_owner(state, id, actor)?;
    if ops.len() > MAX_ABILITY_OPS {
        return Err(ActionError::InvalidAbility);
    }
    let ship = ship_mut(state, id)?;
    let card = ship.card.as_ref().ok_or(ActionError::InvalidAbility)?;
    // Licznik ładunków karty i jej wartość startowa.
    let (charge_counter, charge_max) = match slot {
        CardSlot::Pilot => (Counter::Charges, card.charges),
        // Krok P.13.2: zdolność statku i karta stanu nie mają ładunków (stare `UseAbility`).
        CardSlot::ShipAbility
        | CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => {
            return Err(ActionError::InvalidAbility);
        }
        CardSlot::Upgrade(i) => {
            let u = card
                .upgrades
                .get(usize::from(i))
                .ok_or(ActionError::UnknownCard { ship: id, card: i })?;
            // Limit z aktywnej strony karty dwustronnej (PLAN.md 10c.2 p. 10).
            (
                Counter::UpgradeCharges(i),
                u.charges_on(ship.flipped.contains(&i)),
            )
        }
    };
    let (force_max, shields_max) = (card.force, card.shields);
    for op in ops {
        match (op, slot) {
            (AbilityOp::Flip, CardSlot::Pilot) => return Err(ActionError::InvalidAbility),
            (AbilityOp::Flip, CardSlot::Upgrade(i)) if !card.upgrades[usize::from(i)].dual => {
                return Err(ActionError::NotDual { ship: id, card: i });
            }
            _ => {}
        }
    }
    let mut events = vec![Event::AbilityUsed {
        ship: id,
        card: slot,
        ops: ops.to_vec(),
    }];
    let mut undo = vec![UndoOp::Ability {
        ship: id,
        card: slot,
    }];
    let cannot_pay = ActionError::CannotPay { ship: id };
    // Najpierw koszty, potem skutki.
    for pay in [true, false] {
        for op in ops {
            let (counter, max, delta) = match *op {
                AbilityOp::CardCharge(d) => (charge_counter, charge_max, d),
                AbilityOp::Force(d) => (Counter::Force, force_max, d),
                AbilityOp::Shields(d) => (Counter::Shields, shields_max, d),
                AbilityOp::Token { token, delta } => {
                    if delta == 0 || (delta < 0) != pay {
                        continue;
                    }
                    if let Token::Lock { target } = token
                        && delta > 0
                        && (target == id
                            || !state.lock_target(target)
                            || obstacle::gas_blocks_lock(state, id, target))
                    {
                        return Err(ActionError::InvalidLockTarget(target));
                    }
                    let ship = ship_mut(state, id)?;
                    let mut count = ship.token_count(token);
                    for _ in 0..delta.unsigned_abs() {
                        if pay {
                            count = remove_token(ship, token).ok_or(cannot_pay)?;
                            undo.push(UndoOp::TokenRemoved { ship: id, token });
                        } else {
                            count = add_token(ship, token)
                                .ok_or(ActionError::TooManyTokens { ship: id, token })?;
                            undo.push(UndoOp::TokenAdded { ship: id, token });
                        }
                    }
                    events.push(if pay {
                        Event::TokenRemoved {
                            ship: id,
                            token,
                            count,
                        }
                    } else {
                        Event::TokenAdded {
                            ship: id,
                            token,
                            count,
                        }
                    });
                    // Skutki żetonu przy nałożeniu (zagłuszenie, jonizacja; krok 12a).
                    if !pay {
                        let mut fx = rules::Effects {
                            events: Vec::new(),
                            ops: Vec::new(),
                        };
                        if token == Token::Tractor {
                            rules::ability::steps_move::queue_tractor(
                                state,
                                actor,
                                id,
                                u16::from(delta.unsigned_abs()),
                                &mut fx,
                            );
                        } else {
                            for _ in 0..delta.unsigned_abs() {
                                rules::token_gained(state, actor, id, token, &mut fx);
                            }
                        }
                        events.extend(fx.events);
                        undo.extend(fx.ops);
                    }
                    continue;
                }
                AbilityOp::Flip => {
                    if !pay && let CardSlot::Upgrade(i) = slot {
                        flip_card(ship_mut(state, id)?, id, i, &mut events, &mut undo);
                    }
                    continue;
                }
            };
            if delta == 0 || (delta < 0) != pay {
                continue;
            }
            let ship = ship_mut(state, id)?;
            let from = ship.counter(counter);
            let step = u16::from(delta.unsigned_abs());
            let to = if pay {
                from.checked_sub(step).ok_or(cannot_pay)?
            } else {
                // Do wartości startowej z karty; licznik już wyższy (ręcznie) zostaje.
                from.saturating_add(step).min(max.max(from))
            };
            if to == from {
                continue;
            }
            set_counter(ship, counter, to);
            undo.push(UndoOp::Counter {
                ship: id,
                counter,
                from,
                to,
            });
            events.push(Event::CounterChanged {
                ship: id,
                counter,
                from,
                to,
            });
        }
    }
    Ok((events, undo))
}

/// Manewr (`ExecuteManeuver`, a z kolorem z akcji `ExecuteManeuverAs`): kolor z tarczy karty,
/// zamiana na "stress maneuver" (bez zamiany czerwonego przy `keep_red`), ruch, krok "Check
/// Difficulty" (`rules::maneuver`), naprawa po manewrze jonowym, a statek nieaktywowany
/// w fazie aktywacji zostaje aktywowany.
fn execute_maneuver(
    state: &mut GameState,
    id: ObjectId,
    maneuver: Maneuver,
    difficulty: Option<Difficulty>,
    keep_red: bool,
    source: Source,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let ship = state.ships.get(&id).ok_or(ActionError::UnknownObject(id))?;
    let difficulty = difficulty.unwrap_or_else(|| rules::maneuver_difficulty(state, id, maneuver));
    let run = rules::maneuver_run(state, id, ship, maneuver, difficulty, keep_red);
    if source == Source::Intent {
        rules::check_tallon(state, id, run.maneuver)?;
    }
    execute_run(state, id, run)
}

pub(crate) fn execute_run(
    state: &mut GameState,
    id: ObjectId,
    run: ManeuverRun,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let (events, ops) = execute_move(state, id, run.maneuver.into(), Some(run), false)?;
    let mut fx = rules::Effects { events, ops };
    if state.phase != Phase::Setup
        && state
            .ship(id)
            .is_some_and(|s| rules::off_mat(s.pose, s.size))
    {
        if !reserve::offer_flight(state, id, &mut fx) {
            remove_ship(state, id, true, &mut fx.events, &mut fx.ops);
        }
        return Ok((fx.events, fx.ops));
    }
    rules::check_after_moving(state, id, &run, &mut fx);
    rules::after_ion_maneuver(state, id, &run, &mut fx);
    activation::moved(state, id, run.maneuver.speed, false, &mut fx);
    rules::damage_after_maneuver(state, id, &run, &mut fx);
    // Manewr statku nieaktywowanego w fazie aktywacji to jego aktywacja.
    if state.phase == Phase::Activation
        && let Some(op) = set_round(state, id, Some(true), None)
    {
        fx.ops.push(op);
    }
    Ok((fx.events, fx.ops))
}

/// Ruch statku z kolizjami względem pozostałych statków. Ruch, który nic nie zmienił (zablokowany,
/// bez wykonania tarczy), nie daje odwrócenia (pusta lista). `run` = manewr z kolorem dla
/// zdarzenia (`None` dla ruchu z akcji).
pub(crate) fn execute_move(
    state: &mut GameState,
    id: ObjectId,
    m: Move,
    run: Option<ManeuverRun>,
    slam: bool,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let ship = state.ships.get(&id).ok_or(ActionError::UnknownObject(id))?;
    let (start, size, owner) = (ship.pose, ship.size, ship.owner);
    let result = rules::resolve_ship_move(state, id, m)?;
    check_pose(result.pose)?;
    if state.phase != Phase::Setup
        && (slam || matches!(m, Move::Action(_)))
        && rules::off_mat(result.pose, size)
    {
        return Ok((
            vec![Event::Moved {
                ship: id,
                from: start,
                to: start,
                kind: crate::geometry::MoveKind::Blocked,
                movement: m,
                bumped: Vec::new(),
                crossed: Vec::new(),
                touched: Vec::new(),
                maneuver: None,
            }],
            Vec::new(),
        ));
    }
    let ship = ship_mut(state, id)?;
    ship.pose = result.pose;
    // Manewr (nie ruch z akcji) statku z odsłoniętą, niewykonaną tarczą wykonuje tę tarczę,
    // także gdy to inny manewr: zasad pilnują gracze.
    let dial_executed = match state.dials.get_mut(&id) {
        Some(d)
            if !slam && matches!(m, Move::Maneuver(_)) && d.revealed.is_some() && !d.executed =>
        {
            d.executed = true;
            Some(d.commit)
        }
        _ => None,
    };
    let op = UndoOp::Pose {
        ship: id,
        from: start,
        to: result.pose,
        dial_executed,
    };
    let movement = devices::moved(state, id, start, m, &result);
    let ev = Event::Moved {
        ship: id,
        from: start,
        to: result.pose,
        kind: result.kind,
        movement: m,
        bumped: result.bumped,
        crossed: result.crossed,
        touched: result.touched,
        maneuver: run,
    };
    let changed = start != result.pose || dial_executed.is_some();
    let mut events = vec![ev];
    events.extend(movement.events);
    let mut ops = if changed { vec![op] } else { Vec::new() };
    ops.extend(movement.ops);
    if state.phase != Phase::Setup && matches!(m, Move::Action(_)) {
        if let Move::Action(crate::geometry::ActionMove::Boost { speed, .. }) = m
            && matches!(result.kind, crate::geometry::MoveKind::Partial { .. })
        {
            // Efekty kolizji jak po manewrze, ale to nadal ruch z akcji:
            // nie wykonujemy tarczy ani nie zmieniamy aktywnego statku.
            let mut fx = rules::Effects { events, ops };
            let activation = state.activation;
            activation::moved(state, id, speed, true, &mut fx);
            if activation.is_none_or(|a| a.ship != id) {
                state.activation = activation;
            }
            return Ok((fx.events, fx.ops));
        }
        rules::obstacle_effects::enqueue(state, id, owner, &mut events);
    }
    Ok((events, ops))
}

/// Błąd dla rzutu, którego nie ma w oczekiwanym miejscu: istnieje na innym etapie (w toku albo
/// już ujawniony) => zła kolejność; nie ma go wcale => nieznany.
fn missing_roll(state: &GameState, roll: RollId) -> ActionError {
    if state.rolls.contains_key(&roll) || state.roll_results.contains_key(&roll) {
        ActionError::RollOutOfOrder(roll)
    } else {
        ActionError::UnknownRoll(roll)
    }
}

/// Wspólny koniec rzutu obrażeń od razu albo po wszystkich wyborach.
pub(crate) fn finish_damage(
    state: &mut GameState,
    owner: PlayerId,
    roll: RollId,
    spec: &RollSpec,
    key: Secret32,
    fx: &mut rules::Effects,
) -> Result<Event, ActionError> {
    let RollSpec::Damage { ship, hits, crits } = *spec else {
        return Err(ActionError::InvalidRollSpec);
    };
    let mut stream = RollStream::new(key);
    let emergency = reserve::before_damage(state, ship, fx);
    let rules::Suffered {
        replaced,
        shields_lost,
        cards,
    } = rules::suffer_damage(
        state,
        ship,
        u16::from(hits),
        u16::from(crits),
        &mut stream,
        fx,
    );
    if let Some(carrier) = emergency {
        reserve::after_damage(state, carrier, fx)?;
    }
    state.roll_results.insert(
        roll,
        RollResult {
            owner,
            outcome: RollOutcome::Damage {
                ship,
                hits,
                crits,
                shields_lost,
                cards: cards.clone(),
            },
        },
    );
    let (hits, crits) = state
        .abilities
        .damage_review
        .take()
        .map_or((hits, crits), |r| r.effective());
    Ok(Event::DamageSuffered {
        replaced,
        roll,
        ship,
        hits,
        crits,
        shields_lost,
        cards,
    })
}

/// Ujawnienie rzutu: kontrola kroku i commitu, wyliczenie wyniku z obu ziaren. Skutki
/// ujawnienia (obrażenia, karty, żetony; krok 12b.1) idą do `fx`.
fn reveal_roll(
    state: &mut GameState,
    actor: PlayerId,
    roll: RollId,
    seed_a: &Secret32,
    fx: &mut rules::Effects,
) -> Result<Event, ActionError> {
    let missing = missing_roll(state, roll);
    let p = state.rolls.get(&roll).ok_or(missing)?;
    if p.owner != actor {
        return Err(ActionError::WrongRollPlayer(roll));
    }
    let seed_b = p.contribution.ok_or(ActionError::RollOutOfOrder(roll))?;
    if fair::roll_commit(seed_a) != p.commit {
        return Err(ActionError::RollMismatch(roll));
    }
    let PendingRoll { owner, spec, .. } = state.rolls.remove(&roll).ok_or(missing)?;
    let game_id = state.game_id;
    Ok(match spec {
        RollSpec::ProtonShot { ship, focus } | RollSpec::MissionStrike { ship, focus } => {
            let faces = faces_of(fair::draw(
                game_id,
                roll,
                &spec,
                DieColor::Red,
                seed_a,
                &seed_b,
            ));
            mission::campaign::resolve(state, roll, ship, focus, faces, fx)?
        }
        RollSpec::Mission => {
            let mut stream = RollStream::for_roll(game_id, roll, seed_a, &seed_b);
            let scenario = mission::draw_scenario(state.mission.scenario, &mut stream);
            let draw = state.mission_draw().unwrap_or_default().saturating_add(1);
            mission::retire_draw(state);
            state.mission.select(scenario);
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::Mission {
                        scenario,
                        draw,
                        active: true,
                    },
                },
            );
            // Zamiast cofania jawnego wyniku gracze mogą zainicjować kolejny rzut.
            fx.ops.push(UndoOp::Sealed);
            Event::MissionDrawn {
                roll,
                scenario,
                draw,
            }
        }
        RollSpec::FriendlyOverlap { ship } => {
            let mut stream = RollStream::for_roll(game_id, roll, seed_a, &seed_b);
            let color = DieColor::Red;
            let face = stream.next_face(color);
            let index = state
                .pending
                .iter()
                .position(|p| {
                    p.ship == ship
                        && p.owner == owner
                        && matches!(
                            p.kind,
                            PendingKind::Roll {
                                reason: RollReason::FriendlyOverlap
                            }
                        )
                })
                .ok_or(ActionError::InvalidRollSpec)?;
            fx.ops.push(UndoOp::Pending {
                item: state.pending.remove(index),
                index: index as u16,
                added: false,
            });
            if matches!(face, DieFace::Hit | DieFace::Crit) {
                let rules::Suffered {
                    replaced,
                    shields_lost,
                    cards,
                } = rules::suffer_damage(state, ship, 1, 0, &mut stream, fx);
                fx.events.push(Event::DamageSuffered {
                    replaced,
                    roll,
                    ship,
                    hits: 1,
                    crits: 0,
                    shields_lost,
                    cards,
                });
            }
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::Dice {
                        color,
                        faces: vec![face],
                    },
                },
            );
            Event::DiceRolled {
                roll,
                owner,
                color,
                faces: vec![face],
            }
        }
        // Kości ataku i obrony bieżącego ataku (krok 12b.2) to zwykły wynik kośćmi.
        RollSpec::Dice { .. }
        | RollSpec::Ability { .. }
        | RollSpec::Attack { .. }
        | RollSpec::Defense { .. } => {
            let color = match spec {
                RollSpec::Dice { color, .. } | RollSpec::Ability { color, .. } => color,
                RollSpec::Defense { .. } => DieColor::Green,
                _ => DieColor::Red,
            };
            let faces = faces_of(fair::draw(game_id, roll, &spec, color, seed_a, &seed_b));
            let of = roll_target(state, &spec, roll);
            if of != roll {
                let Some(RollResult {
                    owner: original,
                    outcome:
                        RollOutcome::Dice {
                            color: old_color,
                            faces: old,
                        },
                }) = state.roll_results.get_mut(&of)
                else {
                    return Err(ActionError::InvalidRollSpec);
                };
                if *original != owner
                    || *old_color != color
                    || old.len() + faces.len() > usize::from(MAX_DICE)
                {
                    return Err(ActionError::InvalidRollSpec);
                }
                old.extend_from_slice(&faces);
                return Ok(Event::DiceAdded {
                    roll,
                    of,
                    owner,
                    color,
                    faces,
                });
            }
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::Dice {
                        color,
                        faces: faces.clone(),
                    },
                },
            );
            Event::DiceRolled {
                roll,
                owner,
                color,
                faces,
            }
        }
        // Przerzut w ataku (krok 12b.3): cel = rzut bieżącego okna (okno nie kończy się przed
        // ujawnieniem). Atak, który zniknął w międzyczasie (statek zdjęty), nic nie dostaje.
        RollSpec::ModReroll { ref dice, .. } => {
            let target = rules::dice_target(state).and_then(|(of, _)| {
                match &mut state.roll_results.get_mut(&of)?.outcome {
                    RollOutcome::Dice { color, faces } => Some((of, *color, faces)),
                    _ => None,
                }
            });
            match target {
                Some((of, color, faces)) => {
                    let new = faces_of(fair::draw(game_id, roll, &spec, color, seed_a, &seed_b));
                    for (&i, &f) in dice.iter().zip(&new) {
                        *faces
                            .get_mut(usize::from(i))
                            .ok_or(ActionError::InvalidRollSpec)? = f;
                    }
                    Event::DiceRerolled {
                        roll,
                        owner,
                        of,
                        dice: dice.clone(),
                        faces: new,
                    }
                }
                None => Event::DiceRerolled {
                    roll,
                    owner,
                    of: roll,
                    dice: Vec::new(),
                    faces: Vec::new(),
                },
            }
        }
        RollSpec::Reroll { of, ref dice } => {
            // Cel sprawdzony przy `RollCommit`; wyniki rzutów nie są usuwane ani zmieniane
            // co do koloru i liczby kości, więc nadal pasuje.
            let target = state
                .roll_results
                .get_mut(&of)
                .ok_or(ActionError::UnknownRoll(of))?;
            let RollOutcome::Dice { color, faces } = &mut target.outcome else {
                return Err(ActionError::InvalidRollSpec);
            };
            let new = faces_of(fair::draw(game_id, roll, &spec, *color, seed_a, &seed_b));
            for (&i, &f) in dice.iter().zip(&new) {
                *faces
                    .get_mut(usize::from(i))
                    .ok_or(ActionError::InvalidRollSpec)? = f;
            }
            Event::DiceRerolled {
                roll,
                owner,
                of,
                dice: dice.clone(),
                faces: new,
            }
        }
        RollSpec::FirstPlayer => {
            let faces = faces_of(fair::draw(
                game_id,
                roll,
                &spec,
                DieColor::Red,
                seed_a,
                &seed_b,
            ));
            let (host, guest, winner) = rules::first_player_roll(&faces);
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::FirstPlayer {
                        host: host.clone(),
                        guest: guest.clone(),
                        winner,
                    },
                },
            );
            Event::FirstPlayerRolled {
                roll,
                owner,
                host,
                guest,
                winner,
            }
        }
        RollSpec::Index { n } => {
            if let Some((
                _,
                rules::ability::Wait::DealFaceup {
                    ship,
                    roll: Some(r),
                    ..
                },
            )) = state.abilities.runs.last().and_then(|f| f.wait.as_ref())
                && *r == roll
            {
                let key = fair::roll_key(game_id, roll, seed_a, &seed_b);
                rules::review::faceup(state, *ship, roll, key, fx);
            }
            if let Some((
                _,
                rules::ability::Wait::Inspect {
                    ship,
                    roll: Some(r),
                    ..
                },
            )) = state.abilities.runs.last().and_then(|f| f.wait.as_ref())
                && *r == roll
            {
                let mut stream = RollStream::for_roll(game_id, roll, seed_a, &seed_b);
                rules::inspect_damage(state, *ship, &mut stream, fx);
            }
            let value = match fair::draw(game_id, roll, &spec, DieColor::Red, seed_a, &seed_b) {
                Drawn::Index(v) => v,
                Drawn::Faces(_) => unreachable!("rzut indeksu daje indeks"),
            };
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::Index { n, value },
                },
            );
            Event::IndexDrawn {
                roll,
                owner,
                n,
                value,
            }
        }
        // Obrażenia i odkrycie karty losują wprost ze strumienia rzutu, tyle wartości, ile
        // kart trzeba odkryć (`rules\damage.rs`); `fair::draw` ich nie zna.
        RollSpec::Damage { ship, hits, crits } => {
            // Krok P.13.3: obrażenia ataku z wyniku zamrożonego w ataku (karta mogła go zmienić
            // po commicie, np. `AttackFlag(CancelAllResults)` z obowiązku `AttackHit`).
            let (hits, crits) = match state.attack.as_ref() {
                Some(a) if a.step == AttackStep::Damage && a.defender == ship => {
                    a.result.map_or((hits, crits), |r| (r.hits, r.crits))
                }
                _ => (hits, crits),
            };
            let key = fair::roll_key(game_id, roll, seed_a, &seed_b);
            state.abilities.damage_review =
                rules::review::Review::new(state, ship, roll, hits, crits, key);
            if rules::review::pending(state) {
                fx.ops.push(UndoOp::Sealed);
                Event::ReviewingDamage { ship }
            } else {
                finish_damage(
                    state,
                    owner,
                    roll,
                    &RollSpec::Damage { ship, hits, crits },
                    key,
                    fx,
                )?
            }
        }
        RollSpec::ExposeDamage { ship } => {
            let mut stream = RollStream::for_roll(game_id, roll, seed_a, &seed_b);
            let (card, kind) = rules::expose_damage(state, ship, roll, &mut stream, fx);
            state.roll_results.insert(
                roll,
                RollResult {
                    owner,
                    outcome: RollOutcome::Exposed { ship, card, kind },
                },
            );
            Event::DamageCardExposed {
                roll,
                ship,
                card,
                kind,
            }
        }
    })
}

/// Rzut, którego wynik zmienia rzut `roll` o opisie `spec`: przerzut - rzut przerzucany
/// (`Reroll::of`, w ataku rzut bieżącego okna), inne - on sam.
fn roll_target(state: &GameState, spec: &RollSpec, roll: RollId) -> RollId {
    match spec {
        RollSpec::Attack { .. } | RollSpec::Defense { .. } => {
            use crate::state::AttackStep;
            state
                .attack
                .as_ref()
                .and_then(|a| match (spec, a.step) {
                    (RollSpec::Attack { .. }, AttackStep::ExtraAttack(_)) => a.attack_roll,
                    (RollSpec::Defense { .. }, AttackStep::ExtraDefense(_)) => a.defense_roll,
                    _ => None,
                })
                .unwrap_or(roll)
        }
        RollSpec::Reroll { of, .. } => *of,
        RollSpec::ModReroll { .. } => rules::dice_target(state).map_or(roll, |(r, _)| r),
        _ => roll,
    }
}

fn faces_of(d: Drawn) -> Vec<DieFace> {
    match d {
        Drawn::Faces(f) => f,
        Drawn::Index(_) => unreachable!("rzut kośćmi daje ścianki"),
    }
}

/// Poprawność opisu rzutu. Przerzut: tylko własny, ujawniony rzut kośćmi, indeksy rosnąco.
fn check_roll_spec(state: &GameState, actor: PlayerId, spec: &RollSpec) -> Result<(), ActionError> {
    match spec {
        RollSpec::Mission | RollSpec::ProtonShot { .. } | RollSpec::MissionStrike { .. } => {
            if let Some(&roll) = state.rolls.keys().next() {
                return Err(ActionError::RollPending(roll));
            }
        }
        RollSpec::Dice { count, .. } => {
            if !(1..=MAX_DICE).contains(count) {
                return Err(ActionError::InvalidRollSpec);
            }
        }
        // Krok P.13.2: rzut z karty tylko dla przebiegu, który na niego czeka.
        RollSpec::Ability { .. } => rules::ability::roll_allowed(state, actor, spec)?,
        RollSpec::FriendlyOverlap { ship } => {
            check_ship_owner(state, *ship, actor)?;
            if !activation::owes_roll(state, *ship, actor) {
                return Err(ActionError::InvalidRollSpec);
            }
            if let Some(id) = rules::damage_roll_pending(state) {
                return Err(ActionError::RollPending(id));
            }
        }
        // Zgodność z liczbą kości wyliczoną przez rdzeń sprawdził `rules::validate` (krok 12b.2).
        RollSpec::Attack { count } | RollSpec::Defense { count } => {
            if !(1..=rules::MAX_ATTACK_DICE).contains(count) {
                return Err(ActionError::InvalidRollSpec);
            }
        }
        RollSpec::Index { n } => {
            if *n == 0 {
                return Err(ActionError::InvalidRollSpec);
            }
            rules::ability::roll_allowed(state, actor, spec)?;
        }
        RollSpec::FirstPlayer => {
            // Jeden rzut o pierwszego gracza naraz (także rzut przeciwnika w toku).
            if let Some(id) = state.first_player_roll() {
                return Err(ActionError::RollPending(id));
            }
        }
        RollSpec::Reroll { of, dice } => {
            let target = state.roll_results.get(of).ok_or(missing_roll(state, *of))?;
            if target.owner != actor {
                return Err(ActionError::WrongRollPlayer(*of));
            }
            let RollOutcome::Dice { faces, .. } = &target.outcome else {
                return Err(ActionError::InvalidRollSpec);
            };
            let increasing = dice.windows(2).all(|w| w[0] < w[1]);
            let in_range = dice.iter().all(|&i| usize::from(i) < faces.len());
            if dice.is_empty() || !increasing || !in_range {
                return Err(ActionError::InvalidRollSpec);
            }
        }
        // Przerzut w ataku (krok 12b.3): legalność sprawdził `rules::validate`; tu indeksy
        // rosnąco i w zakresie rzutu bieżącego okna.
        RollSpec::ModReroll { dice, .. } => {
            let n = match rules::dice_target(state)
                .and_then(|(r, _)| state.roll_results.get(&r))
                .map(|r| &r.outcome)
            {
                Some(RollOutcome::Dice { faces, .. }) => faces.len(),
                _ => 0,
            };
            let increasing = dice.windows(2).all(|w| w[0] < w[1]);
            let in_range = dice.iter().all(|&i| usize::from(i) < n);
            if dice.is_empty() || !increasing || !in_range {
                return Err(ActionError::InvalidRollSpec);
            }
        }
        // Obrażenia klika właściciel statku (R7, decyzja P6); liczby poza atakiem bez
        // sprawdzania wartości (klasa (c)), tylko zakres.
        // W ataku (obrońca) liczby sprawdził `rules::validate` (równe porównaniu, także 0/0).
        RollSpec::Damage { ship, hits, crits } => {
            if state
                .devices
                .remote(*ship)
                .is_some_and(|d| d.owner == actor)
                && state.attack.as_ref().is_some_and(|a| a.defender == *ship)
            {
                // Obrona obiektu zdalnego. Tylko obrażenia bieżącego ataku.
            } else if state.reserve.needs_damage() != Some(*ship)
                || state.reserve.ship(*ship).is_none_or(|s| s.owner != actor)
            {
                check_ship_owner(state, *ship, actor)?;
            }
            // Krok P.13.2: obrażenia, na które czeka przebieg zdolności (recenzja).
            rules::ability::roll_allowed(state, actor, spec)?;
            if let Some(id) = rules::damage_roll_pending(state) {
                return Err(ActionError::RollPending(id));
            }
            let n = u16::from(*hits) + u16::from(*crits);
            let in_attack = state.attack.as_ref().is_some_and(|a| a.defender == *ship);
            let min = u16::from(!in_attack);
            if !(min..=u16::from(MAX_DICE)).contains(&n) {
                return Err(ActionError::InvalidRollSpec);
            }
        }
        RollSpec::ExposeDamage { ship } => {
            check_ship_owner(state, *ship, actor)?;
            if let Some(id) = rules::damage_roll_pending(state) {
                return Err(ActionError::RollPending(id));
            }
            if state.ships[ship].damage.iter().all(|c| c.faceup) {
                return Err(ActionError::NoFacedownDamage { ship: *ship });
            }
        }
    }
    Ok(())
}

/// Statek istnieje i należy do `actor`.
fn check_ship_owner(state: &GameState, id: ObjectId, actor: PlayerId) -> Result<(), ActionError> {
    let ship = state.ships.get(&id).ok_or(ActionError::UnknownObject(id))?;
    if ship.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    Ok(())
}

fn ship_mut(state: &mut GameState, id: ObjectId) -> Result<&mut Ship, ActionError> {
    state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))
}

fn check_pose(p: Pose) -> Result<(), ActionError> {
    if crate::state::pose_ok(p) {
        Ok(())
    } else {
        Err(ActionError::PoseOutOfRange)
    }
}

fn check_text(text: &str, max: usize, allow_empty: bool) -> Result<(), ActionError> {
    if !allow_empty && text.trim().is_empty() {
        return Err(ActionError::EmptyText);
    }
    if text.len() > max {
        return Err(ActionError::TextTooLong {
            len: u32::try_from(text.len()).unwrap_or(u32::MAX),
            max: u32::try_from(max).unwrap_or(u32::MAX),
        });
    }
    Ok(())
}

fn failed_action(events: &mut [Event]) {
    for event in events {
        if let Event::ActionPerformed {
            ship,
            action,
            difficulty,
        } = *event
        {
            *event = Event::ActionFailed {
                ship,
                action,
                difficulty,
            };
        }
    }
}
