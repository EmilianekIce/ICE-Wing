//! ICE-Wing, XWA. Przenoszenie kart między statkami, stan i zwrot po partii.
//! Reguły własne, bez kodu FlyCasual (zob. NOTICE).
use super::super::Effects;
use super::AbilityRef;
use crate::ability::{
    AbilitySpec, CardProgram, Cond, Ev, Limit, Mode, Num, SetRef, ShipRef, ShipSet, Step, Subject,
    When,
};
use crate::geometry::ObjectId;
use crate::signal::CardSlot;
use crate::squad::{CardRef, MAX_UPGRADES, UpgradeCard};
use crate::state::{CardState, Counter, GameState, Ship, UndoOp};
use serde::{Deserialize, Serialize};

type Place = (ObjectId, u8);

/// Stan zastępczy, jeżeli biorca opuścił stół przed końcem gry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Equipped {
    upgrade: UpgradeCard,
    charges: u16,
    flipped: bool,
    state: Option<CardState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Loan {
    origin: Place,
    current: Place,
    original: Equipped,
    /// Miejsce powstało przez dopisanie karty. Nie należało do wyposażenia statku.
    added: Option<Place>,
}

fn read(s: &Ship, i: u8) -> Option<Equipped> {
    Some(Equipped {
        upgrade: s.card.as_ref()?.upgrades.get(usize::from(i))?.clone(),
        charges: s.counter(Counter::UpgradeCharges(i)),
        flipped: s.flipped.contains(&i),
        state: s.card_state.get(&CardSlot::Upgrade(i)).cloned(),
    })
}

fn install(s: &mut Ship, i: u8, data: Equipped) {
    let idx = usize::from(i);
    let Some(card) = s.card.as_mut() else { return };
    if idx == card.upgrades.len() && idx < MAX_UPGRADES {
        card.upgrades.push(data.upgrade);
    } else if let Some(slot) = card.upgrades.get_mut(idx) {
        *slot = data.upgrade;
    } else {
        return;
    }
    crate::reducer::set_counter(s, Counter::UpgradeCharges(i), data.charges);
    if data.flipped {
        s.flipped.insert(i);
    } else {
        s.flipped.remove(&i);
    }
    let slot = CardSlot::Upgrade(i);
    if let Some(cs) = data.state {
        s.card_state.insert(slot, cs);
    } else {
        s.card_state.remove(&slot);
    }
}

fn update(st: &mut GameState, id: ObjectId, fx: &mut Effects, change: impl FnOnce(&mut Ship)) {
    if let Some(s) = st.ships.get_mut(&id) {
        let before = Box::new(s.clone());
        change(s);
        fx.ops.push(UndoOp::BoardChange {
            ship: id,
            before: Some(before),
            after: Some(Box::new(s.clone())),
        });
    } else if st.reserve.ship(id).is_some() {
        let before = Box::new(st.reserve.clone());
        if let Some((_, s)) = st.reserve.all_mut().find(|(k, _)| *k == id) {
            change(s);
        }
        fx.ops.push(UndoOp::Reserve {
            before,
            after: Box::new(st.reserve.clone()),
        });
    }
}

fn next(st: &GameState, id: ObjectId) -> Option<u8> {
    let n = st.ship(id)?.card.as_ref()?.upgrades.len();
    (n < MAX_UPGRADES).then_some(n as u8)
}

pub(crate) fn available(st: &GameState, source: ObjectId, id: ObjectId) -> bool {
    next(st, id).is_some()
        && !st
            .abilities
            .loans
            .iter()
            .any(|l| l.origin.0 == source && l.added.is_some_and(|p| p.0 == id))
}

pub(crate) fn valid(rt: &super::AbilityRuntime, next: ObjectId) -> bool {
    let valid = |(s, i): Place| s > 0 && s < next && usize::from(i) < MAX_UPGRADES;
    rt.loans.len() <= crate::squad::MAX_SQUAD_SHIPS * 2 * MAX_UPGRADES
        && rt.loans.iter().enumerate().all(|(i, l)| {
            valid(l.origin)
                && valid(l.current)
                && l.added.is_none_or(valid)
                && rt.loans[..i]
                    .iter()
                    .all(|o| o.origin != l.origin && o.current != l.current)
        })
}

fn basic(xws: &str, name: &str, slot: &str) -> UpgradeCard {
    UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
            xws: xws.into(),
            name: name.into(),
        },
        slot: slot.into(),
        points: 0,
        charges: 0,
        charge_recover: 0,
        dual: false,
        charges_b: 0,
        charge_recover_b: 0,
        attack: None,
        program: CardProgram::default(),
        program_b: CardProgram::default(),
        bar: Default::default(),
    }
}
fn fresh(upgrade: UpgradeCard) -> Equipped {
    Equipped {
        charges: upgrade.charges,
        flipped: false,
        state: None,
        upgrade,
    }
}
pub(super) fn equip(st: &mut GameState, id: ObjectId, upgrade: UpgradeCard, fx: &mut Effects) {
    if let Some(i) = next(st, id) {
        update(st, id, fx, |s| install(s, i, fresh(upgrade)));
    }
}

pub(super) fn add_switch(st: &mut GameState, id: ObjectId, fx: &mut Effects) {
    let mut u = basic("deadmansswitch", "Deadman's Switch", "Illicit");
    u.program.abilities.push(AbilitySpec {
        label: "Damage nearby ships".into(),
        when: When::Event(Ev::ShipDestroyed, Subject::This),
        mode: Mode::Must,
        limit: Limit::PerMoment,
        cond: Cond::True,
        targets: vec![],
        cost: vec![],
        steps: vec![Step::ForEach(
            SetRef::Where(ShipSet {
                range: Some((0, 1)),
                other: true,
                ..Default::default()
            }),
            vec![Step::Damage {
                who: ShipRef::Each,
                hits: Num::N(1),
                crits: Num::N(0),
            }],
        )],
    });
    equip(st, id, u, fx);
}

/// Limity, także raz na grę, wędrują za kartą. Skutki przyznane
/// konkretnemu statkowi zachowują adresata.
fn remap(st: &mut GameState, a: Place, b: Place) {
    let shift = |src: &mut AbilityRef| {
        let CardSlot::Upgrade(i) = src.card else {
            return;
        };
        let at = (src.ship, i);
        let new = if at == a {
            b
        } else if at == b {
            a
        } else {
            return;
        };
        src.ship = new.0;
        src.card = CardSlot::Upgrade(new.1);
    };
    for u in &mut st.abilities.used {
        shift(&mut u.src);
    }
    for m in &mut st.abilities.moments {
        for src in m.used.iter_mut().chain(m.destroyed_for.iter_mut()) {
            shift(src);
        }
    }
    for d in &mut st.abilities.delayed {
        shift(&mut d.src);
    }
}

pub(super) fn assign(st: &mut GameState, from: Place, to: ObjectId, fx: &mut Effects) {
    let Some(src) = st.ship(from.0).and_then(|s| read(s, from.1)) else {
        return;
    };
    let Some(i) = next(st, to) else { return };
    if from.0 == to
        || !available(st, from.0, to)
        || !matches!(src.upgrade.slot.as_str(), "Illicit" | "Talent")
    {
        return;
    }
    let dst = (to, i);
    st.abilities.loans.push(Loan {
        origin: from,
        current: dst,
        original: src.clone(),
        added: Some(dst),
    });
    // Nie przesuwaj indeksów pozostałych ulepszeń, także dwustronnych.
    update(st, from.0, fx, |s| {
        install(s, from.1, fresh(basic("assigned", "Assigned", "Assigned")))
    });
    update(st, to, fx, |s| install(s, i, src));
    remap(st, from, dst);
}

pub(super) fn exchange(st: &mut GameState, a: Place, b: Place, fx: &mut Effects) {
    let Some(x) = st.ship(a.0).and_then(|s| read(s, a.1)) else {
        return;
    };
    let Some(y) = st.ship(b.0).and_then(|s| read(s, b.1)) else {
        return;
    };
    if a == b || x.upgrade.slot != "Illicit" || y.upgrade.slot != "Illicit" {
        return;
    }
    let loans = &mut st.abilities.loans;
    for (place, data) in [(a, &x), (b, &y)] {
        if !loans.iter().any(|l| l.current == place) {
            loans.push(Loan {
                origin: place,
                current: place,
                original: data.clone(),
                added: None,
            });
        }
    }
    for l in loans {
        if l.current == a {
            l.current = b;
        } else if l.current == b {
            l.current = a;
        }
    }
    update(st, a.0, fx, |s| install(s, a.1, y));
    update(st, b.0, fx, |s| install(s, b.1, x));
    remap(st, a, b);
}

pub(crate) fn restore(st: &mut GameState, fx: &mut Effects) {
    let mut loans = std::mem::take(&mut st.abilities.loans);
    for l in &mut loans {
        if let Some(current) = st
            .ship(l.current.0)
            .or_else(|| st.reserve.ship(l.current.0))
            .and_then(|s| read(s, l.current.1))
        {
            l.original = current;
        }
    }
    let mut added: Vec<_> = loans.iter().filter_map(|l| l.added).collect();
    for l in loans {
        update(st, l.origin.0, fx, |s| install(s, l.origin.1, l.original));
    }
    added.sort_unstable();
    for (id, i) in added.into_iter().rev() {
        update(st, id, fx, |s| {
            let n = s.card.as_ref().map_or(0, |c| c.upgrades.len()) as u8;
            if n <= i {
                return;
            }
            for k in i + 1..n {
                if let Some(data) = read(s, k) {
                    install(s, k - 1, data);
                }
            }
            if let Some(c) = &mut s.card {
                c.upgrades.pop();
            }
            s.counters.remove(&Counter::UpgradeCharges(n - 1));
            s.card_state.remove(&CardSlot::Upgrade(n - 1));
            s.flipped.remove(&(n - 1));
        });
    }
}
