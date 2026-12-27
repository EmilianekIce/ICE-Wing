//! Kod per karta (PLAN.md P-D14 pkt 8): identyfikatory zdolności, których nie da się zapisać
//! słownikiem programu karty (`crate::ability`), i ich rozdzielnia (krok P.13.5). Karta z kodem
//! nadal ma wpis w danych (wyzwalacz, koszt, cele); `Special(..)` jest krokiem albo warunkiem
//! tego wpisu. Implementacje w `pilots.rs` (Aurra Sing, Maul) i `conditions.rs` (tajne stany
//! Zam Wesell); karty uszkodzeń zostają w `rules\damage.rs`.
//!
//! Sygnatury (P-D14 pkt 8, dopasowane do przebiegów z P.13.1): krok [`exec`] dostaje stan,
//! skutki i indeks ramki przebiegu i zwraca `Flow` (dalej, przebieg potomny, czekanie, koniec);
//! wejście gracza dla czekania `Wait::Special` idzie przez [`input`]; warunek [`cond`] czyta
//! tylko stan i źródło zdolności. Kod per karta nie czyta niczego poza `GameState` i
//! przebiegiem.
//!
//! Pochodzenie: sam enum i rozdzielnia, bez logiki zasad; implementacje portowane z FlyCasual
//! (MIT, commit c5ed93ae, `NOTICE`) mają nagłówek pochodzenia w swoich plikach.
//!
//! Osobny plik, żeby dopisywanie kart nie kolidowało z ogonami enumów słownika. Nowe warianty
//! tylko na końcu (stan i zapis kodują je numerem).

mod conditions;
mod pilots;

pub use conditions::{ZAM_WESELL_SECRETS, secret_commit};

use serde::{Deserialize, Serialize};

use crate::action::{AbilityDeny, AbilityInput, ActionError};
use crate::geometry::ObjectId;
use crate::state::{GameState, PlayerId};

use super::Effects;
use super::ability::AbilityRef;
use super::ability::steps_basic::Flow;

/// Zdolność (albo jej nietypowa część) zaimplementowana kodem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SpecialId {
    /// Zam Wesell (pilot i załoga): "During the System Phase, you may assign 1 of your secret
    /// conditions to yourself facedown: You Should Thank Me / You'd Better Mean Business."
    /// Krok: czeka na commit tożsamości właściciela (`AbilityInput::Commit`), stan dostaje
    /// kartę zakrytą (`conditions.rs`).
    ZamWesellSecretCondition,
    /// Aurra Sing (pilot): "Transfer any number of orange and red tokens between those two
    /// ships." (pytanie tak/nie o każdy żeton `Target(0)` i `Target(1)`; `pilots.rs`).
    AurraSingTransfer,
    /// Maul (pilot): "While you perform a [Coordinate] action, if you choose a ship with an
    /// initiative lower than yours, you may spend 1 [Force]. If you do, treat the action as
    /// white and you may coordinate 1 additional friendly ship with an initiative lower than
    /// yours; each friendly ship you coordinate this way gains 1 strain token." (zwrot kosztu
    /// koloru, dodatkowa koordynacja, strain; `pilots.rs`).
    MaulCoordinate,
    /// Zam Wesell, tajne stany: "Reveal it after you defend." / "At the end of the Engagement
    /// Phase, if this card is facedown and you are in an enemy ship's firing arc, you may
    /// reveal this card." Krok: czeka na klucz i nonce (`AbilityInput::Reveal`).
    ZamWesellReveal,
    /// Warunek: statek tej karty ma zakrytą tajną kartę stanu jej właściciela.
    ZamWesellFacedown,
    /// Warunek: statek tej karty ma tajną kartę stanu jej właściciela (zakrytą albo odkrytą).
    ZamWesellAssigned,
    /// Zam Wesell, tajne stany: "At the start of the System Phase, remove this condition."
    /// Krok: zdjęcie kart zakrytych i odkrytych z zestawu ze statku tej karty.
    ZamWesellCleanup,
}

/// Krok `Special(id)` na ramce `i` wierzchu stosu.
pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, i: usize, id: SpecialId) -> Flow {
    match id {
        SpecialId::AurraSingTransfer => pilots::aurra_sing(state, i),
        SpecialId::MaulCoordinate => pilots::maul(state, i),
        SpecialId::ZamWesellSecretCondition
        | SpecialId::ZamWesellReveal
        | SpecialId::ZamWesellCleanup => conditions::exec(state, fx, i, id),
        // Warunki użyte jako krok: nic.
        SpecialId::ZamWesellFacedown | SpecialId::ZamWesellAssigned => Flow::Next,
    }
}

/// Warunek `Cond::Special(id)` zdolności `src` właściciela `owner`.
pub(crate) fn cond(st: &GameState, src: AbilityRef, owner: PlayerId, id: SpecialId) -> bool {
    match id {
        SpecialId::ZamWesellFacedown | SpecialId::ZamWesellAssigned => {
            conditions::cond(st, src, owner, id)
        }
        // Kroki użyte jako warunek: fałsz.
        _ => false,
    }
}

/// Wejście gracza dla `Wait::Special` (ramka `i`); błąd = odmowa, stan odrzuca reducer.
pub(crate) fn input(
    state: &mut GameState,
    fx: &mut Effects,
    i: usize,
    id: SpecialId,
    ship: ObjectId,
    data: u32,
    inp: &AbilityInput,
) -> Result<Flow, ActionError> {
    match id {
        SpecialId::ZamWesellSecretCondition | SpecialId::ZamWesellReveal => {
            conditions::input(state, fx, i, id, ship, data, inp)
        }
        _ => Err(ActionError::AbilityDenied {
            reason: AbilityDeny::BadInput,
        }),
    }
}
