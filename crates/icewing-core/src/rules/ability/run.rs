//! Stos przebiegów zdolności i wejścia graczy (krok P.13.1, P-D14 pkt 4, 6).
//!
//! Pochodzenie: odpowiednik kolejki triggerów i podfaz decyzji FlyCasual
//! (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`):
//! `Tools\Triggers.cs`, `Phases\SubPhases\DecisionSubPhase.cs`, `SelectShipSubPhase.cs`; kodu
//! C# nie kopiujemy. U nas wstrzymanie to zwykły stan (`Frame::wait`), więc zapis, `Undo` i
//! drugi gracz widzą to samo.
//!
//! Kolejność w zdolności: cele (`targets`, gracz wskazuje) -> koszt (wszystko albo nic,
//! sprawdzony w całości przed pierwszym pobraniem) -> kroki. Listy zagnieżdżone to ramki
//! potomne z kopią kontekstu; po zakończeniu ramki kontekst (cele, wybory) wraca do rodzica,
//! poza bieżącym elementem `ForEach` rodzica.

use crate::ability::{AbilitySpec, Cost, Mode, Step};
use crate::action::{AbilityDeny, AbilityInput, ActionError, Event};
use crate::geometry::ObjectId;
use crate::state::{GameState, PlayerId};

use super::super::{Effects, obstacle_effects};
use super::eval::{Env, SetMiss};
use super::steps_basic::{self, Flow};
use super::{AbilityRef, Frame, MAX_RUNS, RunCtx, Wait, moments, spec};

/// Przy jednoczesnym zrzucie kilku żetonów gracz sam wybiera, który
/// uzbroić w bezpiecznik. Zwykłe okno opcji pojawia się po kliknięciu karty.
fn fuse_choices(
    state: &GameState,
    src: AbilityRef,
    a: &AbilitySpec,
) -> Vec<(RunCtx, crate::ability::Opt)> {
    state
        .devices
        .tokens
        .iter()
        .filter(|d| d.ship == src.ship)
        .filter_map(|d| {
            let ctx = moments::open_for(state, src, a, Some(d.id)).ok()?;
            Some((
                ctx,
                crate::ability::Opt {
                    label: format!("{} #{}", d.kind.name(), d.id),
                    cost: Vec::new(),
                    steps: Vec::new(),
                },
            ))
        })
        .collect()
}

/// Ramka początkowa zdolności.
pub(crate) fn push_root(
    state: &mut GameState,
    src: AbilityRef,
    owner: PlayerId,
    a: &AbilitySpec,
    ctx: RunCtx,
) {
    let mut targets = a.targets.clone();
    // Po wybuchu, obrażeniach lub wydaniu Mocy może być kilka legalnych
    // celów dla tej samej karty. Wybór należy do gracza.
    if let crate::ability::When::Event(
        ev @ (crate::ability::Ev::Detonated
        | crate::ability::Ev::DamageSuffered
        | crate::ability::Ev::ForceSpent),
        _,
    ) = a.when
        && a.mode == Mode::May
        && targets.is_empty()
        && state.abilities.moments.iter().any(|m| {
            m.ev == ev
                && Some(m.subject) != ctx.ev
                && moments::open_for(state, src, a, Some(m.subject)).is_ok()
        })
    {
        targets.push(crate::ability::ShipSet::default());
    }
    let mut wait = None;
    if a.mode == Mode::May && a.steps == [Step::FuseDevice] {
        let options = fuse_choices(state, src, a);
        if options.len() > 1 {
            wait = Some((
                owner,
                Wait::Option(options.into_iter().map(|(_, o)| o).collect()),
            ));
        }
    }
    let already_resolved = a.mode == Mode::Must
        && super::steps_action::resolves_coordinate(&a.steps)
        && ctx.moment.is_some_and(|id| {
            state.abilities.moments.iter().any(|m| {
                m.id == id
                    && m.subject == src.ship
                    && super::steps_action::coordinate_handled(state, m)
            })
        });
    state.abilities.runs.push(Frame {
        src,
        owner,
        root: true,
        mode: a.mode,
        ctx,
        targets,
        started: false,
        cost: a.cost.clone(),
        // Pozostałe efekty karty wciąż muszą zobaczyć wykonaną akcję.
        steps: a.steps[usize::from(already_resolved)..].to_vec(),
        pc: 0,
        each: Vec::new(),
        wait,
    });
}

/// Ramka potomna z kopią kontekstu rodzica.
pub(crate) fn child(parent: &Frame, cost: Vec<Cost>, steps: Vec<Step>) -> Frame {
    Frame {
        src: parent.src,
        owner: parent.owner,
        root: false,
        mode: parent.mode,
        ctx: parent.ctx.clone(),
        targets: Vec::new(),
        started: true,
        cost,
        steps,
        pc: 0,
        each: Vec::new(),
        wait: None,
    }
}

fn deny(reason: AbilityDeny) -> ActionError {
    ActionError::AbilityDenied { reason }
}

/// Wykonuje wierzchnie przebiegi, dopóki stos nie jest pusty albo wierzch nie czeka.
pub(crate) fn drive(state: &mut GameState, fx: &mut Effects) {
    drive_queue(state, fx, false);
}

/// Rozpatrz jedną przeszkodę wybraną przed rzutem za kolizję. Kolejna
/// przeszkoda ponownie zatrzyma kolejkę, jeśli kolizja wciąż czeka.
pub(crate) fn obstacle_first(state: &mut GameState, fx: &mut Effects) {
    drive_queue(state, fx, true);
}

fn drive_queue(state: &mut GameState, fx: &mut Effects, mut obstacle_first: bool) {
    // Strażnik: każdy obrót przesuwa licznik albo zdejmuje ramkę; limity programu (16 kroków,
    // głębokość 4, 32 statki w pętli) mieszczą się z zapasem.
    for _ in 0..8192 {
        if state
            .abilities
            .damage_review
            .as_ref()
            .is_some_and(|r| r.direct())
        {
            return;
        }
        match state.abilities.runs.last() {
            Some(top) if top.wait.is_none() => step(state, fx),
            // Krok P.13.3: przebieg czekający na atak dodatkowy nie wstrzymuje obowiązków
            // (wg RR skutki "po ataku" przed atakami dodatkowymi, a w trakcie ataku dodatkowego
            // jego okna i zdarzenia): startują nad nim.
            Some(top) if !matches!(top.wait, Some((_, Wait::Attack { .. }))) => return,
            Some(_) if state.abilities.queue.is_empty() => return,
            // Pusty stos: następny obowiązek z kolejki (P-D14 pkt 6: po kolei, nie naraz).
            _ if !state.abilities.queue.is_empty() => {
                if !obstacle_first && obstacle_effects::deferred(state, &state.abilities.queue[0]) {
                    return;
                }
                obstacle_first = false;
                let q = state.abilities.queue.remove(0);
                if q.src.card == crate::signal::CardSlot::Tractor
                    && !super::steps_move::tractor_allowed(state, q.src.ship)
                {
                    continue;
                }
                if obstacle_effects::lost(state, q.src) {
                    continue;
                }
                // Otworzenie podpór na pierwszej przeszkodzie działa również
                // na pozostałe przeszkody w zasięgu 0 tego samego ruchu.
                if matches!(q.src.card, crate::signal::CardSlot::Obstacle(_))
                    && let Some(id) = q.ctx.obstacle
                    && obstacle_effects::ignored(state, q.src.ship, id, true, false)
                {
                    continue;
                }
                // Skutek odroczony (`Later`): same kroki, bez celów, kosztu i limitu.
                if let Some(steps) = q.steps {
                    if state.unit_owner(q.src.ship).is_none() {
                        continue;
                    }
                    fx.events.push(Event::AbilityStarted {
                        ship: q.src.ship,
                        card: q.src.card,
                        ability: q.src.ability,
                        owner: q.owner,
                        action: None,
                    });
                    state.abilities.runs.push(Frame {
                        src: q.src,
                        owner: q.owner,
                        root: true,
                        mode: Mode::Must,
                        ctx: q.ctx,
                        targets: Vec::new(),
                        started: true,
                        cost: Vec::new(),
                        steps,
                        pc: 0,
                        each: Vec::new(),
                        wait: None,
                    });
                    continue;
                }
                let Some(a) = spec(state, q.src).cloned() else {
                    continue;
                };
                fx.events.push(Event::AbilityStarted {
                    ship: q.src.ship,
                    card: q.src.card,
                    ability: q.src.ability,
                    owner: q.owner,
                    action: None,
                });
                push_root(state, q.src, q.owner, &a, q.ctx);
            }
            None => {
                if !super::super::devices::advance(state, fx) {
                    return;
                }
            }
            _ => return,
        }
    }
}

/// Zdolność pominięta z braku miejsca na stosie: jawne zdarzenie i zdjęcie przebiegu.
fn overflow(state: &mut GameState, fx: &mut Effects) {
    if let Some(f) = state.abilities.runs.last() {
        fx.events.push(Event::AbilityOverflow {
            ship: f.src.ship,
            card: f.src.card,
            ability: f.src.ability,
        });
    }
    abort(state, fx);
}

/// Zdejmuje cały wierzchni przebieg (do ramki `root` włącznie).
pub(crate) fn abort(state: &mut GameState, fx: &mut Effects) {
    while let Some(f) = state.abilities.runs.pop() {
        if f.root {
            fx.events.push(Event::AbilityFinished {
                ship: f.src.ship,
                card: f.src.card,
                ability: f.src.ability,
                cancelled: true,
            });
            return;
        }
    }
}

pub(crate) fn set_wait(state: &mut GameState, fx: &mut Effects, i: usize, who: PlayerId, w: Wait) {
    let f = &mut state.abilities.runs[i];
    f.wait = Some((who, w));
    fx.events.push(Event::AbilityWaiting {
        ship: f.src.ship,
        card: f.src.card,
        ability: f.src.ability,
        who,
    });
}

/// Skutek kroku albo kosztu na ramce `i`.
pub(crate) fn apply_flow(state: &mut GameState, fx: &mut Effects, i: usize, flow: Flow) {
    match flow {
        Flow::Next => state.abilities.runs[i].pc += 1,
        Flow::Push(f) => {
            state.abilities.runs[i].pc += 1;
            if state.abilities.runs.len() < MAX_RUNS {
                state.abilities.runs.push(*f);
            } else {
                overflow(state, fx);
            }
        }
        Flow::Wait(who, w) => set_wait(state, fx, i, who, w),
        Flow::Finish => finish(state, fx),
        Flow::Abort => abort(state, fx),
    }
}

/// Jeden krok wierzchniej ramki.
fn step(state: &mut GameState, fx: &mut Effects) {
    let i = state.abilities.runs.len() - 1;
    let f = state.abilities.runs[i].clone();
    if obstacle_effects::lost(state, f.src) && usize::from(f.pc) < f.cost.len() + f.steps.len() {
        abort(state, fx);
        return;
    }
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    if f.root && !f.targets.is_empty() {
        let t = &f.targets[0];
        let n = env.set(t).len();
        // Brak legalnego celu: obowiązek przepada ("if able"); klik sprawdził to wcześniej.
        if n == 0 || n < usize::from(t.count.0) {
            abort(state, fx);
        } else {
            set_wait(state, fx, i, f.owner, Wait::Targets);
        }
        return;
    }
    if f.root && !f.started {
        if !env.can_pay(&f.cost)
            || super::super::devices::check_steps(state, f.src, &f.ctx, &f.steps).is_err()
        {
            abort(state, fx);
            return;
        }
        // Limit jeszcze raz przy starcie: dwa obowiązki tej samej zdolności z jednej akcji
        // (np. dwa żetony naraz) nie mogą przejść limitu rundy (recenzja P.13.1).
        let Some(a) = spec(state, f.src).cloned() else {
            abort(state, fx);
            return;
        };
        let used = f.ctx.moment.is_some_and(|id| {
            state
                .abilities
                .moments
                .iter()
                .any(|m| m.id == id && m.used.contains(&f.src))
        });
        if used || !moments::limit_ok(state, f.src, &a, f.ctx.moment) {
            abort(state, fx);
            return;
        }
        state.abilities.runs[i].started = true;
        moments::mark_used(state, f.src, a.limit, f.ctx.moment);
        // "Action:": koszt koloru i zapis akcji dopiero teraz (po celach).
        if let crate::ability::When::Action(d) = a.when {
            // Wybór celów mógł zostać anulowany. Dopiero teraz zużywamy
            // uprawnienie ramki poniżej i przekazujemy jej kolor akcji.
            let d = if let [.., parent, _] = state.abilities.runs.as_mut_slice()
                && let Some((_, Wait::Action { ship, color, .. })) = parent.wait
                && ship == f.src.ship
            {
                parent.wait = None;
                parent.ctx.attempted = true;
                let kind = crate::state::ActionKind::Card {
                    card: f.src.card,
                    ability: f.src.ability,
                };
                parent.ctx.granted = Some((kind, false));
                parent.ctx.granted_target = None;
                parent.ctx.group_action.get_or_insert((ship, kind.into()));
                parent.pc += 1;
                color.unwrap_or(d)
            } else {
                d
            };
            let d = moments::card_action_color(state, f.src, d);
            moments::card_action_pay(state, f.owner, f.src, d, fx);
            fx.events.push(Event::AbilityStarted {
                ship: f.src.ship,
                card: f.src.card,
                ability: f.src.ability,
                owner: f.owner,
                action: Some(d),
            });
        }
        return;
    }
    let pc = usize::from(f.pc);
    let flow = if let Some(c) = f.cost.get(pc) {
        steps_basic::pay(state, fx, i, c)
    } else if let Some(s) = f.steps.get(pc - f.cost.len()) {
        steps_basic::exec(state, fx, i, s)
    } else {
        finish(state, fx);
        return;
    };
    apply_flow(state, fx, i, flow);
}

/// Koniec wierzchniej ramki: następny element pętli albo zdjęcie i powrót kontekstu.
fn finish(state: &mut GameState, fx: &mut Effects) {
    let runs = &mut state.abilities.runs;
    let Some(top) = runs.last_mut() else {
        return;
    };
    if !top.each.is_empty() {
        top.ctx.each = Some(top.each.remove(0));
        top.pc = 0;
        return;
    }
    let Some(f) = runs.pop() else {
        return;
    };
    if f.root {
        if let Some(owner) = f.ctx.bomb_owner
            && matches!(f.src.card, crate::signal::CardSlot::Device(_))
        {
            fx.events.push(Event::BombEffect {
                ship: f.src.ship,
                owner,
            });
        }
        fx.events.push(Event::AbilityFinished {
            ship: f.src.ship,
            card: f.src.card,
            ability: f.src.ability,
            cancelled: false,
        });
    } else if let Some(p) = runs.last_mut() {
        let each = p.ctx.each;
        p.ctx = f.ctx;
        p.ctx.each = each;
    }
}

/// Kontrola wskazanych statków względem zbioru.
fn check_ships(
    env: &Env,
    set: &crate::ability::ShipSet,
    list: &[ObjectId],
    min: u8,
) -> Result<(), ActionError> {
    let (lo, hi) = (usize::from(min), usize::from(set.count.1));
    if list.len() < lo || list.len() > hi {
        return Err(deny(AbilityDeny::BadTarget));
    }
    for (k, id) in list.iter().enumerate() {
        if list[..k].contains(id) {
            return Err(deny(AbilityDeny::BadTarget));
        }
        match env.why_not(set, *id) {
            None => {}
            Some(SetMiss::Side) => return Err(deny(AbilityDeny::WrongSide)),
            Some(SetMiss::Range) => return Err(deny(AbilityDeny::OutOfRange)),
            Some(SetMiss::Other) => return Err(deny(AbilityDeny::BadTarget)),
        }
    }
    Ok(())
}

/// Odpowiedź gracza dla wierzchniego przebiegu. Przy błędzie stan odrzuca reducer.
pub(crate) fn input(
    state: &mut GameState,
    actor: PlayerId,
    inp: &AbilityInput,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let Some(i) = state.abilities.runs.len().checked_sub(1) else {
        return Err(deny(AbilityDeny::NoWaitingRun));
    };
    let f = state.abilities.runs[i].clone();
    let Some((who, w)) = f.wait.clone() else {
        return Err(deny(AbilityDeny::NoWaitingRun));
    };
    if who != actor {
        return Err(deny(AbilityDeny::NotYourInput));
    }
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let bad = || Err(deny(AbilityDeny::BadInput));
    let mut flow = Flow::Next;
    match (w, inp) {
        (Wait::Illicit { reveal: false }, AbilityInput::Commit(digest)) => {
            if state.abilities.illicit.contains_key(&f.src.ship) {
                return bad();
            }
            state.abilities.illicit.insert(f.src.ship, *digest);
        }
        (Wait::Illicit { reveal: true }, AbilityInput::Reveal { xws, nonce }) => {
            let id = f.src.ship;
            if state.abilities.illicit.get(&id)
                != Some(&super::super::cards::secret_commit(xws, nonce))
            {
                return bad();
            }
            let Some(card) = super::illicit_options(state, id)
                .find(|u| u.card.xws == *xws)
                .cloned()
            else {
                return bad();
            };
            state.abilities.illicit.remove(&id);
            super::equipment::equip(state, id, card, fx);
        }
        (Wait::Illicit { reveal: true }, AbilityInput::Done) => {}
        (Wait::DevicePosition(kind), AbilityInput::DevicePosition(pose)) => {
            super::super::devices::equipment::position(state, fx, &f, kind, *pose)?;
        }
        (Wait::Targets, AbilityInput::Ships(list)) => {
            let Some(t) = f.targets.first() else {
                return bad();
            };
            check_ships(&env, t, list, t.count.0.max(1))?;
            let mut ctx = f.ctx.clone();
            if let Some(a) = spec(state, f.src)
                && a.targets.is_empty()
                && matches!(
                    a.when,
                    crate::ability::When::Event(
                        crate::ability::Ev::Detonated
                            | crate::ability::Ev::DamageSuffered
                            | crate::ability::Ev::ForceSpent,
                        _
                    )
                )
            {
                ctx = moments::open_for(state, f.src, a, list.first().copied())
                    .map_err(|_| deny(AbilityDeny::BadTarget))?;
            } else {
                ctx.targets.push(list.clone());
            }
            let rest = f.targets.get(1..).unwrap_or_default().to_vec();
            if rest.is_empty() {
                let env = Env {
                    st: state,
                    src: f.src,
                    owner: f.owner,
                    ctx: &ctx,
                };
                if !env.can_pay(&f.cost) {
                    return Err(deny(AbilityDeny::CannotPay));
                }
                super::super::devices::check_steps(state, f.src, &ctx, &f.steps)?;
            }
            let fr = &mut state.abilities.runs[i];
            fr.ctx = ctx;
            fr.targets = rest;
            fr.wait = None;
            return Ok(());
        }
        (Wait::Targets, AbilityInput::No | AbilityInput::Done) => {
            if f.mode != Mode::May {
                return bad();
            }
            abort(state, fx);
            return Ok(());
        }
        (Wait::Ships(set), AbilityInput::Ships(list)) => {
            check_ships(&env, &set, list, set.count.0)?;
            state.abilities.runs[i].ctx.targets.push(list.clone());
        }
        (Wait::Option(opts), AbilityInput::Option(k)) => {
            let Some(o) = opts.get(usize::from(*k)) else {
                return bad();
            };
            if !f.started && f.steps == [Step::FuseDevice] {
                let Some(a) = spec(state, f.src) else {
                    return bad();
                };
                let Some((ctx, _)) = fuse_choices(state, f.src, a)
                    .into_iter()
                    .find(|(_, option)| option == o)
                else {
                    return bad();
                };
                state.abilities.runs[i].ctx = ctx;
                state.abilities.runs[i].wait = None;
                return Ok(());
            }
            if o.steps.iter().any(|s| matches!(s, Step::DropEquipment(_))) {
                super::super::devices::check_steps(state, f.src, &f.ctx, &o.steps)?;
            }
            if !env.can_pay(&o.cost) {
                return Err(deny(AbilityDeny::CannotPay));
            }
            let step = f.current_step();
            if f.tractor_move() {
                flow = super::steps_move::tractor_move(state, fx, &f, *k)?;
            } else if let Some(Step::SelectStartingDamage) = step {
                let Some(kind) = super::steps_damage::ship_damage_options(state, f.owner)
                    .get(usize::from(*k))
                    .copied()
                else {
                    return bad();
                };
                let [.., parent, _] = state.abilities.runs.as_mut_slice() else {
                    return bad();
                };
                if !matches!(parent.wait,Some((_,Wait::StartingDamage{ship})) if ship==f.src.ship)
                    || o.label != kind.title()
                {
                    return bad();
                }
                parent.wait = None;
                parent.pc += 1;
                super::super::damage::deal_selected(state, f.src.ship, Some(kind), fx);
            } else if let Some(
                step @ (Step::DropEquipment(_)
                | Step::RelocateTeam
                | Step::RepeatDeviceDie
                | Step::PreventDetonation),
            ) = step
            {
                flow = super::super::devices::equipment::choose(state, fx, &f, step, *k)?;
            } else if let Some(Step::Reposition(kind)) = step {
                super::steps_move::reposition(state, fx, &f, *kind, *k)?;
            } else if let Some(
                s @ (Step::ChangeDial(..)
                | Step::ChangeSpeed(_)
                | Step::AdjacentSpeed(_)
                | Step::FasterBasic(_)
                | Step::Navigate(_)),
            ) = step
            {
                let Some((ship, m)) = super::steps_move::dial_choice(&env, s, *k) else {
                    return bad();
                };
                if matches!(s, Step::ChangeSpeed(_)) {
                    if state.abilities.timed.len() >= super::MAX_TIMED {
                        return bad();
                    }
                    state.abilities.timed.push(super::TimedRule {
                        src: f.src,
                        ship,
                        hook: crate::ability::Hook::ManeuverSpeed(m.speed),
                        value: 0,
                        until: crate::ability::Until::ManeuverExecuted,
                    });
                } else {
                    super::steps_move::set_dial(state, fx, ship, m);
                }
            } else if let Some(Step::ChooseDamage(who)) = step {
                let Some(ship) = env.ship(*who) else {
                    return bad();
                };
                let Some((index, c)) = state.ships[&ship]
                    .damage
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| !c.faceup && c.kind.is_some())
                    .nth(usize::from(*k))
                else {
                    return bad();
                };
                if c.kind.is_none_or(|kind| kind.title() != o.label) {
                    return bad();
                }
                let choice = Some((ship, crate::signal::CardSlot::Damage(index as u8)));
                if let [.., parent, _] = state.abilities.runs.as_mut_slice()
                    && matches!(parent.wait, Some((_,Wait::Expose{ship:target,roll:None,..})) if target==ship)
                {
                    parent.ctx.card = choice;
                    flow = Flow::Finish;
                } else {
                    state.abilities.runs[i].ctx.card = choice;
                }
            } else if let Some(Step::Condition(_, _, who)) = step {
                let Some(target) = env.ship(*who) else {
                    return bad();
                };
                super::steps_card::select_pilot_damage(state, fx, target, f.owner, *k)?;
            } else {
                flow = Flow::Push(Box::new(child(&f, o.cost.clone(), o.steps.clone())));
            }
        }
        (Wait::YesNo(steps), AbilityInput::Yes) => {
            if steps.iter().any(|s| matches!(s, Step::DropEquipment(_))) {
                super::super::devices::check_steps(state, f.src, &f.ctx, &steps)?;
            }
            flow = Flow::Push(Box::new(child(&f, Vec::new(), steps)))
        }
        (Wait::YesNo(_), AbilityInput::No | AbilityInput::Done) => {}
        // Krok P.13.2: rezygnacja z przyznanej akcji.
        (
            Wait::Action {
                ship,
                grant: super::Grant::Optional,
                ..
            },
            AbilityInput::Done | AbilityInput::No,
        ) => {
            if f.steps
                .contains(&Step::DropEquipment(crate::ability::DeviceOrder::Bomb))
                && spec(state, f.src).is_some_and(|a| {
                    a.when
                        == crate::ability::When::Window(crate::ability::Window::ReplaceAction(
                            crate::state::ActionKind::Slam,
                        ))
                })
                && super::super::activation::can_slam(state, ship)
            {
                return bad();
            }
            state.abilities.runs[i].ctx.attempted = false;
            state.abilities.runs[i].ctx.granted = None;
            state.abilities.runs[i].ctx.granted_target = None;
        }
        // Krok P.13.3: rezygnacja z przerzutu ("up to": 0 kości) albo z ataku dodatkowego
        // (przed deklaracją).
        (Wait::StartingDamage { ship }, AbilityInput::Done) => {
            super::super::damage::deal_facedown(state, ship, fx);
        }
        (Wait::DiceReview { .. }, AbilityInput::Done) => {
            if let Some((owner, next)) = after_device_review(state, &f, None) {
                flow = Flow::Wait(owner, next);
            }
        }
        (Wait::MoveReview { .. }, AbilityInput::Done) => {}
        (Wait::Dice { face, count }, AbilityInput::Dice(dice)) => {
            if !super::steps_dice::choose_dice(state, fx, &f, face, count, dice) {
                return bad();
            }
        }
        (
            Wait::Reroll {
                min: 0, roll: None, ..
            },
            AbilityInput::Done | AbilityInput::No,
        ) => {}
        (Wait::Attack { started: None, .. }, AbilityInput::Done | AbilityInput::No) => {
            flow = Flow::Finish
        }
        (Wait::PayCard { ship, cards, n }, AbilityInput::Card(c)) => {
            if !cards.contains(c) {
                return bad();
            }
            let Some((counter, _)) = state
                .ship(ship)
                .and_then(|s| super::eval::charge_slot(s, *c))
            else {
                return bad();
            };
            let have = state.ship(ship).map_or(0, |s| s.counter(counter));
            let Some(to) = have.checked_sub(u16::from(n)) else {
                return Err(deny(AbilityDeny::CannotPay));
            };
            steps_basic::set_counter_fx(state, ship, counter, to, fx);
        }
        // Krok P.13.5: wejście kodu per karta.
        (Wait::Special { id, ship, data }, inp) => {
            flow = crate::rules::cards::input(state, fx, i, id, ship, data, inp)?;
        }
        (Wait::GuessDial { ship }, AbilityInput::Option(k)) => {
            let Some(m) = state
                .ship(ship)
                .and_then(|s| s.card.as_ref())
                .and_then(|c| c.dial.get(usize::from(*k)))
            else {
                return bad();
            };
            state.abilities.runs[i].ctx.guess = Some(m.maneuver);
        }
        (Wait::Recommit { .. }, AbilityInput::Done | AbilityInput::No) => {}
        (Wait::Number(max), AbilityInput::Number(k)) => {
            if *k > max {
                return bad();
            }
            state.abilities.runs[i].ctx.chosen = Some(*k);
        }
        (
            Wait::Repair {
                ship,
                what,
                roll: None,
            },
            AbilityInput::Card(crate::signal::CardSlot::Damage(card)),
        ) => {
            if !super::repair_choices(state, ship, what).selectable(*card) {
                return bad();
            }
            super::steps_damage::repair_choice(state, fx, ship, *card, what);
        }
        (Wait::Card { ship, cards }, AbilityInput::Card(c)) => {
            if !cards.contains(c) {
                return bad();
            }
            if let Some(Step::LaunchBomb(speed)) =
                f.steps.get(usize::from(f.pc).saturating_sub(f.cost.len()))
            {
                super::super::devices::launch_bomb(state, fx, ship, *c, *speed)?;
            }
            state.abilities.runs[i].ctx.card = Some((ship, *c));
        }
        (
            Wait::Token {
                ship,
                sel,
                left,
                pay: true,
                to: None,
            },
            AbilityInput::SharedToken(holder, t),
        ) => {
            if !env.tokens_match(&sel, *t)
                || !super::shared_tokens(state, ship).contains(&(*holder, *t))
            {
                return bad();
            }
            steps_basic::pay_shared(state, fx, ship, *holder, *t);
            super::super::combat::note_spent(state, ship, *t, fx);
            state.abilities.runs[i].wait = None;
            let next = steps_basic::take_tokens(
                state,
                fx,
                i,
                ship,
                &sel,
                left.saturating_sub(1),
                true,
                None,
            );
            apply_flow(state, fx, i, next);
            return Ok(());
        }
        (
            Wait::Token {
                ship,
                sel,
                left,
                pay,
                to,
            },
            AbilityInput::Token(t),
        ) => {
            let ok = env.tokens_match(&sel, *t)
                && super::hooks::can_remove(state, ship, *t)
                && (!pay || super::hooks::can_spend(state, ship, *t))
                && state.ship(ship).is_some_and(|s| s.token_count(*t) > 0)
                && steps_basic::transferable(state, *t, to);
            if !ok {
                return bad();
            }
            steps_basic::take_one(state, fx, f.owner, ship, *t, pay, to);
            state.abilities.runs[i].wait = None;
            let next =
                steps_basic::take_tokens(state, fx, i, ship, &sel, left.saturating_sub(1), pay, to);
            apply_flow(state, fx, i, next);
            return Ok(());
        }
        _ => return bad(),
    }
    state.abilities.runs[i].wait = None;
    apply_flow(state, fx, i, flow);
    Ok(())
}

// --- Krok P.13.2: rzuty i akcje przebiegu ---------------------------------------------------

fn top_wait(state: &GameState) -> Option<&(PlayerId, Wait)> {
    state.abilities.runs.last().and_then(|f| f.wait.as_ref())
}

/// `RollCommit(RollSpec::Ability)` tylko gdy wierzchni przebieg czeka na ten rzut gracza.
pub(crate) fn roll_allowed(
    state: &GameState,
    actor: PlayerId,
    spec: &crate::state::RollSpec,
) -> Result<(), ActionError> {
    if let Some((who, Wait::DealFaceup { ship, n, roll })) = top_wait(state) {
        return if matches!(spec, crate::state::RollSpec::Index { n: count } if count == n)
            && *who == actor
            && roll.is_none()
            && super::super::damage::draw_count(state, *ship) == Some(*n)
        {
            Ok(())
        } else {
            Err(deny(AbilityDeny::NotNow))
        };
    }
    if let Some((who, Wait::Inspect { ship, n, roll })) = top_wait(state) {
        return if matches!(spec, crate::state::RollSpec::Index{n:count} if count==n)
            && *who == actor
            && roll.is_none()
            && super::super::damage::inspection(state, *ship) == Some(*n)
        {
            Ok(())
        } else {
            Err(deny(AbilityDeny::NotNow))
        };
    }
    if let crate::state::RollSpec::Index { n } = spec
        && let Some((who, Wait::Repair { ship, what, roll })) = top_wait(state)
    {
        let hidden = super::repair_choices(state, *ship, *what).facedown;
        if *who != actor || roll.is_some() || hidden.len() < 2 || *n as usize != hidden.len() {
            return Err(deny(AbilityDeny::NotNow));
        }
        if let Some(id) = super::super::damage_roll_pending(state) {
            return Err(ActionError::RollPending(id));
        }
        return Ok(());
    }
    // Recenzja P.13.2: gdy przebieg czeka na obrażenia statku, rzut obrażeń tego statku idzie
    // tylko do przebiegu (te same liczby, poza atakiem) albo jest obrażeniami bieżącego ataku;
    // inaczej odmowa (bez drugiej, ręcznej ścieżki).
    if let crate::state::RollSpec::Damage {
        ship: s,
        hits: h,
        crits: c,
    } = spec
    {
        return match top_wait(state) {
            Some((
                who,
                Wait::Damage {
                    ship,
                    hits,
                    crits,
                    roll,
                },
            )) if ship == s => {
                let in_attack = state.attack.as_ref().is_some_and(|a| a.defender == *s);
                let linked = *who == actor
                    && roll.is_none()
                    && state.attack.is_none()
                    && (hits, crits) == (h, c);
                if in_attack || linked {
                    Ok(())
                } else {
                    Err(deny(AbilityDeny::NotNow))
                }
            }
            _ => Ok(()),
        };
    }
    let crate::state::RollSpec::Ability { color, count } = spec else {
        return Ok(());
    };
    match top_wait(state) {
        Some((
            who,
            Wait::Roll {
                color: c,
                count: n,
                roll: None,
            },
        )) if *who == actor && c == color && n == count => Ok(()),
        _ => Err(deny(AbilityDeny::NotNow)),
    }
}

/// Po `RollCommit` (identyfikator nadany): rzut podpięty pod czekający przebieg. Obrażenia z
/// karty w trakcie ataku nie są przyjmowane (idą po ataku).
pub(crate) fn roll_committed(
    state: &mut GameState,
    actor: PlayerId,
    spec: &crate::state::RollSpec,
    id: crate::state::RollId,
) {
    use crate::state::RollSpec;
    let attack = state.attack.is_some();
    let Some(f) = state.abilities.runs.last_mut() else {
        return;
    };
    let Some((who, w)) = f.wait.as_mut() else {
        return;
    };
    if *who != actor {
        return;
    }
    match (w, spec) {
        (
            Wait::Inspect { roll: r @ None, .. }
            | Wait::Repair { roll: r @ None, .. }
            | Wait::DealFaceup { roll: r @ None, .. },
            RollSpec::Index { .. },
        ) => *r = Some(id),
        (
            Wait::Roll {
                color,
                count,
                roll: r @ None,
            },
            RollSpec::Ability { color: c, count: n },
        ) if color == c && count == n => *r = Some(id),
        (
            Wait::Damage {
                ship,
                hits,
                crits,
                roll: r @ None,
            },
            RollSpec::Damage {
                ship: s,
                hits: h,
                crits: c,
            },
        ) if !attack && ship == s && hits == h && crits == c => *r = Some(id),
        (
            Wait::Expose {
                ship,
                roll: r @ None,
                ..
            },
            RollSpec::ExposeDamage { ship: s },
        ) if ship == s => *r = Some(id),
        // Krok P.13.3: przerzut z karty (zgodność sprawdził `combat::validate`).
        (
            Wait::Reroll { roll: r @ None, .. },
            RollSpec::ModReroll {
                source: crate::state::ModSource::Card { .. },
                ..
            },
        ) => *r = Some(id),
        _ => {}
    }
}

/// Modyfikacja rzutu przez kontrolera urządzenia nie zabiera
/// właścicielowi trafionego statku jego własnego okna modyfikacji.
fn after_device_review(
    state: &GameState,
    frame: &Frame,
    rerolled: Option<u8>,
) -> Option<(PlayerId, Wait)> {
    let Some((_, Wait::DiceReview { ship, color, .. })) = frame.wait else {
        return None;
    };
    if frame.ctx.device_reviewer != Some(ship) || frame.src.ship == ship {
        return None;
    }
    let (owner, ship) = roller_review(state, frame.src.ship)?;
    Some((
        owner,
        Wait::DiceReview {
            ship,
            color,
            rerolled,
        },
    ))
}

fn roller_review(state: &GameState, id: ObjectId) -> Option<(PlayerId, ObjectId)> {
    let ship = state.ship(id)?;
    super::hooks::last(state, id, ship, |h| {
        (*h == crate::ability::Hook::ReviewAbilityRoll).then_some((ship.owner, id))
    })
    .map(|(r, _)| r)
}

/// Po ujawnieniu rzutu `id`: przebieg, który na niego czekał, idzie dalej. `true` = rzut
/// należał do przebiegu (wpis rzutu staje się nieaktualny dla `Undo`: znany wynik nie może dać
/// nowego rzutu; decyzja 2026-12-04, P-D14 pkt 9).
pub(crate) fn roll_revealed(
    state: &mut GameState,
    id: crate::state::RollId,
    event: &crate::action::Event,
    fx: &mut Effects,
) -> bool {
    let Some(i) = state.abilities.runs.len().checked_sub(1) else {
        return false;
    };
    let faces = match state.roll_results.get(&id).map(|r| &r.outcome) {
        Some(crate::state::RollOutcome::Dice { faces, .. }) => faces.clone(),
        _ => Vec::new(),
    };
    let parent = &state.abilities.runs[i];
    let step = usize::from(parent.pc)
        .checked_sub(parent.cost.len())
        .and_then(|j| parent.steps.get(j));
    let repeat = match step {
        Some(Step::RepeatAbilityRoll(filter)) => Some(*filter),
        _ => None,
    };
    let roller = match step {
        Some(Step::Roll { .. }) => Some(parent.src.ship),
        Some(Step::RollBy { who, .. }) => Env {
            st: state,
            src: parent.src,
            owner: parent.owner,
            ctx: &parent.ctx,
        }
        .ship(*who),
        _ => None,
    };
    let device_die = if step == Some(&Step::RepeatDeviceDie) {
        parent.ctx.chosen
    } else {
        None
    };
    let reviewer = parent.ctx.device_reviewer.and_then(|id| {
        state
            .ship(id)
            .filter(|s| !super::super::destroyed(s))
            .map(|s| (s.owner, id))
    });
    let review = roller.and_then(|id| roller_review(state, id));
    let after_device = device_die.and_then(|index| {
        let frame = state.abilities.runs.get(i.checked_sub(1)?)?;
        after_device_review(state, frame, Some(index))
    });
    let f = &mut state.abilities.runs[i];
    let Some((_, w)) = f.wait.as_mut() else {
        return false;
    };
    match w {
        Wait::Inspect { roll: Some(r), .. } if *r == id => {
            f.wait = None;
            f.pc += 1;
        }
        Wait::DealFaceup { roll: Some(r), .. } if *r == id => {
            // DealFacedown przesunął już licznik przed decyzją gracza.
            f.wait = None;
        }
        Wait::Repair {
            ship,
            what,
            roll: Some(r),
        } if *r == id => {
            let (ship, what) = (*ship, *what);
            f.wait = None;
            f.pc += 1;
            if let Some(crate::state::RollOutcome::Index { value, .. }) =
                state.roll_results.get(&id).map(|r| &r.outcome)
                && let Some(&card) = super::repair_choices(state, ship, what)
                    .facedown
                    .get(*value as usize)
            {
                super::steps_damage::repair(state, fx, ship, card);
            }
        }
        Wait::Roll {
            roll: Some(r),
            color,
            ..
        } if *r == id => {
            if let Some((owner, ship)) = reviewer
                .filter(|_| *color == crate::state::DieColor::Red)
                .or(review)
            {
                f.ctx.rolled = faces;
                f.wait = Some((
                    owner,
                    Wait::DiceReview {
                        ship,
                        color: *color,
                        rerolled: None,
                    },
                ));
            } else {
                f.wait = None;
                f.pc += 1;
                if let Some(index) = device_die
                    && let [.., parent, _] = state.abilities.runs.as_mut_slice()
                    && matches!(parent.wait, Some((_, Wait::DiceReview { .. })))
                    && let Some(slot) = parent.ctx.rolled.get_mut(usize::from(index))
                    && let Some(&face) = faces.first()
                {
                    *slot = face;
                    parent.wait = after_device;
                    if parent.wait.is_none() {
                        parent.pc += 1;
                    }
                } else if let Some(filter) = repeat
                    && let [.., parent, _] = state.abilities.runs.as_mut_slice()
                    && let Some((_, Wait::DiceReview { rerolled, .. })) = parent.wait
                {
                    // Przerzucane wyniki zastępują tylko odpowiednie pozycje.
                    // Pozostałe kości trafiają do efektu pierwotnej karty bez zmian.
                    for (dst, face) in parent
                        .ctx
                        .rolled
                        .iter_mut()
                        .enumerate()
                        .filter(|(index, f)| {
                            filter.is_none_or(|face| {
                                face == **f && rerolled.map(usize::from) != Some(*index)
                            })
                        })
                        .map(|(_, f)| f)
                        .zip(faces)
                    {
                        *dst = face;
                    }
                    parent.wait = None;
                    parent.pc += 1;
                } else {
                    state.abilities.runs[i].ctx.rolled = faces;
                }
            }
        }
        Wait::Reroll { roll: Some(r), .. } if *r == id => {
            // Taca zawiera cały zmieniony rzut. Dla efektu po przerzucie
            // liczą się wyłącznie wyniki faktycznie przerzuconych kości.
            if let crate::action::Event::DiceRerolled { faces, .. } = event {
                f.ctx.rolled.clone_from(faces);
            }
            f.wait = None;
            f.pc += 1;
        }
        Wait::Damage { roll: Some(r), .. } if *r == id => {
            f.wait = None;
            f.pc += 1;
        }
        Wait::Expose {
            ship,
            left,
            roll: r @ Some(_),
        } if *r == Some(id) => {
            let ship = *ship;
            *left = left.saturating_sub(1);
            *r = None;
            let more = *left > 0
                && state
                    .ships
                    .get(&ship)
                    .is_some_and(|s| s.damage.iter().any(|c| !c.faceup));
            if !more {
                let f = &mut state.abilities.runs[i];
                f.wait = None;
                f.pc += 1;
            }
        }
        _ => return false,
    }
    drive(state, fx);
    true
}

/// Uprawnienie do akcji `kind` statku `ship` z czekającego przebiegu: (kolor, `even_stressed`).
/// Ruchy bez odpowiednika na pasku pasują tylko do uprawnienia na dowolną akcję.
pub fn grant_for(
    state: &GameState,
    ship: ObjectId,
    kind: Option<crate::squad::BarKind>,
) -> Option<(Option<crate::squad::Difficulty>, bool)> {
    match top_wait(state) {
        Some((
            _,
            Wait::Action {
                ship: s,
                kinds,
                color,
                even_stressed,
                ..
            },
        )) if *s == ship
            && kinds
                .as_ref()
                .is_none_or(|allowed| kind.is_some_and(|k| allowed.contains(&k))) =>
        {
            Some((*color, *even_stressed))
        }
        _ => None,
    }
}

/// Ograniczenie pozostaje w mocy także przy akcji zastępowanej kliknięciem karty.
pub(crate) fn granted_lock_target(state: &GameState, ship: ObjectId, target: ObjectId) -> bool {
    state.abilities.runs.iter().all(|f| {
        if !matches!(f.wait,Some((_,Wait::Action{ship:id,..})) if ship==id) {
            return true;
        }
        let Some(Step::GrantAction {
            filter: crate::ability::ActionFilter::LockObject(chosen),
            ..
        }) = usize::from(f.pc)
            .checked_sub(f.cost.len())
            .and_then(|i| f.steps.get(i))
        else {
            return true;
        };
        let env = Env {
            st: state,
            src: f.src,
            owner: f.owner,
            ctx: &f.ctx,
        };
        env.object(*chosen) == Some(target)
    })
}

/// Karta zmieniająca sposób wykonania akcji. Przebieg nie przyznaje
/// dodatkowego kroku, tylko zawęża wcześniej dostępny wybór.
pub(crate) fn replacement(state: &GameState) -> Option<AbilityRef> {
    let frame = state.abilities.runs.last()?;
    if !matches!(frame.wait, Some((_, Wait::Action { .. }))) {
        return None;
    }
    if !frame.root {
        return None;
    }
    let spec = super::spec(state, frame.src)?;
    matches!(
        spec.when,
        crate::ability::When::Window(crate::ability::Window::ReplaceAction(_))
    )
    .then_some(frame.src)
}

pub(crate) fn replaces_regular(state: &GameState) -> bool {
    replacement(state).is_some()
        && !matches!(state.abilities.runs.as_slice(),
        [.., parent, _] if matches!(parent.wait, Some((_, Wait::Action { .. }))))
}

/// Akcja wykonana z uprawnienia (`PerformAction` albo ruch z akcji): przebieg idzie dalej.
pub(crate) fn action_done(
    state: &mut GameState,
    ship: ObjectId,
    kind: crate::squad::BarKind,
    fx: &mut Effects,
) {
    if grant_for(state, ship, Some(kind)).is_none() {
        return;
    }
    let granted = fx.events.iter().find_map(|e| match e {
        crate::action::Event::ActionPerformed {
            ship: id, action, ..
        } if *id == ship => Some((
            action.kind(),
            super::super::actions::has_action(state, ship, action.kind()),
        )),
        _ => None,
    });
    let target = fx.events.iter().find_map(|e| match e {
        crate::action::Event::ActionPerformed {
            ship: id, action, ..
        } if *id == ship => action.target(),
        _ => None,
    });
    // Kolejka może zawierać kilka reakcji na tę samą koordynację
    // (np. Sai i Ciena Ree). Przekazujemy wynik wyłącznie temu zdarzeniu.
    if let Some(moment) = state
        .abilities
        .moments
        .iter()
        .rev()
        .find(|m| m.other == Some(ship) && super::steps_action::coordinate_handled(state, m))
    {
        let (id, source) = (moment.id, moment.subject);
        for i in 0..state.abilities.queue.len() {
            let q = &state.abilities.queue[i];
            if q.ctx.moment == Some(id)
                && q.src.ship == source
                && super::spec(state, q.src)
                    .is_some_and(|a| super::steps_action::resolves_coordinate(&a.steps))
            {
                state.abilities.queue[i].ctx.granted = granted;
                state.abilities.queue[i].ctx.granted_target = target;
            }
        }
    }
    if replacement(state).is_some()
        && let [.., parent, _] = state.abilities.runs.as_mut_slice()
        && matches!(parent.wait, Some((_, Wait::Action { ship: target, .. })) if target == ship)
    {
        parent.ctx.granted = granted;
        parent.ctx.granted_target = target;
        parent.ctx.group_action.get_or_insert((ship, kind));
        parent.ctx.attempted = true;
        parent.wait = None;
        parent.pc += 1;
    }
    let i = state.abilities.runs.len().saturating_sub(1);
    if let Some(f) = state.abilities.runs.last_mut() {
        f.ctx.granted = granted;
        f.ctx.granted_target = target;
        f.ctx.group_action.get_or_insert((ship, kind));
        f.ctx.attempted = true;
        // XWA FAQ s. 39: najpierw cała akcja obrotu, potem ruch za
        // traktor, dopiero dalej inne zdolności z kolejki.
        if let Some((
            owner,
            Wait::Action {
                grant: super::Grant::Pinpoint { move_after: true },
                ..
            },
        )) = f.wait
        {
            set_wait(
                state,
                fx,
                i,
                owner,
                Wait::Option(super::steps_move::tractor_choices()),
            );
            return;
        }
        f.wait = None;
        f.pc += 1;
    }
    drive(state, fx);
}

// --- Krok P.13.3: przerzut z karty i atak dodatkowy ---------------------------------------

/// Przerzut z karty, na który czeka wierzchni przebieg gracza `actor`: zdolność, najwięcej kości
/// i wyniki, które wolno przerzucić (puste = dowolne).
pub(crate) fn reroll_wait(
    state: &GameState,
    actor: PlayerId,
) -> Option<(AbilityRef, u8, u8, Vec<crate::state::DieFace>)> {
    let f = state.abilities.runs.last()?;
    match f.wait.as_ref()? {
        (
            who,
            Wait::Reroll {
                min,
                max,
                faces,
                roll: None,
            },
        ) if *who == actor => Some((f.src, *min, *max, faces.clone())),
        _ => None,
    }
}

/// Statek karty przerzutu w toku albo czekającego (strona modyfikacji, `Attack::modified`).
pub(crate) fn reroll_source(state: &GameState) -> Option<ObjectId> {
    let f = state.abilities.runs.last()?;
    matches!(f.wait, Some((_, Wait::Reroll { .. }))).then_some(f.src.ship)
}

/// Przebieg, który wstrzymuje kroki ataku: wierzch czeka na gracza na coś innego niż atak
/// dodatkowy (statek karty do błędu `RuleError::Pending`).
pub fn blocks_attack(state: &GameState) -> Option<ObjectId> {
    let f = state.abilities.runs.last()?;
    match &f.wait {
        Some((_, Wait::Attack { .. })) | None => None,
        Some(_) => Some(f.src.ship),
    }
}

/// Uprawnienie do ataku dodatkowego statku `ship` z czekającego przebiegu (jeszcze nie użyte):
/// zdolność i ograniczenia `Wait::Attack`.
pub fn attack_grant(state: &GameState, ship: ObjectId) -> Option<(AbilityRef, &Wait)> {
    let f = state.abilities.runs.last()?;
    match &f.wait {
        Some((
            _,
            w @ Wait::Attack {
                ship: s,
                started: None,
                ..
            },
        )) if *s == ship => Some((f.src, w)),
        _ => None,
    }
}

/// Atak dodatkowy zadeklarowany z uprawnienia (`Engage` z numerem wpisu `seq`): przebieg czeka
/// na koniec ataku; bez otwartego ataku (statek bez karty) idzie dalej od razu.
pub(crate) fn bonus_engaged(state: &mut GameState, ship: ObjectId, seq: u64, fx: &mut Effects) {
    let opened = state.attack.as_ref().is_some_and(|a| a.seq == seq);
    let Some(f) = state.abilities.runs.last_mut() else {
        return;
    };
    let Some((
        _,
        Wait::Attack {
            ship: s, started, ..
        },
    )) = f.wait.as_mut()
    else {
        return;
    };
    if *s != ship || started.is_some() {
        return;
    }
    if opened {
        *started = Some(seq);
    } else {
        f.wait = None;
        f.pc += 1;
        drive(state, fx);
    }
}

/// Atak dodatkowy przebiegu zakończony (albo atak zniknął): przebieg idzie dalej.
pub(crate) fn bonus_finished(state: &mut GameState) -> bool {
    let attack = state.attack.as_ref().map(|a| a.seq);
    let Some(f) = state.abilities.runs.last_mut() else {
        return false;
    };
    match f.wait {
        Some((
            _,
            Wait::Attack {
                started: Some(seq), ..
            },
        )) if attack != Some(seq) => {
            f.wait = None;
            f.pc += 1;
            true
        }
        _ => false,
    }
}

/// W trakcie przyznanej akcji dopuszczamy wyłącznie nagłówek „Action:”
/// właściwego statku. Filtr akcji i jej koszt sprawdza card_action_check.
/// Obowiązki w kolejce poczekają do zakończenia bieżącego przebiegu.
pub(crate) fn click_blocked(
    state: &GameState,
    ship: ObjectId,
    when: &crate::ability::When,
) -> bool {
    let rt = &state.abilities;
    if rt.runs.len() >= MAX_RUNS {
        return true;
    }
    match rt.runs.last().map(|f| &f.wait) {
        Some(Some((_, Wait::Action { ship: target, .. }))) => {
            ship != *target
                || !(matches!(when, crate::ability::When::Action(_))
                    || (matches!(
                        when,
                        crate::ability::When::Window(crate::ability::Window::ReplaceAction(_))
                    ) && replacement(state).is_none()))
        }
        Some(Some((
            _,
            Wait::Expose {
                ship: target,
                roll: None,
                ..
            },
        ))) => {
            ship != *target
                || !matches!(
                    when,
                    crate::ability::When::Window(crate::ability::Window::SelectExposure)
                )
                || rt.runs.last().is_some_and(|f| f.ctx.card.is_some())
        }
        Some(Some((
            _,
            Wait::MoveReview {
                ship: target,
                obstacle,
            },
        ))) => {
            use crate::ability::{When, Window};
            ship != *target
                || *when
                    != When::Window(if obstacle.is_some() {
                        Window::ObstacleReview
                    } else {
                        Window::BeforeDifficulty
                    })
        }
        Some(Some((_, Wait::StartingDamage { ship: target }))) => {
            ship != *target
                || !matches!(
                    when,
                    crate::ability::When::Window(crate::ability::Window::StartingDamage)
                )
        }
        Some(Some((_, Wait::DiceReview { ship: target, .. }))) => {
            ship != *target
                || !matches!(
                    when,
                    crate::ability::When::Window(crate::ability::Window::AfterAbilityRoll)
                )
        }
        None | Some(Some((_, Wait::Attack { .. }))) => !rt.queue.is_empty(),
        _ => true,
    }
}

/// Klik może rozpocząć akcję od razu albo dopiero po wskazaniu celów.
/// Obydwa przypadki zachowują zwykły krok akcji po manewrze.
pub(crate) fn granted_card_action(state: &GameState, action: &crate::Action) -> bool {
    let runs = state.abilities.runs.as_slice();
    match (action, runs) {
        (crate::Action::UseCardAbility { ship, .. }, [.., parent]) => {
            matches!(parent.wait, Some((_, Wait::Action { ship: target, .. })) if target == *ship)
        }
        (crate::Action::AbilityInput { .. }, [.., parent, child]) => {
            matches!(parent.wait, Some((_, Wait::Action { ship, .. })) if ship == child.src.ship)
                && matches!(child.wait, Some((_, Wait::Targets)))
        }
        _ => false,
    }
}
