//! Automaty koloru manewru: stres, Moc, strain, deplete (krok 10c.2).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Rules\RulesList\StressRule.cs`,
//! `PurpleManeuversRule.cs`, `StrainRule.cs`, `DepleteRule.cs`,
//! `Phases\SubPhases\MovementExecutionSubPhase.cs` (gałęzie STR-*, PUR-*, STN-*, DEP-* w
//! docs/flycasual-port.md; odstępstwa XWA wg docs/rules-notes.md p. 3-5 i 15).
//!
//! Kolejność w jednym wpisie `ExecuteManeuver`/`ExecuteManeuverAs` (docs/flycasual-port.md,
//! sekcja 2): kolor manewru -> zamiana na "stress maneuver" ([`substitute`]) -> ruch (także
//! częściowy) -> krok "Check Difficulty" ([`check_difficulty`]). Wszystko klasy (a): skutek
//! kliknięcia gracza, bez pytań, cofany jednym `Undo`.
//!
//! Gałęzie:
//! - STR-6 (`MovementExecutionSubPhase.cs:41-47`): czerwony przy stresie -> biały prosty 2,
//!   bez nowego stresu (RR STRESS). Wyjątki z kart (STR-8) realizuje hak
//!   `RedWhileStressed` albo `keep_red` dla ręcznych manewrów zamiennych.
//! - STR-7 (`:49-53`): fioletowy przy Mocy 0 -> biały prosty 2, bez wydania Mocy (RR ACTIONS).
//! - STR-1, PUR-2 (`StressRule.cs:15`, `PurpleManeuversRule.cs:11`): w FlyCasual statek poza
//!   matą pomija stres i Moc. RR FLEE rozliczamy w reducerze przed trudnością.
//!   Poza rozstawieniem wylot kończy manewr, zaś SLAM poza matę kończy się porażką.
//! - STR-2 (`StressRule.cs:34-46`): czerwony -> +1 stres; STR-3 (`:47-59`): niebieski -> -1
//!   stres, jeśli jest; STR-4 (`:60-62`): biały i fioletowy bez zmiany stresu.
//! - PUR-1 (`PurpleManeuversRule.cs:9-29`): fioletowy -> -1 Moc.
//! - STN-3 (`StrainRule.cs:55-74`), DEP-3 (`DepleteRule.cs:38-52`): niebieski -> -1 strain i
//!   -1 deplete, jeśli są (RR MANEUVER, docs/rules-notes.md p. 4).
//! - Ruch częściowy (najechanie) i ruch zablokowany to nadal wykonany manewr (RR OVERLAP,
//!   docs/rules-notes.md p. 7): automaty działają tak samo.

use super::tokens::{gain, lose};
use crate::geometry::{BaseSize, Bearing, Maneuver, ManeuverExtra, ObjectId, Pose, ship_shape};
use crate::squad::Difficulty;
use crate::state::{Counter, DamageKind, GameState, Ship, Token};

use super::Effects;
use super::damage::crit_count;

/// Pół boku maty (914,4 mm) w mm.
const MAT_HALF_MM: f64 = 457.2;
/// Tolerancja przy krawędzi maty (mm): baza stykająca się z krawędzią jest na macie.
const EDGE_EPS: f64 = 1e-6;

/// Powód zamiany manewru na "stress maneuver" (biały prosty 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replaced {
    /// Czerwony manewr statku ze stresem (STR-6).
    RedWhileStressed,
    /// Fioletowy manewr statku bez Mocy (STR-7).
    PurpleWithoutForce,
    /// Statek zjonizowany: niebieski manewr jonowy zamiast manewru z tarczy (RR ION, krok 12a;
    /// `rules\tokens.rs`).
    Ion,
}

/// Manewr faktycznie wykonany przez `ExecuteManeuver`/`ExecuteManeuverAs` (w zdarzeniu
/// `Event::Moved`): po zamianie; `difficulty` to kolor wykonanego manewru.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManeuverRun {
    pub maneuver: Maneuver,
    pub difficulty: Difficulty,
    /// Manewr zamieniony na biały prosty 2 (z jakiego powodu); `None` = bez zamiany.
    pub replaced: Option<Replaced>,
}

/// Manewr wykonywany zamiast czerwonego przy stresie i fioletowego bez Mocy.
pub const STRESS_MANEUVER: Maneuver = Maneuver::straight(2);

/// Kolor manewru z tarczy zapisanej w karcie statku (stan, nie paczka). Manewr spoza tarczy
/// i statek bez karty: biały. Odkryta karta Damaged Engine (krok 12b.5; FlyCasual
/// `DamagedEngine.cs:37-46`, `GenericMovement.cs:383-395`; XWA "Increase the difficulty of your
/// turn maneuvers ([Turn Left] and [Turn Right])"): skręt bez odmian o stopień trudniejszy
/// (niebieski -> biały -> czerwony); czerwony i fioletowy bez zmian (RR DIFFICULTY).
pub fn dial_difficulty(ship: &Ship, maneuver: Maneuver) -> Difficulty {
    difficulty(None, ship, maneuver)
}

/// RR FAQ, Cova Nell oraz Hera. Odsłonięty symbol ma kolor z tarczy.
pub(super) fn printed_difficulty(ship: &Ship, maneuver: Maneuver) -> Difficulty {
    ship.card
        .as_ref()
        .and_then(|c| c.dial.iter().find(|d| d.maneuver == maneuver.on_dial()))
        .map_or(Difficulty::White, |d| d.difficulty)
}

/// Trudność przy wykonaniu przed zamianą za stres lub jony.
pub fn maneuver_difficulty(st: &GameState, id: ObjectId, maneuver: Maneuver) -> Difficulty {
    st.ship(id).map_or(Difficulty::White, |ship| {
        difficulty(Some((st, id)), ship, maneuver)
    })
}

/// O wyborze ustawienia decyduje manewr po zamianach z kart, jonów i stresu.
/// Sam wybór nie zmienia tarczy, jej koloru ani zobowiązania z Planning.
pub fn tallon_run(st: &GameState, id: ObjectId) -> Option<ManeuverRun> {
    let m = st.dials.get(&id).filter(|d| !d.executed)?.revealed?;
    let ship = st.ship(id).filter(|s| !s.activated)?;
    let run = super::maneuver_run(st, id, ship, m, maneuver_difficulty(st, id, m), false);
    run.maneuver.tallon_offset().map(|_| run)
}

/// RR 1.4.6, FAQ s. 36. Jeżeli choć jedna pozycja jest wolna, gracz
/// nie może celowo wymusić częściowego skrętu. Sprawdzenie po potwierdzeniu.
pub(crate) fn check_tallon(
    st: &GameState,
    id: ObjectId,
    m: Maneuver,
) -> Result<(), crate::ActionError> {
    use crate::geometry::{MoveKind, RollOffset};
    let Some(chosen) = m.tallon_offset() else {
        return Ok(());
    };
    if super::resolve_ship_move(st, id, m)?.kind != MoveKind::Full {
        for offset in [
            RollOffset::Center,
            RollOffset::Forward,
            RollOffset::Backward,
        ] {
            if offset != chosen
                && super::resolve_ship_move(st, id, m.with_tallon_offset(offset))?.kind
                    == MoveKind::Full
            {
                return Err(super::RuleError::TallonOverlap.into());
            }
        }
    }
    Ok(())
}

/// Uprawnienie dotyczy konkretnego manewru, także wykonywanego w akcji SLAM.
/// Trudność zawiera już skutki kart i uszkodzeń. Jonizacja ma pierwszeństwo.
pub(super) fn red_while_stressed(
    st: &GameState,
    id: ObjectId,
    ship: &Ship,
    maneuver: Maneuver,
) -> bool {
    use super::ability::{MomentManeuver, RunCtx, hooks};
    use crate::ability::Hook;
    let mut ctx = RunCtx {
        maneuver: Some(MomentManeuver {
            maneuver,
            difficulty: Difficulty::Red,
            full: false,
        }),
        ..Default::default()
    };
    let mut permitted = false;
    hooks::visit_ctx(
        st,
        id,
        ship,
        &mut ctx,
        |h| (*h == Hook::RedWhileStressed).then_some(()),
        |_, _, _| permitted = true,
    );
    permitted
}

fn difficulty(game: Option<(&GameState, ObjectId)>, ship: &Ship, maneuver: Maneuver) -> Difficulty {
    use super::ability::{MomentManeuver, RunCtx, hooks};
    use crate::ability::Hook;
    use Difficulty::*;
    let printed = printed_difficulty(ship, maneuver);
    if printed == Purple {
        return Purple;
    }
    let basic = maneuver.extra == ManeuverExtra::None && maneuver.speed > 0;
    let mut delta = if basic && maneuver.bearing == Bearing::Turn {
        crit_count(ship, DamageKind::DamagedEngine) as i64
    } else {
        0
    };
    let rank = |d| match d {
        Blue => 0i64,
        White => 1,
        Red => 2,
        Purple => unreachable!(),
    };
    let mut base = printed;
    if let Some((st, id)) = game {
        let mut ctx = RunCtx {
            maneuver: Some(MomentManeuver {
                maneuver,
                difficulty: printed,
                full: false,
            }),
            ..Default::default()
        };
        // Wszystkie filtry badają ten sam kolor. Para czerwony→biały i biały→niebieski
        // na jednej karcie obniża trudność tylko raz.
        hooks::visit_ctx(
            st,
            id,
            ship,
            &mut ctx,
            |h| match h {
                Hook::DialColor {
                    bearing,
                    speed,
                    from,
                    to,
                } if *to != Purple
                    && bearing.is_none_or(|b| basic && b == maneuver.bearing)
                    && speed.is_none_or(|(lo, hi)| (lo..=hi).contains(&maneuver.speed))
                    && from.is_none_or(|d| d == printed) =>
                {
                    Some(Some((*from, *to)))
                }
                Hook::DialDifficulty => Some(None),
                _ => None,
            },
            |change, n, _| match change {
                Some((None, to)) => base = to,
                Some((Some(from), to)) => delta += rank(to) - rank(from),
                None => delta += i64::from(n),
            },
        );
    }
    match rank(base) + delta {
        ..=0 => Blue,
        1 => White,
        _ => Red,
    }
}

/// Zamiana manewru przed ruchem (STR-6, STR-7): czerwony przy stresie i fioletowy przy Mocy 0
/// stają się białym prostym 2. `keep_red` (krok 12b.5, `ExecuteManeuverAs::keep_red`, zdolność
/// karty "You can execute red maneuvers even while stressed", np. Sickening Maneuver "Sicko"):
/// czerwony przy stresie zostaje czerwony (stres +1 jak zwykle w "Check Difficulty").
pub fn substitute(
    ship: &Ship,
    maneuver: Maneuver,
    difficulty: Difficulty,
    keep_red: bool,
) -> ManeuverRun {
    let replaced = match difficulty {
        Difficulty::Red if !keep_red && ship.token_count(Token::Stress) > 0 => {
            Some(Replaced::RedWhileStressed)
        }
        Difficulty::Purple if ship.counter(Counter::Force) == 0 => {
            Some(Replaced::PurpleWithoutForce)
        }
        _ => None,
    };
    match replaced {
        Some(_) => ManeuverRun {
            maneuver: STRESS_MANEUVER,
            difficulty: Difficulty::White,
            replaced,
        },
        None => ManeuverRun {
            maneuver,
            difficulty,
            replaced: None,
        },
    }
}

/// Baza statku wystaje poza matę (FlyCasual `Board.IsOffTheBoard`: punkty krawędzi podstawki).
pub fn off_mat(pose: Pose, size: BaseSize) -> bool {
    ship_shape(pose, size).parts().first().is_some_and(|base| {
        base.points()
            .iter()
            .any(|p| p.x.abs() > MAT_HALF_MM + EDGE_EPS || p.y.abs() > MAT_HALF_MM + EDGE_EPS)
    })
}

/// Pełny czerwony ruch może mieć osobne okno przed sprawdzeniem koloru.
/// W kolejce wyprzedza ono skutki przeszkód i karty „po manewrze”.
pub(crate) fn check_after_moving(
    state: &mut GameState,
    id: ObjectId,
    run: &ManeuverRun,
    fx: &mut Effects,
) {
    use super::ability::{self, MomentManeuver, Queued, RunCtx};
    use crate::ability::{Step, Window};
    if run.difficulty==Difficulty::Red && state.phase!=crate::state::Phase::Setup
        && fx.events.iter().any(|e| matches!(e,crate::Event::Moved{ship,kind:crate::geometry::MoveKind::Full,..} if *ship==id))
        && state.abilities.queue.len()<ability::MAX_QUEUE
        && let Some(src)=ability::movement_window(state,id,Window::BeforeDifficulty)
        && let Some(owner)=state.unit_owner(id)
    {
        state.abilities.queue.push(Queued { src,owner,
            ctx: RunCtx{maneuver:Some(MomentManeuver{maneuver:run.maneuver,difficulty:run.difficulty,full:true}),..Default::default()},
            steps: Some(vec![Step::ReviewMotion,Step::CheckRedDifficulty]),
        });
    } else {
        check_difficulty(state,id,run,fx);
    }
}

/// Krok "Check Difficulty" po ruchu statku `id` (stan ma już pozę po ruchu): skutki koloru
/// wykonanego manewru, dopisywane do zdarzeń i odwróceń wpisu manewru.
pub(crate) fn check_difficulty(
    state: &mut GameState,
    id: ObjectId,
    run: &ManeuverRun,
    fx: &mut Effects,
) {
    let clear_stress = run.difficulty == Difficulty::Blue
        && super::ability::hooks::can_remove(state, id, Token::Stress);
    let Some(ship) = state.ships.get_mut(&id) else {
        return;
    };
    match run.difficulty {
        Difficulty::Red => {
            gain(ship, id, Token::Stress, fx);
        }
        Difficulty::Blue => {
            if clear_stress {
                lose(ship, id, Token::Stress, fx);
            }
            lose(ship, id, Token::Strain, fx);
            lose(ship, id, Token::Deplete, fx);
        }
        Difficulty::Purple => {
            fx.spend_force(ship, id, 1);
        }
        _ => {}
    }
    if state
        .abilities
        .timed
        .iter()
        .any(|rule| rule.ship == id && rule.hook == crate::ability::Hook::StopAndStress)
    {
        gain(ship, id, Token::Stress, fx);
    }
    // R0 przydziela strain dopiero po zdjęciu wcześniejszego za niebieski manewr.
    if state
        .abilities
        .timed
        .iter()
        .any(|rule| rule.ship == id && rule.hook == crate::ability::Hook::StrainAfterDifficulty)
        && let Some(ship) = state.ships.get_mut(&id)
    {
        gain(ship, id, Token::Strain, fx);
    }
}
