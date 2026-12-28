//! Klasy żetonów: kolor, kształt, czy znikają w fazie końcowej (krok 10c.2), oraz skutki
//! żetonów przy nałożeniu i jonizacja (krok 12a).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Tokens\*.cs`, `TargetLocksRule.cs`,
//! `JamRule.cs`, `WeaponsDisabledRule.cs`, `IonizationRule.cs`, `Editions\SecondEdition.cs`
//! (sekcja 5 i 4.10-4.13 docs/flycasual-port.md; tabela XWA w docs/rules-notes.md p. 10 i 15).
//!
//! Gałęzie: TOK-3 (tabela klas), END-5 (żetony tymczasowe znikają w fazie końcowej), JAM-5
//! (zagłuszenie bez skutku zostaje do fazy końcowej), DIS-2 (rozbrojenie znika), TRB-6
//! (promień ściągający znika; zgodne z RR "Green and orange tokens are removed during the End
//! Phase", docs/rules-notes.md p. 15, P3). W FlyCasual "tymczasowy" to pole klasy żetonu
//! (`Temporary`); u nas wynika z koloru: zielone i pomarańczowe są okrągłe i znikają.
//!
//! Krok 12a (skutki żetonów, klasa (a) przy nałożeniu: `AddToken`, żeton z `UseAbility` albo
//! z `PerformAction`; [`gained`]):
//! - JAM-2 (`JamRule.cs:79-87, 97-117`): statek dostaje żeton zagłuszenia, a ma zielony żeton
//!   albo namierzenie -> zobowiązanie `ChoiceKind::Jam` gracza, który dał żeton (RR JAM:
//!   wybiera "the player whose effect caused the ship to gain the jam token"); rozwiązuje je
//!   akcja `ResolveJam` ([`resolve_jam`]). Jedno zobowiązanie na każdy żeton (jak FlyCasual).
//! - JAM-3, XWA (RR JAM; docs/rules-notes.md p. 10): zagłuszony statek, który zdobywa zielony
//!   żeton albo namierzenie, od razu je traci i zdejmuje 1 zagłuszenie. FlyCasual (`:88-94`)
//!   otwiera tu znowu wybór; RR nie daje wyboru, więc automat.
//! - JAM-4 (`SecondEdition.cs:259-262`): zagłuszalne są zielone żetony i własne namierzenia;
//!   promień ściągający nie ([`jammable`]).
//! - ION-1 (`IonizationRule.cs:83-87`, `SecondEdition.cs:69-81`): zjonizowany = żetonów jonu
//!   co najmniej mały 1, średni 2, duży 3 ([`ion_threshold`]).
//! - XWA (RR ION): zjonizowany nie zdobywa ani nie utrzymuje namierzeń; zjonizowanie zrywa
//!   wszystkie jego namierzenia (FlyCasual tej gałęzi nie ma).
//! - ION-2, ION-3, XWA (RR ION, docs/rules-notes.md p. 10 i 15: "zmienić"): zjonizowany statek
//!   ma tarczę i ją odsłania (bez wyjątku w `can_advance`; FlyCasual nie daje mu tarczy);
//!   w aktywacji zamiast manewru z tarczy wykonuje manewr jonowy: niebieski, prędkość 1, prosto
//!   albo łuk w kierunku z tarczy, stop jako prosto 1 ([`maneuver_run`], [`ion_maneuver`]).
//! - ION-4 (`IonizationRule.cs:53-81`): po manewrze jonowym wszystkie żetony jonu znikają, w
//!   tym samym wpisie co manewr ([`after_ion_maneuver`]; RR: "na końcu aktywacji"). Znacznik
//!   `Ship::ion_maneuver` trzyma ograniczenie ION-5 do końca fazy aktywacji (`rules\actions.rs`).
//! - DIS-1 (`WeaponsDisabledRule.cs:24-31`): rozbrojony nie atakuje; [`disarmed`] liczy także
//!   pelerynę (RR CLOAK: "It is disarmed"). Odrzucenie `Engage` należy do etapu 11
//!   (`rules\targeting.rs`, PLAN.md etap 11); tu tylko funkcja.

use crate::action::{ActionError, Event};
use crate::geometry::{BaseSize, Maneuver, ObjectId};
use crate::reducer::{add_token, remove_token};
use crate::squad::Difficulty;
use crate::state::{
    ChoiceKind, GameState, Pending, PendingKind, Phase, PlayerId, Ship, Token, UndoOp,
};

use super::{Effects, ManeuverRun, Replaced, substitute};

/// Kolor żetonu (RR TOKENS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenColor {
    Green,
    Orange,
    Red,
    Blue,
}

/// Kształt żetonu: okrągłe (zielone, pomarańczowe) i rombowe (czerwone, niebieskie).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenShape {
    Circular,
    Square,
}

/// Kolor żetonu. `Lock` u nas leży na statku namierzającym, więc odpowiada niebieskiemu
/// żetonowi namierzenia z FlyCasual (`BlueTargetLockToken.cs`); czerwona połówka leży na celu
/// i nie ma osobnego żetonu w stanie.
pub fn color(token: Token) -> TokenColor {
    match token {
        // FocusToken.cs, EvadeToken.cs, CalculateToken.cs, Reinforce*Token.cs.
        Token::Focus
        | Token::Evade
        | Token::Calculate
        | Token::ReinforceFore
        | Token::ReinforceAft => TokenColor::Green,
        // JamToken.cs, WeaponsDisabledToken.cs, TractorBeamToken.cs.
        Token::Jam | Token::Disarm | Token::Tractor => TokenColor::Orange,
        // StressToken.cs, StrainToken.cs, DepleteToken.cs, IonToken.cs.
        Token::Stress | Token::Strain | Token::Deplete | Token::Ion => TokenColor::Red,
        // CloakToken.cs, BlueTargetLockToken.cs.
        Token::Cloak | Token::Lock { .. } => TokenColor::Blue,
    }
}

/// Kształt żetonu (z koloru, RR TOKENS).
pub fn shape(token: Token) -> TokenShape {
    match color(token) {
        TokenColor::Green | TokenColor::Orange => TokenShape::Circular,
        TokenColor::Red | TokenColor::Blue => TokenShape::Square,
    }
}

/// Żeton znika w fazie końcowej (okrągły: zielony albo pomarańczowy; END-5, TOK-3).
pub fn removed_in_end_phase(token: Token) -> bool {
    shape(token) == TokenShape::Circular
}

/// Kolejność zdejmowania w fazie końcowej: najpierw zielone, potem pomarańczowe (RR END PHASE,
/// docs/rules-notes.md p. 1). Żetony, które nie znikają, mają `None`.
pub fn end_phase_order(token: Token) -> Option<u8> {
    match color(token) {
        TokenColor::Green => Some(0),
        TokenColor::Orange => Some(1),
        TokenColor::Red | TokenColor::Blue => None,
    }
}

// --- Krok 12a: skutki żetonów ----------------------------------------------------------------

/// Próg jonizacji wg rozmiaru bazy (ION-1, RR ION).
pub const fn ion_threshold(size: BaseSize) -> u16 {
    match size {
        BaseSize::Small => 1,
        BaseSize::Medium => 2,
        BaseSize::Large => 3,
    }
}

/// Statek zjonizowany (ION-1).
pub fn ionized(ship: &Ship) -> bool {
    ship.token_count(Token::Ion) >= ion_threshold(ship.size)
}

/// Statek "tractored": co najmniej tyle żetonów promienia ściągającego, ile wymaga rozmiar
/// bazy (RR TRACTOR: mały 1, średni 2, duży 3; ten sam próg co jonizacja). Krok 12b.2:
/// -1 kość obrony (TRB-1).
pub fn tractored(ship: &Ship) -> bool {
    ship.token_count(Token::Tractor) >= ion_threshold(ship.size)
}

/// Statek zagłuszony: co najmniej jeden żeton zagłuszenia (RR JAM).
pub fn jammed(ship: &Ship) -> bool {
    ship.token_count(Token::Jam) > 0
}

/// Statek z peleryną (RR CLOAK).
pub fn cloaked(ship: &Ship) -> bool {
    ship.token_count(Token::Cloak) > 0
}

/// Statek rozbrojony: żeton rozbrojenia albo peleryna (DIS-1, RR DISARMED, RR CLOAK). Nie
/// atakuje; w walce nadal "angażuje się" (`Pass`).
pub fn disarmed(ship: &Ship) -> bool {
    ship.token_count(Token::Disarm) > 0 || cloaked(ship)
}

/// Żeton, który zagłuszenie może zdjąć: zielony albo własne namierzenie (JAM-4).
pub fn jammable(token: Token) -> bool {
    color(token) == TokenColor::Green || matches!(token, Token::Lock { .. })
}

fn has_jammable(ship: &Ship) -> bool {
    ship.tokens.keys().any(|t| jammable(*t))
}

/// Manewr jonowy dla manewru `m` z tarczy (RR ION): prędkość 1, łuk w kierunku manewru albo
/// prosto (także z manewru bez kierunku, np. stop i K-turn).
pub fn ion_maneuver(m: Maneuver) -> Maneuver {
    match m.direction {
        Some(d) => Maneuver::bank(d, 1),
        None => Maneuver::straight(1),
    }
}

/// Manewr faktycznie wykonywany przez `ExecuteManeuver`/`ExecuteManeuverAs` statku `ship`:
/// zjonizowany statek przy swojej aktywacji (faza aktywacji, jeszcze nieaktywowany) wykonuje
/// niebieski manewr jonowy (ION-3, XWA), inaczej zamiana na "stress maneuver" z 10c.2
/// ([`substitute`], `keep_red` jak tam). Jonizacja liczy się w chwili wykonania (RR: statek, który przestał być
/// zjonizowany, aktywuje się normalnie).
pub fn maneuver_run(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    maneuver: Maneuver,
    difficulty: Difficulty,
    keep_red: bool,
) -> ManeuverRun {
    if state.phase == Phase::Activation && !ship.activated && ionized(ship) {
        return ManeuverRun {
            maneuver: ion_maneuver(maneuver),
            difficulty: Difficulty::Blue,
            replaced: Some(Replaced::Ion),
        };
    }
    let (maneuver, difficulty) = super::ability::steps_move::swap(state, id, maneuver, difficulty);
    if difficulty == Difficulty::Purple
        && super::ability::hooks::spendable_force(state, id, ship) == 0
    {
        return ManeuverRun {
            maneuver: super::maneuver::STRESS_MANEUVER,
            difficulty: Difficulty::White,
            replaced: Some(Replaced::PurpleWithoutForce),
        };
    }
    let keep_red = keep_red
        || (difficulty == Difficulty::Red
            && ship.token_count(Token::Stress) > 0
            && super::maneuver::red_while_stressed(state, id, ship, maneuver));
    substitute(ship, maneuver, difficulty, keep_red)
}

/// ION-4: po manewrze jonowym statek zdejmuje wszystkie żetony jonu i dostaje znacznik
/// `Ship::ion_maneuver` (ION-5 do końca fazy aktywacji).
pub(crate) fn after_ion_maneuver(
    state: &mut GameState,
    id: ObjectId,
    run: &ManeuverRun,
    fx: &mut Effects,
) {
    if run.replaced != Some(Replaced::Ion) {
        return;
    }
    let Some(ship) = state.ships.get_mut(&id) else {
        return;
    };
    for _ in 0..ship.token_count(Token::Ion) {
        lose(ship, id, Token::Ion, fx);
    }
    if !ship.ion_maneuver {
        ship.ion_maneuver = true;
        fx.ops.push(UndoOp::IonManeuver { ship: id });
    }
}

/// +1 żeton bez automatów (przepełnienie licznika: bez zmiany, `false`).
pub(super) fn gain(ship: &mut Ship, id: ObjectId, token: Token, fx: &mut Effects) -> bool {
    match add_token(ship, token) {
        Some(count) => {
            fx.ops.push(UndoOp::TokenAdded { ship: id, token });
            fx.events.push(Event::TokenAdded {
                ship: id,
                token,
                count,
            });
            true
        }
        None => false,
    }
}

/// -1 żeton, jeśli jest.
pub(super) fn lose(ship: &mut Ship, id: ObjectId, token: Token, fx: &mut Effects) {
    if let Some(count) = remove_token(ship, token) {
        fx.ops.push(UndoOp::TokenRemoved { ship: id, token });
        fx.events.push(Event::TokenRemoved {
            ship: id,
            token,
            count,
        });
    }
}

/// Zerwanie wszystkich namierzeń, które statek utrzymuje.
pub(super) fn break_locks(ship: &mut Ship, id: ObjectId, fx: &mut Effects) {
    let locks: Vec<(Token, u16)> = ship
        .tokens
        .iter()
        .filter(|(t, _)| matches!(t, Token::Lock { .. }))
        .map(|(t, n)| (*t, *n))
        .collect();
    for (t, n) in locks {
        for _ in 0..n {
            lose(ship, id, t, fx);
        }
    }
}

/// Skutki żetonu `token`, który statek `id` właśnie dostał (licznik już podniesiony, wpis
/// `TokenAdded` już w `fx`); `actor` = gracz, którego efekt dał żeton. Kolejność: jonizacja
/// blokuje namierzenie, zagłuszenie (JAM-2, JAM-3), zjonizowanie zrywa namierzenia.
pub(crate) fn gained(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    token: Token,
    fx: &mut Effects,
) {
    if token == Token::Tractor {
        super::ability::steps_move::queue_tractor(state, actor, id, 1, fx);
        return;
    }
    // Disruptor prevents the gain itself, including any subsequent triggers.
    if token == Token::Jam
        && state.ship(id).is_some_and(|s| {
            super::ability::hooks::last(state, id, s, |h| {
                (*h == crate::ability::Hook::NoJamToken).then_some(())
            })
            .is_some()
        })
    {
        if let Some(s) = state.ships.get_mut(&id) {
            remove_token(s, token);
        }
        if let Some(pos) = fx
            .events
            .iter()
            .rposition(|e| matches!(e,Event::TokenAdded{ship,token:Token::Jam,..} if *ship==id))
        {
            fx.events.remove(pos);
        }
        if let Some(pos) = fx
            .ops
            .iter()
            .rposition(|op| matches!(op,UndoOp::TokenAdded{ship,token:Token::Jam} if *ship==id))
        {
            fx.ops.remove(pos);
        }
        return;
    }
    let Some(ship) = state.ships.get_mut(&id) else {
        return;
    };
    if token == Token::Cloak && state.mission.towing(id).is_some() {
        lose(ship, id, token, fx);
        return;
    }
    // RR ION: zjonizowany nie zdobywa namierzeń (nie ma też skutku zagłuszenia).
    if matches!(token, Token::Lock { .. }) && ionized(ship) {
        lose(ship, id, token, fx);
        return;
    }
    let mut choice = false;
    if token == Token::Jam {
        // JAM-2: wybór zagłuszającego, o ile jest co zdjąć (JAM-5: inaczej żeton zostaje).
        choice = has_jammable(ship);
    } else if jammable(token) && jammed(ship) {
        // JAM-3 (XWA): zdobyty żeton albo namierzenie znika od razu, potem 1 zagłuszenie.
        lose(ship, id, token, fx);
        lose(ship, id, Token::Jam, fx);
    }
    // RR ION: zjonizowanie zrywa wszystkie namierzenia statku.
    if token == Token::Ion && ionized(ship) {
        break_locks(ship, id, fx);
    }
    if choice {
        let item = Pending {
            owner: actor,
            ship: id,
            kind: PendingKind::Choice {
                choice: ChoiceKind::Jam,
            },
        };
        let index = u16::try_from(state.pending.len()).unwrap_or(u16::MAX);
        state.pending.push(item.clone());
        fx.ops.push(UndoOp::Pending {
            item,
            index,
            added: true,
        });
        fx.events.push(Event::Jammed {
            ship: id,
            by: actor,
        });
    }
}

/// `ResolveJam`: pierwsze zobowiązanie zagłuszenia statku `id` należące do `actor`. `token`
/// (zielony albo namierzenie statku) znika razem z jednym żetonem zagłuszenia (JAM-2). `None`
/// tylko wtedy, gdy nie ma czego zdjąć (statek stracił żetony albo zagłuszenie po powstaniu
/// zobowiązania; JAM-5). Skutek główny wpisu cofania: zobowiązanie wraca na swoje miejsce.
pub(crate) fn resolve_jam(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    token: Option<Token>,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let jam = PendingKind::Choice {
        choice: ChoiceKind::Jam,
    };
    let index = state
        .pending
        .iter()
        .position(|p| p.owner == actor && p.ship == id && p.kind == jam)
        .ok_or(ActionError::NoJamChoice { ship: id })?;
    let ship = state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))?;
    let can_remove = jammed(ship) && has_jammable(ship);
    let ok = match token {
        Some(t) => can_remove && jammable(t) && ship.token_count(t) > 0,
        None => !can_remove,
    };
    if !ok {
        return Err(ActionError::InvalidJamChoice { ship: id });
    }
    let mut fx = Effects {
        events: vec![Event::JamResolved { ship: id, token }],
        ops: Vec::new(),
    };
    if let Some(t) = token {
        lose(ship, id, t, &mut fx);
        lose(ship, id, Token::Jam, &mut fx);
    }
    let item = state.pending.remove(index);
    fx.ops.insert(
        0,
        UndoOp::Pending {
            item,
            index: u16::try_from(index).unwrap_or(u16::MAX),
            added: false,
        },
    );
    Ok((fx.events, fx.ops))
}
