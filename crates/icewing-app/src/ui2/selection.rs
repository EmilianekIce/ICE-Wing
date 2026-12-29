//! Wybór (krok UI.2): [`Selected`] jako jedno źródło "co jest wybrane" dla nowego interfejsu.
//!
//! To lustrzane odbicie wyboru na stole (`table::Selection`); wybór z klawiatury, zakładek
//! i kolejki idzie tą samą drogą co klik w statek (`SelectGameShip`). Konsola statku
//! (`console.rs`) pokazuje wybrany statek.
//!
//! Kolejność własnych statków (klawisze `1`-`8`, `Tab`) to kolejność zakładek eskadry: rosnąco
//! wg inicjatywy (`widgets::squad_tab_order`). `Tab` przechodzi tylko po własnych statkach
//! z `current` w kolejce (w planowaniu: bez tarczy), a gdy takich nie ma, po wszystkich
//! własnych. To wygoda obsługi, nie podpowiedź: pokazuje to samo co otoczki kolejki.
//!
//! Automatyczny przeskok (U2, decyzja użytkownika 2026-12-02): po ustawieniu tarczy w
//! planowaniu z interfejsu (polecenie `CommitDial`) wybór sam przechodzi na następny własny
//! statek bez tarczy; ustawienie `auto_next_dial`. Kroki skryptu `Dial` go nie wyzwalają.

use bevy::prelude::*;
use icewing_core::geometry::ObjectId;
use icewing_core::rules::{self, QueueItem};
use icewing_core::state::{GameId, GameState, Phase, PlayerId};

use super::console::{ConsoleState, Tab};
use super::widgets::squad_tab_order;
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox};
use crate::table::{SelectGameShip, Selection, Ship};

/// Co jest wybrane (statek gry albo, od etapu 13, inny obiekt na stole).
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Selected {
    #[default]
    None,
    Ship(ObjectId),
    /// Przeszkoda i inne obiekty (etap 13).
    #[allow(dead_code)]
    Object(ObjectId),
}

impl Selected {
    pub fn ship(self) -> Option<ObjectId> {
        match self {
            Selected::Ship(id) => Some(id),
            _ => None,
        }
    }
}

/// Lustro wyboru ze stołu (po systemach stołu, więc w następnej klatce jest aktualne).
pub fn mirror_selection(
    selection: Res<Selection>,
    ships: Query<&Ship>,
    mut selected: ResMut<Selected>,
) {
    let now = match selection.0.and_then(|e| ships.get(e).ok()) {
        Some(Ship { game: Some(id), .. }) => Selected::Ship(*id),
        _ => Selected::None,
    };
    if *selected != now {
        *selected = now;
    }
}

/// Wybór statku jak klik w statek na stole (konsola pokazuje wybrany statek).
pub fn select_ship(id: ObjectId, select: &mut SelectGameShip) {
    info!("ui: select ship {id}");
    select.0 = Some(id);
}

/// Wybór w tej chwili: prośba jeszcze nie spełniona przez stół wygrywa z lustrem.
pub fn current_ship(select: &SelectGameShip, selected: Selected) -> Option<ObjectId> {
    select.0.or(selected.ship())
}

/// Własne statki w kolejności zakładek eskadry (inicjatywa rosnąco, przy równej numer statku).
pub fn own_tab_order(st: &GameState, me: PlayerId) -> Vec<ObjectId> {
    let own: Vec<(ObjectId, u8)> = st
        .ships
        .iter()
        .filter(|(_, s)| s.owner == me)
        .map(|(id, _)| (*id, icewing_core::rules::initiative(st, *id)))
        .collect();
    let inits: Vec<u8> = own.iter().map(|(_, i)| *i).collect();
    squad_tab_order(&inits)
        .into_iter()
        .map(|i| own[i].0)
        .collect()
}

/// Własne statki z `current` w kolejce.
pub fn own_current(items: &[QueueItem], me: PlayerId) -> Vec<ObjectId> {
    items
        .iter()
        .filter(|q| q.owner == me && q.current)
        .map(|q| q.ship)
        .collect()
}

/// Następny (`dir > 0`) albo poprzedni statek w kolejności `order` spośród `current`; gdy
/// żaden statek z `order` nie jest w `current`, przy `fallback` spośród wszystkich z `order`,
/// inaczej `None`. Od wybranego (także spoza kandydatów) z zawinięciem; bez wyboru pierwszy
/// albo ostatni.
pub fn cycle_own(
    order: &[ObjectId],
    current: &[ObjectId],
    selected: Option<ObjectId>,
    dir: i8,
    fallback: bool,
) -> Option<ObjectId> {
    let mut cand: Vec<usize> = (0..order.len())
        .filter(|&i| current.contains(&order[i]))
        .collect();
    if cand.is_empty() && fallback {
        cand = (0..order.len()).collect();
    }
    let (&first, &last) = (cand.first()?, cand.last()?);
    let at = selected.and_then(|id| order.iter().position(|&o| o == id));
    let i = match (at, dir > 0) {
        (None, true) => first,
        (None, false) => last,
        (Some(p), true) => cand.iter().copied().find(|&i| i > p).unwrap_or(first),
        (Some(p), false) => cand.iter().copied().rev().find(|&i| i < p).unwrap_or(last),
    };
    Some(order[i])
}

/// Cel klawisza `Tab` / `Shift+Tab` w bieżącym stanie.
pub fn tab_target(
    st: &GameState,
    me: PlayerId,
    selected: Option<ObjectId>,
    dir: i8,
) -> Option<ObjectId> {
    let order = own_tab_order(st, me);
    let current = own_current(&rules::live_queue(st), me);
    cycle_own(&order, &current, selected, dir, true)
}

/// Statek, którego tarczę gracz właśnie ustawił w interfejsie (czekamy, aż stan ją pokaże).
#[derive(Resource, Debug, Default)]
pub struct AutoNext {
    armed: Option<ObjectId>,
}

/// Przed obsługą skrzynki gry: tarcza ustawiona z interfejsu uzbraja przeskok.
pub fn arm_auto_next(inbox: Res<GameInbox>, mut auto: ResMut<AutoNext>) {
    for cmd in &inbox.0 {
        if let GameCmd::CommitDial(ship, _) = cmd {
            auto.armed = Some(*ship);
        }
    }
}

/// Decyzja przeskoku: `Some(następny)`, gdy statek `ship` (wybrany) ma już tarczę, trwa
/// planowanie, a jest jeszcze własny statek bez tarczy. `Err(())` = rozbrój (inna faza, inny
/// wybór, brak kandydata); `Ok(None)` = czekaj na stan.
fn auto_next_target(
    st: &GameState,
    me: PlayerId,
    ship: ObjectId,
    selected: Option<ObjectId>,
) -> Result<Option<ObjectId>, ()> {
    if st.phase != Phase::Planning || selected != Some(ship) {
        return Err(());
    }
    let items = rules::queue(st);
    // W planowaniu `done` = statek ma zakrytą tarczę.
    if !items.iter().any(|q| q.ship == ship && q.done) {
        return Ok(None);
    }
    let order = own_tab_order(st, me);
    match cycle_own(&order, &own_current(&items, me), Some(ship), 1, false) {
        Some(next) if next != ship => Ok(Some(next)),
        _ => Err(()),
    }
}

/// Przeskok wyboru po ustawieniu tarczy (U2).
pub fn auto_next_dial(
    game: Res<Game>,
    settings: Res<AppSettings>,
    selected: Res<Selected>,
    mut auto: ResMut<AutoNext>,
    mut select: ResMut<SelectGameShip>,
) {
    let Some(ship) = auto.armed else {
        return;
    };
    let Some(s) = game.session.as_ref().filter(|_| settings.auto_next_dial) else {
        auto.armed = None;
        return;
    };
    let now = current_ship(&select, *selected);
    match auto_next_target(s.state(), s.me(), ship, now) {
        Ok(None) => {}
        Ok(Some(next)) => {
            auto.armed = None;
            select_ship(next, &mut select);
        }
        Err(()) => auto.armed = None,
    }
}

/// Zmianę wyboru wywołuje dopiero potwierdzona koordynacja. Ręczne
/// przełączenie na inny statek w trakcie decyzji pozostaje możliwe.
#[derive(Default)]
pub(super) struct CoordinateSelection {
    revision: Option<(GameId, PlayerId, u64)>,
    active: Option<(ObjectId, ObjectId)>,
}

impl CoordinateSelection {
    fn target(
        &mut self,
        st: &GameState,
        me: PlayerId,
        selected: Option<ObjectId>,
    ) -> Option<ObjectId> {
        let revision = (st.game_id, me, crate::game::table_revision(st));
        if self.revision == Some(revision) {
            return None;
        }
        if self
            .revision
            .is_some_and(|(game, owner, _)| game != st.game_id || owner != me)
        {
            self.active = None;
        }
        self.revision = Some(revision);
        let own = |id| st.ship(id).is_some_and(|ship| ship.owner == me);
        if let Some(pair) = rules::coordinate_action(st).filter(|&(_, ship)| own(ship)) {
            return (self.active.replace(pair) != Some(pair)).then_some(pair.1);
        }
        let (source, ship) = self.active?;
        // Po pierwszej akcji odbiorcy może pozostać druga część akcji
        // łączonej lub akcja z karty. Nie zabieramy wtedy jego paska.
        if rules::available_actions(st, ship).iter().any(|e| e.linked)
            || matches!(st.abilities.runs.last().and_then(|f| f.wait.as_ref()),
                Some((_, rules::ability::Wait::Action { ship: id, .. })) if *id == ship)
        {
            return None;
        }
        self.active = None;
        (selected == Some(ship) && own(source)).then_some(source)
    }
}

pub(super) fn follow_coordinate(
    game: Res<Game>,
    selected: Res<Selected>,
    mut select: ResMut<SelectGameShip>,
    mut console: ResMut<ConsoleState>,
    mut follow: Local<CoordinateSelection>,
) {
    let Some(s) = game.session.as_ref().filter(|_| !game.joining()) else {
        *follow = CoordinateSelection::default();
        return;
    };
    if let Some(id) = follow.target(s.state(), s.me(), current_ship(&select, *selected)) {
        select_ship(id, &mut select);
        console.tab_request = Some(Tab::Fly);
        console.collapsed = false;
    }
}

#[cfg(test)]
mod tests {
    use icewing_core::action::{AbilityInput, Action, ShipAction};
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::reducer::apply;
    use icewing_core::squad::Difficulty::{Red, White};
    use icewing_core::state::{
        ActionKind, Counter,
        PlayerId::{Guest, Host},
    };

    use super::*;

    fn item(ship: ObjectId, owner: PlayerId, done: bool, current: bool) -> QueueItem {
        QueueItem {
            ship,
            owner,
            initiative: 3,
            done,
            current,
        }
    }

    #[test]
    fn tab_cycles_only_own_current_ships() {
        // Kolejka: [własny done, własny current, obcy current, własny current].
        let items = [
            item(1, Host, true, false),
            item(2, Host, false, true),
            item(3, Guest, false, true),
            item(4, Host, false, true),
        ];
        let order = [1, 2, 4];
        let cur = own_current(&items, Host);
        assert_eq!(cur, vec![2, 4]);
        let mut sel = None;
        let mut seen = Vec::new();
        for _ in 0..4 {
            sel = cycle_own(&order, &cur, sel, 1, true);
            seen.push(sel.unwrap());
        }
        assert_eq!(seen, vec![2, 4, 2, 4]);
        // Wstecz i od statku spoza kandydatów.
        assert_eq!(cycle_own(&order, &cur, Some(2), -1, true), Some(4));
        assert_eq!(cycle_own(&order, &cur, Some(1), 1, true), Some(2));
        assert_eq!(cycle_own(&order, &cur, None, -1, true), Some(4));
        // Obcy statek wybrany: jak bez wyboru.
        assert_eq!(cycle_own(&order, &cur, Some(3), 1, true), Some(2));
    }

    #[test]
    fn tab_without_current_ships_goes_over_all_own() {
        let order = [5, 1, 2];
        assert_eq!(cycle_own(&order, &[], Some(5), 1, true), Some(1));
        assert_eq!(cycle_own(&order, &[], Some(2), 1, true), Some(5));
        assert_eq!(cycle_own(&order, &[], Some(5), 1, false), None);
        assert_eq!(cycle_own(&[], &[], None, 1, true), None);
    }

    /// Host: statki 1 (inicjatywa 0, testowy), 2, 3; gość: 4.
    fn planning() -> GameState {
        let mut st = GameState::new(GameId([3; 16]));
        for (owner, x) in [
            (PlayerId::Host, -100_000),
            (PlayerId::Host, 0),
            (PlayerId::Host, 100_000),
            (PlayerId::Guest, 0),
        ] {
            let y = if owner == PlayerId::Host {
                -300_000
            } else {
                300_000
            };
            apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    owner,
                    size: BaseSize::Small,
                    pose: Pose::new(x, y, 0),
                    name: "Kestrel".into(),
                },
            )
            .unwrap();
        }
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SetPhase {
                phase: Phase::Planning,
                round: 1,
            },
        )
        .unwrap();
        st
    }

    #[test]
    fn own_tab_order_is_own_ships_by_initiative_then_id() {
        // Statki testowe nie mają karty (inicjatywa 0): kolejność numerów. Sortowanie po
        // inicjatywie sprawdza test `squad_tab_order` w `widgets.rs`.
        let st = planning();
        assert_eq!(own_tab_order(&st, PlayerId::Host), vec![1, 2, 3]);
        assert_eq!(own_tab_order(&st, PlayerId::Guest), vec![4]);
    }

    #[test]
    fn auto_next_waits_for_the_dial_then_jumps_to_next_without_one() {
        let mut st = planning();
        let me = PlayerId::Host;
        // Tarcza jeszcze niewidoczna w stanie: czekamy.
        assert_eq!(auto_next_target(&st, me, 1, Some(1)), Ok(None));
        // Tarcza statku 1 jest: następny bez tarczy to 2.
        set_dial(&mut st, 1);
        assert_eq!(auto_next_target(&st, me, 1, Some(1)), Ok(Some(2)));
        // Statek 2 ma już tarczę: przeskok na 3; od 3 z zawinięciem na 2.
        set_dial(&mut st, 2);
        assert_eq!(auto_next_target(&st, me, 1, Some(1)), Ok(Some(3)));
        st.dials.remove(&2);
        set_dial(&mut st, 3);
        assert_eq!(auto_next_target(&st, me, 3, Some(3)), Ok(Some(2)));
        set_dial(&mut st, 2);
        // Gracz wybrał w międzyczasie coś innego: rozbrojenie.
        assert_eq!(auto_next_target(&st, me, 1, Some(4)), Err(()));
        // Wszystkie własne mają tarcze: bez przeskoku.
        set_dial(&mut st, 3);
        assert_eq!(auto_next_target(&st, me, 3, Some(3)), Err(()));
        // Poza planowaniem nic.
        st.phase = Phase::Activation;
        assert_eq!(auto_next_target(&st, me, 1, Some(1)), Err(()));
    }

    fn set_dial(st: &mut GameState, ship: ObjectId) {
        let owner = st.ships[&ship].owner;
        st.dials.insert(
            ship,
            icewing_core::state::Dial {
                owner,
                commit: [0; 32],
                revealed: None,
                shown: None,
                executed: false,
            },
        );
    }

    fn coordination() -> GameState {
        let mut st = planning();
        st.phase = Phase::Activation;
        for (id, bar) in [
            (
                1,
                "[(kind:Standard(Coordinate),color:White),(kind:Standard(Focus),color:White)]",
            ),
            (
                2,
                "[(kind:Standard(Focus),color:White),(kind:Standard(Evade),color:Red,linked:true),(kind:Boost,color:White)]",
            ),
        ] {
            let ship = st.ships.get_mut(&id).unwrap();
            let mut card = crate::testships::test_card("Pilot", 1, &[]);
            card.bar = Some(ron::from_str(bar).unwrap());
            ship.counters.insert(Counter::Hull, 3);
            ship.card = Some(card);
        }
        st
    }

    fn coordinate(target: ObjectId) -> Action {
        Action::PerformAction {
            ship: 1,
            action: ShipAction::Coordinate { target },
            difficulty: White,
        }
    }

    #[test]
    fn coordinate_follows_only_a_confirmed_friendly_target_and_keeps_its_link() {
        let mut st = coordination();
        let mut follow = CoordinateSelection::default();
        assert!(apply(&mut st, Host, &coordinate(4)).is_err());
        assert_eq!(follow.target(&st, Host, Some(1)), None);
        apply(&mut st, Host, &coordinate(2)).unwrap();
        assert_eq!(follow.target(&st, Host, Some(1)), Some(2));
        assert_eq!(
            CoordinateSelection::default().target(&st, Guest, Some(4)),
            None
        );
        assert_eq!(rules::available_actions(&st, 2).len(), 2);
        apply(&mut st, Guest, &Action::Chat { text: "ok".into() }).unwrap();
        assert_eq!(follow.target(&st, Host, Some(3)), None);
        apply(
            &mut st,
            Host,
            &Action::PerformAction {
                ship: 2,
                action: ShipAction::Focus,
                difficulty: White,
            },
        )
        .unwrap();
        assert_eq!(follow.target(&st, Host, Some(2)), None);
        assert!(rules::available_actions(&st, 2)[0].linked);
        apply(
            &mut st,
            Host,
            &Action::PerformAction {
                ship: 2,
                action: ShipAction::Evade,
                difficulty: Red,
            },
        )
        .unwrap();
        assert_eq!(follow.target(&st, Host, Some(2)), Some(1));
    }

    #[test]
    fn squad_leader_switches_to_common_actions_and_undo_reopens_the_choice() {
        let mut st = coordination();
        st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().program = ron::from_str(
            r#"(passives:[(hook:CoordinateOwnBar)], abilities:[(
                label:"Coordinate", when:Event(ActionPerformed,This), mode:Must,
                cond:EvAction(kind:Some(Coordinate)),
                steps:[GrantAction(who:EvOther,filter:OnBarOf(This))],
            )])"#,
        )
        .unwrap();
        let mut follow = CoordinateSelection::default();
        apply(&mut st, Host, &coordinate(2)).unwrap();
        assert!(st.abilities.waiting().is_some());
        assert_eq!(follow.target(&st, Host, Some(1)), Some(2));
        assert_eq!(
            crate::text::rule_reason(&st, &rules::RuleError::Pending { ship: 1 }),
            format!("{} · decision pending", crate::text::ship_label(&st, 2))
        );
        let bar = rules::available_actions(&st, 2);
        assert_eq!(bar.len(), 1);
        assert_eq!(bar[0].kind, ActionKind::Focus.into());
        let skip = Action::AbilityInput {
            input: AbilityInput::Done,
        };
        apply(&mut st, Host, &skip).unwrap();
        assert_eq!(follow.target(&st, Host, Some(2)), Some(1));
        apply(&mut st, Host, &Action::Undo).unwrap();
        assert_eq!(follow.target(&st, Host, Some(1)), Some(2));
        apply(&mut st, Host, &skip).unwrap();
        assert_eq!(follow.target(&st, Host, Some(3)), None);
    }

    #[test]
    fn card_effect_coordinating_an_enemy_only_switches_the_receiving_player() {
        let mut st = coordination();
        st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().program = ron::from_str(
            r#"(abilities:[(
                label:"Coordinate", when:Phase(Activation,During),
                targets:[(side:Enemy)],
                steps:[Perform(who:This,action:Coordinate,target:Some(Target(0)),ignore_range:true)],
            )])"#,
        )
        .unwrap();
        apply(
            &mut st,
            Host,
            &Action::UseCardAbility {
                ship: 1,
                card: icewing_core::signal::CardSlot::Pilot,
                ability: 0,
            },
        )
        .unwrap();
        assert_eq!(rules::coordinate_action(&st), None);
        apply(
            &mut st,
            Host,
            &Action::AbilityInput {
                input: AbilityInput::Ships(vec![4]),
            },
        )
        .unwrap();
        assert_eq!(
            CoordinateSelection::default().target(&st, Host, Some(1)),
            None
        );
        let mut guest = CoordinateSelection::default();
        assert_eq!(guest.target(&st, Guest, None), Some(4));
        apply(
            &mut st,
            Guest,
            &Action::AbilityInput {
                input: AbilityInput::Done,
            },
        )
        .unwrap();
        assert_eq!(guest.target(&st, Guest, Some(4)), None);
    }
}
