//! Granica zwykłej partii i narzędzi do budowy pozycji testowych.
//! Pochodzenie reguł akcji i kolejności jak w actions.rs oraz initiative.rs
//! (FlyCasual, Sandrem, MIT, c5ed93ae, NOTICE), z decyzjami projektu i RR XWA.
//!
//! Te blokady uzupełniają walidację reducera. Stare skrypty testowe ustawiają
//! pozycje, fazy, żetony i wyniki wprost, więc odtwarzanie ich logów pozostaje
//! możliwe. Przy zwykłej grze sekwencer sprawdza każdą intencję obu stron.

use super::{RuleError, ability, activation};
use crate::ability::{ActionFilter, Ev, ShipRef, Step, When, Window};
use crate::action::{ActionError, ShipAction};
use crate::geometry::{ActionMove, ObjectId};
use crate::squad::Difficulty;
use crate::state::{ActionKind, Phase, RollSpec, UndoOp};
use crate::{Action, GameState, PlayerId};
use ability::Wait;

fn last_action(st: &GameState) -> Option<&ability::Moment> {
    st.abilities
        .moments
        .iter()
        .rev()
        .find(|m| matches!(m.ev, Ev::ActionPerformed | Ev::ActionFailed))
        .filter(|m| m.ev == Ev::ActionPerformed)
}

fn open_coordinate(st: &GameState) -> Option<(ObjectId, ObjectId)> {
    let m = last_action(st)?;
    let target = m.other?;
    (matches!(m.action, Some((ActionKind::Coordinate, _)))
        && !ability::steps_action::coordinate_handled(st, m))
    .then_some((m.subject, target))
}

pub(super) fn coordinated(st: &GameState, ship: ObjectId) -> bool {
    open_coordinate(st).is_some_and(|(_, target)| target == ship)
}

/// Nadawca i bieżący odbiorca koordynacji. Przy zwykłej akcji decyduje
/// ostatnie zdarzenie, przy kartach (m.in. Squad Leader, Hux, Hondo)
/// sam przebieg wskazuje, który statek ma teraz wybrać akcję.
pub fn coordinate_action(st: &GameState) -> Option<(ObjectId, ObjectId)> {
    let Some(f) = st.abilities.runs.last() else {
        return open_coordinate(st);
    };
    let (_, Wait::Action { ship, .. }) = f.wait.as_ref()? else {
        return None;
    };
    let coordinate = match f.current_step()? {
        Step::Perform {
            action: ActionKind::Coordinate,
            ..
        }
        | Step::GrantAction {
            filter: ActionFilter::GroupCoordinate,
            ..
        } => true,
        Step::GrantAction {
            who: ShipRef::EvOther,
            ..
        } => {
            matches!(f.ctx.action, Some((ActionKind::Coordinate, _)))
        }
        _ => false,
    };
    coordinate.then_some((f.src.ship, *ship))
}

/// Koordynacja albo druga część akcji łączonej mogą przypaść poza kolejką
/// inicjatywy wykonawcy. Rodzaj i kolor akcji sprawdza action_source.
pub(super) fn after_action(st: &GameState, id: ObjectId) -> bool {
    coordinated(st, id) || last_action(st).is_some_and(|m| m.subject == id)
}

/// Okno paska. W tym oknie lista dostępnych ikon może być pusta.
pub fn action_window(st: &GameState, id: ObjectId) -> bool {
    st.activation.is_some_and(|a| a.ship == id)
        || matches!(st.abilities.runs.last().and_then(|f| f.wait.as_ref()),
            Some((_, Wait::Action { ship, .. })) if *ship == id)
        || after_action(st, id)
}

/// W rozgrywce kolejka czeka na zakończenie rozpoczętej aktywacji, także
/// przy równej inicjatywie. Skryptowe pozycje testowe mają luźniejszą kolejkę.
fn activating(st: &GameState) -> Option<ObjectId> {
    if st.phase != Phase::Activation {
        return None;
    }
    activation::unfinished(st)
        .or_else(|| super::pending::first(st))
        .or_else(|| {
            st.dials.iter().find_map(|(&id, d)| {
                (d.revealed.is_some() && !d.executed && st.ship(id).is_some_and(|s| !s.activated))
                    .then_some(id)
            })
        })
}

pub fn live_queue(st: &GameState) -> Vec<super::QueueItem> {
    if st.phase == Phase::Setup {
        return super::deployment::queue(st);
    }
    let mut queue = super::queue(st);
    if let Some(ship) = activating(st) {
        for item in &mut queue {
            item.current = item.ship == ship;
            if item.current {
                item.done = false;
            }
        }
    }
    queue
}

fn activation_order(st: &GameState, action: &Action) -> Result<(), RuleError> {
    let Some(ship) = activating(st) else {
        return Ok(());
    };
    let blocked = match *action {
        Action::DialReveal { ship: id, .. }
        | Action::ExecuteTallon { ship: id, .. }
        | Action::ExecuteManeuver { ship: id, .. } => id != ship,
        Action::NextPhase | Action::Jettison { .. } => true,
        Action::UseCardAbility {
            ship: id,
            card,
            ability,
        } => {
            let src = ability::AbilityRef {
                ship: id,
                card,
                ability,
            };
            ability::spec(st, src).is_some_and(|a| {
                matches!(
                    a.when,
                    When::Window(Window::BeforeActivate | Window::AfterActivate)
                        | When::Phase(Phase::Activation, crate::ability::PhaseAt::End)
                )
            })
        }
        _ => false,
    };
    if !blocked {
        return Ok(());
    }
    Err(if activation::action_required(st).is_some() {
        RuleError::ActionRequired { ship }
    } else {
        RuleError::Pending { ship }
    })
}

fn owned(st: &GameState, actor: PlayerId, id: ObjectId) -> Result<(), ActionError> {
    let s = st.ship(id).ok_or(ActionError::UnknownObject(id))?;
    if s.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    Ok(())
}

/// Po ustawieniu kolejnego statku nie wracamy do poprzedniego, także przez
/// przeciągnięcie, zmianę początkowej pozycji wieżyczki albo cofnięcie.
pub fn setup_window(st: &GameState, actor: PlayerId, id: ObjectId) -> bool {
    st.phase == Phase::Setup
        && st.ship(id).is_some_and(|s| s.owner == actor)
        && (super::deployment::current(st, id) || st.deployed.last() == Some(&id))
}

fn undo(st: &GameState, actor: PlayerId) -> Result<(), RuleError> {
    let Some(entry) = st.player(actor).undo.last() else {
        return Ok(());
    };
    // Gracz, który jeszcze nic nie zrobił w tym ataku, nie może cofnąć
    // własnej wcześniejszej akcji po poznaniu celu i zadeklarowanej broni.
    if st.attack.as_ref().is_some_and(|a| entry.seq < a.seq) {
        return Err(RuleError::AttackInProgress);
    }
    if let Some(UndoOp::Turret { ship, .. }) = entry.ops.first()
        && !setup_window(st, actor, *ship)
    {
        return Err(RuleError::DeployTurn);
    }
    for op in &entry.ops {
        match op {
            // Campaign starts in Planning with both formations already in place.
            UndoOp::Phase {
                from: (Phase::Setup, _),
                ..
            } if st.mission.scenario.is_campaign() => {
                return Err(RuleError::DeployTurn);
            }
            UndoOp::Dial { .. } if st.phase != Phase::Planning || st.first_player.is_some() => {
                return Err(RuleError::FirstPlayerDecided);
            }
            UndoOp::Roll { after: Some(_), .. } => return Err(RuleError::RollResolved),
            UndoOp::Deployed { ship, .. } if !setup_window(st, actor, *ship) => {
                return Err(RuleError::DeployTurn);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Akcja z paska wymaga także jej rzeczywistego koloru. Akcja z nagłówka
/// karty ma własny, sprawdzany przez card_action_check koszt.
/// Zwraca, czy uprawnienie pochodzi z drugiej części akcji łączonej.
pub(super) fn action_source(
    st: &GameState,
    actor: PlayerId,
    ship: ObjectId,
    kind: ActionKind,
    difficulty: Option<Difficulty>,
) -> Result<bool, ActionError> {
    owned(st, actor, ship)?;
    let granted = ability::grant_for(st, ship, Some(kind.into()));
    if granted.is_none() {
        if let Some((ship, _)) = st.abilities.waiting() {
            return Err(RuleError::Pending { ship }.into());
        }
        if st.attack.is_some() {
            return Err(RuleError::AttackInProgress.into());
        }
    }
    if let Some(ship) = super::pending::first(st) {
        return Err(RuleError::Pending { ship }.into());
    }
    let regular = activation::open(st, ship)
        || activation::red_overlap(st, ship, kind)
        || coordinated(st, ship);
    let Some(d) = difficulty else {
        return if granted.is_some() || regular {
            Ok(false)
        } else {
            Err(RuleError::ActionStepClosed { ship }.into())
        };
    };

    let color = super::action_difficulty(st, ship, kind, d);
    let bar = super::action_bar(st, ship);
    let on_bar = bar
        .iter()
        .any(|e| !e.linked && e.kind == kind.into() && e.color == color);
    if let Some((forced, _)) = granted {
        // Any i zwykła koordynacja dają akcję dostępną na tym statku.
        // Wskazany rodzaj z karty może wykraczać poza pasek, np. darmowy
        // obrót wieżyczki. Bez narzuconego koloru stosujemy kolor z paska.
        let specific = matches!(
            st.abilities.runs.last().and_then(|f| f.wait.as_ref()),
            Some((_, Wait::Action { kinds: Some(_), .. }))
        );
        let off_bar = !bar.iter().any(|e| !e.linked && e.kind == kind.into());
        if on_bar || (specific && off_bar && (forced.is_some() || d == Difficulty::White)) {
            return Ok(false);
        }
        return Err(RuleError::ActionSource { ship }.into());
    }
    // RR Linked Action: nie łączymy drugiej części z kolejną. Osobna akcja
    // (także z karty) otwiera własne okno. Gdy rodzaj i kolor są identyczne
    // z akcją zwykłą, najpierw rozpatrujemy wcześniejsze okno łączenia.
    let previous = st
        .abilities
        .moments
        .iter()
        .rev()
        .find(|m| {
            matches!(
                m.ev,
                Ev::ActionPerformed | Ev::ActionFailed | Ev::LinkedAction
            )
        })
        .filter(|m| m.subject == ship && m.ev == Ev::ActionPerformed)
        .and_then(|m| m.action);
    if let Some((first, _)) = previous
        && bar.windows(2).any(|p| {
            !p[0].linked
                && p[0].kind == first.into()
                && p[1].linked
                && p[1].kind == kind.into()
                && p[1].color == color
        })
    {
        return Ok(true);
    }
    if regular && on_bar {
        return Ok(false);
    }
    Err(if regular {
        RuleError::ActionSource { ship }
    } else {
        RuleError::ActionStepClosed { ship }
    }
    .into())
}

fn roll_source(st: &GameState, actor: PlayerId, spec: &RollSpec) -> Result<(), RuleError> {
    let wait = st
        .abilities
        .runs
        .last()
        .and_then(|f| f.wait.as_ref())
        .filter(|(who, _)| *who == actor)
        .map(|(_, w)| w);
    let linked = match *spec {
        RollSpec::FirstPlayer if st.first_player.is_some() => {
            return Err(RuleError::FirstPlayerDecided);
        }
        RollSpec::Damage { ship, .. } => {
            st.attack.as_ref().is_some_and(|a| a.defender == ship)
                || st.reserve.needs_damage() == Some(ship)
                || matches!(wait, Some(Wait::Damage { ship: target, roll: None, .. }) if *target == ship)
        }
        RollSpec::ExposeDamage { ship } => {
            matches!(wait, Some(Wait::Expose { ship: target, roll: None, .. }) if *target == ship)
        }
        RollSpec::Index { .. } => matches!(
            wait,
            Some(Wait::Inspect { .. } | Wait::Repair { .. } | Wait::DealFaceup { .. })
        ),
        RollSpec::Dice { .. } | RollSpec::Reroll { .. } => false,
        // Reducer sprawdza zobowiązanie lub krok, stronę i liczbę kości.
        RollSpec::Attack { .. }
        | RollSpec::Defense { .. }
        | RollSpec::ModReroll { .. }
        | RollSpec::Mission
        | RollSpec::ProtonShot { .. }
        | RollSpec::MissionStrike { .. }
        | RollSpec::FirstPlayer
        | RollSpec::Ability { .. }
        | RollSpec::FriendlyOverlap { .. } => true,
    };
    if linked {
        Ok(())
    } else {
        Err(RuleError::ManualEdit)
    }
}

/// Dodatkowe warunki dla intencji w partii. Po nich należy zawsze wykonać
/// normalną walidację reducerem (łącznie z kosztami i programami kart).
pub fn validate_live(st: &GameState, actor: PlayerId, action: &Action) -> Result<(), ActionError> {
    // Older logs allow corrections of the last deployed ship. Apply the
    // lock only to new intents so those games can still be resumed.
    if let Action::SetPose { object, .. } = action
        && st.phase == Phase::Setup
        && super::deployment::placed(st, *object)
    {
        return Err(RuleError::DeployTurn.into());
    }
    validate_live_entry(st, actor, action, false)
}

/// Tylko przy odtwarzaniu wpisów z formatu 25 obowiązują stare zasady
/// rozstawienia i domyślne pomijanie akcji przy odsłonięciu kolejnej tarczy.
pub(crate) fn validate_live_entry(
    st: &GameState,
    actor: PlayerId,
    action: &Action,
    legacy_setup: bool,
) -> Result<(), ActionError> {
    if matches!(action, Action::Concede) {
        if let Some(&roll) = st.rolls.keys().next() {
            return Err(ActionError::RollPending(roll));
        }
        return super::validate(st, actor, action).map_err(Into::into);
    }
    if matches!(
        action,
        Action::ManualBatch { .. } | Action::ManualRevert { .. }
    ) {
        // Zgody sprawdza sesja przed sekwencjonowaniem. Przy odtwarzaniu
        // wymagamy tej samej walidacji struktury w reducerze co na żywo.
        return crate::manual::available(st);
    }
    if matches!(action, Action::Undo) && crate::manual::blocked(st, actor) {
        return Err(crate::manual::blocked_error());
    }
    super::obstacle::validate_live(st, actor, action, legacy_setup)?;
    if let Some((&roll, _)) = st.rolls.iter().next()
        && !matches!(
            action,
            Action::RollContribute { .. } | Action::RollReveal { .. } | Action::Chat { .. }
        )
    {
        return Err(ActionError::RollPending(roll));
    }
    let granted = super::granted_move(st, action);
    let action = granted.as_ref().unwrap_or(action);
    if !legacy_setup {
        activation_order(st, action)?;
    }
    match *action {
        Action::SpawnTestShip { .. }
        | Action::SetCounter { .. }
        | Action::AddToken { .. }
        | Action::RemoveToken { .. }
        | Action::UseAbility { .. }
        | Action::SetDieFace { .. }
        | Action::FlipCard { .. }
        | Action::RepairDamage { .. }
        | Action::SetObjectives { .. }
        | Action::ExecuteManeuverAs { .. } => return Err(RuleError::ManualEdit.into()),
        Action::SetPhase { .. } => return Err(RuleError::UseNextPhase.into()),
        Action::SpawnSquad { .. } if st.phase != Phase::Setup => {
            return Err(RuleError::WrongPhase.into());
        }
        Action::NextPhase if st.phase == Phase::Setup && st.first_player.is_none() => {
            return Err(RuleError::FirstPlayerMissing.into());
        }
        Action::Undo => undo(st, actor)?,
        Action::SetPose { object, .. } => {
            owned(st, actor, object)?;
            if st.phase != Phase::Setup {
                return Err(RuleError::WrongPhase.into());
            }
            if !setup_window(st, actor, object) {
                return Err(RuleError::DeployTurn.into());
            }
        }
        Action::RotateTurret { ship, .. } => {
            owned(st, actor, ship)?;
            if st.phase != Phase::Setup {
                return Err(RuleError::ManualEdit.into());
            }
            if !setup_window(st, actor, ship) {
                return Err(RuleError::DeployTurn.into());
            }
        }
        Action::DialCommit { ship, .. } if !st.abilities.resetting_dial(ship) => {
            if st.phase != Phase::Planning {
                return Err(RuleError::WrongPhase.into());
            }
            if st.first_player.is_some() {
                return Err(RuleError::FirstPlayerDecided.into());
            }
        }
        Action::DialReveal { ship, maneuver, .. } => {
            if st.phase == Phase::Setup {
                return Err(RuleError::WrongPhase.into());
            }
            let card = st.ship(ship).and_then(|s| s.card.as_ref());
            if !card.is_some_and(|c| c.dial.iter().any(|d| d.maneuver == maneuver)) {
                return Err(RuleError::DialRequired.into());
            }
        }
        Action::ExecuteManeuver { ship, .. } | Action::ExecuteTallon { ship, .. } => {
            owned(st, actor, ship)?;
            if st.phase != Phase::Activation {
                return Err(RuleError::WrongPhase.into());
            }
            let revealed = st
                .dials
                .get(&ship)
                .filter(|d| !d.executed)
                .and_then(|d| d.revealed);
            let matches = match *action {
                Action::ExecuteManeuver { maneuver, .. } => revealed == Some(maneuver),
                _ => super::tallon_run(st, ship).is_some(),
            };
            if st.ships[&ship].activated || !matches {
                return Err(RuleError::DialRequired.into());
            }
        }
        Action::Pass { .. } if st.phase == Phase::Activation => {
            return Err(RuleError::DialRequired.into());
        }
        Action::ExecuteActionMove { ship, action_move } => {
            owned(st, actor, ship)?;
            if st.attack.is_some() {
                return Err(RuleError::AttackInProgress.into());
            }
            if let Some((ship, _)) = st.abilities.waiting() {
                return Err(RuleError::Pending { ship }.into());
            }
            // Tylko odsłonięcie nie jest akcją. Wymóg maskowania, użycie
            // oraz kolizje sprawdzają devices i reducer.
            let bank = ability::steps_move::bank_decloak(st, ship);
            let legal = match action_move {
                ActionMove::Decloak { .. } | ActionMove::DecloakForward => !bank,
                ActionMove::EchoDecloak { .. } | ActionMove::EchoDecloakForward { .. } => bank,
                _ => false,
            };
            if st.phase != Phase::System || !legal {
                return Err(RuleError::ManualEdit.into());
            }
        }
        Action::PerformAction {
            ship,
            action,
            difficulty,
        } => {
            action_source(st, actor, ship, action.kind(), Some(difficulty))?;
            if let ShipAction::Reposition(mv) = action
                && !ability::steps_move::standard_template(st, ship, mv)
            {
                return Err(RuleError::ActionSource { ship }.into());
            }
        }
        Action::UseCardAbility {
            ship,
            card,
            ability,
        } => {
            let src = ability::AbilityRef {
                ship,
                card,
                ability,
            };
            if ability::spec(st, src).is_some_and(|a| matches!(a.when, When::Action(_))) {
                action_source(st, actor, ship, ActionKind::Card { card, ability }, None)?;
            }
        }
        Action::RollCommit { ref spec, .. } => roll_source(st, actor, spec)?,
        _ => {}
    }
    if let Some((ship, _)) = st.abilities.waiting()
        && (matches!(
            action,
            Action::ExecuteManeuver { .. } | Action::ExecuteTallon { .. } | Action::Pass { .. }
        ) || matches!(action, Action::DialReveal {ship: s, ..} if !st.abilities.showing_dial(*s))
            || matches!(action, Action::Engage {ship: s,..} | Action::EngageObstructed {ship: s,..}
                if ability::attack_grant(st, *s).is_none()))
    {
        return Err(RuleError::Pending { ship }.into());
    }
    Ok(())
}
