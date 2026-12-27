//! Testy kodu per karta (krok P.13.5, PLAN.md P-D14 pkt 8; nazwy `card_*`): Aurra Sing, Maul,
//! Zam Wesell. Programy jak we wpisach `overrides\abilities\samples.ron`; każde wejście z
//! kontrolą `Undo` (`step_undo`), na końcu odtworzenie logu i porównanie hasha.

use super::*;
use crate::action::ShipAction;
use crate::log::replay;
use crate::rules::cards::secret_commit;
use crate::state::state_hash;

const AURRA: &str = r#"(abilities: [(
    label: "Swap tokens between enemies",
    when: Window(BeforeEngage),
    targets: [
        (side: Enemy, range: Some((0, 1))),
        (side: Enemy, range: Some((0, 1)), cond: Not(Is(Each, Target(0)))),
    ],
    cost: [Force(1)],
    steps: [Special(AurraSingTransfer)],
)])"#;

const MAUL: &str = r#"(abilities: [(
    label: "Empowered coordinate",
    when: Event(Coordinated, This),
    limit: PerRound,
    cond: Initiative(EvOther, Lt, Initiative(This)),
    cost: [Force(1)],
    steps: [Special(MaulCoordinate)],
)])"#;

const ZAM: &str = r#"(abilities: [
    (label: "Setup: lose 2 charges", when: Setup, mode: Must, steps: [Lose(This, Charge, N(2))]),
    (label: "Assign secret condition", when: Phase(System, During), limit: PerPhase,
     steps: [Special(ZamWesellSecretCondition)]),
    (label: "Reveal after defending", when: Event(Defended, This), mode: Must,
     cond: Special(ZamWesellFacedown), steps: [Special(ZamWesellReveal)]),
    (label: "Reveal in enemy arc", when: Phase(Engagement, End),
     cond: All([Special(ZamWesellFacedown),
                NumCmp(Count((side: Enemy, cond: InArc(of: Each, target: This, arc: Firing))),
                       Ge, N(1))]),
     steps: [Special(ZamWesellReveal)]),
    (label: "Remove secret conditions", when: Phase(System, Start), mode: Must,
     cond: Special(ZamWesellAssigned), steps: [Special(ZamWesellCleanup)]),
])"#;

fn ships(v: Vec<ObjectId>) -> Action {
    inp(AbilityInput::Ships(v))
}

/// Log od początku partii daje ten sam stan (i hash).
fn replays_all(g: &G) {
    let r = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&r), state_hash(&g.s));
    assert_eq!(r, g.s);
}

#[test]
fn card_aurra_sing_transfers_chosen_orange_and_red_tokens() {
    let (mut g, [a, b, _, c, d]) = table(prog(AURRA), 0);
    // Dwa wrogie statki w zasięgu 0-1 od A (D obok C, bez nachodzenia).
    g.place(d, mm(70, 120, true));
    g.give(c, Token::Stress, 1);
    g.give(c, Token::Jam, 1);
    g.give(d, Token::Ion, 1);
    g.give(d, Token::Focus, 1);
    // B namierza C: czerwona połówka namierzenia leży na C.
    g.give(b, Token::Lock { target: c }, 1);
    g.set(a, Counter::Force, 1);
    // Rozstawienie: okno "before you engage" zamknięte.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    g.ok(HOST, use_(a, 0));
    assert_eq!(deny(&mut g, HOST, ships(vec![b])), AbilityDeny::WrongSide);
    step_undo(&mut g, HOST, ships(vec![c]));
    // Drugi cel inny niż pierwszy.
    assert_eq!(deny(&mut g, HOST, ships(vec![c])), AbilityDeny::BadTarget);
    // Rezygnacja przy celach nic nie kosztuje.
    g.ok(HOST, inp(AbilityInput::No));
    assert_eq!(g.cnt(a, Counter::Force), 1);
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, ships(vec![c]));
    // Koszt (Moc) i pierwsze pytanie: stres C -> D.
    let ev = step_undo(&mut g, HOST, ships(vec![d]));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::AbilityWaiting { who: HOST, .. }))
    );
    assert_eq!(g.cnt(a, Counter::Force), 0);
    // Kolejność pytań: żetony C (stres, zagłuszenie), namierzenie B na C, żetony D (jon).
    step_undo(&mut g, HOST, inp(AbilityInput::Yes));
    assert_eq!(
        deny(&mut g, GUEST, inp(AbilityInput::No)),
        AbilityDeny::NotYourInput
    );
    step_undo(&mut g, HOST, inp(AbilityInput::No));
    step_undo(&mut g, HOST, inp(AbilityInput::Yes));
    step_undo(&mut g, HOST, inp(AbilityInput::Yes));
    assert!(!g.s.abilities.busy());
    let t = |g: &G, s, k| g.tok(s, k);
    assert_eq!(
        (
            t(&g, c, Token::Stress),
            t(&g, c, Token::Jam),
            t(&g, c, Token::Ion)
        ),
        (0, 1, 1)
    );
    // Zielony żeton nie jest przenoszony (nie było o niego pytania).
    assert_eq!(t(&g, d, Token::Focus), 1);
    assert_eq!((t(&g, d, Token::Stress), t(&g, d, Token::Ion)), (1, 0));
    assert_eq!(
        (
            t(&g, b, Token::Lock { target: c }),
            t(&g, b, Token::Lock { target: d })
        ),
        (0, 1)
    );
    // Raz w oknie tej fazy.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    replays_all(&g);
}

#[test]
fn card_maul_white_coordinate_extra_ship_and_strain() {
    let (mut g, [a, b, f, ..]) = table(prog(MAUL), 0);
    // F w zasięgu 1-2 od A (koordynacja), inicjatywa B i F (2) niższa niż A (3).
    g.place(f, mm(130, 0, false));
    g.set(a, Counter::Force, 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    let coordinate = Action::PerformAction {
        ship: a,
        action: ShipAction::Coordinate { target: b },
        difficulty: Difficulty::Red,
    };
    g.ok(HOST, coordinate);
    assert_eq!(g.tok(a, Token::Stress), 1);
    // Moc, zwrot stresu z czerwonej koordynacji, pytanie o dodatkowy statek.
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!((g.cnt(a, Counter::Force), g.tok(a, Token::Stress)), (0, 0));
    // Tak: jedyny kandydat (F) wybrany bez okna, F wykonuje akcję z koordynacji.
    step_undo(&mut g, HOST, inp(AbilityInput::Yes));
    let focus = Action::PerformAction {
        ship: f,
        action: ShipAction::Focus,
        difficulty: Difficulty::White,
    };
    step_undo(&mut g, HOST, focus);
    assert!(!g.s.abilities.busy());
    assert_eq!(g.tok(f, Token::Focus), 1);
    assert_eq!((g.tok(f, Token::Strain), g.tok(b, Token::Strain)), (1, 1));
    // Moment koordynacji dodatkowej: ponowne użycie blokuje limit rundy.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    replays_all(&g);
}

#[test]
fn card_maul_white_action_keeps_stress_and_no_extra_ship() {
    let (mut g, [a, b, ..]) = table(prog(MAUL), 0);
    g.set(a, Counter::Force, 1);
    g.ok(
        HOST,
        Action::PerformAction {
            ship: a,
            action: ShipAction::Coordinate { target: b },
            difficulty: Difficulty::White,
        },
    );
    g.give(a, Token::Stress, 1);
    g.ok(HOST, use_(a, 0));
    // Biała koordynacja: nic do zwrotu; rezygnacja z dodatkowej, strain dla B.
    g.ok(HOST, inp(AbilityInput::No));
    assert_eq!((g.tok(a, Token::Stress), g.tok(b, Token::Strain)), (1, 1));
    replays_all(&g);
}

/// Zam Wesell (host, inicjatywa 3) naprzeciw statku gościa (inicjatywa 2) w zasięgu 1;
/// karta stanu "You Should Thank Me" w kartach dodatkowych hosta (program: skupienie po
/// obronie, obowiązek). Faza `Planning` rundy 1 (po "Setup:").
fn zam_table() -> (G, ObjectId, ObjectId) {
    let mut z = card(3);
    z.program = prog(ZAM);
    z.charges = 2;
    let thank = prog(
        r#"(abilities: [(label: "Thank me", when: Event(Defended, This), mode: Must,
            steps: [Gain(This, Focus, N(1))])])"#,
    );
    let extra = |xws: &str, program| crate::ability::ExtraCard {
        xws: xws.into(),
        name: xws.into(),
        kind: crate::ability::ExtraKind::Condition,
        program,
    };
    let mut g = G::new();
    let host = Squad {
        extras: vec![
            extra("youshouldthankme", thank),
            extra("youdbettermeanbusiness", CardProgram::default()),
        ],
        ships: vec![z],
        ..squad(&[])
    };
    let a = match g
        .ok(
            HOST,
            Action::SpawnSquad {
                player: HOST,
                squad: host,
            },
        )
        .last()
    {
        Some(Event::SquadSpawned { ships, .. }) => ships[0],
        ev => panic!("{ev:?}"),
    };
    let c = g.squad_of(GUEST, vec![card(2)])[0];
    g.place(a, mm(0, 0, false));
    g.place(c, mm(0, 140, true));
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
    // "Setup: lose 2 charges".
    assert_eq!(g.cnt(a, Counter::Charges), 0);
    (g, a, c)
}

/// Planowanie -> System: tarcze obu statków i rzut o pierwszego gracza.
fn to_system(g: &mut G, a: ObjectId, c: ObjectId, m: Maneuver) {
    g.dial(a, m);
    g.dial(c, m);
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
}

#[test]
fn card_zam_wesell_secret_condition_commit_reveal_and_cleanup() {
    let (mut g, a, c) = zam_table();
    let nonce = [7u8; 32];
    let commit = secret_commit("youshouldthankme", &nonce);
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::NotNow);
    to_system(&mut g, a, c, Maneuver::straight(1));
    g.ok(HOST, use_(a, 1));
    assert_eq!(
        deny(&mut g, GUEST, inp(AbilityInput::Commit(commit))),
        AbilityDeny::NotYourInput
    );
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::Ships(vec![a]))),
        AbilityDeny::BadInput
    );
    let ev = step_undo(&mut g, HOST, inp(AbilityInput::Commit(commit)));
    assert!(ev.contains(&Event::ConditionChanged {
        ship: a,
        xws: String::new(),
        assigned: true
    }));
    // Karta leży zakryta: stan zna tylko commit, programu karty nie ma.
    let cond = g.s.ship(a).unwrap().conditions[0].clone();
    assert_eq!((cond.xws.as_str(), cond.secret), ("", Some(commit)));
    assert!(rules::usable(&g.s, a, CardSlot::Condition(cond.id)).is_empty());
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::Limit);
    // Aktywacja i walka: gość atakuje Zam (pudło).
    g.next();
    g.activate(c);
    g.activate(a);
    g.next();
    g.ok(HOST, Action::Pass { ship: a });
    g.ok(
        GUEST,
        Action::Engage {
            ship: c,
            target: a,
            weapon: Weapon::default(),
        },
    );
    g.resolve_attack(true);
    // Obowiązek odkrycia po obronie: czeka na hosta, blokuje fazę.
    assert_eq!(g.s.abilities.waiting(), Some((a, HOST)));
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::Pending { ship: a }
    );
    let reveal = |xws: &str, nonce| {
        inp(AbilityInput::Reveal {
            xws: xws.into(),
            nonce,
        })
    };
    assert_eq!(
        deny(&mut g, HOST, reveal("youshouldthankme", [8; 32])),
        AbilityDeny::BadInput
    );
    assert_eq!(
        deny(&mut g, HOST, reveal("youdbettermeanbusiness", nonce)),
        AbilityDeny::BadInput
    );
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::No)),
        AbilityDeny::BadInput
    );
    assert_eq!(
        deny(&mut g, GUEST, reveal("youshouldthankme", nonce)),
        AbilityDeny::NotYourInput
    );
    step_undo(&mut g, HOST, reveal("youshouldthankme", nonce));
    let cond = g.s.ship(a).unwrap().conditions[0].clone();
    assert_eq!((cond.xws.as_str(), cond.secret), ("youshouldthankme", None));
    // Obowiązek odkrytej karty z tego samego momentu obrony.
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert!(!g.s.abilities.busy());
    // Następna runda: na początku fazy System karta schodzi.
    g.next();
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
    to_system(&mut g, a, c, Maneuver::straight(1));
    assert!(g.s.ship(a).unwrap().conditions.is_empty());
    replays_all(&g);
}

#[test]
fn card_zam_wesell_reveal_in_enemy_arc_at_end_of_engagement() {
    let (mut g, a, c) = zam_table();
    let nonce = [9u8; 32];
    to_system(&mut g, a, c, Maneuver::straight(1));
    g.ok(HOST, use_(a, 1));
    g.ok(
        HOST,
        inp(AbilityInput::Commit(secret_commit(
            "youdbettermeanbusiness",
            &nonce,
        ))),
    );
    // Bez ruchu: pas w aktywacji i w walce.
    g.next();
    g.ok(GUEST, Action::Pass { ship: c });
    g.ok(HOST, Action::Pass { ship: a });
    g.next();
    g.ok(HOST, Action::Pass { ship: a });
    // Koniec fazy walki dopiero, gdy wszystkie statki zaatakowały albo spasowały.
    assert_eq!(deny(&mut g, HOST, use_(a, 3)), AbilityDeny::NotNow);
    g.ok(GUEST, Action::Pass { ship: c });
    g.ok(HOST, use_(a, 3));
    // Odkrycie z kliknięcia można odrzucić (karta zostaje zakryta); cofnięcie i odkrycie.
    g.ok(HOST, inp(AbilityInput::No));
    assert!(g.s.ship(a).unwrap().conditions[0].secret.is_some());
    assert!(g.undo(HOST));
    step_undo(
        &mut g,
        HOST,
        inp(AbilityInput::Reveal {
            xws: "youdbettermeanbusiness".into(),
            nonce,
        }),
    );
    assert_eq!(
        g.s.ship(a).unwrap().conditions[0].xws,
        "youdbettermeanbusiness"
    );
    assert!(!g.s.abilities.busy());
    assert_eq!(deny(&mut g, HOST, use_(a, 3)), AbilityDeny::Limit);
    replays_all(&g);
}
