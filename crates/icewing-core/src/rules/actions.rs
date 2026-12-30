//! Akcje statku (`Action::PerformAction`, krok 12a): ekonomia akcji, namierzenie, zagłuszenie,
//! koordynacja, przeładowanie.
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Rules\RulesList\ActionsRule.cs`,
//! `StressRule.cs:66-72`, `TargetLocksRule.cs`, `JamRule.cs:34-60`, `Actions\Actions.cs`,
//! `Content\Core\Ship\GenericShipActions.cs`, `Editions\SecondEdition.cs:199-228` (gałęzie
//! ACT-*, STR-5, TL-*, JAM-1, ION-5, END-4 w docs/flycasual-port.md; odstępstwa XWA wg
//! docs/rules-notes.md p. 10 i 15 oraz RR ACTIONS, LOCK, JAM, COORDINATE, RELOAD, CLOAK).
//!
//! Pasek pokazuje dostępne teraz rodzaje i kolory akcji. Cel i wariant wybiera gracz.
//! Silnik pilnuje legalności i liczy skutki w jednym wpisie logu, cofanym jednym `Undo`.
//!
//! Gałęzie:
//! - STR-5 (`StressRule.cs:66-72`, RR STRESS): statek ze stresem nie wykonuje akcji. Wyjątki z
//!   kart (c): gracz zdejmuje stres ręcznie albo używa zdolności karty.
//! - ACT-1 (`ActionsRule.cs:18`, `GenericShipActions.cs:365-400`): ta sama akcja najwyżej raz
//!   na rundę; zapis przy próbie. Akcje nieudane: namierzenie i zagłuszenie poza zasięgiem są
//!   u nas odrzucane, a nie "nieudane" (TL-3), więc nie zużywają akcji.
//! - ACT-2 (`:20`): fioletowa akcja wymaga Mocy.
//! - ACT-3, ACT-7 (`:23-42, 56-59`): czerwona akcja daje 1 stres; ACT-4, ACT-8 XWA (RR
//!   ACTIONS: koszt "to attempt"): fioletowa zdejmuje 1 Moc przy próbie, przed skutkiem
//!   (FlyCasual po wykonaniu i bez kosztu przy porażce). Kolor podaje akcja (z paska akcji albo
//!   karty w danych, jak `ExecuteManeuverAs`), więc zmiany koloru przez karty (ACT-9) wybiera
//!   gracz.
//! - ACT-5 USER: akcja łączona pojawia się po udanej pierwszej akcji. Gracz klika ją jako
//!   kolejną `PerformAction` w kolorze łączenia.
//! - ACT-6, P5 (decyzja 12a): RR stosuje blokady stresu, jonizacji i "raz na rundę" do każdej
//!   akcji, także darmowej z karty, więc `PerformAction` jest każdą akcją statku w każdej
//!   fazie. Po najechaniu na statek obowiązują ograniczenia z `activation`.
//!   Lądowanie na przeszkodzie pozostaje do rozliczenia w etapie 13.
//! - ION-5 (`SecondEdition.cs:199-228`), XWA (RR ION: "cannot perform any action except the
//!   focus action"): zjonizowany statek wykonuje tylko skupienie, a po manewrze jonowym (żetony
//!   jonu już zdjęte, ION-4) do końca fazy aktywacji (`Ship::ion_maneuver`; RR: do końca jego
//!   aktywacji, której koniec rdzeń zna tylko jako koniec fazy).
//! - TL-1 (`TargetLocksRule.cs:36-47`): namierzenie innego statku lub przeszkody w zasięgu 0-3; TL-2
//!   (`Actions.cs:135-220`): nowe namierzenie zdejmuje dotychczasowe (RR LOCK: jedno
//!   namierzenie). Wyjątki kart (R3 Astromech) (c): `AddToken`.
//! - JAM-1 (`JamRule.cs:34-60`): wrogi statek w zasięgu 1 albo 2 w łuku bullseye (zasięg
//!   baza-baza i pas bullseye z `rules\targeting.rs`, etap 11).
//! - RR COORDINATE, FAIL: inny własny statek w zasięgu 1-2, jego akcję gracz klika osobno.
//!   Przy braku legalnego odbiorcy próba zużywa akcję i koszt koloru.
//! - RR RELOAD: ulepszenie torpedy, rakiety albo urządzenia z ładunkami poniżej limitu odzyskuje
//!   1 ładunek; statek dostaje żeton rozbrojenia.
//! - RR CLOAK: statek z peleryną nie wykonuje akcji peleryny.
//! - Damaged Sensor Array (`DamageDeck\DamagedSensorArray.cs:40-46`, krok 12b.5): statek
//!   z odkrytą kartą wykonuje tylko skupienie (akcje z kart uszkodzeń to `RepairDamage`).
//! - END-4 (`EndPhaseCleanupRule.cs:52`): lista akcji rundy zerowana na końcu rundy
//!   ([`reset_round`], razem z `activated`/`engaged`).

use crate::action::{Action, ActionError, Event, ShipAction};
use crate::geometry::ObjectId;

use crate::squad::Difficulty;
use crate::state::{
    ActionKind, Counter, DamageKind, GameState, Phase, PlayerId, Ship, Token, UndoOp,
};

use super::ability::hooks;
use super::damage::crit_active;
use super::targeting::{Sector, measure};
use super::tokens::{break_locks, cloaked, gain, gained, ionized};
use super::{Effects, RuleError};
use crate::ability::Hook;
use crate::squad::{BarEntry, BarKind};

mod available;
pub use available::available_actions;

/// Sloty kart, które przeładowanie może odnowić (RR RELOAD).
const RELOAD_SLOTS: [&str; 3] = ["Torpedo", "Missile", "Device"];

/// Pasek wydrukowany na pilocie i aktualnie odkrytych stronach ulepszeń.
pub fn printed_bar(ship: &Ship) -> impl Iterator<Item = BarEntry> + '_ {
    ship.card.iter().flat_map(|c| {
        let upgrades = c.upgrades.iter().enumerate().flat_map(|(i, u)| {
            let side = usize::from(ship.flipped.contains(&(i as u8)));
            u.bar[side].iter()
        });
        c.bar.iter().flatten().chain(upgrades).copied()
    })
}

fn raw_bar(state: &GameState, id: ObjectId, ship: &Ship) -> Vec<BarEntry> {
    let mut out: Vec<_> = printed_bar(ship).collect();
    hooks::visit(
        state,
        id,
        ship,
        None,
        |h| match h {
            Hook::ActionBarAdd(b) => Some(*b),
            _ => None,
        },
        |b, _| {
            out.push(BarEntry {
                kind: BarKind::from(b.action),
                color: b.color,
                linked: false,
            });
            if let Some((kind, color)) = b.linked {
                out.push(BarEntry {
                    kind: BarKind::from(kind),
                    color,
                    linked: true,
                });
            }
        },
    );
    out
}

/// HasAction pyta o rodzaj akcji przed zastosowaniem reguł koloru.
pub(super) fn has_action(state: &GameState, id: ObjectId, kind: ActionKind) -> bool {
    state.ship(id).is_some_and(|s| {
        raw_bar(state, id, s)
            .iter()
            .any(|e| e.kind == BarKind::from(kind))
    })
}

/// Pełna lista bez filtrowania według legalności w tej chwili.
pub fn action_bar(state: &GameState, id: ObjectId) -> Vec<BarEntry> {
    let Some(ship) = state.ship(id) else {
        return Vec::new();
    };
    let mut out = raw_bar(state, id, ship);
    for entry in &mut out {
        if let Some(k) = entry.kind.action_kind() {
            entry.color = action_difficulty(state, id, k, entry.color);
        }
    }
    out
}

/// Granice dla miarki. Linia warunkowa dotyczy paska celu, bez sprawdzania
/// innych statków. Wybrany cel jest oceniany osobno przez in_action_range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionRange {
    pub max: u8,
    pub bullseye_max: Option<u8>,
    pub conditional: Option<u8>,
    pub exclude_one: bool,
    pub beyond_three_only: bool,
    /// Brak zewnętrznej granicy, również poza pięcioma pasmami linijki.
    pub unlimited: bool,
}

impl ActionRange {
    fn allows_lock(self, band: Option<u8>) -> bool {
        if self.beyond_three_only {
            return band.is_none_or(|b| b > 3);
        }
        if self.exclude_one && band == Some(1) {
            return false;
        }
        self.unlimited || band.is_some_and(|b| b <= self.max)
    }
}

pub fn action_range(state: &GameState, id: ObjectId, kind: ActionKind) -> Option<ActionRange> {
    let mut range = range_for(state, id, kind, None, false)?;
    if matches!(kind, ActionKind::Coordinate | ActionKind::Lock) {
        let alt = range_for(state, id, kind, None, true)?;
        if alt.max != range.max {
            range.conditional = Some(alt.max);
        }
    }
    Some(range)
}

fn range_for(
    state: &GameState,
    id: ObjectId,
    kind: ActionKind,
    each: Option<ObjectId>,
    assume_target_bar: bool,
) -> Option<ActionRange> {
    let ship = state.ship(id)?;
    let max = match kind {
        ActionKind::Lock => 3,
        ActionKind::Coordinate => 2,
        ActionKind::Jam => 1,
        _ => return None,
    };
    let mut range = ActionRange {
        max,
        bullseye_max: (kind == ActionKind::Jam).then_some(2),
        ..Default::default()
    };
    let mut ctx = super::ability::RunCtx {
        each,
        assume_target_bar,
        ..Default::default()
    };
    hooks::visit_ctx(
        state,
        id,
        ship,
        &mut ctx,
        |h| match (kind, h) {
            (ActionKind::Coordinate, Hook::CoordinateRange)
            | (
                ActionKind::Coordinate | ActionKind::Jam,
                Hook::JamCoordinateRange | Hook::SpendLockForRange,
            )
            | (
                ActionKind::Lock,
                Hook::LockRange
                | Hook::LockBeyondThree
                | Hook::NoLockAtOne
                | Hook::LocksOnlyBeyondThree,
            ) => Some(h.clone()),
            _ => None,
        },
        |hook, n, _| match hook {
            Hook::NoLockAtOne => range.exclude_one = true,
            Hook::LocksOnlyBeyondThree => {
                range.beyond_three_only = true;
                range.unlimited = true;
            }
            Hook::LockBeyondThree | Hook::SpendLockForRange => range.unlimited = true,
            Hook::JamCoordinateRange => {
                let add = |b: u8| (i32::from(b) + n).clamp(0, i32::from(super::MAX_RANGE)) as u8;
                range.bullseye_max = range.bullseye_max.map(add);
                range.max = add(range.max);
            }
            _ => range.max = n.clamp(0, i32::from(super::MAX_RANGE)) as u8,
        },
    );
    Some(range)
}

/// Ograniczenia zdobywania namierzeń obowiązują też przy efekcie karty,
/// którego własny zasięg ustala zbiór celów.
pub(super) fn protected_target(state: &GameState, locker: ObjectId, target: ObjectId) -> bool {
    state.ship(target).is_some_and(|s| {
        let enemy = state
            .unit_owner(locker)
            .is_some_and(|owner| owner != s.owner);
        hooks::last(state, target, s, |h| {
            (*h == Hook::CannotBeLocked || (enemy && *h == Hook::CannotBeLockedByEnemies))
                .then_some(())
        })
        .is_some()
    })
}

pub(super) fn lock_forbidden(state: &GameState, id: ObjectId, target: ObjectId) -> bool {
    let Some(ship) = state.ship(id) else {
        return true;
    };
    protected_target(state, id, target)
        || super::obstacle::gas_blocks_lock(state, id, target)
        || range_for(state, id, ActionKind::Lock, Some(target), false).is_some_and(|r| {
            let band = lock_band(state, ship, target);
            (r.exclude_one && band == Some(1)
                || r.beyond_three_only && band.is_some_and(|b| b <= 3))
                && !super::devices::via_probe(state, ship.owner, target, |alt| r.allows_lock(alt))
        })
}

fn lock_band(state: &GameState, ship: &Ship, target: ObjectId) -> Option<u8> {
    if let Some(other) = state.ship(target) {
        measure((ship.pose, ship.size), (other.pose, other.size), &[], &[]).base_range
    } else {
        super::range_band(super::devices::lock_distance(state, target, ship)?)
    }
}

/// Standardowe namierzenie zastępuje poprzednie. Z TwoLocks pozostają oba,
/// lecz nigdy dwie kopie na tym samym obiekcie. Nadmiar rozlicza obowiązkowy
/// wybór po LockAcquired również dla przeszkód i obiektów zdalnych.
pub(super) fn prepare_lock(
    state: &mut GameState,
    id: ObjectId,
    target: ObjectId,
    fx: &mut Effects,
) {
    let preserve = state.ship(id).is_some_and(|ship| {
        hooks::last(state, id, ship, |h| (*h == Hook::TwoLocks).then_some(())).is_some()
    });
    if let Some(ship) = state.ships.get_mut(&id) {
        if preserve {
            let lock = Token::Lock { target };
            for _ in 0..ship.token_count(lock) {
                super::tokens::lose(ship, id, lock, fx);
            }
        } else {
            break_locks(ship, id, fx);
        }
    }
}

/// Wybór celu przez kartę bez własnego ograniczenia zasięgu używa tych
/// samych źródeł pomiaru i wyjątków co zwykła akcja namierzenia.
pub(super) fn can_acquire_lock(state: &GameState, id: ObjectId, target: ObjectId) -> bool {
    let Some(ship) = state.ship(id) else {
        return false;
    };
    id != target
        && state.lock_target(target)
        && !lock_forbidden(state, id, target)
        && range_for(state, id, ActionKind::Lock, Some(target), false).is_some_and(|range| {
            range.allows_lock(lock_band(state, ship, target))
                || super::devices::via_probe(state, ship.owner, target, |r| range.allows_lock(r))
        })
}

/// Zasięg akcji z celem (TL-1, JAM-1, RR COORDINATE): pasmo baza-baza i pas bullseye
/// statku akcji, oba z [`measure`] (`rules\targeting.rs`, etap 11). Bez przeszkód: zasięg
/// akcji nie zależy od przesłonięcia.
fn in_action_range(
    state: &GameState,
    id: ObjectId,
    action: ShipAction,
    ship: &Ship,
    other: ObjectId,
    target: &Ship,
) -> bool {
    let shot = measure(
        (ship.pose, ship.size),
        (target.pose, target.size),
        &[Sector::Bullseye],
        &[],
    );
    let Some(range) = range_for(state, id, action.kind(), Some(other), false) else {
        return shot.base_range.is_some();
    };
    if action.kind() == ActionKind::Lock {
        return range.allows_lock(shot.base_range)
            || super::devices::via_probe(state, ship.owner, other, |r| range.allows_lock(r));
    }
    // C-3PO’s conditional CoordinateRange uses the last band for “beyond 2”.
    // The target's full bar was checked by HasAction(Each, Calculate).
    // Only SpendLockForRange marks a coordinate action as requiring a lock.
    if !range.unlimited && action.kind() == ActionKind::Coordinate && range.max == super::MAX_RANGE
    {
        return shot.base_range != Some(0);
    }
    if range.unlimited {
        let token = Token::Lock { target: other };
        return ship.token_count(token) > 0 && hooks::can_spend(state, id, token);
    }
    if action.kind() == ActionKind::Jam
        && super::devices::via_probe(state, ship.owner, other, |r| r == Some(1))
    {
        return true;
    }
    let Some(band) = shot.base_range else {
        return false;
    };
    if band == 0 {
        return false;
    }
    band <= range.max || (shot.in_arc && range.bullseye_max.is_some_and(|max| band <= max))
}

/// Ograniczenie ION-5: statek zjonizowany albo po manewrze jonowym w tej fazie aktywacji.
fn ion_limited(state: &GameState, ship: &Ship) -> bool {
    ionized(ship) || (state.phase == Phase::Activation && ship.ion_maneuver)
}

/// Kolor tej samej akcji w interfejsie, przy sprawdzaniu kosztu i w zdarzeniu.
/// Reguła „traktuj jako” obejmuje również akcję przyznaną przez inną kartę.
pub fn action_difficulty(
    state: &GameState,
    id: ObjectId,
    kind: ActionKind,
    base: Difficulty,
) -> Difficulty {
    if super::activation::red_overlap(state, id, kind) {
        return Difficulty::Red;
    }
    let Some(ship) = state.ship(id) else {
        return base;
    };
    let base = super::ability::grant_for(state, id, Some(kind.into()))
        .and_then(|(c, _)| c)
        .unwrap_or(base);
    hooks::last(state, id, ship, |hook| match hook {
        Hook::ActionColorFrom(k, from, to) if *k == kind && *from == base => Some(*to),
        Hook::ActionColor(k, c) if *k == kind => Some(*c),
        _ => None,
    })
    .map(|(color, _)| color)
    .unwrap_or(base)
}

/// Także obrót z menu wieżyczki lub ruch wybrany z pełnej listy szablonów podczas przyznanej akcji
/// korzysta z jej koloru, blokad, kosztów i zdarzenia. Poza nią pozostaje ręczny.
pub(crate) fn granted_move(state: &GameState, action: &Action) -> Option<Action> {
    if let Action::RotateTurret { ship, facing } = *action {
        let (color, _) = super::ability::grant_for(state, ship, Some(BarKind::RotateArc))?;
        return Some(Action::PerformAction {
            ship,
            action: ShipAction::RotateArc(facing),
            difficulty: color.unwrap_or(Difficulty::White),
        });
    }
    let Action::ExecuteActionMove { ship, action_move } = *action else {
        return None;
    };
    let kind = BarKind::from_move(action_move)?;
    super::ability::grant_for(state, ship, Some(kind))?;
    Some(Action::PerformAction {
        ship,
        action: ShipAction::Reposition(action_move),
        difficulty: Difficulty::White,
    })
}

/// Nie wolno ominąć ograniczenia aktywnego uprawnienia przez ręczny wybór akcji.
pub(super) fn check_grant(
    state: &GameState,
    ship: ObjectId,
    kind: Option<BarKind>,
) -> Result<(), RuleError> {
    if let Some(s) = state.ship(ship)
        && hooks::last(state, ship, s, |h| match h {
            Hook::NoActions => Some(()),
            Hook::NoActionsActivating if super::activation::activating(state, ship) => Some(()),
            _ => None,
        })
        .is_some()
    {
        return Err(RuleError::NotGranted { ship });
    }
    if matches!(state.abilities.runs.last().and_then(|f| f.wait.as_ref()),
        Some((_, super::ability::Wait::Action { ship: s, .. })) if *s == ship)
        && super::ability::grant_for(state, ship, kind).is_none()
    {
        return Err(RuleError::NotGranted { ship });
    }
    Ok(())
}

pub(super) fn stress_blocks(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    kind: ActionKind,
    color: Difficulty,
) -> bool {
    ship.token_count(Token::Stress) > 0
        && !super::ability::grant_for(state, id, Some(kind.into()))
            .is_some_and(|(_, allowed)| allowed)
        && hooks::last(state, id, ship, |h| match h {
            Hook::AnyActionWhileStressed => Some(()),
            Hook::WhiteWhileStressed if color == Difficulty::White => Some(()),
            Hook::ActWhileStressed(k) if *k == kind => Some(()),
            _ => None,
        })
        .is_none()
}

/// Koszt Pinpoint Tractor Array wolno przyjąć tylko wtedy, gdy istnieje
/// inny dozwolony łuk i statek może wykonać samą akcję (XWA FAQ, s. 39).
pub(super) fn check_pinpoint(
    state: &GameState,
    actor: PlayerId,
    ship: ObjectId,
) -> Result<(), RuleError> {
    let mut error = RuleError::TurretRestricted { ship };
    for facing in super::TurretFacing::ALL {
        if facing == state.ships[&ship].turret {
            continue;
        }
        let rotate = Action::PerformAction {
            ship,
            action: ShipAction::RotateArc(facing),
            difficulty: Difficulty::White,
        };
        match validate(state, actor, &rotate) {
            Ok(()) => return Ok(()),
            Err(e) => error = e,
        }
    }
    Err(error)
}

/// Blokady akcji statku (klasa (b)); wołane z [`super::validate`]. Statek nieistniejący, cudzy
/// i zły cel przechodzą: błąd formalny zgłasza [`perform`].
pub(super) fn validate(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<(), RuleError> {
    let Action::PerformAction {
        ship: id,
        action: a,
        difficulty,
    } = action
    else {
        return Ok(());
    };
    let id = *id;
    let Some(ship) = state.ships.get(&id) else {
        return Ok(());
    };
    if ship.owner != actor {
        return Ok(());
    }
    check_grant(state, id, Some(a.kind().into()))?;
    let color = action_difficulty(state, id, a.kind(), *difficulty);
    if let ShipAction::Reposition(mv) = a {
        super::ability::steps_move::check_template(state, id, *mv, Some(color))?;
    }
    if hooks::last(state, id, ship, |h| {
        (*h == Hook::ForbidAction(a.kind())).then_some(())
    })
    .is_some()
    {
        return Err(RuleError::NotGranted { ship: id });
    }
    if stress_blocks(state, id, ship, a.kind(), color) {
        return Err(RuleError::Stressed { ship: id });
    }
    if a.kind() != ActionKind::Focus && ion_limited(state, ship) {
        return Err(RuleError::Ionized { ship: id });
    }
    // FlyCasual: DamagedSensorArray.cs:40-46 (krok 12b.5): tylko skupienie; naprawa karty to
    // osobne `RepairDamage`, nie `PerformAction`.
    if a.kind() != ActionKind::Focus && crit_active(ship, DamageKind::DamagedSensorArray) {
        return Err(RuleError::SensorsDamaged { ship: id });
    }
    if ship.actions.contains(&a.kind()) {
        return Err(RuleError::ActionRepeated { ship: id });
    }
    super::activation::check(state, id, *a, *difficulty)?;
    if color == Difficulty::Purple && hooks::spendable_force(state, id, ship) == 0 {
        return Err(RuleError::NoForce { ship: id });
    }
    if matches!(a, ShipAction::Cloak) && cloaked(ship) {
        return Err(RuleError::Cloaked { ship: id });
    }
    if let ShipAction::RotateArc(facing) = *a {
        super::targeting::check_rotate(state, actor, id, facing)?;
        // Podwójny wskaźnik po obrocie o 180° nadal obejmuje te same łuki.
        if facing == ship.turret
            || (facing == ship.turret.opposite()
                && super::weapons(ship)
                    .iter()
                    .any(|(_, w)| w.arc == super::ArcKind::DoubleTurret))
        {
            return Err(RuleError::TurretUnchanged { ship: id });
        }
    }
    if let ShipAction::Lock { target } = *a
        && let Some(distance) = super::devices::lock_distance(state, target, ship)
        && let Some(range) = range_for(state, id, ActionKind::Lock, Some(target), false)
    {
        let band = super::range_band(distance);
        if !range.allows_lock(band)
            && !super::devices::via_probe(state, ship.owner, target, |r| range.allows_lock(r))
        {
            return Err(RuleError::ActionOutOfRange { ship: id, target });
        }
    }
    if let Some(target) = a.target()
        && target != id
        && let Some(other) = state.ships.get(&target)
        // Zły rodzaj celu (własny przy zagłuszeniu, wrogi przy koordynacji): błąd formalny
        // zgłasza `perform`, nie zasięg.
        && match a {
            ShipAction::Jam { .. } => other.owner != ship.owner || (hooks::friendly(state,id,target) && friendly_jam(state, id, ship)),
            ShipAction::Coordinate { .. } => other.owner == ship.owner,
            _ => true,
        }
        && !in_action_range(state,id,*a, ship,target, other)
    {
        return Err(RuleError::ActionOutOfRange { ship: id, target });
    }
    Ok(())
}

fn friendly_jam(state: &GameState, id: ObjectId, ship: &Ship) -> bool {
    hooks::last(state, id, ship, |h| (*h == Hook::FriendlyJam).then_some(())).is_some()
}

pub(super) fn coordinate_target(state: &GameState, id: ObjectId, target: ObjectId) -> bool {
    let Some((ship, other)) = state.ship(id).zip(state.ship(target)) else {
        return false;
    };
    ship.owner == other.owner
        && may_coordinate(state, id, target)
        && in_action_range(
            state,
            id,
            ShipAction::Coordinate { target },
            ship,
            target,
            other,
        )
}

/// Dotyczy też koordynacji przez efekt karty bez wykonania akcji.
/// Each to koordynujący, Affected to wybrany statek.
pub(super) fn may_coordinate(state: &GameState, id: ObjectId, target: ObjectId) -> bool {
    let Some((ship, other)) = state.ship(id).zip(state.ship(target)) else {
        return false;
    };
    // Hondo może koordynować wroga. Stronę celu określa wtedy tekst karty.
    if id == target
        || (ship.owner == other.owner
            && !hooks::friendly(state, id, target)
            && (!hooks::allied(ship, other)
                || hooks::broken_trust(state, ship)
                || hooks::broken_trust(state, other)
                || hooks::last(state, id, ship, |h| {
                    (*h == Hook::CoordinateAllies).then_some(())
                })
                .is_none()))
    {
        return false;
    }
    let mut allowed = true;
    hooks::visit(
        state,
        id,
        ship,
        Some(target),
        |h| (*h == Hook::CannotCoordinate).then_some(()),
        |_, _| allowed = false,
    );
    hooks::visit(
        state,
        target,
        other,
        Some(id),
        |h| (*h == Hook::NoCoordinate).then_some(()),
        |_, _| allowed = false,
    );
    allowed
}

/// Specjalna koordynacja oddziału komandosów z karty. Ten sam pomiar
/// rozstrzyga też, czy wolno zgłosić brak legalnego celu.
fn coordinate_team(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    target: ObjectId,
) -> Result<(), ActionError> {
    if !state
        .devices
        .remote(target)
        .is_some_and(|t| t.owner == ship.owner && t.kind.is_team())
        || hooks::last(state, id, ship, |h| {
            (*h == Hook::CoordinateTeam).then_some(())
        })
        .is_none()
    {
        return Err(ActionError::InvalidActionTarget(target));
    }
    let range = range_for(state, id, ActionKind::Coordinate, Some(target), false)
        .ok_or(ActionError::InvalidActionTarget(target))?;
    if !super::devices::lock_distance(state, target, ship)
        .and_then(super::range_band)
        .is_some_and(|r| (1..=range.max).contains(&r))
    {
        return Err(RuleError::ActionOutOfRange { ship: id, target }.into());
    }
    Ok(())
}

/// Warunki formalne celu i karty akcji.
fn check_target(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    a: ShipAction,
) -> Result<(), ActionError> {
    match a {
        ShipAction::Reposition(m) if BarKind::from_move(m).is_none() => {
            return Err(crate::geometry::MoveError::InvalidCombination.into());
        }
        ShipAction::Lock { target } => {
            let restricted =
                hooks::last(state, id, ship, |h| (*h == Hook::AxialLock).then_some(())).is_some();
            if target == id
                || !state.lock_target(target)
                || !super::ability::run::granted_lock_target(state, id, target)
                || (restricted
                    && !super::targeting::measure_unit(
                        state,
                        ship,
                        target,
                        &[
                            super::targeting::Sector::Front,
                            super::targeting::Sector::Rear,
                        ],
                        &[],
                        false,
                    )
                    .is_some_and(|s| s.in_arc))
            {
                return Err(ActionError::InvalidLockTarget(target));
            }
        }
        ShipAction::CoordinateNoTarget
            if state.ships.keys().any(|&t| coordinate_target(state, id, t))
                || state.devices.tokens.iter().any(|t| {
                    t.kind.is_team() && coordinate_team(state, id, ship, t.id).is_ok()
                }) =>
        {
            return Err(ActionError::CoordinateTargetRequired);
        }
        ShipAction::Coordinate { target } if state.devices.remote(target).is_some() => {
            coordinate_team(state, id, ship, target)?;
        }
        ShipAction::Jam { target } | ShipAction::Coordinate { target } => {
            let other = state
                .ships
                .get(&target)
                .ok_or(ActionError::UnknownObject(target))?;
            let enemy = other.owner != ship.owner;
            let ok = match a {
                ShipAction::Jam { .. } => {
                    enemy || (hooks::friendly(state, id, target) && friendly_jam(state, id, ship))
                }
                _ => !enemy && may_coordinate(state, id, target),
            };
            if !ok {
                return Err(ActionError::InvalidActionTarget(target));
            }
        }
        ShipAction::Reload { card } => {
            let u = ship
                .card
                .as_ref()
                .and_then(|c| c.upgrades.get(usize::from(card)))
                .ok_or(ActionError::UnknownCard { ship: id, card })?;
            let limit = u.charges_on(ship.flipped.contains(&card));
            let below = ship.counter(Counter::UpgradeCharges(card)) < limit;
            if !RELOAD_SLOTS.contains(&u.slot.as_str())
                || !below
                || super::devices::cannot_reload(&u.card.xws)
            {
                return Err(ActionError::CannotReload { ship: id, card });
            }
        }
        _ => {}
    }
    Ok(())
}

/// Żeton ze skutkami przy nałożeniu ([`gained`]).
pub(crate) fn give(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    token: Token,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let ship = state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))?;
    if !gain(ship, id, token, fx) {
        return Err(ActionError::TooManyTokens { ship: id, token });
    }
    gained(state, actor, id, token, fx);
    Ok(())
}

/// `PerformAction`: kontrola formalna, zapis akcji w rundzie (skutek główny), koszt próby,
/// skutek akcji. Blokady zasad sprawdził już [`validate`].
pub(crate) fn perform(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    action: ShipAction,
    difficulty: Difficulty,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let ship = state.ships.get(&id).ok_or(ActionError::UnknownObject(id))?;
    if ship.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    check_target(state, id, ship, action)?;
    let kind = action.kind();
    let difficulty = action_difficulty(state, id, kind, difficulty);
    let event = if action == ShipAction::CoordinateNoTarget {
        Event::ActionFailed {
            ship: id,
            action,
            difficulty,
        }
    } else {
        Event::ActionPerformed {
            ship: id,
            action,
            difficulty,
        }
    };
    let mut fx = Effects {
        events: vec![event],
        ops: vec![UndoOp::ActionPerformed { ship: id, kind }],
    };
    if let Some((
        _,
        super::ability::Wait::Action {
            ship,
            gain_on_attempt: Some(token),
            ..
        },
    )) = state.abilities.runs.last().and_then(|f| f.wait.as_ref())
        && *ship == id
        && let Some(token) = super::ability::eval::token_of(*token)
    {
        give(state, actor, id, token, &mut fx)?;
    }
    if let ShipAction::Coordinate { target } | ShipAction::Jam { target } = action
        && range_for(state, id, kind, Some(target), false).is_some_and(|r| r.unlimited)
    {
        let token = Token::Lock { target };
        let ship = state
            .ships
            .get_mut(&id)
            .ok_or(ActionError::UnknownObject(id))?;
        if ship.token_count(token) == 0 {
            return Err(ActionError::CannotPay { ship: id });
        }
        super::tokens::lose(ship, id, token, &mut fx);
        fx.events.push(Event::TokenSpent { ship: id, token });
    }
    if let ShipAction::Reposition(mv) = action {
        super::ability::steps_move::pay_template(state, id, mv, true, &mut fx)?;
    }
    let ship = state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))?;
    ship.actions.insert(kind);
    // Koszt próby (ACT-3, ACT-4/ACT-8 XWA).
    match difficulty {
        Difficulty::Red => {
            if !gain(ship, id, Token::Stress, &mut fx) {
                return Err(ActionError::TooManyTokens {
                    ship: id,
                    token: Token::Stress,
                });
            }
        }
        Difficulty::Purple => {
            if !fx.spend_force(ship, id, 1) {
                return Err(ActionError::CannotPay { ship: id });
            }
        }
        Difficulty::White | Difficulty::Blue => {}
    }
    // Skutek.
    match action {
        ShipAction::Focus => give(state, actor, id, Token::Focus, &mut fx)?,
        ShipAction::Evade => give(state, actor, id, Token::Evade, &mut fx)?,
        ShipAction::Calculate => give(state, actor, id, Token::Calculate, &mut fx)?,
        ShipAction::Reinforce { aft } => {
            let t = if aft {
                Token::ReinforceAft
            } else {
                Token::ReinforceFore
            };
            give(state, actor, id, t, &mut fx)?;
        }
        ShipAction::Cloak => give(state, actor, id, Token::Cloak, &mut fx)?,
        ShipAction::Lock { target } => {
            // TL-2: najpierw zdjęcie dotychczasowego namierzenia.
            prepare_lock(state, id, target, &mut fx);
            give(state, actor, id, Token::Lock { target }, &mut fx)?;
        }
        ShipAction::Jam { target } => give(state, actor, target, Token::Jam, &mut fx)?,
        ShipAction::Reload { card } => {
            let bonus = hooks::last(state, id, &state.ships[&id], |h| {
                (*h == Hook::ReloadBonus).then_some(())
            })
            .and_then(|(_, n)| u16::try_from(n).ok())
            .unwrap_or_default();
            if let Some(ship) = state.ships.get_mut(&id) {
                let counter = Counter::UpgradeCharges(card);
                let from = ship.counter(counter);
                let u = &ship
                    .card
                    .as_ref()
                    .expect("checked by check_target")
                    .upgrades[usize::from(card)];
                let amount = if u.card.xws == "thermaldetonators" {
                    2
                } else {
                    1
                };
                let to = from
                    .saturating_add(amount)
                    .saturating_add(bonus)
                    .min(u.charges_on(ship.flipped.contains(&card)));
                fx.set_counter(ship, id, counter, to);
            }
            give(state, actor, id, Token::Disarm, &mut fx)?;
        }
        ShipAction::RotateArc(to) => {
            let from = core::mem::replace(&mut ship.turret, to);
            fx.ops.push(UndoOp::Turret { ship: id, from, to });
            fx.events.push(Event::TurretRotated { ship: id, from, to });
        }
        ShipAction::Coordinate { .. }
        | ShipAction::CoordinateNoTarget
        | ShipAction::Reposition(_)
        | ShipAction::Slam(_) => {}
    }
    Ok((fx.events, fx.ops))
}

/// END-4: koniec rundy zeruje akcje rundy i znacznik manewru jonowego wszystkich statków
/// (rosnąco po identyfikatorze); zwraca odwrócenia.
pub(crate) fn reset_round(state: &mut GameState) -> Vec<UndoOp> {
    let mut ops = Vec::new();
    for (&id, ship) in state.ships.iter_mut() {
        if ship.actions.is_empty() && !ship.ion_maneuver {
            continue;
        }
        let kinds: Vec<ActionKind> = core::mem::take(&mut ship.actions).into_iter().collect();
        ops.push(UndoOp::RoundActionsCleared {
            ship: id,
            kinds,
            ion_maneuver: core::mem::replace(&mut ship.ion_maneuver, false),
        });
    }
    ops
}
