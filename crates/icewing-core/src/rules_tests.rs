//! Testy przebiegu rundy (kroki 10c.1, 10c.1b i 10c.2): kolejka, przejścia faz, blokady,
//! cofanie, zniszczenie, zobowiązania, automaty manewrów, faza końcowa, `UseAbility`; gałęzie
//! FlyCasual `fc_*`, odstępstwa `xwa_*` i `user_*`.

use crate::action::{AbilityOp, Action, ActionError, Event};
use crate::fair::{FIRST_PLAYER_ATTEMPTS, Secrets, contribute};
use crate::geometry::{ActionMove, BaseSize, Direction, Maneuver, ObjectId, Pose};
use crate::log::{LogEntry, execute, replay};
use crate::rules::{self, RuleError, Weapon};
use crate::save::{SaveError, SaveFile};
use crate::signal::CardSlot;
use crate::squad::{ArcAttack, CardRef, DialManeuver, Difficulty, ShipCard, Squad, UpgradeCard};
use crate::state::{
    AttackStep, Counter, DieFace, GameId, GameState, Pending, PendingKind, Phase, PlayerId,
    RollOutcome, RollReason, RollSpec, Token, UndoEntry, UndoOp, state_hash,
};

const GAME: GameId = GameId([10; 16]);
const HOST: PlayerId = PlayerId::Host;
const GUEST: PlayerId = PlayerId::Guest;

fn card(initiative: u8) -> ShipCard {
    let r = |xws: &str| CardRef {
        xws: xws.into(),
        name: format!("Card {xws}"),
    };
    ShipCard {
        pilot: r("pilot"),
        ship: r("t65xwing"),
        faction: "rebelalliance".into(),
        size: BaseSize::Small,
        initiative,
        points: 4,
        loadout: 0,
        limited: 0,
        attacks: vec![ArcAttack {
            arc: "Front Arc".into(),
            value: 3,
        }],
        agility: 2,
        hull: 3,
        shields: 0,
        charges: 0,
        force: 0,
        dial: Vec::new(),
        upgrades: Vec::new(),
        charge_recover: 0,
        force_recover: 0,
        turret_front_rear: false,
        turret_slots: Vec::new(),
        program: Default::default(),
        bar: Default::default(),
        ship_program: Default::default(),
        ship_ability_name: None,
        droid: false,
    }
}

fn squad(inits: &[u8]) -> Squad {
    Squad {
        extras: Vec::new(),
        name: String::new(),
        faction: "rebelalliance".into(),
        points_set: "XWA test".into(),
        points: 8,
        ships: inits.iter().map(|i| card(*i)).collect(),
    }
}

fn secret(i: u64) -> [u8; 32] {
    *blake3::hash(&i.to_le_bytes()).as_bytes()
}

/// Partia z logiem i sekretami obu graczy; każdy stan po akcji przechodzi `validate`.
struct G {
    s: GameState,
    log: Vec<LogEntry>,
    sec: [Secrets; 2],
    n: u64,
}

impl G {
    fn new() -> Self {
        Self {
            s: GameState::new(GAME),
            log: Vec::new(),
            sec: [Secrets::new(GAME), Secrets::new(GAME)],
            n: 0,
        }
    }

    fn ok(&mut self, actor: PlayerId, action: Action) -> Vec<Event> {
        // `check` przepuszcza dokładnie to, co przechodzi w reducerze, i niczego nie zmienia.
        let before = self.s.clone();
        assert_eq!(rules::check(&self.s, actor, &action), Ok(()), "{action:?}");
        assert_eq!(self.s, before);
        let (entry, events) = execute(&mut self.s, actor, action.clone())
            .unwrap_or_else(|e| panic!("{action:?} odrzucone: {e}"));
        self.s.validate().expect("stan po akcji spójny");
        self.log.push(entry);
        events
    }

    /// Akcja odrzucona: stan i `state_hash` bez zmian; `check` daje ten sam błąd.
    fn err(&mut self, actor: PlayerId, action: Action) -> ActionError {
        let before = self.s.clone();
        let hash = state_hash(&self.s);
        let checked = rules::check(&self.s, actor, &action).unwrap_err();
        let e = execute(&mut self.s, actor, action).map(|_| ()).unwrap_err();
        assert_eq!(self.s, before, "błędna akcja zmieniła stan");
        assert_eq!(state_hash(&self.s), hash);
        assert_eq!(checked, e);
        e
    }

    fn rule(&mut self, actor: PlayerId, action: Action) -> RuleError {
        match self.err(actor, action.clone()) {
            ActionError::Rule(r) => r,
            e => panic!("{action:?}: oczekiwano błędu zasad, jest {e:?}"),
        }
    }

    fn undo(&mut self, actor: PlayerId) -> bool {
        match &self.ok(actor, Action::Undo)[..] {
            [Event::Undone { applied, .. }] => *applied,
            ev => panic!("{ev:?}"),
        }
    }

    fn squad(&mut self, p: PlayerId, inits: &[u8]) -> Vec<ObjectId> {
        let ev = self.ok(
            p,
            Action::SpawnSquad {
                player: p,
                squad: squad(inits),
            },
        );
        match ev.last() {
            Some(Event::SquadSpawned { ships, .. }) => ships.clone(),
            _ => panic!("{ev:?}"),
        }
    }

    /// Etap 11 (`Engage` sprawdza łuk i zasięg): w rozstawieniu statki obu graczy stają
    /// naprzeciw siebie (`SetPose`), host przy `y = -y_mm`, gość przy `+y_mm`, co 50 mm w osi X
    /// rosnąco po identyfikatorze. Przy 160 mm statki są w łuku i w zasięgu 3, a po manewrze prosto 1-2 bliżej (bez zderzeń).
    fn face_off(&mut self, y_mm: i32) {
        for p in [HOST, GUEST] {
            let ids: Vec<ObjectId> = self
                .s
                .ships
                .iter()
                .filter(|(_, s)| s.owner == p)
                .map(|(id, _)| *id)
                .collect();
            let n = ids.len() as i32;
            for (i, id) in ids.into_iter().enumerate() {
                let x = (2 * i as i32 - (n - 1)) * 25_000;
                let pose = match p {
                    PlayerId::Host => Pose::new(x, -y_mm * 1000, 0),
                    PlayerId::Guest => Pose::new(x, y_mm * 1000, 180_000),
                };
                self.ok(p, Action::SetPose { object: id, pose });
            }
        }
    }

    fn owner(&self, ship: ObjectId) -> PlayerId {
        self.s.unit_owner(ship).unwrap()
    }

    fn dial(&mut self, ship: ObjectId, m: Maneuver) {
        let p = self.owner(ship);
        self.n += 1;
        let a = self.sec[usize::from(p.index())].commit_dial(ship, m, secret(self.n));
        self.ok(p, a);
    }

    fn reveal_action(&self, ship: ObjectId) -> Action {
        let p = self.owner(ship);
        self.sec[usize::from(p.index())]
            .reveal_dial(&self.s, ship)
            .expect("sekret tarczy")
    }

    fn reveal(&mut self, ship: ObjectId) {
        let a = self.reveal_action(ship);
        self.ok(self.owner(ship), a);
    }

    /// Odsłonięcie i manewr z tarczy (aktywacja).
    fn activate(&mut self, ship: ObjectId) {
        if self.s.dials[&ship].revealed.is_none() {
            self.reveal(ship);
        }
        let m = self.s.dials[&ship].revealed.unwrap();
        self.ok(
            self.owner(ship),
            Action::ExecuteManeuver { ship, maneuver: m },
        );
        assert!(self.s.ship(ship).unwrap().activated);
    }

    fn current(&self) -> Vec<ObjectId> {
        rules::queue(&self.s)
            .iter()
            .filter(|q| q.current)
            .map(|q| q.ship)
            .collect()
    }

    fn next(&mut self) {
        self.ok(HOST, Action::NextPhase);
    }

    /// Uczciwy rzut `spec` gracza `who` w trzech krokach; zdarzenia ujawnienia.
    fn fair_roll(&mut self, who: PlayerId, spec: RollSpec) -> Vec<Event> {
        self.n += 1;
        let seed_a = secret(5000 + self.n);
        let roll = self.s.next_roll;
        let a = self.sec[usize::from(who.index())].commit_roll(spec, seed_a);
        self.ok(who, a);
        self.ok(who.opponent(), contribute(roll, secret(6000 + self.n)));
        self.ok(who, Action::RollReveal { roll, seed_a })
    }

    /// Jeden krok bieżącego ataku (krok 12b.2) gracza, którego jest krok: rzut kośćmi ataku
    /// albo obrony z liczbą z rdzenia, `EndDiceStep` w oknie, "Apply damage" z wynikiem
    /// porównania w ostatnim oknie obrońcy. `miss`: obrońca w swoim oknie kości ataku zmienia
    /// wszystkie trafienia i krytyki na puste (`SetDieFace`), więc atak chybia. Zdarzenia kroku.
    fn attack_step(&mut self, miss: bool) -> Vec<Event> {
        let a = self.s.attack.clone().expect("atak w toku");
        let who = rules::step_player(&self.s).expect("gracz kroku");
        match a.step {
            AttackStep::RollAttack => {
                let count = rules::attack_dice(&self.s);
                self.fair_roll(who, RollSpec::Attack { count })
            }
            AttackStep::RollDefense => {
                let count = rules::defense_dice(&self.s);
                self.fair_roll(who, RollSpec::Defense { count })
            }
            AttackStep::DefenderModifiesAttack => {
                if miss && let Some(roll) = a.attack_roll {
                    let RollOutcome::Dice { faces, .. } =
                        self.s.roll_results[&roll].outcome.clone()
                    else {
                        panic!("kości ataku");
                    };
                    for (die, f) in faces.iter().enumerate() {
                        if matches!(f, DieFace::Hit | DieFace::Crit) {
                            let face = DieFace::Blank;
                            let die = die as u8;
                            self.ok(who, Action::SetDieFace { roll, die, face });
                        }
                    }
                }
                self.ok(who, Action::EndDiceStep)
            }
            AttackStep::DefenderAfterNeutralize => {
                let r = rules::outcome(&self.s).unwrap();
                let (ship, hits, crits) = (a.defender, r.hits, r.crits);
                self.fair_roll(who, RollSpec::Damage { ship, hits, crits })
            }
            AttackStep::Damage => panic!("rzut obrażeń w toku"),
            _ => self.ok(who, Action::EndDiceStep),
        }
    }

    fn neutralize(&mut self) {
        for step in [
            AttackStep::DefenderModifiesDefense,
            AttackStep::AttackerBeforeNeutralize,
            AttackStep::DefenderBeforeNeutralize,
            AttackStep::AttackerAfterNeutralize,
        ] {
            assert_eq!(self.s.attack.as_ref().unwrap().step, step);
            self.attack_step(false);
        }
        assert_eq!(
            self.s.attack.as_ref().unwrap().step,
            AttackStep::DefenderAfterNeutralize
        );
    }

    /// Dokończenie bieżącego ataku (`miss`: jako pudło); zdarzenia ostatniego kroku.
    fn resolve_attack(&mut self, miss: bool) -> Vec<Event> {
        let mut last = Vec::new();
        for _ in 0..11 {
            if self.s.attack.is_none() {
                return last;
            }
            last = self.attack_step(miss);
        }
        panic!("atak nie skończył się w 10 krokach: {:?}", self.s.attack);
    }

    /// Rzut o pierwszego gracza przez `who` (trzy kroki uczciwego rzutu); zwraca zwycięzcę.
    fn first_player(&mut self, who: PlayerId) -> PlayerId {
        self.n += 1;
        let seed_a = secret(1000 + self.n);
        let roll = self.s.next_roll;
        let a = self.sec[usize::from(who.index())].commit_roll(RollSpec::FirstPlayer, seed_a);
        self.ok(who, a);
        self.ok(who.opponent(), contribute(roll, secret(2000 + self.n)));
        let ev = self.ok(who, Action::RollReveal { roll, seed_a });
        match ev[..] {
            [Event::FirstPlayerRolled { winner, .. }] => {
                assert_eq!(self.s.first_player, Some(winner));
                winner
            }
            _ => panic!("{ev:?}"),
        }
    }
}

/// Host: statki 1 (ini 2) i 2 (ini 5); gość: 3 (ini 2) i 4 (ini 5). Faza `Planning`, runda 1.
fn two_squads() -> (G, [ObjectId; 4]) {
    let mut g = G::new();
    let h = g.squad(HOST, &[2, 5]);
    let gs = g.squad(GUEST, &[2, 5]);
    g.face_off(160);
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 1));
    (g, [h[0], h[1], gs[0], gs[1]])
}

/// `two_squads` doprowadzone do aktywacji (tarcze s2, pierwszy gracz = host).
fn in_activation() -> (G, [ObjectId; 4]) {
    in_activation_with_first(HOST)
}

fn in_activation_with_first(first: PlayerId) -> (G, [ObjectId; 4]) {
    let (mut g, ids) = two_squads();
    for id in ids {
        g.dial(id, Maneuver::straight(2));
    }
    // Stałe ziarna dla obu wyników, z pełnym odtworzeniem rzutu.
    if first == HOST {
        g.n += 1;
    }
    assert_eq!(g.first_player(GUEST), first);
    g.next();
    g.next();
    assert_eq!(g.s.phase, Phase::Activation);
    (g, ids)
}

/// `in_activation` po wszystkich aktywacjach, w fazie walki.
fn in_engagement() -> (G, [ObjectId; 4]) {
    let (mut g, [h2, h5, g2, g5]) = in_activation();
    for id in [h2, g2, h5, g5] {
        g.activate(id);
    }
    let ids = [h2, h5, g2, g5];
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
    (g, ids)
}

#[test]
fn rules_full_round() {
    let (mut g, [h2, h5, g2, g5]) = two_squads();
    // Planowanie: lista wszystkich statków, `current` = bez tarczy.
    assert_eq!(g.current().len(), 4);
    for id in [h2, h5, g2, g5] {
        g.dial(id, Maneuver::straight(2));
    }
    assert!(g.current().is_empty());
    assert_eq!(rules::can_advance(&g.s), Err(RuleError::FirstPlayerMissing));
    let first = g.first_player(HOST);
    // Przy tej samej inicjatywie statki pierwszego gracza są wyświetlane pierwsze.
    let pair = |h: ObjectId, gs: ObjectId| {
        if first == HOST { [h, gs] } else { [gs, h] }
    };
    g.next(); // System
    assert!(rules::queue(&g.s).is_empty());
    g.ok(GUEST, Action::NextPhase); // Activation
    assert_eq!(g.s.phase, Phase::Activation);
    // Aktywacja rosnąco: najpierw inicjatywa 2 obu graczy.
    let q: Vec<ObjectId> = rules::queue(&g.s).iter().map(|q| q.ship).collect();
    assert_eq!(q, [pair(h2, g2), pair(h5, g5)].concat());
    for id in q {
        assert_eq!(g.current(), [id]);
        g.activate(id);
    }
    g.next(); // Engagement
    // Walka malejąco.
    let q: Vec<ObjectId> = rules::queue(&g.s).iter().map(|q| q.ship).collect();
    assert_eq!(q, [pair(h5, g5), pair(h2, g2)].concat());
    for id in q {
        assert_eq!(g.current(), [id]);
        if id == g5 || id == h2 {
            let target = if id == g5 { h2 } else { g5 };
            let ev = g.ok(
                g.owner(id),
                Action::Engage {
                    ship: id,
                    target,
                    weapon: Weapon::default(),
                },
            );
            assert!(
                matches!(ev[..], [Event::Engaged { ship, target:t, .. }] if ship == id && target == t)
            );
            g.resolve_attack(true);
        } else {
            g.ok(g.owner(id), Action::Pass { ship: id });
        }
    }
    assert!(g.current().is_empty());
    g.next(); // End
    assert_eq!(g.s.phase, Phase::End);
    let ev = g.ok(GUEST, Action::NextPhase);
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::RoundReset { round: 2, dials: 4 }))
    );
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert!(g.s.dials.is_empty());
    assert!(g.s.ships.values().all(|s| !s.activated && !s.engaged));
    // Pierwszy gracz losowany od nowa co rundę.
    assert_eq!(g.s.first_player, None);
    assert_eq!(
        rules::can_advance(&g.s),
        Err(RuleError::DialsMissing { count: 4 })
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn rules_every_block_has_its_error() {
    let (mut g, [h2, h5, g2, _g5]) = two_squads();
    let m = Maneuver::straight(2);
    let man = |ship| Action::ExecuteManeuver { ship, maneuver: m };
    let boost = |ship| Action::ExecuteActionMove {
        ship,
        action_move: ActionMove::Adjust { forward: true },
    };
    let pose = |object| Action::SetPose {
        object,
        pose: Pose::new(0, 0, 0),
    };
    // Planowanie.
    assert_eq!(g.rule(HOST, man(h2)), RuleError::WrongPhase);
    assert_eq!(g.rule(HOST, boost(h2)), RuleError::WrongPhase);
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h2 }),
        RuleError::WrongPhase
    );
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: h2,
                target: g2,
                weapon: Weapon::default()
            }
        ),
        RuleError::WrongPhase
    );
    assert_eq!(g.rule(HOST, pose(h2)), RuleError::WrongPhase);
    assert_eq!(
        g.rule(
            HOST,
            Action::SetPhase {
                phase: Phase::Activation,
                round: 1
            }
        ),
        RuleError::UseNextPhase
    );
    g.dial(h2, m);
    let reveal = g.reveal_action(h2);
    assert_eq!(g.rule(HOST, reveal), RuleError::WrongPhase);
    // Rzut o pierwszego gracza dopiero po wszystkich tarczach.
    let early = g.sec[0].commit_roll(RollSpec::FirstPlayer, secret(76));
    assert_eq!(g.rule(HOST, early), RuleError::DialsMissing { count: 3 });
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::DialsMissing { count: 3 }
    );
    for id in [h5, g2, _g5] {
        g.dial(id, m);
    }
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    // Rzut o pierwszego gracza w toku u gościa: drugi naraz nie wejdzie, a wyjście z
    // planowania czeka na wynik.
    let seed = secret(1006);
    let roll = g.s.next_roll;
    let commit = g.sec[1].commit_roll(RollSpec::FirstPlayer, seed);
    g.ok(GUEST, commit);
    let again = g.sec[0].commit_roll(RollSpec::FirstPlayer, secret(78));
    assert_eq!(g.err(HOST, again), ActionError::RollPending(roll));
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    g.ok(HOST, contribute(roll, secret(2006)));
    g.ok(GUEST, Action::RollReveal { roll, seed_a: seed });
    assert_eq!(g.s.first_player, Some(HOST));
    let third = g.sec[0].commit_roll(RollSpec::FirstPlayer, secret(80));
    assert_eq!(g.rule(HOST, third), RuleError::FirstPlayerDecided);
    g.next();
    // System: rzut o pierwszego gracza już nie wchodzi.
    let late = g.sec[1].commit_roll(RollSpec::FirstPlayer, secret(81));
    assert_eq!(g.rule(GUEST, late), RuleError::WrongPhase);
    g.next();
    // Aktywacja: tylko statki inicjatywy 2.
    assert_eq!(g.rule(HOST, man(h5)), RuleError::NotYourTurn { ship: h5 });
    assert_eq!(g.rule(HOST, boost(h5)), RuleError::NotYourTurn { ship: h5 });
    let reveal5 = g.reveal_action(h5);
    assert_eq!(g.rule(HOST, reveal5), RuleError::NotYourTurn { ship: h5 });
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h5 }),
        RuleError::NotYourTurn { ship: h5 }
    );
    assert_eq!(
        g.rule(HOST, man(h2)),
        RuleError::DialNotRevealed { ship: h2 }
    );
    // Ruch z akcji statku na kolejce przed manewrem: wolny (nie aktywuje).
    g.ok(HOST, boost(h2));
    assert!(!g.s.ship(h2).unwrap().activated);
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: h2,
                target: g2,
                weapon: Weapon::default()
            }
        ),
        RuleError::WrongPhase
    );
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::NotActivated { count: 4 }
    );
    // Błędy formalne: cudzy statek, cel nie-przeciwnik, nieistniejący statek.
    assert_eq!(
        g.err(GUEST, Action::Pass { ship: h2 }),
        ActionError::NotOwner(h2)
    );
    assert_eq!(
        g.err(GUEST, Action::Pass { ship: 99 }),
        ActionError::UnknownObject(99)
    );
    assert_eq!(g.err(HOST, man(99)), ActionError::UnknownObject(99));
    g.ok(HOST, Action::Pass { ship: h2 });
    g.ok(GUEST, Action::Pass { ship: g2 });
    g.ok(HOST, Action::Pass { ship: h5 });
    g.ok(GUEST, Action::Pass { ship: _g5 });
    g.next();
    // Walka.
    assert_eq!(
        g.err(
            HOST,
            Action::Engage {
                ship: h5,
                target: h2,
                weapon: Weapon::default()
            }
        ),
        ActionError::InvalidTarget(h2)
    );
    assert_eq!(
        g.err(
            HOST,
            Action::Engage {
                ship: h5,
                target: 99,
                weapon: Weapon::default()
            }
        ),
        ActionError::UnknownObject(99)
    );
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: h2,
                target: g2,
                weapon: Weapon::default()
            }
        ),
        RuleError::NotYourTurn { ship: h2 }
    );
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h2 }),
        RuleError::NotYourTurn { ship: h2 }
    );
    assert_eq!(
        g.rule(GUEST, Action::NextPhase),
        RuleError::NotEngaged { count: 4 }
    );
    assert_eq!(g.rule(HOST, pose(h2)), RuleError::WrongPhase);
    let ev = g.ok(
        HOST,
        Action::Engage {
            ship: h5,
            target: g2,
            weapon: Weapon::default(),
        },
    );
    assert_eq!(ev.len(), 1);
    // Atak w toku (krok 12b.2): inne `Engage`, `Pass` i `NextPhase` czekają.
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: h5,
                target: g2,
                weapon: Weapon::default()
            }
        ),
        RuleError::AttackInProgress
    );
    g.resolve_attack(true);
    // Drugi atak tym samym statkiem: już nie na kolejce.
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: h5,
                target: g2,
                weapon: Weapon::default()
            }
        ),
        RuleError::NotYourTurn { ship: h5 }
    );
}

#[test]
fn xwa_player_order_within_initiative() {
    for starter in [HOST, GUEST] {
        let mut g = G::new();
        let a = g.squad(starter, &[3, 3]);
        let b = g.squad(starter.opponent(), &[3, 3]);
        g.face_off(220);
        g.next();
        for &id in a.iter().chain(&b) {
            g.dial(id, Maneuver::straight(1));
        }
        let first = g.first_player(starter);
        let (a, b) = if first == starter { (a, b) } else { (b, a) };
        let second = first.opponent();
        g.next();
        g.next();
        assert_eq!(g.current(), a);
        for id in [a[1], a[0]] {
            let reveal = g.reveal_action(b[0]);
            assert_eq!(
                g.rule(second, reveal),
                RuleError::NotYourTurn { ship: b[0] }
            );
            g.activate(id);
        }
        assert_eq!(g.current(), b);
        g.activate(b[1]);
        g.activate(b[0]);
        g.next();
        assert_eq!(g.current(), a);
        for &id in &a {
            for action in [
                Action::Pass { ship: b[0] },
                Action::Engage {
                    ship: b[0],
                    target: id,
                    weapon: Weapon::default(),
                },
            ] {
                assert_eq!(
                    g.rule(second, action),
                    RuleError::NotYourTurn { ship: b[0] }
                );
            }
            g.ok(first, Action::Pass { ship: id });
        }
        assert_eq!(g.current(), b);
        assert!(g.undo(first));
        assert_eq!(g.current(), [a[1]]);
        g.ok(first, Action::Pass { ship: a[1] });
        for id in b {
            g.ok(second, Action::Pass { ship: id });
        }
        assert!(g.current().is_empty());
        g.next();
        g.s.validate().unwrap();
    }
}

#[test]
fn rules_own_ships_same_initiative_any_order() {
    let mut g = G::new();
    let h = g.squad(HOST, &[3, 3, 1]);
    g.face_off(300);
    g.next();
    for id in &h {
        g.dial(*id, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    assert_eq!(g.current(), vec![h[2]]);
    g.activate(h[2]);
    assert_eq!(g.current(), vec![h[0], h[1]]);
    // Druga przed pierwszą.
    g.activate(h[1]);
    assert_eq!(g.current(), vec![h[0]]);
    g.activate(h[0]);
    assert!(g.current().is_empty());
    assert_eq!(rules::can_advance(&g.s), Ok(()));
}

/// Stan bez `seq` i stosów cofania.
fn norm(s: &GameState) -> GameState {
    let mut s = s.clone();
    s.seq = 0;
    for p in &mut s.players {
        p.undo.clear();
    }
    s
}

#[test]
fn rules_undo_restores_round_and_activation() {
    let (mut g, [h2, h5, g2, g5]) = in_engagement();
    for (p, ship) in [(HOST, h5), (GUEST, g5), (HOST, h2), (GUEST, g2)] {
        g.ok(p, Action::Pass { ship });
    }
    g.next();
    let before = g.s.clone();
    assert_eq!(before.dials.len(), 4);
    g.next(); // End -> Planning, runda 2
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    assert_eq!((g.s.phase, g.s.round), (Phase::End, 1));
    assert_eq!(g.s.dials, before.dials);
    assert_eq!(g.s.first_player, before.first_player);

    // Cofnięcie manewru w aktywacji zdejmuje `activated`, statek wraca na kolejkę.
    let (mut g, [h2, ..]) = in_activation();
    let start = g.s.ship(h2).unwrap().pose;
    g.activate(h2);
    assert!(!g.current().contains(&h2));
    assert!(g.undo(HOST));
    let s = g.s.ship(h2).unwrap();
    assert!(!s.activated && s.pose == start);
    assert!(g.current().contains(&h2));
    assert!(!g.s.dials[&h2].executed);
    // Pas też się cofa.
    g.ok(HOST, Action::Pass { ship: h2 });
    assert!(g.s.ship(h2).unwrap().activated);
    assert!(g.undo(HOST));
    assert!(!g.s.ship(h2).unwrap().activated);
}

#[test]
fn rules_undo_is_never_blocked() {
    // W każdej fazie i w cudzej kolejce: `Undo` przechodzi `validate`.
    let (mut g, [_, h5, g2, _]) = in_activation_with_first(GUEST);
    // Gość cofa swoje odsłonięcie w trakcie aktywacji (tarcza znów zakryta).
    g.reveal(g2);
    assert!(g.undo(GUEST));
    assert!(g.s.dials[&g2].revealed.is_none());
    g.activate(g2);
    // Stos hosta: wystawienie, NextPhase, tarcze h2 i h5, NextPhase x2. Host cofa przejścia
    // faz, choć gość ruszył się już w aktywacji, a potem w planowaniu swoją tarczę.
    assert!(g.undo(HOST));
    assert_eq!(g.s.phase, Phase::System);
    assert!(g.undo(HOST));
    assert_eq!(g.s.phase, Phase::Planning);
    assert!(g.undo(HOST));
    assert!(!g.s.dials.contains_key(&h5));
    for phase in [
        Phase::Setup,
        Phase::Planning,
        Phase::System,
        Phase::Activation,
        Phase::Engagement,
        Phase::End,
    ] {
        g.s.phase = phase;
        assert_eq!(rules::validate(&g.s, HOST, &Action::Undo), Ok(()));
        assert_eq!(rules::validate(&g.s, GUEST, &Action::Undo), Ok(()));
    }
}

#[test]
fn rules_free_moves_after_activation_and_in_engagement() {
    let (mut g, [h2, ..]) = in_activation();
    g.activate(h2);
    // Ruch z akcji statku już aktywowanego i drugi manewr: wolne.
    g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: h2,
            action_move: ActionMove::Adjust { forward: true },
        },
    );
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: h2,
            maneuver: Maneuver::straight(1),
        },
    );
    let (mut g, [_, h5e, ..]) = in_engagement();
    // W walce ruchy (z kart) są wolne dla każdego statku.
    g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: h5e,
            action_move: ActionMove::Adjust { forward: true },
        },
    );
    g.ok(
        GUEST,
        Action::ExecuteManeuver {
            ship: h5e,
            maneuver: Maneuver::straight(1),
        },
    );
}

#[test]
fn rules_setup_is_free_and_set_phase_only_there() {
    let mut g = G::new();
    let h = g.squad(HOST, &[2]);
    // Rozstawienie: przeciąganie, ruchy, tarcze i odsłanianie bez kolejki.
    g.ok(
        HOST,
        Action::SetPose {
            object: h[0],
            pose: Pose::new(0, -300_000, 0),
        },
    );
    g.dial(h[0], Maneuver::straight(1));
    g.reveal(h[0]);
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: h[0],
            maneuver: Maneuver::straight(1),
        },
    );
    assert!(rules::queue(&g.s).is_empty());
    g.ok(
        GUEST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 3,
        },
    );
    assert_eq!(
        g.rule(
            GUEST,
            Action::SetPhase {
                phase: Phase::Setup,
                round: 0
            }
        ),
        RuleError::UseNextPhase
    );
    // Cofnięcie `SetPhase` jest wolne.
    assert!(g.undo(GUEST));
    assert_eq!(g.s.phase, Phase::Setup);
}

#[test]
fn rules_destroyed_ship_is_removed_with_dial_and_locks() {
    let (mut g, [h2, h5, g2, g5]) = in_engagement();
    let hull0 = |ship| Action::SetCounter {
        ship,
        counter: Counter::Hull,
        value: 0,
    };
    // Gość namierza h5; h5 traci kadłub i schodzi od razu (nikt w tej fazie jeszcze nie
    // walczył, więc ogień jednoczesny niczego nie wstrzymuje; krok 12b.2), razem z
    // namierzeniem na niego.
    g.ok(
        GUEST,
        Action::AddToken {
            ship: g5,
            token: Token::Lock { target: h5 },
        },
    );
    let lock = Token::Lock { target: h5 };
    let ev = g.ok(GUEST, hull0(h5));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::ShipDestroyed { ship, .. } if *ship == h5))
    );
    assert!(g.s.ship(h5).is_none());
    assert!(!g.s.dials.contains_key(&h5));
    assert_eq!(g.s.ship(g5).unwrap().token_count(lock), 0);
    assert_eq!(g.current(), vec![g5]);
    // Jedno `Undo` gościa przywraca kadłub, statek, tarczę i namierzenie.
    assert!(g.undo(GUEST));
    let s = g.s.ship(h5).unwrap();
    assert_eq!(s.counter(Counter::Hull), 3);
    assert!(g.s.dials.contains_key(&h5));
    assert_eq!(g.s.ship(g5).unwrap().token_count(lock), 1);
    // Poza walką tak samo.
    let (mut g, [h2b, ..]) = in_activation();
    g.ok(GUEST, hull0(h2b));
    assert!(g.s.ship(h2b).is_none());
    assert!(g.undo(GUEST));
    assert_eq!(g.s.ship(h2b).unwrap().counter(Counter::Hull), 3);
    // Statek testowy bez karty nigdy nie jest zniszczony.
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SpawnTestShip {
            owner: HOST,
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "t".into(),
        },
    );
    g.next();
    assert_eq!(g.s.ships.len(), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    let _ = (h2, g2);
}

#[test]
fn rules_replay_full_round_with_undo_and_save() {
    let (mut g, [h2, h5, g2, g5]) = in_activation();
    g.activate(h2);
    assert!(g.undo(HOST)); // 1
    g.activate(h2);
    g.activate(g2);
    g.activate(h5);
    g.ok(GUEST, Action::Pass { ship: g5 });
    assert!(g.undo(GUEST)); // 2
    g.activate(g5);
    g.next();
    for (p, ship, t) in [(HOST, h5, g5), (GUEST, g5, h5), (HOST, h2, g2)] {
        g.ok(
            p,
            Action::Engage {
                ship,
                target: t,
                weapon: Weapon::default(),
            },
        );
        g.resolve_attack(true);
    }
    g.ok(GUEST, Action::Pass { ship: g2 });
    g.next();
    g.next();
    assert!(g.undo(HOST)); // 3: z powrotem w fazie końcowej
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&replayed), state_hash(&g.s));
    assert_eq!(replayed, g.s);
    let undos = g.log.iter().filter(|e| e.action == Action::Undo).count();
    assert_eq!(undos, 3);
    // Zapis w bieżącym formacie (7) zachowuje stan; format 6 jest odrzucany.
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(back.restore().unwrap(), g.s);
    let old = SaveFile {
        format: 6,
        ..save.clone()
    }
    .to_bytes();
    assert_eq!(
        SaveFile::from_bytes(&old),
        Err(SaveError::UnsupportedFormat(6))
    );
}

#[test]
fn undo_maneuver_clears_executed_only_on_its_own_dial() {
    // Uwaga recenzenta do 10b.1: `UndoOp::Pose` pamięta commit tarczy, którą wykonał.
    let mut g = G::new();
    let a = g.squad(HOST, &[2])[0];
    g.dial(a, Maneuver::straight(1));
    g.reveal(a);
    let p1 = {
        g.ok(
            GUEST,
            Action::ExecuteManeuver {
                ship: a,
                maneuver: Maneuver::straight(1),
            },
        );
        g.s.ship(a).unwrap().pose
    };
    // Host: nowa tarcza B, odsłonięta i wykonana; statek ręcznie z powrotem w p1.
    g.dial(a, Maneuver::straight(2));
    g.reveal(a);
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(2),
        },
    );
    g.ok(
        HOST,
        Action::SetPose {
            object: a,
            pose: p1,
        },
    );
    let b = g.s.dials[&a];
    assert!(b.executed);
    // Gość cofa swój manewr (tarcza A): statek wraca, tarcza B zostaje wykonana.
    assert!(g.undo(GUEST));
    assert_ne!(g.s.ship(a).unwrap().pose, p1);
    assert_eq!(g.s.dials[&a], b);
}

#[test]
fn rules_first_player_roll_compares_crits_focus_hits_and_rerolls_ties() {
    use DieFace::*;
    let attempt = |h: [DieFace; 3], g: [DieFace; 3]| [h, g].concat();
    // Krytyk bije dwa trafienia.
    let f = attempt([Crit, Blank, Blank], [Hit, Hit, Hit]);
    assert_eq!(rules::first_player_roll(&f).2, HOST);
    // Remis krytyków: więcej skupień.
    let f = attempt([Crit, Hit, Hit], [Crit, Focus, Blank]);
    assert_eq!(rules::first_player_roll(&f).2, GUEST);
    // Remis krytyków i skupień: więcej trafień.
    let f = attempt([Focus, Hit, Blank], [Blank, Focus, Blank]);
    assert_eq!(rules::first_player_roll(&f).2, HOST);
    // Pełny remis: rozstrzyga następna próba; wynik ma kości obu prób.
    let f = [
        attempt([Hit, Blank, Focus], [Focus, Hit, Blank]),
        attempt([Blank, Blank, Blank], [Hit, Blank, Blank]),
        attempt([Crit, Crit, Crit], [Blank, Blank, Blank]),
    ]
    .concat();
    let (h, g, w) = rules::first_player_roll(&f);
    assert_eq!((h.len(), g.len(), w), (6, 6, GUEST));
    // Remis we wszystkich próbach: host.
    let f: Vec<DieFace> = (0..usize::from(FIRST_PLAYER_ATTEMPTS) * 6)
        .map(|_| Blank)
        .collect();
    let (h, _, w) = rules::first_player_roll(&f);
    assert_eq!((h.len(), w), (usize::from(FIRST_PLAYER_ATTEMPTS) * 3, HOST));
}

#[test]
fn rules_first_player_roll_is_fair_undoable_and_reset_each_round() {
    let (mut g, ids) = two_squads();
    for id in ids {
        g.dial(id, Maneuver::straight(2));
    }
    let before = g.s.clone();
    let roll = g.s.next_roll;
    let winner = g.first_player(GUEST);
    let RollOutcome::FirstPlayer {
        host,
        guest,
        winner: w,
    } = &g.s.roll_results[&roll].outcome
    else {
        panic!()
    };
    assert_eq!(*w, winner);
    assert_eq!(host.len(), guest.len());
    // Ścianek rzutu o pierwszego gracza nie da się zmienić ani przerzucić.
    assert_eq!(
        g.err(
            HOST,
            Action::SetDieFace {
                roll,
                die: 0,
                face: DieFace::Hit
            }
        ),
        ActionError::InvalidDie { roll, die: 0 }
    );
    // Cofnięcie (jawne w dzienniku) zdejmuje wynik i pierwszego gracza.
    assert!(g.undo(GUEST));
    let mut expect = norm(&before);
    expect.next_roll = g.s.next_roll;
    assert_eq!(norm(&g.s), expect);
    assert_eq!(g.s.first_player, None);
    // Ponowny rzut (tym razem hosta) i replay całego logu.
    g.first_player(HOST);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

// --- Krok 10c.1b: gałęzie z docs/flycasual-port.md (sekcja 3 "Fazy", 4.1, 4.6, 4.16, 4.19),
// odstępstwa XWA i decyzje użytkownika, zobowiązania, poprawki z recenzji 10c.1. ---

/// Zobowiązanie testowe (rzut bez skutku liczonego przez silnik).
fn pending(owner: PlayerId, ship: ObjectId) -> Pending {
    Pending {
        owner,
        ship,
        kind: PendingKind::Roll {
            reason: RollReason::Manual,
        },
    }
}

/// Ostatni wpis cofania gracza.
fn last_ops(g: &G, p: PlayerId) -> Vec<UndoOp> {
    g.s.player(p).undo.last().unwrap().ops.clone()
}

#[test]
fn fc_phase_order_and_round_counter() {
    // FlyCasual: Phases\MainPhases\SetupPhase.cs:27-40 (PH-1), SubPhases\RoundStartSubPhase.cs:18-31
    // (PH-2), MainPhases\PlanningPhase.cs:24-41 (PH-5), MainPhases\EndPhase.cs:22-35 (PH-18).
    use Phase::*;
    assert_eq!(rules::advance(Setup, 0), (Planning, 1));
    assert_eq!(rules::advance(Planning, 1), (System, 1));
    assert_eq!(rules::advance(System, 1), (Activation, 1));
    assert_eq!(rules::advance(Activation, 1), (Engagement, 1));
    assert_eq!(rules::advance(Engagement, 1), (End, 1));
    assert_eq!(rules::advance(End, 1), (Planning, 2));
    // PH-5: faza System jest zawsze (nikt nie ma zdolności systemowej) i nic nie wymaga.
    let (mut g, ids) = two_squads();
    for id in ids {
        g.dial(id, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, System);
    assert_eq!(rules::can_advance(&g.s), Ok(()));
}

#[test]
fn fc_phase_moments_have_no_side_effects_yet() {
    // FlyCasual: SubPhases\PlanningStartSubPhase.cs:18-23 (PH-3), ActivationStartSubPhase.cs
    // (PH-8), MainPhases\CombatPhase.cs:13-41 (PH-12), SubPhases\CombatSubPhase.cs:129-149
    // (PH-16), ActivationSubPhase.cs:118-138 (PH-11). Wyjście z aktywacji zamyka krok
    // akcji ostatniego statku. Wejście w planowanie zapisuje warunek cofnięcia
    // nawet przed pierwszym rzutem. Pozostałe przejścia dają samo UndoOp::Phase.
    let only_phase = |g: &mut G, p: PlayerId| {
        let before = g.s.activation;
        let ev = g.ok(p, Action::NextPhase);
        assert!(matches!(ev[..], [Event::PhaseChanged { .. }]), "{ev:?}");
        let ops = last_ops(g, p);
        assert!(matches!(ops[0], UndoOp::Phase { .. }));
        if g.s.phase == Phase::Planning {
            assert_eq!(
                ops[1..],
                [UndoOp::FirstPlayer {
                    from: None,
                    to: None
                }]
            );
            return;
        }
        assert_eq!(
            ops[1..],
            before
                .map(|a| UndoOp::Activation {
                    before: Some(a),
                    after: None
                })
                .as_slice()[..]
        );
    };
    let mut g = G::new();
    let h = g.squad(HOST, &[2]);
    let gs = g.squad(GUEST, &[4]);
    g.face_off(300);
    only_phase(&mut g, HOST); // Setup -> Planning (PH-1, PH-2, PH-3)
    g.dial(h[0], Maneuver::straight(1));
    g.dial(gs[0], Maneuver::straight(1));
    g.first_player(GUEST);
    only_phase(&mut g, GUEST); // System
    only_phase(&mut g, HOST); // Activation (PH-8)
    g.activate(h[0]);
    g.activate(gs[0]);
    only_phase(&mut g, HOST); // Engagement (PH-11, PH-12)
    // PH-12: walka zaczyna się od najwyższej inicjatywy.
    assert_eq!(g.current(), vec![gs[0]]);
    g.ok(GUEST, Action::Pass { ship: gs[0] });
    g.ok(HOST, Action::Pass { ship: h[0] });
    only_phase(&mut g, GUEST); // End (PH-16)
}

#[test]
fn fc_phase_activation_marks_ship_activated() {
    // FlyCasual: SubPhases\ActivationSubPhase.cs:191-199, MovementExecutionSubPhase.cs:30 (PH-10).
    // U nas `activated` ustawia pierwszy manewr albo `Pass`; ruch z akcji nie aktywuje.
    let (mut g, [h2, _, g2, _]) = in_activation();
    g.reveal(h2);
    g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: h2,
            action_move: ActionMove::Adjust { forward: true },
        },
    );
    assert!(!g.s.ship(h2).unwrap().activated);
    g.activate(h2);
    let ev = g.ok(GUEST, Action::Pass { ship: g2 });
    assert!(matches!(ev[..], [Event::Passed { ship, phase: Phase::Activation }] if ship == g2));
    assert!(g.s.ship(g2).unwrap().activated);
}

#[test]
fn fc_phase_pass_needs_no_confirmation() {
    // FlyCasual: SubPhases\CombatSubPhase.cs:294-375 (PH-15): okno "Are you sure?" przy celach.
    // USER U1: `Pass` przechodzi od razu, także gdy wrogi statek jest w zasięgu.
    let (mut g, [_, h5, _, g5]) = in_engagement();
    let ev = g.ok(HOST, Action::Pass { ship: h5 });
    assert!(matches!(ev[..], [Event::Passed { ship, phase: Phase::Engagement }] if ship == h5));
    assert!(g.s.ship(h5).unwrap().engaged);
    assert_eq!(g.current(), vec![g5]);
}

#[test]
fn fc_end_phase_resets_round_markers_and_dials() {
    // FlyCasual: Rules\RulesList\EndPhaseCleanupRule.cs:48-66, 76-103 (END-2), :51, 105-108
    // (END-3); u nas na końcu fazy końcowej, w jednym wpisie z `NextPhase`.
    let (mut g, ids) = in_engagement();
    for id in [ids[1], ids[3], ids[0], ids[2]] {
        let p = g.owner(id);
        g.ok(p, Action::Pass { ship: id });
    }
    g.next();
    assert!(g.s.ships.values().all(|s| s.activated && s.engaged));
    let ev = g.ok(GUEST, Action::NextPhase);
    assert!(matches!(
        ev[..],
        [
            Event::PhaseChanged {
                phase: Phase::Planning,
                round: 2
            },
            Event::RoundReset { round: 2, dials: 4 }
        ]
    ));
    assert!(g.s.ships.values().all(|s| !s.activated && !s.engaged));
    assert!(g.s.dials.is_empty());
    let ops = last_ops(&g, GUEST);
    let count = |f: fn(&UndoOp) -> bool| ops.iter().filter(|o| f(o)).count();
    assert!(matches!(ops[0], UndoOp::Phase { .. }));
    assert_eq!(count(|o| matches!(o, UndoOp::ShipRound { .. })), 4);
    assert_eq!(count(|o| matches!(o, UndoOp::DialRemoved { .. })), 4);
    assert_eq!(count(|o| matches!(o, UndoOp::FirstPlayer { .. })), 1);
    // Nawet po sprzątaniu rundy obaj gracze muszą móc odzyskać swoje tarcze.
    for local in &mut g.sec {
        local.prune(&g.s);
    }
    assert!(g.undo(GUEST));
    for id in ids {
        let local = &g.sec[usize::from(g.owner(id).index())];
        assert!(local.dials.contains_key(&g.s.dials[&id].commit));
    }
}

#[test]
fn fc_engage_target_must_be_enemy() {
    // FlyCasual: SubPhases\CombatSubPhase.cs:242-263 (LEG-4).
    let (mut g, [h2, h5, _, g5]) = in_engagement();
    assert_eq!(
        g.err(
            HOST,
            Action::Engage {
                ship: h5,
                target: h2,
                weapon: Weapon::default()
            }
        ),
        ActionError::InvalidTarget(h2)
    );
    assert_eq!(
        g.err(
            HOST,
            Action::Engage {
                ship: h5,
                target: h5,
                weapon: Weapon::default()
            }
        ),
        ActionError::InvalidTarget(h5)
    );
    g.ok(
        HOST,
        Action::Engage {
            ship: h5,
            target: g5,
            weapon: Weapon::default(),
        },
    );
}

#[test]
fn xwa_first_player_rolled_each_round() {
    // FlyCasual: MainPhases\PlanningPhase.cs:43-48 (PH-6, losowanie 50/50). XWA
    // (docs/rules-notes.md p. 2): rzut 3 kośćmi ataku na gracza, co rundę, po wszystkich
    // tarczach; planowanie kończy się dopiero po nim.
    let (mut g, ids) = two_squads();
    assert_eq!(g.s.first_player, None);
    let early = g.sec[0].commit_roll(RollSpec::FirstPlayer, secret(301));
    assert_eq!(g.rule(HOST, early), RuleError::DialsMissing { count: 4 });
    for id in ids {
        g.dial(id, Maneuver::straight(2));
    }
    assert_eq!(
        g.rule(GUEST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    let roll = g.s.next_roll;
    let w1 = g.first_player(HOST);
    let RollOutcome::FirstPlayer { host, guest, .. } = &g.s.roll_results[&roll].outcome else {
        panic!()
    };
    assert!(host.len() >= 3 && host.len().is_multiple_of(3) && host.len() == guest.len());
    assert_eq!(g.s.first_player, Some(w1));
    // Pełna runda (same pasy), potem nowa runda: pierwszy gracz od nowa.
    g.next();
    g.next();
    let [a, b, c, d] = if w1 == HOST {
        ids
    } else {
        [ids[2], ids[3], ids[0], ids[1]]
    };
    for id in [a, c, b, d] {
        let p = g.owner(id);
        g.ok(p, Action::Pass { ship: id });
    }
    g.next();
    for id in [b, d, a, c] {
        let p = g.owner(id);
        g.ok(p, Action::Pass { ship: id });
    }
    g.next();
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert_eq!(g.s.first_player, None);
    for id in ids {
        g.dial(id, Maneuver::straight(1));
    }
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    g.first_player(GUEST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
}

#[test]
fn restored_dial_can_be_revealed_after_cleanup_and_restart() {
    let (mut g, [ship, _, _, _]) = in_activation();
    g.ok(
        GUEST,
        Action::SetCounter {
            ship,
            counter: Counter::Hull,
            value: 0,
        },
    );
    assert!(g.s.ship(ship).is_none());
    g.sec[0].prune(&g.s);
    g.sec[0] = Secrets::from_bytes(&g.sec[0].to_bytes()).unwrap();
    assert!(g.undo(GUEST));
    g.reveal(ship);

    // Po zastąpieniu odsłoniętej tarczy można cofnąć i zamianę, i odsłonięcie.
    g.dial(ship, Maneuver::straight(1));
    g.sec[0].prune(&g.s);
    assert!(g.undo(HOST));
    assert!(g.undo(HOST));
    g.reveal(ship);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn setup_roll_must_finish_before_round_one() {
    let mut g = G::new();
    let seed_a = secret(610);
    let commit = g.sec[1].commit_roll(RollSpec::FirstPlayer, seed_a);
    g.ok(GUEST, commit);
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    g.ok(HOST, contribute(1, secret(611)));
    assert_eq!(
        g.rule(
            HOST,
            Action::SetPhase {
                phase: Phase::Planning,
                round: 1
            }
        ),
        RuleError::FirstPlayerMissing
    );
    g.ok(GUEST, Action::RollReveal { roll: 1, seed_a });
    g.next();
    assert_eq!(g.s.first_player, None);
    let commit = g.sec[1].commit_roll(RollSpec::FirstPlayer, secret(612));
    g.ok(GUEST, commit);
    assert_eq!(g.err(HOST, Action::Undo), ActionError::RollPending(2));
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert_eq!(g.s.phase, Phase::Setup);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn undo_destruction_does_not_restore_lock_on_missing_target() {
    let (mut g, [ship, _, target, _]) = in_engagement();
    let token = Token::Lock { target };
    g.ok(HOST, Action::AddToken { ship, token });
    for (actor, id) in [(HOST, ship), (GUEST, target)] {
        g.ok(
            actor,
            Action::SetCounter {
                ship: id,
                counter: Counter::Hull,
                value: 0,
            },
        );
    }
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(ship).unwrap().token_count(token), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_setup_roll_does_not_decide_round_one() {
    // Recenzja 10c.1 (zz_setup_roll_carries_into_round1): rzut w rozstawieniu ustala tylko
    // kolejność rozstawiania (RR SETUP); runda 1 ma własny rzut po tarczach (RR PLANNING).
    let mut g = G::new();
    let h = g.squad(HOST, &[2]);
    let gs = g.squad(GUEST, &[2]);
    let w = g.first_player(HOST);
    assert_eq!(g.s.first_player, Some(w));
    g.next();
    assert_eq!((g.s.phase, g.s.first_player), (Phase::Planning, None));
    assert!(last_ops(&g, HOST).contains(&UndoOp::FirstPlayer {
        from: Some(w),
        to: None
    }));
    // Cofnięcie przejścia przywraca rozstawienie razem z wynikiem rzutu.
    assert!(g.undo(HOST));
    assert_eq!((g.s.phase, g.s.first_player), (Phase::Setup, Some(w)));
    g.next();
    g.dial(h[0], Maneuver::straight(2));
    g.dial(gs[0], Maneuver::straight(2));
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::FirstPlayerMissing
    );
    g.first_player(GUEST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
}

#[test]
fn xwa_player_order_resets_at_each_initiative_in_engagement() {
    for first in [HOST, GUEST] {
        let (mut g, [h2, h5, g2, g5]) = in_engagement();
        g.s.first_player = Some(first);
        for (h, other) in [(h5, g5), (h2, g2)] {
            let (a, b) = if first == HOST {
                (h, other)
            } else {
                (other, h)
            };
            assert_eq!(g.current(), [a]);
            assert_eq!(
                g.rule(first.opponent(), Action::Pass { ship: b }),
                RuleError::NotYourTurn { ship: b }
            );
            g.ok(first, Action::Pass { ship: a });
            assert_eq!(g.current(), [b]);
            g.ok(first.opponent(), Action::Pass { ship: b });
        }
    }
}

#[test]
fn user_no_drag_outside_setup() {
    // USER U4: przeciąganie tylko w rozstawieniu; korekta pozycji w grze to `Undo`.
    let mut g = G::new();
    let h = g.squad(HOST, &[2])[0];
    let pose = |p| Action::SetPose {
        object: h,
        pose: Pose::new(0, p, 0),
    };
    g.ok(HOST, pose(-100_000));
    for phase in [
        Phase::Planning,
        Phase::System,
        Phase::Activation,
        Phase::Engagement,
        Phase::End,
    ] {
        let mut s = g.s.clone();
        s.phase = phase;
        assert_eq!(
            rules::validate(&s, HOST, &pose(0)),
            Err(RuleError::WrongPhase),
            "{phase:?}"
        );
        assert_eq!(
            rules::validate(&s, GUEST, &pose(0)),
            Err(RuleError::WrongPhase)
        );
    }
    g.next();
    assert_eq!(g.rule(HOST, pose(0)), RuleError::WrongPhase);
}

#[test]
fn user_system_phase_has_no_queue() {
    // FlyCasual: SubPhases\SystemsSubPhase.cs:64-115 (PH-7). USER U1: faza System bez listy
    // statków; odsłonięcia tarczy w niej nie ma (tylko w aktywacji).
    let (mut g, [h2, ..]) = two_squads();
    for id in g.s.ships.keys().copied().collect::<Vec<_>>() {
        g.dial(id, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
    assert!(rules::queue(&g.s).is_empty());
    let reveal = g.reveal_action(h2);
    assert_eq!(g.rule(HOST, reveal), RuleError::WrongPhase);
}

#[test]
fn pending_blocks_next_phase() {
    // Zobowiązanie wstawione ręcznie (dopisują je etapy 12-14): `NextPhase` czeka w każdej
    // fazie, `Undo` nie; stan przechodzi `validate` i zapis.
    let (mut g, [h2, h5, g2, g5]) = two_squads();
    for id in [h2, h5, g2, g5] {
        g.dial(id, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.s.pending.push(pending(GUEST, g5));
    g.s.validate().expect("stan z zobowiązaniem spójny");
    for phase in [
        Phase::Setup,
        Phase::Planning,
        Phase::System,
        Phase::Activation,
        Phase::Engagement,
        Phase::End,
    ] {
        let mut s = g.s.clone();
        s.phase = phase;
        assert_eq!(
            rules::can_advance(&s),
            Err(RuleError::Pending { ship: g5 }),
            "{phase:?}"
        );
    }
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::Pending { ship: g5 }
    );
    assert!(g.undo(GUEST)); // tarcza g5
    g.dial(g5, Maneuver::straight(1));
    g.s.pending.clear();
    g.next();
    assert_eq!(g.s.phase, Phase::System);
    // Migawka spoza zakresu jest odrzucana.
    let mut bad = g.s.clone();
    bad.pending.push(pending(HOST, bad.next_id));
    assert!(bad.validate().is_err());
}

#[test]
fn pending_blocks_next_initiative_only() {
    // Zobowiązanie statku ini 2 wstrzymuje krok ini 5, ale nie statki tej samej inicjatywy.
    let (mut g, [h2, h5, g2, g5]) = in_activation();
    g.activate(h2);
    g.s.pending.push(pending(HOST, h2));
    g.activate(g2);
    assert_eq!(g.current(), [h5]);
    let reveal = g.reveal_action(h5);
    assert_eq!(g.rule(HOST, reveal), RuleError::Pending { ship: h2 });
    assert_eq!(
        g.rule(GUEST, Action::Pass { ship: g5 }),
        RuleError::NotYourTurn { ship: g5 }
    );
    // Ruch statku już aktywowanego i `Undo` są wolne.
    g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: h2,
            action_move: ActionMove::Adjust { forward: true },
        },
    );
    // Zobowiązanie statku, którego nie ma na stole, wstrzymuje każdy krok kolejki.
    g.s.pending = vec![pending(HOST, 99)];
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h5 }),
        RuleError::Pending { ship: 99 }
    );
    g.s.pending.clear();
    g.activate(h5);
    g.activate(g5);
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
}

#[test]
fn pending_undo_op_restores_list() {
    // `UndoOp::Pending`: dopisane zobowiązanie cofa się zdjęciem, rozwiązane wstawieniem na
    // to samo miejsce; zmienione później - wpis nieaktualny. Wpisy wstawione ręcznie (żadna
    // akcja jeszcze ich nie tworzy).
    let (mut g, [h2, _, g2, _]) = in_activation();
    let (a, b) = (pending(HOST, h2), pending(GUEST, g2));
    let push_entry = |g: &mut G, op: UndoOp| {
        g.ok(HOST, Action::Chat { text: "x".into() });
        let seq = g.s.seq;
        g.s.players[0].undo.push(UndoEntry { seq, ops: vec![op] });
        g.s.validate().unwrap();
    };
    // Dopisane `b` na pozycji 1.
    g.s.pending = vec![a.clone(), b.clone()];
    push_entry(
        &mut g,
        UndoOp::Pending {
            item: b.clone(),
            index: 1,
            added: true,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.pending, vec![a.clone()]);
    // Rozwiązane `b` z pozycji 0: wraca przed `a`.
    push_entry(
        &mut g,
        UndoOp::Pending {
            item: b.clone(),
            index: 0,
            added: false,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.pending, vec![b.clone(), a.clone()]);
    // Nieaktualne: na pozycji 1 jest coś innego.
    push_entry(
        &mut g,
        UndoOp::Pending {
            item: b.clone(),
            index: 1,
            added: true,
        },
    );
    assert!(!g.undo(HOST));
    assert_eq!(g.s.pending, vec![b, a]);
}

#[test]
fn rules_replay_with_pending_snapshot_and_save() {
    // Determinizm: migawka z zobowiązaniem, log od migawki z cofaniem; zapis i odtworzenie
    // dają ten sam `state_hash`.
    let (mut g, [h2, h5, g2, g5]) = in_activation();
    g.s.pending.push(pending(GUEST, g2));
    let snapshot = g.s.clone();
    let from = g.log.len();
    g.activate(h2);
    g.activate(g2);
    assert!(g.undo(HOST));
    g.activate(h2);
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h5 }),
        RuleError::Pending { ship: g2 }
    );
    g.s.pending.clear();
    let snapshot2 = g.s.clone();
    let from2 = g.log.len();
    g.activate(h5);
    g.activate(g5);
    g.next();
    let save = SaveFile::new(snapshot.clone(), g.log[from..from2].to_vec());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    let mut mid = back.restore().unwrap();
    mid.pending.clear();
    assert_eq!(mid, snapshot2);
    let end = replay(snapshot2, &g.log[from2..]).unwrap();
    assert_eq!(state_hash(&end), state_hash(&g.s));
}

#[test]
fn destroyed_ship_takes_its_pending_with_it() {
    // Recenzja 10c.1b (PLAN.md 10c.2 p. 7): zdjęty statek zabiera swoje zobowiązania, inaczej
    // `NextPhase` czekałby na nie zawsze; `Undo` przywraca je na swoje miejsca.
    let (mut g, [h2, h5, g2, g5]) = in_engagement();
    g.s.pending = vec![pending(GUEST, g5), pending(HOST, h2), pending(GUEST, g5)];
    let snapshot = g.s.clone();
    g.ok(
        HOST,
        Action::SetCounter {
            ship: g5,
            counter: Counter::Hull,
            value: 0,
        },
    );
    assert!(g.s.ship(g5).is_none());
    assert_eq!(g.s.pending, vec![pending(HOST, h2)]);
    assert!(g.undo(HOST));
    assert_eq!(g.s.pending, snapshot.pending);
    assert!(g.s.ship(g5).is_some());
    // Kontrola migawki: zobowiązanie u gracza, który nie jest właścicielem statku.
    let mut bad = g.s.clone();
    bad.pending = vec![pending(HOST, g2)];
    assert!(bad.validate().is_err());
    let _ = h5;
}

#[test]
fn rules_full_tables_next_round_fits_undo_limit() {
    // Recenzja 10c.1 (zz_many_ships_end_deadlock): 2 x 16 statków; przejście z fazy końcowej
    // ma 2n + 2 skutków i nie może trafić na `TooManyChanges`.
    let mut g = G::new();
    let inits = vec![1; 16];
    let h = g.squad(HOST, &inits);
    let gs = g.squad(GUEST, &inits);
    g.next();
    let all: Vec<ObjectId> = h.iter().chain(&gs).copied().collect();
    for id in &all {
        g.dial(*id, Maneuver::straight(2));
    }
    g.first_player(GUEST);
    g.next();
    g.next();
    for _ in 0..2 {
        for id in &all {
            let p = g.owner(*id);
            g.ok(p, Action::Pass { ship: *id });
        }
        g.next();
    }
    assert_eq!(g.s.phase, Phase::End);
    let before = g.s.clone();
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert_eq!(last_ops(&g, HOST).len(), 2 * all.len() + 2);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
}

#[test]
fn rules_undo_round_marker_keeps_later_changes() {
    // Recenzja 10c.1: cofnięcie manewru cudzego statku po jego ataku nie zdejmuje `engaged`
    // (wpis pamięta tylko zmieniony znacznik), więc statek nie atakuje drugi raz.
    let mut g = G::new();
    let h = g.squad(HOST, &[2])[0];
    let x = g.squad(GUEST, &[5])[0];
    g.face_off(160);
    g.next();
    g.dial(h, Maneuver::straight(1));
    g.dial(x, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    g.next();
    g.activate(h);
    g.reveal(x);
    // Host wykonuje manewr statku gościa (rdzeń tego nie zabrania).
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: x,
            maneuver: Maneuver::straight(1),
        },
    );
    assert!(g.s.ship(x).unwrap().activated);
    g.ok(GUEST, Action::NextPhase);
    g.ok(
        GUEST,
        Action::Engage {
            ship: x,
            target: h,
            weapon: Weapon::default(),
        },
    );
    assert!(g.undo(HOST));
    let s = g.s.ship(x).unwrap();
    assert!(!s.activated && s.engaged);
    g.resolve_attack(true);
    assert_eq!(
        g.rule(
            GUEST,
            Action::Engage {
                ship: x,
                target: h,
                weapon: Weapon::default()
            }
        ),
        RuleError::NotYourTurn { ship: x }
    );
}

// --- Krok 10c.2: automaty manewrów, faza końcowa, `UseAbility` ------------------------------

/// Karta z tarczą: s1 niebieski, s2 biały, s3 czerwony, bl2 fioletowy; `f` zmienia resztę.
fn dial_card(f: impl FnOnce(&mut ShipCard)) -> ShipCard {
    let mut c = card(2);
    c.dial = vec![
        DialManeuver {
            maneuver: Maneuver::straight(1),
            difficulty: Difficulty::Blue,
        },
        DialManeuver {
            maneuver: Maneuver::straight(2),
            difficulty: Difficulty::White,
        },
        DialManeuver {
            maneuver: Maneuver::straight(3),
            difficulty: Difficulty::Red,
        },
        DialManeuver {
            maneuver: Maneuver::bank(Direction::Left, 2),
            difficulty: Difficulty::Purple,
        },
    ];
    f(&mut c);
    c
}

fn upgrade(xws: &str, charges: u16, charge_recover: i8, dual: bool) -> UpgradeCard {
    UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
            xws: xws.into(),
            name: format!("Card {xws}"),
        },
        slot: "Astromech".into(),
        points: 0,
        charges,
        dual,
        charge_recover,
        charges_b: 0,
        charge_recover_b: 0,
        program: Default::default(),
        bar: Default::default(),
        program_b: Default::default(),
        attack: None,
    }
}

const PURPLE: Maneuver = Maneuver::bank(Direction::Left, 2);

impl G {
    fn squad_of(&mut self, p: PlayerId, ships: Vec<ShipCard>) -> Vec<ObjectId> {
        let squad = Squad {
            extras: Vec::new(),
            ships,
            ..squad(&[])
        };
        let ev = self.ok(p, Action::SpawnSquad { player: p, squad });
        match ev.last() {
            Some(Event::SquadSpawned { ships, .. }) => ships.clone(),
            _ => panic!("{ev:?}"),
        }
    }

    fn place(&mut self, ship: ObjectId, pose: Pose) {
        self.ok(self.owner(ship), Action::SetPose { object: ship, pose });
    }

    fn give(&mut self, ship: ObjectId, token: Token, n: u16) {
        for _ in 0..n {
            self.ok(self.owner(ship), Action::AddToken { ship, token });
        }
    }

    fn set(&mut self, ship: ObjectId, counter: Counter, value: u16) {
        self.ok(
            self.owner(ship),
            Action::SetCounter {
                ship,
                counter,
                value,
            },
        );
    }

    fn tok(&self, ship: ObjectId, token: Token) -> u16 {
        self.s.ship(ship).unwrap().token_count(token)
    }

    fn cnt(&self, ship: ObjectId, counter: Counter) -> u16 {
        self.s.ship(ship).unwrap().counter(counter)
    }

    fn maneuver(&mut self, ship: ObjectId, m: Maneuver) -> Vec<Event> {
        self.ok(
            self.owner(ship),
            Action::ExecuteManeuver { ship, maneuver: m },
        )
    }
}

/// Wykonany manewr ze zdarzenia `Moved`.
fn run_of(ev: &[Event]) -> rules::ManeuverRun {
    ev.iter()
        .find_map(|e| match e {
            Event::Moved { maneuver, .. } => *maneuver,
            _ => None,
        })
        .expect("manewr w zdarzeniach")
}

/// Host i gość po jednym statku (`host`, `guest`), ustawione na macie daleko od siebie;
/// faza `Setup` (manewry bez blokad przebiegu).
fn duel(host: ShipCard, guest: ShipCard) -> (G, ObjectId, ObjectId) {
    let mut g = G::new();
    let h = g.squad_of(HOST, vec![host])[0];
    let x = g.squad_of(GUEST, vec![guest])[0];
    g.place(h, Pose::new(-200_000, -200_000, 0));
    g.place(x, Pose::new(200_000, 200_000, 180_000));
    (g, h, x)
}

/// `duel` w aktywacji: tarcze `mh` i `mg`, pierwszy gracz wylosowany.
fn duel_activation(
    host: ShipCard,
    guest: ShipCard,
    mh: Maneuver,
    mg: Maneuver,
) -> (G, ObjectId, ObjectId) {
    let (mut g, h, x) = duel(host, guest);
    g.next();
    g.dial(h, mh);
    g.dial(x, mg);
    g.first_player(HOST);
    g.next();
    g.next();
    assert_eq!(g.s.phase, Phase::Activation);
    (g, h, x)
}

/// Z aktywacji (`duel_activation`) do wejścia w fazę końcową: aktywacje, pasy w walce.
fn to_end(g: &mut G, ships: &[ObjectId]) -> Vec<Event> {
    while let Some(&s) = g.current().first() {
        assert!(ships.contains(&s));
        g.activate(s);
    }
    g.next();
    while let Some(&s) = g.current().first() {
        g.ok(g.owner(s), Action::Pass { ship: s });
    }
    let ev = g.ok(HOST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::End);
    ev
}

#[test]
fn fc_red_maneuver_gives_stress_and_undo_restores() {
    // STR-2 (`StressRule.cs:34-46`): czerwony z tarczy -> +1 stres, w tym samym wpisie co
    // ruch i aktywacja; jedno `Undo` przywraca pozę, znacznik aktywacji i stres.
    let (mut g, h, x) = duel_activation(
        dial_card(|_| {}),
        dial_card(|_| {}),
        Maneuver::straight(3),
        Maneuver::straight(2),
    );
    g.reveal(h);
    let before = g.s.clone();
    let ev = g.maneuver(h, Maneuver::straight(3));
    let run = run_of(&ev);
    assert_eq!(
        (run.maneuver, run.difficulty, run.replaced),
        (Maneuver::straight(3), Difficulty::Red, None)
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::TokenAdded { ship, token: Token::Stress, count: 1 } if *ship == h
    )));
    assert_eq!(g.tok(h, Token::Stress), 1);
    assert!(g.s.ship(h).unwrap().activated);
    assert!(g.undo(HOST));
    let s = g.s.ship(h).unwrap();
    assert_eq!(s.pose, before.ship(h).unwrap().pose);
    assert!(!s.activated);
    assert_eq!(g.tok(h, Token::Stress), 0);
    assert_eq!(g.s.ship(h), before.ship(h));
    assert_eq!(g.s.dials[&h], before.dials[&h]);
    // STR-4: biały bez zmian stresu.
    g.ok(HOST, Action::Pass { ship: h });
    g.reveal(x);
    let ev = g.maneuver(x, Maneuver::straight(2));
    assert_eq!(run_of(&ev).difficulty, Difficulty::White);
    assert_eq!(g.tok(x, Token::Stress), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_blue_maneuver_removes_one_stress_strain_and_deplete() {
    // STR-3 (`StressRule.cs:47-59`), STN-3 (`StrainRule.cs:55-74`), DEP-3
    // (`DepleteRule.cs:38-52`), docs/rules-notes.md p. 4.
    let (mut g, h, _) = duel(dial_card(|_| {}), dial_card(|_| {}));
    g.give(h, Token::Stress, 2);
    g.give(h, Token::Strain, 1);
    g.give(h, Token::Deplete, 1);
    let ev = g.maneuver(h, Maneuver::straight(1));
    assert_eq!(run_of(&ev).difficulty, Difficulty::Blue);
    assert_eq!(g.tok(h, Token::Stress), 1);
    assert_eq!(g.tok(h, Token::Strain), 0);
    assert_eq!(g.tok(h, Token::Deplete), 0);
    let ops = last_ops(&g, HOST);
    assert_eq!(
        ops.iter()
            .filter(|o| matches!(o, UndoOp::TokenRemoved { .. }))
            .count(),
        3
    );
    // Bez żetonów niebieski niczego nie zmienia poza pozą.
    g.maneuver(h, Maneuver::straight(1));
    g.maneuver(h, Maneuver::straight(1));
    assert_eq!(g.tok(h, Token::Stress), 0);
    let ops = last_ops(&g, HOST);
    assert!(matches!(ops[..], [UndoOp::Pose { .. }]), "{ops:?}");
    // Cofnięcie pierwszego niebieskiego przywraca po jednym stresie, strain i deplete.
    for _ in 0..3 {
        assert!(g.undo(HOST));
    }
    assert_eq!(g.tok(h, Token::Stress), 2);
    assert_eq!(g.tok(h, Token::Strain), 1);
    assert_eq!(g.tok(h, Token::Deplete), 1);
}

#[test]
fn xwa_purple_without_force_is_white_2_straight() {
    // STR-7 (`MovementExecutionSubPhase.cs:49-53`), PUR-1 (`PurpleManeuversRule.cs:9-29`),
    // docs/rules-notes.md p. 5: bez Mocy fioletowy wykonuje się jako biały prosty 2, bez
    // wydania Mocy i bez stresu (zamiast `RuleError::NoForce` z pierwotnego opisu 10c.2).
    let (mut g, h, x) = duel(dial_card(|c| c.force = 2), dial_card(|_| {}));
    let start = g.s.ship(x).unwrap().pose;
    let ev = g.maneuver(x, PURPLE);
    let run = run_of(&ev);
    assert_eq!(
        (run.maneuver, run.difficulty, run.replaced),
        (
            rules::STRESS_MANEUVER,
            Difficulty::White,
            Some(rules::Replaced::PurpleWithoutForce)
        )
    );
    let s2 = crate::geometry::final_pose(start, Maneuver::straight(2), BaseSize::Small).unwrap();
    assert_eq!(g.s.ship(x).unwrap().pose, s2);
    assert_eq!(g.tok(x, Token::Stress), 0);
    assert_eq!(g.cnt(x, Counter::Force), 0);
    // Z Mocą 2 -> Moc 1, bez stresu.
    assert_eq!(g.cnt(h, Counter::Force), 2);
    let ev = g.maneuver(h, PURPLE);
    let run = run_of(&ev);
    assert_eq!((run.difficulty, run.replaced), (Difficulty::Purple, None));
    assert_eq!(g.cnt(h, Counter::Force), 1);
    assert_eq!(g.tok(h, Token::Stress), 0);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(h, Counter::Force), 2);
}

#[test]
fn xwa_red_while_stressed_becomes_white_2_straight() {
    // STR-6 (`MovementExecutionSubPhase.cs:41-47`), docs/rules-notes.md p. 3: statek ze
    // stresem zamiast czerwonego wykonuje biały prosty 2, bez nowego stresu. Zdolność
    // zmieniająca manewr działa przed zamianą: gracz klika `ExecuteManeuverAs` z innym kolorem.
    let (mut g, h, _) = duel(dial_card(|_| {}), dial_card(|_| {}));
    g.give(h, Token::Stress, 1);
    let start = g.s.ship(h).unwrap().pose;
    let ev = g.maneuver(h, Maneuver::straight(3));
    assert_eq!(
        run_of(&ev).replaced,
        Some(rules::Replaced::RedWhileStressed)
    );
    let s2 = crate::geometry::final_pose(start, Maneuver::straight(2), BaseSize::Small).unwrap();
    assert_eq!(g.s.ship(h).unwrap().pose, s2);
    assert_eq!(g.tok(h, Token::Stress), 1);
    // Ten sam manewr jako biały (karta zmieniła kolor) wykonuje się normalnie.
    let pose = g.s.ship(h).unwrap().pose;
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuverAs {
            ship: h,
            maneuver: Maneuver::straight(3),
            difficulty: Difficulty::White,
            keep_red: false,
        },
    );
    assert_eq!(run_of(&ev).replaced, None);
    let s3 = crate::geometry::final_pose(pose, Maneuver::straight(3), BaseSize::Small).unwrap();
    assert_eq!(g.s.ship(h).unwrap().pose, s3);
    assert_eq!(g.tok(h, Token::Stress), 1);
}

#[test]
fn fc_maneuver_as_uses_given_color_and_same_blocks() {
    // `ExecuteManeuverAs`: kolor z akcji, poza tym jak `ExecuteManeuver` (blokady, tarcza,
    // aktywacja). Czerwony dla manewru białego na tarczy daje stres; statek bez karty
    // (`ExecuteManeuver`) ma zawsze biały.
    let (mut g, h, x) = duel_activation(
        dial_card(|_| {}),
        dial_card(|_| {}),
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    let as_red = |ship| Action::ExecuteManeuverAs {
        ship,
        maneuver: Maneuver::straight(2),
        difficulty: Difficulty::Red,
        keep_red: false,
    };
    assert_eq!(
        g.rule(HOST, as_red(h)),
        RuleError::DialNotRevealed { ship: h }
    );
    g.reveal(h);
    let ev = g.ok(HOST, as_red(h));
    assert_eq!(run_of(&ev).difficulty, Difficulty::Red);
    assert_eq!(g.tok(h, Token::Stress), 1);
    assert!(g.s.ship(h).unwrap().activated);
    assert!(g.s.dials[&h].executed);
    // Statek testowy bez karty: manewr z `ExecuteManeuver` jest biały.
    let mut t = G::new();
    t.ok(
        HOST,
        Action::SpawnTestShip {
            owner: HOST,
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "t".into(),
        },
    );
    let ev = t.maneuver(1, Maneuver::straight(3));
    assert_eq!(run_of(&ev).difficulty, Difficulty::White);
    assert_eq!(t.tok(1, Token::Stress), 0);
    let _ = x;
}

#[test]
fn xwa_off_mat_still_checks_difficulty() {
    // Odstępstwo od STR-1 (`StressRule.cs:15`) i PUR-2 (`PurpleManeuversRule.cs:11`) do etapu
    // 13: FlyCasual pomija stres i Moc statku poza matą, bo ten od razu ucieka; RR takiej
    // reguły nie ma, a ucieczki (OFF-1) jeszcze nie ma, więc skutki koloru działają zawsze.
    let (mut g, h, _) = duel(dial_card(|c| c.force = 1), dial_card(|_| {}));
    g.place(h, Pose::new(0, 400_000, 0));
    let ev = g.maneuver(h, Maneuver::straight(3));
    let to = g.s.ship(h).unwrap().pose;
    assert!(rules::off_mat(to, BaseSize::Small), "{to:?}");
    assert_eq!(run_of(&ev).difficulty, Difficulty::Red);
    assert_eq!(g.tok(h, Token::Stress), 1);
    g.place(h, Pose::new(0, 400_000, 0));
    g.maneuver(h, PURPLE);
    assert!(rules::off_mat(g.s.ship(h).unwrap().pose, BaseSize::Small));
    assert_eq!(g.cnt(h, Counter::Force), 0);
    assert_eq!(g.tok(h, Token::Stress), 1);
    g.place(h, Pose::new(0, 400_000, 0));
    g.give(h, Token::Strain, 1);
    g.maneuver(h, Maneuver::straight(1));
    assert!(rules::off_mat(g.s.ship(h).unwrap().pose, BaseSize::Small));
    assert_eq!(g.tok(h, Token::Stress), 0);
    assert_eq!(g.tok(h, Token::Strain), 0);
    // Granica maty (dla ucieczki w etapie 13): baza stykająca się z krawędzią jest na macie.
    assert!(!rules::off_mat(Pose::new(0, 437_200, 0), BaseSize::Small));
    assert!(rules::off_mat(Pose::new(0, 437_201, 0), BaseSize::Small));
}

#[test]
fn xwa_partial_maneuver_still_checks_difficulty() {
    // docs/rules-notes.md p. 7 (RR OVERLAP): częściowo wykonany manewr jest wykonany, więc
    // czerwony daje stres także przy najechaniu na statek.
    let (mut g, h, x) = duel(dial_card(|_| {}), dial_card(|_| {}));
    g.place(x, Pose::new(-200_000, -50_000, 180_000));
    let ev = g.maneuver(h, Maneuver::straight(3));
    assert!(
        ev.iter().any(|e| matches!(
            e,
            Event::Moved { kind: crate::geometry::MoveKind::Partial { .. }, bumped, .. } if bumped == &[x]
        )),
        "{ev:?}"
    );
    assert_eq!(g.tok(h, Token::Stress), 1);
}

#[test]
fn fc_end_phase_recovers_charges_and_force() {
    // CHG-1, CHG-3 (`ChargeRule.cs:13-24`), FRC-1 (`ForceRule.cs:9-21`): wejście w fazę końcową
    // odnawia ładunki pilota, ulepszeń i Moc o `*_recover`, nie ponad wartość startową;
    // `Undo` przejścia przywraca liczniki.
    let card_h = dial_card(|c| {
        c.charges = 2;
        c.charge_recover = 1;
        c.force = 2;
        c.force_recover = 1;
        c.upgrades = vec![upgrade("r2astromech", 2, 1, false)];
    });
    let (mut g, h, x) = duel_activation(
        card_h.clone(),
        card_h,
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    g.set(h, Counter::Charges, 0);
    g.set(h, Counter::Force, 0);
    g.set(h, Counter::UpgradeCharges(0), 1);
    let ev = to_end(&mut g, &[h, x]);
    assert_eq!(g.cnt(h, Counter::Charges), 1);
    assert_eq!(g.cnt(h, Counter::Force), 1);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    // Statek z pełnymi licznikami: bez zmian (nie ponad wartość startową).
    assert_eq!(g.cnt(x, Counter::Charges), 2);
    assert_eq!(g.cnt(x, Counter::Force), 2);
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, Event::CounterChanged { .. }))
            .count(),
        3
    );
    // `Undo` wejścia w fazę końcową przywraca liczniki.
    assert!(g.undo(HOST));
    assert_eq!(g.s.phase, Phase::Engagement);
    assert_eq!(g.cnt(h, Counter::Charges), 0);
    assert_eq!(g.cnt(h, Counter::Force), 0);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 1);
    // Licznik ponad wartością startową (ręcznie) nie jest obcinany.
    assert_eq!(rules::recovered(3, 2, 1), 3);
    assert_eq!(rules::recovered(0, 2, 1), 1);
    assert_eq!(rules::recovered(1, 2, 3), 2);
}

#[test]
fn fc_negative_recover_loses_charges_not_below_zero() {
    // CHG-2 (`GenericShipCore.cs:397-400`, `UpgradeCardState.cs:99-102`), docs/rules-notes.md
    // p. 6: ujemne odnawianie odbiera ładunki, nie poniżej 0.
    let card_h = dial_card(|c| {
        c.charges = 3;
        c.charge_recover = -2;
        c.upgrades = vec![upgrade("bomb", 1, -1, false)];
    });
    let (mut g, h, x) = duel_activation(
        card_h,
        dial_card(|_| {}),
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    to_end(&mut g, &[h, x]);
    assert_eq!(g.cnt(h, Counter::Charges), 1);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 0);
    g.next();
    for s in [h, x] {
        g.dial(s, Maneuver::straight(2));
    }
    g.first_player(GUEST);
    g.next();
    g.next();
    to_end(&mut g, &[h, x]);
    assert_eq!(g.cnt(h, Counter::Charges), 0);
    assert_eq!(rules::recovered(1, 3, -2), 0);
}

#[test]
fn xwa_flipped_card_uses_side_b_charges_and_recover() {
    // CHG-3/CHG-4 (`ChargeRule.cs:21-33`) z wartościami aktywnej strony (XWA, PLAN.md 10c.2
    // p. 10): Intercept Booster ma na stronie A 3 ładunki i `recovers: -1`, na stronie B nic.
    // Po obróceniu faza końcowa nie odbiera ładunku, a limit `UseAbility` bierze stronę B.
    let mut booster = upgrade("interceptbooster", 3, -1, true);
    booster.charges_b = 0;
    booster.charge_recover_b = 0;
    // Karta odwrotna: strona B z ładunkami i odnawianiem (limit i odnawianie ze strony B).
    let mut other = upgrade("sidebcharges", 0, 0, true);
    other.charges_b = 2;
    other.charge_recover_b = 1;
    let card_h = dial_card(|c| c.upgrades = vec![booster, other]);
    let (mut g, h, x) = duel_activation(
        card_h,
        dial_card(|_| {}),
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 3);
    g.ok(HOST, Action::FlipCard { ship: h, card: 0 });
    g.ok(HOST, Action::FlipCard { ship: h, card: 1 });
    // Strona B karty 1 ma 2 ładunki: licznik 0 rośnie do 2, nie wyżej.
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Upgrade(1),
            ops: vec![AbilityOp::CardCharge(5)],
        },
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(1)), 2);
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Upgrade(1),
            ops: vec![AbilityOp::CardCharge(-2)],
        },
    );
    // Strona B karty 0 ma 0 ładunków: dodatnia delta nie podnosi licznika ponad 3 ani
    // nie obcina go (ręczna wartość zostaje).
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Upgrade(0),
            ops: vec![AbilityOp::CardCharge(1)],
        },
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 3);
    to_end(&mut g, &[h, x]);
    // Karta 0 obrócona: `recovers` strony B = 0, ładunek zostaje (strona A odebrałaby 1).
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 3);
    // Karta 1 obrócona: strona B odnawia 1.
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(1)), 1);
    // `Undo` przejścia i obrót z powrotem: strona A odbiera ładunek.
    assert!(g.undo(HOST));
    g.ok(HOST, Action::FlipCard { ship: h, card: 0 });
    g.next();
    assert_eq!(g.s.phase, Phase::End);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(1)), 1);
}

#[test]
fn xwa_first_flip_to_side_b_starts_its_charges() {
    // `SpawnSquad` zakłada licznik ładunków tylko ze strony A. Karta z ładunkami wyłącznie na
    // stronie B dostaje przy pierwszym obróceniu wartość startową strony B (bez zmiany formatu);
    // licznik niepusty zostaje, `Undo` obrotu cofa też licznik. Tak samo `AbilityOp::Flip`.
    let mut card_b = upgrade("onlyb", 0, 0, true);
    card_b.charges_b = 2;
    let (mut g, h, _) = duel(dial_card(|c| c.upgrades = vec![card_b]), dial_card(|_| {}));
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 0);
    let ev = g.ok(HOST, Action::FlipCard { ship: h, card: 0 });
    assert_eq!(ev.len(), 2);
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    assert!(g.undo(HOST));
    assert!(!g.s.ship(h).unwrap().flipped.contains(&0));
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 0);
    // Przez zdolność z obrotem, potem wydanie ładunku i obrót tam i z powrotem: licznik 1 zostaje.
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Upgrade(0),
            ops: vec![AbilityOp::Flip],
        },
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Upgrade(0),
            ops: vec![AbilityOp::CardCharge(-1)],
        },
    );
    g.ok(HOST, Action::FlipCard { ship: h, card: 0 });
    g.ok(HOST, Action::FlipCard { ship: h, card: 0 });
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 1);
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&replayed), state_hash(&g.s));
}

fn tractor_choice(choice: u8) -> Action {
    Action::AbilityInput {
        input: crate::action::AbilityInput::Option(choice),
    }
}

#[test]
fn xwa_end_phase_cleanup_before_recover() {
    // PH-17 (XWA: sprzątanie przed odnawianiem), END-5, TOK-3, JAM-5 (zagłuszenie zostaje do
    // fazy końcowej i wtedy znika), DIS-2, TRB-6 (promień znika; docs/rules-notes.md p. 15):
    // znikają zielone i pomarańczowe, zostają czerwone, niebieskie i namierzenia. Jeden wpis
    // cofania przywraca żetony i liczniki.
    let card_h = dial_card(|c| {
        c.force = 1;
        c.force_recover = 1;
    });
    let (mut g, h, x) = duel_activation(
        card_h,
        dial_card(|_| {}),
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    // Od kroku 12a żetony mają skutki przy nałożeniu: zagłuszenie zdejmuje zielone żetony
    // i namierzenia, jonizacja zrywa namierzenia, a manewr jonowy zdejmuje jony. Dlatego
    // statki aktywują się przed nałożeniem, a zagłuszenie i jony leżą na drugim statku.
    g.activate(h);
    g.activate(x);
    let gone = [
        Token::Focus,
        Token::Evade,
        Token::Calculate,
        Token::ReinforceFore,
        Token::ReinforceAft,
        Token::Tractor,
        Token::Disarm,
    ];
    let stay = [
        Token::Stress,
        Token::Strain,
        Token::Deplete,
        Token::Cloak,
        Token::Lock { target: x },
    ];
    for t in gone.iter().chain(&stay) {
        g.give(h, *t, 2);
        if *t == Token::Tractor {
            g.ok(HOST, tractor_choice(0));
        }
    }
    g.give(x, Token::Jam, 2);
    g.give(x, Token::Ion, 2);
    g.set(h, Counter::Force, 0);
    let before_tokens = g.s.ship(h).unwrap().tokens.clone();
    let before_x = g.s.ship(x).unwrap().tokens.clone();
    let ev = to_end(&mut g, &[h, x]);
    for t in gone {
        assert_eq!(g.tok(h, t), 0, "{t:?}");
    }
    for t in stay {
        assert_eq!(g.tok(h, t), 2, "{t:?}");
    }
    assert_eq!(g.tok(x, Token::Jam), 0);
    assert_eq!(g.tok(x, Token::Ion), 2);
    assert_eq!(g.cnt(h, Counter::Force), 1);
    // Kolejność zdarzeń: najpierw zdjęcie żetonów (zielone, potem pomarańczowe), potem
    // odnawianie.
    let i_clear = ev
        .iter()
        .position(|e| matches!(e, Event::TokensCleared { .. }))
        .unwrap();
    let i_rec = ev
        .iter()
        .position(|e| matches!(e, Event::CounterChanged { .. }))
        .unwrap();
    assert!(i_clear < i_rec);
    match &ev[i_clear] {
        Event::TokensCleared { ship, tokens } => {
            assert_eq!(*ship, h);
            let order: Vec<Token> = tokens.iter().map(|(t, _)| *t).collect();
            assert_eq!(
                order,
                [
                    Token::Focus,
                    Token::Evade,
                    Token::Calculate,
                    Token::ReinforceFore,
                    Token::ReinforceAft,
                    Token::Tractor,
                    Token::Disarm
                ]
            );
            assert!(tokens.iter().all(|(_, n)| *n == 2));
        }
        e => panic!("{e:?}"),
    }
    // Jedna pozycja odwrócenia na statek dla żetonów.
    let ops = last_ops(&g, HOST);
    assert_eq!(
        ops.iter()
            .filter(|o| matches!(o, UndoOp::TokensCleared { .. }))
            .count(),
        2
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(h).unwrap().tokens, before_tokens);
    assert_eq!(g.s.ship(x).unwrap().tokens, before_x);
    assert_eq!(g.cnt(h, Counter::Force), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_token_classes() {
    // TOK-3: tabela klas z `Tokens\*.cs` i RR TOKENS (docs/rules-notes.md p. 10).
    use rules::{TokenColor::*, TokenShape::*};
    let table = [
        (Token::Focus, Green),
        (Token::Evade, Green),
        (Token::Calculate, Green),
        (Token::ReinforceFore, Green),
        (Token::ReinforceAft, Green),
        (Token::Jam, Orange),
        (Token::Tractor, Orange),
        (Token::Disarm, Orange),
        (Token::Stress, Red),
        (Token::Strain, Red),
        (Token::Deplete, Red),
        (Token::Ion, Red),
        (Token::Cloak, Blue),
        (Token::Lock { target: 1 }, Blue),
    ];
    for (t, c) in table {
        assert_eq!(rules::token_color(t), c, "{t:?}");
        let round = matches!(c, Green | Orange);
        assert_eq!(rules::token_shape(t) == Circular, round, "{t:?}");
        assert_eq!(rules::token_shape(t) == Square, !round, "{t:?}");
        assert_eq!(rules::removed_in_end_phase(t), round, "{t:?}");
    }
}

#[test]
fn ability_pays_costs_first_and_undoes_in_one_step() {
    // `UseAbility`: koszt ładunkiem karty i skutek żetonem; jedno `Undo` cofa oba; bez ładunków
    // `CannotPay` (stan bez zmian); gość nie użyje karty statku hosta.
    let card_h = dial_card(|c| {
        c.charges = 1;
        c.force = 2;
        c.shields = 2;
        c.upgrades = vec![
            upgrade("r2astromech", 2, 0, false),
            upgrade("foils", 0, 0, true),
        ];
    });
    let (mut g, h, x) = duel(card_h, dial_card(|_| {}));
    g.next(); // w każdej fazie, poza kolejką
    let use_ = |card, ops: Vec<AbilityOp>| Action::UseAbility { ship: h, card, ops };
    let ev = g.ok(
        HOST,
        use_(
            CardSlot::Pilot,
            vec![
                AbilityOp::Token {
                    token: Token::Evade,
                    delta: 1,
                },
                AbilityOp::CardCharge(-1),
            ],
        ),
    );
    assert!(matches!(ev[0], Event::AbilityUsed { ship, card: CardSlot::Pilot, .. } if ship == h));
    // Koszt przed skutkiem, choć na liście jest drugi.
    let i_pay = ev
        .iter()
        .position(|e| matches!(e, Event::CounterChanged { .. }))
        .unwrap();
    let i_gain = ev
        .iter()
        .position(|e| matches!(e, Event::TokenAdded { .. }))
        .unwrap();
    assert!(i_pay < i_gain);
    assert_eq!(g.cnt(h, Counter::Charges), 0);
    assert_eq!(g.tok(h, Token::Evade), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(h, Counter::Charges), 1);
    assert_eq!(g.tok(h, Token::Evade), 0);
    // Dwa koszty z jednego ładunku: brak pokrycia, nic się nie zmienia (także pierwszy koszt).
    assert_eq!(
        g.err(
            HOST,
            use_(
                CardSlot::Pilot,
                vec![AbilityOp::CardCharge(-1), AbilityOp::CardCharge(-1)]
            )
        ),
        ActionError::CannotPay { ship: h }
    );
    assert_eq!(
        g.err(
            HOST,
            use_(
                CardSlot::Pilot,
                vec![AbilityOp::Token {
                    token: Token::Focus,
                    delta: -1
                }]
            )
        ),
        ActionError::CannotPay { ship: h }
    );
    // Gość nie użyje karty statku hosta.
    assert_eq!(
        g.err(GUEST, use_(CardSlot::Pilot, vec![])),
        ActionError::NotOwner(h)
    );
    // Karta musi istnieć; obrót tylko ulepszenia dwustronnego; najwyżej 8 pozycji.
    assert_eq!(
        g.err(HOST, use_(CardSlot::Upgrade(5), vec![])),
        ActionError::UnknownCard { ship: h, card: 5 }
    );
    assert_eq!(
        g.err(HOST, use_(CardSlot::Upgrade(0), vec![AbilityOp::Flip])),
        ActionError::NotDual { ship: h, card: 0 }
    );
    assert_eq!(
        g.err(HOST, use_(CardSlot::Pilot, vec![AbilityOp::Flip])),
        ActionError::InvalidAbility
    );
    assert_eq!(
        g.err(HOST, use_(CardSlot::Pilot, vec![AbilityOp::Force(0); 9])),
        ActionError::InvalidAbility
    );
    // Ładunki ulepszenia, Moc i tarcze; skutki przycinane do wartości startowej.
    g.ok(
        HOST,
        use_(
            CardSlot::Upgrade(0),
            vec![
                AbilityOp::CardCharge(-2),
                AbilityOp::Force(-1),
                AbilityOp::Shields(-2),
            ],
        ),
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 0);
    assert_eq!(g.cnt(h, Counter::Force), 1);
    assert_eq!(g.cnt(h, Counter::Shields), 0);
    g.ok(
        HOST,
        use_(
            CardSlot::Upgrade(0),
            vec![
                AbilityOp::CardCharge(5),
                AbilityOp::Force(9),
                AbilityOp::Shields(1),
            ],
        ),
    );
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    assert_eq!(g.cnt(h, Counter::Force), 2);
    assert_eq!(g.cnt(h, Counter::Shields), 1);
    // Obrót ulepszenia dwustronnego i samo ogłoszenie (pusta lista) mają wpis cofania.
    g.ok(HOST, use_(CardSlot::Upgrade(1), vec![AbilityOp::Flip]));
    assert!(g.s.ship(h).unwrap().flipped.contains(&1));
    let ev = g.ok(HOST, use_(CardSlot::Upgrade(1), vec![]));
    assert_eq!(ev.len(), 1);
    assert!(g.undo(HOST)); // ogłoszenie
    assert!(g.undo(HOST)); // obrót
    assert!(!g.s.ship(h).unwrap().flipped.contains(&1));
    // Namierzenie przez zdolność: cel musi istnieć.
    assert_eq!(
        g.err(
            HOST,
            use_(
                CardSlot::Pilot,
                vec![AbilityOp::Token {
                    token: Token::Lock { target: h },
                    delta: 1
                }]
            )
        ),
        ActionError::InvalidLockTarget(h)
    );
    g.ok(
        HOST,
        use_(
            CardSlot::Pilot,
            vec![AbilityOp::Token {
                token: Token::Lock { target: x },
                delta: 1,
            }],
        ),
    );
    // Statek testowy bez karty pilota: zdolności nie ma.
    let mut t = G::new();
    t.ok(
        HOST,
        Action::SpawnTestShip {
            owner: HOST,
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "t".into(),
        },
    );
    assert_eq!(
        t.err(
            HOST,
            Action::UseAbility {
                ship: 1,
                card: CardSlot::Pilot,
                ops: vec![]
            }
        ),
        ActionError::InvalidAbility
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn rules_replay_round_with_automata_and_save_format_8() {
    // Pełna runda z czerwonym manewrem, `UseAbility`, cofnięciami i fazą końcową: odtworzenie
    // logu daje ten sam stan; zapis w formacie 8, format 7 odrzucany.
    let card_h = dial_card(|c| {
        c.charges = 2;
        c.charge_recover = 1;
        c.force = 1;
        c.force_recover = 1;
    });
    let (mut g, h, x) = duel_activation(card_h.clone(), card_h, Maneuver::straight(3), PURPLE);
    g.activate(h);
    assert_eq!(g.tok(h, Token::Stress), 1);
    g.activate(x);
    assert_eq!(g.cnt(x, Counter::Force), 0);
    assert!(g.undo(GUEST));
    g.activate(x);
    g.ok(
        HOST,
        Action::UseAbility {
            ship: h,
            card: CardSlot::Pilot,
            ops: vec![
                AbilityOp::CardCharge(-1),
                AbilityOp::Token {
                    token: Token::Focus,
                    delta: 1,
                },
            ],
        },
    );
    to_end(&mut g, &[h, x]);
    assert_eq!(g.tok(h, Token::Focus), 0);
    assert_eq!(g.cnt(h, Counter::Charges), 2);
    assert_eq!(g.cnt(x, Counter::Force), 1);
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&replayed), state_hash(&g.s));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(back.restore().unwrap(), g.s);
    let old = SaveFile {
        format: 8,
        ..save.clone()
    }
    .to_bytes();
    assert_eq!(
        SaveFile::from_bytes(&old),
        Err(SaveError::UnsupportedFormat(8))
    );
}

#[test]
fn rules_full_tables_end_phase_fits_undo_limit() {
    // 2 x 16 statków z żetonami i ładunkami do odnowienia: wejście w fazę końcową mieści się
    // w jednym wpisie cofania (jedna pozycja żetonów na statek).
    let full = dial_card(|c| {
        c.charges = 2;
        c.charge_recover = 1;
        c.force = 2;
        c.force_recover = 1;
        c.upgrades = (0..16)
            .map(|i| upgrade(&format!("u{i}"), 2, 1, false))
            .collect();
    });
    let mut g = G::new();
    let h = g.squad_of(HOST, vec![full.clone(); 16]);
    let gs = g.squad_of(GUEST, vec![full; 16]);
    let all: Vec<ObjectId> = h.iter().chain(&gs).copied().collect();
    for &id in &all {
        g.give(id, Token::Focus, 1);
        // Promień zamiast zagłuszenia: zagłuszenie przy skupieniu daje zobowiązanie (12a).
        g.give(id, Token::Tractor, 1);
        let p = g.owner(id);
        g.ok(
            p,
            Action::UseAbility {
                ship: id,
                card: CardSlot::Pilot,
                ops: vec![AbilityOp::CardCharge(-1), AbilityOp::Force(-1)],
            },
        );
    }
    g.next();
    for &id in &all {
        g.dial(id, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    for &id in &all {
        let p = g.owner(id);
        g.ok(p, Action::Pass { ship: id });
    }
    g.next();
    for &id in &all {
        let p = g.owner(id);
        g.ok(p, Action::Pass { ship: id });
    }
    let before = g.s.clone();
    g.next();
    assert_eq!(g.s.phase, Phase::End);
    assert_eq!(last_ops(&g, HOST).len(), 1 + 3 * all.len());
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
}

// Krok 12a: akcje statku, żetony, jonizacja (osobny plik, żeby nie mieszać z etapem 11).
mod actions_tests;

// Krok 12b.1: obrażenia, karty uszkodzeń, talia.
mod damage_tests;

mod activation_tests;
mod campaign_tests;
mod deployment_tests;
mod device_tests;
mod dial_peek;
mod live_tests;
mod manual_tests;
mod mission_tests;
mod obstacle_effect_tests;
mod obstacle_tests;
mod overlap_undo_tests;
mod salvage_tests;
mod tractor_tests;
mod yavin_tests;

// Krok 12b.2: przebieg ataku, porównanie, ogień jednoczesny.
mod combat_tests;

// Krok P.13.1: silnik zdolności kart.
mod ability_tests;

// Krok P.13.3: kości i atak w zdolnościach kart.
mod ability_dice_tests;
mod reserve_tests;
