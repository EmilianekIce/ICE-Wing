//! Skutki przeszkód po ruchu. Odpowiednik ObstaclesHitRule.cs, ObstacleLandedRule.cs
//! i StunnedPilot.cs z FlyCasual (Sandrem, c5ed93ae, MIT, NOTICE). Pierwszeństwo
//! RR OBSTACLES oraz tekstów XWA, szczególnie przy szczątkach i chmurze gazu.

use super::ability::{AbilityRef, MAX_QUEUE, Queued, Wait};
use super::{RuleError, obstacle};
use crate::ability::{Hook, LockOp, Num, ShipRef, Step, TokenType};
use crate::geometry::obstacle::ObstacleKind;
use crate::geometry::{Blocker, Move, MoveResult, ObjectId, resolve_move_with, ship_shape};
use crate::signal::CardSlot;
use crate::state::{DamageKind, DieColor, DieFace, PendingKind, RollReason, RollSpec};
use crate::{Action, ActionError, Event, GameState, PlayerId};

/// Wyjątek dotyczy konkretnego obiektu. Pozostałe przeszkody tego samego
/// rodzaju nadal mogą przesłaniać strzał, zatrzymać ruch lub zerwać namierzenie.
pub(super) fn ignored(
    state: &GameState,
    id: ObjectId,
    object: ObjectId,
    moving: bool,
    attacking: bool,
) -> bool {
    ignored_at(state, id, object, moving, attacking, None)
}

fn ignored_at(
    state: &GameState,
    id: ObjectId,
    object: ObjectId,
    moving: bool,
    attacking: bool,
    landed: Option<bool>,
) -> bool {
    let Some(ship) = state.ship(id) else {
        return false;
    };
    super::ability::hooks::last(state, id, ship, |h| match h {
        Hook::IgnoreObstacles => Some(()),
        // Electro-Chaff Cloud jest urządzeniem i przeszkodą. Sam Blaze,
        // luźny ładunek i części zapasowe są wyłącznie przeszkodami.
        Hook::IgnoreFriendlyDevices
            if state
                .devices
                .token(object)
                .is_some_and(|d| d.owner == ship.owner && d.kind.is_device()) =>
        {
            Some(())
        }
        Hook::IgnoreObstacle(o) if *o == object => Some(()),
        Hook::IgnoreAtZero if obstacle::at_zero_of(state, ship.pose, ship.size, object) => Some(()),
        Hook::IgnoreOverlapping
            if obstacle::shapes(state)
                .any(|(o, s)| o == object && s.overlaps(&ship_shape(ship.pose, ship.size))) =>
        {
            Some(())
        }
        Hook::IgnoreLockedObstacles
            if (moving || attacking)
                && ship.token_count(crate::state::Token::Lock { target: object }) > 0 =>
        {
            Some(())
        }
        Hook::IgnoreObstaclesMoving(k)
            if moving && k.is_none_or(|k| k == obstacle::kind(state, object)) =>
        {
            Some(())
        }
        // RR Move Through i Overlap. W trakcie obliczania ruchu znamy
        // końcowe nałożenie z geometrii, po ruchu mierzymy z pozycji statku.
        Hook::IgnorePassedObstacles if moving => {
            let overlaps = landed.unwrap_or_else(|| {
                obstacle::shapes(state)
                    .any(|(o, s)| o == object && s.overlaps(&ship_shape(ship.pose, ship.size)))
            });
            (!overlaps).then_some(())
        }
        _ => None,
    })
    .is_some()
}

pub(super) fn can_land(st: &GameState, id: ObjectId, object: ObjectId) -> bool {
    let Some(ship) = st.ship(id) else {
        return false;
    };
    matches!(
        obstacle::kind(st, object),
        ObstacleKind::Asteroid | ObstacleKind::Debris
    ) && obstacle::shapes(st)
        .any(|(o, s)| o == object && s.overlaps(&ship_shape(ship.pose, ship.size)))
        && st
            .ships
            .iter()
            .filter(|(other, s)| {
                **other != id
                    && super::ability::hooks::friendly(st, id, **other)
                    && obstacle::at_zero_of(st, s.pose, s.size, object)
            })
            .take(2)
            .count()
            <= 1
}

/// Wspólna geometria reducera i wyrównania beczki, z wyjątkami z kart.
pub fn resolve_ship_move(
    state: &GameState,
    id: ObjectId,
    m: impl Into<Move>,
) -> Result<MoveResult, ActionError> {
    let ship = state.ship(id).ok_or(ActionError::UnknownObject(id))?;
    let blockers: Vec<_> = state
        .ships
        .iter()
        .filter(|(other, _)| **other != id)
        .map(|(other, s)| Blocker::ship(*other, s.pose, s.size))
        .chain(super::obstacles(state))
        .collect();
    let m = m.into();
    // Promień nie jest akcją. Nie daje częściowego dopalacza ani
    // możliwości przejścia przez przeszkodę dzięki karcie statku.
    if state
        .abilities
        .runs
        .last()
        .is_some_and(|f| f.src.ship == id && f.tractor_move())
    {
        return Ok(crate::geometry::resolve_move(
            ship.pose, m, ship.size, &blockers,
        )?);
    }
    let result = resolve_move_with(ship.pose, m, ship.size, &blockers, |a, object, landed| {
        ignored_at(state, id, object, true, false, Some(landed))
            || (crate::squad::BarKind::from_move(a).is_some()
                && super::ability::hooks::last(state, id, ship, |h| {
                    matches!(h, Hook::RepositionAcrossObstacles).then_some(())
                })
                .is_some())
    })?;
    if let Move::Action(crate::geometry::ActionMove::Boost {
        bearing,
        speed,
        direction,
    }) = m
        && !result.bumped.is_empty()
        && result.kind == crate::geometry::MoveKind::Blocked
        && super::ability::hooks::last(state, id, ship, |h| {
            (*h == Hook::PartialBoost).then_some(())
        })
        .is_some()
    {
        let template = crate::geometry::Maneuver {
            bearing,
            speed,
            direction,
            extra: crate::geometry::ManeuverExtra::None,
        };
        return Ok(crate::geometry::resolve_move(
            ship.pose, template, ship.size, &blockers,
        )?);
    }
    Ok(result)
}

pub(super) fn skips_action(state: &GameState, id: ObjectId, events: &[Event]) -> bool {
    let Some(ship) = state.ship(id) else {
        return false;
    };
    if events.iter().any(|ev| {
        matches!(ev, Event::Moved { touched, .. }
        if touched.iter().any(|&t| obstacle::kind(state,t)==ObstacleKind::Blaze && !ignored(state,id,t,true,false)))
    })
    {
        return true;
    }
    let base = ship_shape(ship.pose, ship.size);
    obstacle::shapes(state).any(|(t, s)| s.overlaps(&base) && !ignored(state, id, t, true, false))
}

/// Jeden przebieg na przeszkodę. Kość i obrażenia używają tych samych rzutów,
/// zapisów i blokad cofania co obowiązkowe programy kart.
fn steps(kind: ObstacleKind) -> Vec<Step> {
    use DieFace::{Crit, Hit};
    use Num::{N, Rolled};
    use ShipRef::This;
    let roll = Step::Roll {
        color: DieColor::Red,
        count: N(1),
    };
    let damage = |hits, crits| Step::Damage {
        who: This,
        hits,
        crits,
    };
    match kind {
        ObstacleKind::Blaze => vec![
            roll,
            damage(
                Num::Add(Box::new(Rolled(Hit)), Box::new(Rolled(Crit))),
                N(0),
            ),
            Step::Gain(This, TokenType::Stress, Rolled(DieFace::Focus)),
        ],
        ObstacleKind::ElectroChaff | ObstacleKind::LooseCargo | ObstacleKind::SpareParts => {
            let mut effects = if kind == ObstacleKind::ElectroChaff {
                vec![
                    Step::Lock(LockOp::BreakAll { who: This }),
                    Step::Gain(This, TokenType::Jam, N(1)),
                ]
            } else {
                vec![Step::Gain(This, TokenType::Strain, N(1))]
            };
            effects.extend([
                roll,
                Step::Gain(
                    This,
                    TokenType::Stress,
                    Num::Add(Box::new(Rolled(Hit)), Box::new(Rolled(Crit))),
                ),
            ]);
            effects
        }
        ObstacleKind::Asteroid => vec![
            damage(N(1), N(0)),
            roll,
            damage(
                Num::Add(Box::new(Rolled(Hit)), Box::new(Rolled(Crit))),
                N(0),
            ),
        ],
        ObstacleKind::Debris => vec![
            Step::Gain(This, TokenType::Stress, N(1)),
            roll,
            damage(Rolled(Hit), Rolled(Crit)),
        ],
        ObstacleKind::Gas => vec![
            // Zerwij własne namierzenia i wszystkie namierzenia na ten statek.
            Step::Lock(LockOp::BreakAll { who: This }),
            Step::Gain(This, TokenType::Strain, N(1)),
            roll,
            Step::Gain(This, TokenType::Ion, Rolled(Hit)),
            Step::If(
                crate::ability::Cond::Rolled(Crit, crate::ability::Cmp::Eq, 1),
                vec![Step::Gain(This, TokenType::Ion, N(3))],
                vec![],
            ),
        ],
    }
}

/// Kolejność z geometrii (od najbliższej pozycji startowej). Obowiązki z kart
/// po manewrze zostaną dodane przez moments::after za skutkami przeszkód.
pub(crate) fn enqueue(
    state: &mut GameState,
    ship: ObjectId,
    owner: PlayerId,
    events: &mut Vec<Event>,
) {
    let touched = events
        .iter()
        .find_map(|e| match e {
            Event::Moved { touched, .. } => Some(touched.as_slice()),
            _ => None,
        })
        .unwrap_or_default();
    let mut overflow = Vec::new();
    for &id in touched {
        let kind = obstacle::kind(state, id);
        if ignored(state, ship, id, true, false) {
            continue;
        }
        let maneuver = events.iter().find_map(|e| match e {
            Event::Moved {
                maneuver: Some(run),
                kind,
                ..
            } => Some(super::ability::MomentManeuver {
                maneuver: run.maneuver,
                difficulty: run.difficulty,
                full: *kind == crate::geometry::MoveKind::Full,
            }),
            _ => None,
        });
        let ctx = super::ability::RunCtx {
            obstacle: Some(id),
            maneuver,
            ..Default::default()
        };
        enqueue_one(state, ship, owner, kind, ctx, &mut overflow);
    }
    events.extend(overflow);
}

/// Przeszkoda wystawiona pod statkiem wywołuje skutki od razu, bez fikcyjnego ruchu.
pub(super) fn placed(
    state: &mut GameState,
    token: super::devices::Device,
    events: &mut Vec<Event>,
) {
    let Some(kind) = token.kind.obstacle() else {
        return;
    };
    let shape = crate::geometry::device::shape(token.kind, token.pose);
    let mut ships: Vec<_> = state
        .ships
        .iter()
        .filter(|(_, s)| !super::destroyed(s) && shape.overlaps(&ship_shape(s.pose, s.size)))
        .map(|(&id, s)| (id, s.owner))
        .collect();
    ships.sort_by_key(|&(id, owner)| (Some(owner) != state.first_player, id));
    for (id, owner) in ships {
        if !ignored(state, id, token.id, false, false) {
            enqueue_one(state, id, owner, kind, Default::default(), events);
        }
    }
}

fn enqueue_one(
    state: &mut GameState,
    ship: ObjectId,
    owner: PlayerId,
    kind: ObstacleKind,
    ctx: super::ability::RunCtx,
    overflow: &mut Vec<Event>,
) {
    let card = CardSlot::Obstacle(kind);
    if state.abilities.queue.len() >= MAX_QUEUE {
        overflow.push(Event::AbilityOverflow {
            ship,
            card,
            ability: 0,
        });
        return;
    }
    let mut effects = steps(kind);
    if ctx.obstacle.is_some()
        && super::ability::movement_window(state, ship, crate::ability::Window::ObstacleReview)
            .is_some()
    {
        effects.insert(0, Step::ReviewMotion);
    }
    state.abilities.queue.push(Queued {
        src: AbilityRef {
            ship,
            card,
            ability: 0,
        },
        owner,
        ctx,
        steps: Some(effects),
    });
}

/// Zatrzymaj automatyczne rozpatrywanie przeszkody do decyzji właściciela.
/// Domyślna kolejność zachowuje zgodność ze starszymi zapisami.
pub(super) fn deferred(st: &GameState, q: &Queued) -> bool {
    matches!(q.src.card, CardSlot::Obstacle(_) | CardSlot::Device(_))
        && st.pending.iter().any(|p| {
            matches!(
                p.kind,
                PendingKind::Roll {
                    reason: RollReason::FriendlyOverlap
                }
            )
        })
}

/// Alternatywa dla rzutu za kolizję. Nie wyprzedzaj trwającej zdolności
/// ani zdarzenia innego statku. Wiele przeszkód zachowuje kolejność na trasie.
pub fn obstacle_choice(st: &GameState) -> Option<(ObjectId, CardSlot)> {
    let q = st.abilities.queue.first()?;
    (st.abilities.runs.is_empty()
        && st.rolls.is_empty()
        && matches!(q.src.card, CardSlot::Obstacle(_))
        && q.ctx.obstacle.is_some()
        && super::activation::owes_roll(st, q.src.ship, q.owner))
    .then_some((q.src.ship, q.src.card))
}

fn source(st: &GameState, src: AbilityRef) -> bool {
    match src.card {
        CardSlot::Obstacle(_) | CardSlot::Device(_) => true,
        CardSlot::Damage(i) => st
            .ship(src.ship)
            .and_then(|s| s.damage.get(usize::from(i)))
            .is_some_and(|c| c.kind == Some(DamageKind::StunnedPilot)),
        _ => false,
    }
}

/// Ujawnienie rzutu obrażeń może wyzerować kadłub tuż przed wznowieniem
/// przebiegu, jeszcze przed zdjęciem statku w reducerze.
pub(super) fn lost(st: &GameState, src: AbilityRef) -> bool {
    source(st, src)
        && st.devices.remote(src.ship).is_none()
        && st.ship(src.ship).is_none_or(super::destroyed)
}

/// Nie można wyprzedzić obowiązkowego rzutu kolejnym manewrem lub akcją.
/// Zrzut zasobnika i utrata wiedzy po obrażeniach mają własne blokady.
pub(super) fn validate(st: &GameState, a: &Action) -> Result<(), RuleError> {
    if let Action::ResolveObstacle { ship } = *a {
        return match obstacle_choice(st) {
            Some((id, _)) if id == ship => Ok(()),
            _ => Err(RuleError::Pending { ship }),
        };
    }
    if matches!(
        a,
        Action::Chat { .. }
            | Action::Undo
            | Action::RollContribute { .. }
            | Action::RollReveal { .. }
            | Action::DropCache { .. }
            | Action::ForgetKnowledge { .. }
    ) {
        return Ok(());
    }
    if let Some(f) = st.abilities.runs.last().filter(|f| source(st, f.src)) {
        match (&f.wait, a) {
            (
                Some((_, Wait::Roll { .. })),
                Action::RollCommit {
                    spec: RollSpec::Ability { .. },
                    ..
                },
            ) => {}
            (
                Some((_, Wait::Damage { ship, .. })),
                Action::RollCommit {
                    spec: RollSpec::Damage { ship: target, .. },
                    ..
                },
            ) if ship == target => {}
            (
                Some((_, Wait::DiceReview { .. })),
                Action::AbilityInput { .. } | Action::UseCardAbility { .. },
            ) => {}
            (
                Some((_, Wait::MoveReview { .. })),
                Action::AbilityInput { .. } | Action::UseCardAbility { .. },
            ) => {}
            (Some((_, Wait::Option(_))), Action::AbilityInput { .. })
                if matches!(f.src.card, CardSlot::Device(_)) => {}
            (
                Some((_, Wait::Expose { ship, .. })),
                Action::RollCommit {
                    spec: RollSpec::ExposeDamage { ship: target },
                    ..
                },
            ) if ship == target => {}
            _ => return Err(RuleError::Pending { ship: f.src.ship }),
        }
    } else if st.abilities.runs.is_empty()
        && let Some(q) = st.abilities.queue.first().filter(|q| deferred(st, q))
        && !matches!(
            a,
            Action::RollCommit {
                spec: RollSpec::FriendlyOverlap { .. },
                ..
            }
        )
    {
        return Err(RuleError::Pending { ship: q.src.ship });
    }
    Ok(())
}
