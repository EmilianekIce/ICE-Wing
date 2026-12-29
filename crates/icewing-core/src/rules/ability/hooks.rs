//! Reguły bierne i czasowe (P.13.4). Odpowiednik modyfikatorów reguł FlyCasual
//! (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem,
//! `NOTICE`). Własna implementacja według P-D14 i tekstów kart.

use super::{AbilityRef, RunCtx, eval::Env, iter_slots, program};
use crate::ability::{Hook, Subject, TokenType};
use crate::geometry::ObjectId;
use crate::state::{GameState, Ship, Token};

/// Stres można normalnie zdjąć, chyba że zabrania tego aktywna reguła.
pub(crate) fn can_remove(st: &GameState, id: ObjectId, token: Token) -> bool {
    token != Token::Stress
        || st.ship(id).is_none_or(|s| {
            last(st, id, s, |hook| (*hook == Hook::KeepStress).then_some(())).is_none()
        })
}

/// Wspólna kontrola zwykłych modyfikacji i kosztów kart. Dotyczy wydawania,
/// więc nie zmienia widocznej liczby żetonów ani efektów ich posiadania.
pub(crate) fn can_spend(st: &GameState, id: ObjectId, token: Token) -> bool {
    let Some(ship) = st.ship(id) else {
        return false;
    };
    if !can_remove(st, id, token) {
        return false;
    }
    use super::super::tokens::{TokenColor, color};
    last(st, id, ship, |h| {
        match h {
            Hook::NoGreenSpend => color(token) == TokenColor::Green,
            Hook::NoAttackTokenMods => {
                st.attack.as_ref().is_some_and(|a| a.attacker == id)
                    && super::super::combat::modification_side(st).is_some()
            }
            Hook::NoGreenDefenseMods => {
                color(token) == TokenColor::Green
                    && super::super::combat::modification_side(st) == Some(1)
            }
            Hook::NoSpend(TokenType::Lock) => matches!(token, Token::Lock { .. }),
            Hook::NoSpend(kind) => super::eval::token_of(*kind) == Some(token),
            _ => false,
        }
        .then_some(())
    })
    .is_none()
}

/// Źródła opcjonalnego kosztu. Udostępnienie nie nadaje żetonu ani
/// nie spełnia warunków jego posiadania (np. wymogu broni).
pub(crate) fn shared_sources(st: &GameState, id: ObjectId) -> Vec<SharedSource> {
    let Some(a) = st.attack.as_ref() else {
        return Vec::new();
    };
    if id != a.attacker && id != a.defender {
        return Vec::new();
    }
    let Some(s) = st.ship(id) else {
        return Vec::new();
    };
    st.ships
        .iter()
        .filter_map(|(&holder, source)| {
            if id == holder || !friendly(st, id, holder) {
                return None;
            }
            let (strain, max) = last(st, holder, source, |h| match h {
                Hook::ShareFocus => Some(false),
                Hook::ShareDefenseTokens
                    if id == a.defender && source.token_count(Token::Strain) == 0 =>
                {
                    Some(true)
                }
                _ => None,
            })?;
            let range =
                super::super::measure((s.pose, s.size), (source.pose, source.size), &[], &[])
                    .base_range?;
            if i32::from(range) > max {
                return None;
            }
            let count = |t| {
                let n = source.token_count(t);
                if n > 0 && can_spend(st, id, t) && can_spend(st, holder, t) {
                    n
                } else {
                    0
                }
            };
            let focus = count(Token::Focus);
            let evade = if strain { count(Token::Evade) } else { 0 };
            (focus > 0 || evade > 0).then_some(SharedSource {
                holder,
                strain,
                focus,
                evade,
            })
        })
        .collect()
}

pub(crate) struct SharedSource {
    pub holder: ObjectId,
    pub strain: bool,
    focus: u16,
    evade: u16,
}

impl SharedSource {
    pub fn choices(&self) -> impl Iterator<Item = Token> + use<> {
        [(Token::Focus, self.focus), (Token::Evade, self.evade)]
            .into_iter()
            .filter_map(|(t, n)| (n > 0).then_some(t))
    }

    /// Po pierwszej płatności Born for This przestaje działać.
    pub fn count_matching(&self, matches: impl Fn(Token) -> bool) -> i32 {
        if self.strain {
            i32::from(self.choices().any(matches))
        } else if matches(Token::Focus) {
            i32::from(self.focus)
        } else {
            0
        }
    }
}

/// Lista do jawnego wyboru płatności już uruchomionej zdolności.
pub fn shared_tokens(st: &GameState, id: ObjectId) -> Vec<(ObjectId, Token)> {
    shared_sources(st, id)
        .into_iter()
        .flat_map(|source| source.choices().map(move |t| (source.holder, t)))
        .collect()
}

/// Broken Trust zmienia kwalifikację w obie strony. Przy sprawdzaniu
/// relacji nie uruchamiamy wizytatora ogólnego, bo ten sam bada relacje.
pub(crate) fn broken_trust(st: &GameState, ship: &Ship) -> bool {
    ship.conditions.iter().any(|c| {
        program(st, ship, crate::signal::CardSlot::Condition(c.id)).is_some_and(|p| {
            p.passives
                .iter()
                .any(|passive| passive.hook == Hook::BrokenTrust)
        })
    })
}

// In It For The Money przestaje oddzielać sojuszników po odwróceniu.
pub(crate) fn allied(a: &Ship, b: &Ship) -> bool {
    fn hired(s: &Ship, other: &Ship) -> bool {
        s.card.as_ref().is_some_and(|c| {
            c.upgrades
                .iter()
                .enumerate()
                .any(|(i, u)| u.card.xws == "initforthemoney" && !s.flipped.contains(&(i as u8)))
        }) && other
            .card
            .as_ref()
            .is_some_and(|c| c.faction != "scumandvillainy")
    }
    a.owner == b.owner && (hired(a, b) || hired(b, a))
}

pub(crate) fn friendly(st: &GameState, a: ObjectId, b: ObjectId) -> bool {
    let (Some(first), Some(second)) = (st.ship(a), st.ship(b)) else {
        return false;
    };
    first.owner == second.owner
        && (a == b
            || (!allied(first, second) && !broken_trust(st, first) && !broken_trust(st, second)))
}

/// Przed wskazaniem obrońcy rozpatrujemy sojuszników w łuku wybranej broni.
/// Nie zależy to od tego, który z przeciwników będzie celem.
pub(crate) fn before_declare(
    st: &mut GameState,
    attacker: ObjectId,
    weapon: crate::rules::Weapon,
    fx: &mut super::super::Effects,
) -> Result<(), crate::action::ActionError> {
    let Some(ship) = st.ship(attacker).filter(|s| broken_trust(st, s)) else {
        return Ok(());
    };
    let Some(stats) = super::super::weapon(ship, weapon) else {
        return Ok(());
    };
    let arcs = stats.arc.sectors(ship.turret);
    let owner = ship.owner;
    let allies: Vec<_> = st
        .ships
        .iter()
        .filter(|(id, other)| {
            **id != attacker
                && other.owner == owner
                && other.token_count(Token::Stress) == 0
                && super::super::measure(
                    (ship.pose, ship.size),
                    (other.pose, other.size),
                    &arcs,
                    &[],
                )
                .in_arc
        })
        .map(|(&id, _)| id)
        .collect();
    for target in allies {
        super::super::give_token(st, owner, target, Token::Stress, fx)?;
    }
    Ok(())
}

/// The Child usuwa symbole odnowienia Mocy również na potrzeby innych kart.
pub(crate) fn force_recovery(st: &GameState, id: ObjectId, ship: &Ship) -> i8 {
    let n = ship.card.as_ref().map_or(0, |card| card.force_recover);
    if n > 0
        && last(st, id, ship, |h| {
            (*h == Hook::NoRecurringForce).then_some(())
        })
        .is_some()
    {
        0
    } else {
        n
    }
}

/// Faktyczna liczba punktów dostępna do wydania, także w akcji fioletowej.
pub(crate) fn spendable_force(st: &GameState, id: ObjectId, ship: &Ship) -> u16 {
    if last(st, id, ship, |h| (*h == Hook::NoForce).then_some(())).is_some() {
        0
    } else {
        ship.counter(crate::state::Counter::Force)
    }
}

/// Kolejność kart, potem reguły czasowe. Najpierw wybieramy rodzaj reguły,
/// aby nie obliczać warunków niezwiązanych z pytaniem.
pub(crate) fn visit<T>(
    st: &GameState,
    id: ObjectId,
    ship: &Ship,
    each: Option<ObjectId>,
    select: impl Fn(&Hook) -> Option<T>,
    mut emit: impl FnMut(T, i32),
) {
    visit_ctx(
        st,
        id,
        ship,
        &mut RunCtx {
            each,
            ..Default::default()
        },
        select,
        |v, n, _| emit(v, n),
    )
}

/// Przy deklaracji strzału kontekst zawiera atak, którego nie ma jeszcze w stanie.
pub(crate) fn visit_ctx<T>(
    st: &GameState,
    id: ObjectId,
    affected: &Ship,
    ctx: &mut RunCtx,
    select: impl Fn(&Hook) -> Option<T>,
    mut emit: impl FnMut(T, i32, bool),
) {
    ctx.affected = Some(id);
    for (&source, ship) in &st.ships {
        for card in iter_slots(ship) {
            let Some(p) = program(st, ship, card) else {
                continue;
            };
            for (i, passive) in p.passives.iter().enumerate() {
                if source != id && passive.on == Subject::This {
                    continue;
                }
                let Some(v) = select(&passive.hook) else {
                    continue;
                };
                let src = AbilityRef {
                    ship: source,
                    card,
                    ability: i as u8,
                };
                if let Some(n) = passive_value(st, src, ship, id, ctx, passive) {
                    emit(v, n, ship.owner != affected.owner);
                }
            }
        }
    }
    for rule in &st.abilities.timed {
        if rule.ship == id
            && let Some(v) = select(&rule.hook)
        {
            emit(
                v,
                rule.value,
                st.ship(rule.src.ship)
                    .is_some_and(|s| s.owner != affected.owner),
            );
        }
    }
}

pub(crate) fn last<T>(
    st: &GameState,
    id: ObjectId,
    ship: &Ship,
    select: impl Fn(&Hook) -> Option<T>,
) -> Option<(T, i32)> {
    let mut result = None;
    visit(st, id, ship, None, select, |v, n| result = Some((v, n)));
    result
}

fn passive_value(
    st: &GameState,
    src: AbilityRef,
    ship: &Ship,
    id: ObjectId,
    ctx: &RunCtx,
    passive: &crate::ability::Passive,
) -> Option<i32> {
    let env = Env {
        st,
        owner: ship.owner,
        src,
        ctx,
    };
    if !super::cond_ok(&passive.cond)
        || !passive.per.as_ref().is_none_or(super::num_ok)
        || !super::moments::matches_subject(&env, &passive.on, id)
        || !env.cond(&passive.cond)
    {
        return None;
    }
    let n = passive.per.as_ref().map_or(1, |n| env.num(n));
    Some(i32::from(passive.value).saturating_mul(n))
}

/// Karta z dodatkowym krokiem musi spełniać jego warunek. Samo okno nie
/// przywraca zwykłej aktywacji ani nie wymaga pasowania po rezygnacji.
pub(super) fn extra_step(st: &GameState, src: AbilityRef, n: u8) -> bool {
    let Some(ship) = st.ship(src.ship) else {
        return false;
    };
    let Some(p) = program(st, ship, src.card) else {
        return false;
    };
    let ctx = RunCtx {
        affected: Some(src.ship),
        ..Default::default()
    };
    let mut has_step = false;
    for passive in &p.passives {
        if passive.hook != Hook::ExtraEngageStep {
            continue;
        }
        has_step = true;
        if passive_value(st, src, ship, src.ship, &ctx, passive) == Some(n.into()) {
            return true;
        }
    }
    !has_step
}
