//! Testy silnika zdolności kart (krok P.13.1, PLAN.md P-D14 pkt 4-6, 9; nazwy `abil_*`):
//! odmowy (moment, limit, warunek, koszt, cel, gracz), skutki na celu, `ChooseBy` bez okna,
//! obowiązki `Must` w jednym wpisie cofania i jako blokada `NextPhase`, `Undo` w każdym punkcie
//! czekania. Harness `G` i pomocniki z `rules_tests.rs`.

use super::*;
use crate::ability::CardProgram;
use crate::action::{AbilityDeny, AbilityInput};

/// Program z zapisu RON (jak w `overrides\abilities\*.ron`).
fn prog(ron: &str) -> CardProgram {
    let p: CardProgram = ron::from_str(ron).unwrap_or_else(|e| panic!("{e}: {ron}"));
    p.check().unwrap();
    p
}

fn mm(x: i32, y: i32, guest: bool) -> Pose {
    Pose::new(x * 1000, y * 1000, if guest { 180_000 } else { 0 })
}

/// Rozstawienie (faza `Setup`): host A (program, zasięg odniesienia), B (zasięg 1 od A), F
/// (zasięg 3 od A); gość C (zasięg 1 przed A), D (zasięg 3 przed A). Zwraca `[A, B, F, C, D]`.
fn table(p: CardProgram, charges: u16) -> (G, [ObjectId; 5]) {
    let mut g = G::new();
    let mut a = card(3);
    a.program = p;
    a.charges = charges;
    let h = g.squad_of(HOST, vec![a, card(2), card(2)]);
    let gs = g.squad_of(GUEST, vec![card(2), card(2)]);
    let ids = [h[0], h[1], h[2], gs[0], gs[1]];
    for (id, pose) in ids.iter().zip([
        mm(0, 0, false),
        mm(60, 0, false),
        mm(250, 0, false),
        mm(0, 140, true),
        mm(0, 300, true),
    ]) {
        g.place(*id, pose);
    }
    (g, ids)
}

fn use_(ship: ObjectId, ability: u8) -> Action {
    Action::UseCardAbility {
        ship,
        card: CardSlot::Pilot,
        ability,
    }
}

fn inp(input: AbilityInput) -> Action {
    Action::AbilityInput { input }
}

fn deny(g: &mut G, actor: PlayerId, a: Action) -> AbilityDeny {
    match g.err(actor, a.clone()) {
        ActionError::AbilityDenied { reason } => reason,
        e => panic!("{a:?}: oczekiwano odmowy zdolności, jest {e:?}"),
    }
}

const FOCUS_AFTER_STRESS: &str = r#"(abilities: [(label: "Focus after stress",
    when: Event(TokenGained, This), cond: EvToken(Kind(Stress)),
    steps: [Gain(This, Focus, N(1))])])"#;

#[test]
fn manual_ability_limits_control_the_next_normal_action_without_triggering_the_card() {
    use crate::manual::{self, ManualOp::SetAbilityUsed, ManualRow};
    let (mut g, [ship, ..]) = table(
        prog(
            r#"(abilities: [
        (label: "Only once", when: Setup, limit: PerRound, steps: [Gain(This, Focus, N(1))]),
        (label: "Unlimited", when: Setup, limit: Unlimited, steps: [Gain(This, Focus, N(1))])
    ])"#,
        ),
        0,
    );
    let card = CardSlot::Pilot;
    let flag = |value| Action::ManualBatch {
        rows: vec![ManualRow {
            player: GUEST,
            op: SetAbilityUsed {
                ship,
                card,
                ability: 0,
                value,
            },
        }],
    };
    assert_eq!(manual::ability_used(&g.s, ship, card, 0), Some(false));
    assert_eq!(manual::ability_used(&g.s, ship, card, 1), None);
    g.ok(GUEST, flag(true));
    assert_eq!(manual::ability_used(&g.s, ship, card, 0), Some(true));
    g.err(HOST, use_(ship, 0));
    assert_eq!(g.s.ships[&ship].token_count(Token::Focus), 0);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    g.ok(HOST, use_(ship, 0));
    g.err(HOST, use_(ship, 0));
    g.ok(GUEST, flag(false));
    g.ok(HOST, use_(ship, 0));
    assert_eq!(g.s.ships[&ship].token_count(Token::Focus), 2);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_denied_without_moment_and_moment_used_once() {
    let (mut g, [a, ..]) = table(prog(FOCUS_AFTER_STRESS), 0);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.give(a, Token::Stress, 1);
    let ev = g.ok(HOST, use_(a, 0));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AbilityFinished {
            cancelled: false,
            ..
        }
    )));
    assert_eq!(g.tok(a, Token::Focus), 1);
    // Ta sama zdolność drugi raz na ten sam moment: limit.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    // Nowy moment z innym żetonem niż stres: dalej "już użyty" (moment stresu otwarty).
    g.give(a, Token::Evade, 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    // Cudzy statek: błąd formalny.
    assert_eq!(g.err(GUEST, use_(a, 0)), ActionError::NotOwner(a));
}

#[test]
fn abil_moment_closed_by_next_game_step() {
    let (mut g, [a, ..]) = table(prog(FOCUS_AFTER_STRESS), 0);
    g.give(a, Token::Stress, 1);
    assert_eq!(rules::usable(&g.s, a, CardSlot::Pilot), vec![0]);
    // Manewr (następny krok gry) zamyka moment.
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    assert!(rules::usable(&g.s, a, CardSlot::Pilot).is_empty());
    // Cofnięcie manewru przywraca moment.
    assert!(g.undo(HOST));
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Focus), 1);
}

#[test]
fn abil_limit_per_phase() {
    let p = prog(
        r#"(abilities: [(label: "System focus", when: Phase(System, During), limit: PerPhase,
            steps: [Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::System,
            round: 1,
        },
    );
    g.ok(HOST, use_(a, 0));
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    assert_eq!(g.tok(a, Token::Focus), 1);
}

#[test]
fn abil_condition_checked() {
    let p = prog(
        r#"(abilities: [(label: "Calm down", when: Setup, limit: Unlimited,
            cond: Stressed(This), steps: [Remove(This, Kind(Stress), N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Condition);
    g.give(a, Token::Stress, 1);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Stress), 0);
}

#[test]
fn abil_cost_all_or_nothing() {
    let p = prog(
        r#"(abilities: [(label: "Shield", when: Setup, limit: Unlimited,
            cost: [Charge(1), Token(Kind(Focus), 1)], steps: [Gain(This, Evade, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p.clone(), 1);
    // Ładunek jest, skupienia nie: nic nie schodzi.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::CannotPay);
    g.give(a, Token::Focus, 1);
    let ev = g.ok(HOST, use_(a, 0));
    assert!(ev.contains(&Event::TokenSpent {
        ship: a,
        token: Token::Focus
    }));
    assert_eq!(g.s.ship(a).unwrap().counter(Counter::Charges), 0);
    assert_eq!((g.tok(a, Token::Focus), g.tok(a, Token::Evade)), (0, 1));
    let (mut g, [a, ..]) = table(p, 0);
    g.give(a, Token::Focus, 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::CannotPay);
}

const GIVE_FOCUS_R1: &str = r#"(abilities: [(label: "Give focus", when: Setup, limit: Unlimited,
    targets: [(side: Friendly, other: true, range: Some((1, 1)))],
    steps: [Gain(Target(0), Focus, N(1))])])"#;

#[test]
fn abil_target_out_of_range_wrong_side_wrong_player_and_effect() {
    let (mut g, [a, b, f, c, _]) = table(prog(GIVE_FOCUS_R1), 0);
    let ev = g.ok(HOST, use_(a, 0));
    assert!(ev.contains(&Event::AbilityWaiting {
        ship: a,
        card: CardSlot::Pilot,
        ability: 0,
        who: HOST
    }));
    // Czekający przebieg: drugi klik odrzucony, `NextPhase` zablokowane jak zobowiązaniem.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Busy);
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::Pending { ship: a }
    );
    let ships = |v: Vec<ObjectId>| inp(AbilityInput::Ships(v));
    assert_eq!(deny(&mut g, HOST, ships(vec![f])), AbilityDeny::OutOfRange);
    assert_eq!(deny(&mut g, HOST, ships(vec![c])), AbilityDeny::WrongSide);
    assert_eq!(deny(&mut g, HOST, ships(vec![a])), AbilityDeny::BadTarget);
    assert_eq!(
        deny(&mut g, HOST, ships(vec![b, b])),
        AbilityDeny::BadTarget
    );
    assert_eq!(
        deny(&mut g, GUEST, ships(vec![b])),
        AbilityDeny::NotYourInput
    );
    g.ok(HOST, ships(vec![b]));
    assert_eq!(g.tok(b, Token::Focus), 1);
    assert!(g.s.abilities.runs.is_empty());
    assert_eq!(
        deny(&mut g, HOST, ships(vec![b])),
        AbilityDeny::NoWaitingRun
    );
    g.next();
}

#[test]
fn abil_no_target_and_cancel_at_targets() {
    let p = prog(
        r#"(abilities: [(label: "Far", when: Setup, limit: Unlimited,
            targets: [(side: Friendly, other: true, range: Some((5, 5)))],
            steps: [Gain(Target(0), Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NoTarget);
    let (mut g, [a, ..]) = table(prog(GIVE_FOCUS_R1), 0);
    g.ok(HOST, use_(a, 0));
    let ev = g.ok(HOST, inp(AbilityInput::No));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AbilityFinished {
            cancelled: true,
            ..
        }
    )));
    assert!(g.s.abilities.runs.is_empty());
}

#[test]
fn abil_choose_by_single_feasible_option_has_no_window() {
    use rules::ability::choice_target;
    let p = prog(
        r#"(abilities: [(label: "Stress unless green", when: Setup, limit: Unlimited,
            targets: [(side: Enemy, range: Some((0, 2)))],
            steps: [ChooseBy(Target(0), [
                (label: "Remove 1 green token", cost: [TokenOf(Target(0), Color(Green), 1)]),
                (label: "Gain 1 stress", steps: [Gain(Target(0), Stress, N(1))]),
            ])])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    let targeted = Event::AbilityTargeted {
        ship: a,
        card: CardSlot::Pilot,
        target: c,
    };
    g.ok(HOST, use_(a, 0));
    assert_eq!(choice_target(&g.s, GUEST), None);
    let ev = g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    // Bez zielonego żetonu jedyna wykonalna opcja: stres od razu, bez okna.
    assert!(ev.contains(&targeted));
    assert_eq!(choice_target(&g.s, GUEST), None);
    assert_eq!(g.tok(c, Token::Stress), 1);
    assert!(g.s.abilities.runs.is_empty());
    // Ze skupieniem: wybiera właściciel celu (gość).
    g.give(c, Token::Focus, 1);
    g.ok(HOST, use_(a, 0));
    let ev = g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert!(ev.contains(&targeted));
    assert_eq!(choice_target(&g.s, HOST), None);
    assert_eq!(choice_target(&g.s, GUEST), Some(c));
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(choice_target(&restored, GUEST), Some(c));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::AbilityWaiting { who, .. } if *who == GUEST))
    );
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::Option(0))),
        AbilityDeny::NotYourInput
    );
    g.ok(GUEST, inp(AbilityInput::Option(0)));
    assert_eq!(choice_target(&g.s, GUEST), None);
    assert_eq!((g.tok(c, Token::Focus), g.tok(c, Token::Stress)), (0, 1));
}

#[test]
fn abil_must_after_maneuver_in_one_undo_entry() {
    let p = prog(
        r#"(abilities: [(label: "Focus after move", when: Event(ManeuverExecuted, This),
            mode: Must, steps: [Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    // Zdolności obowiązkowej nie da się kliknąć.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Mandatory);
    let before = norm(&g.s);
    let pose = g.s.ship(a).unwrap().pose;
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    assert_eq!(g.tok(a, Token::Focus), 1);
    let entry = g.s.player(HOST).undo.last().unwrap().clone();
    assert!(matches!(entry.ops[0], UndoOp::Pose { .. }));
    assert!(
        entry
            .ops
            .iter()
            .any(|o| matches!(o, UndoOp::TokenAdded { .. }))
    );
    // Jedno `Undo` cofa manewr razem ze skutkiem obowiązku.
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(a).unwrap().pose, pose);
    assert_eq!(norm(&g.s), before);
}

#[test]
fn manual_skipping_a_mandatory_choice_and_reversal_restore_the_exact_window() {
    use crate::manual::{ManualOp::SkipAbility, ManualRow};
    let p = prog(
        r#"(abilities: [(label: "Stress an enemy", when: Event(ManeuverExecuted, This),
            mode: Must, targets: [(side: Enemy)], steps: [Gain(Target(0), Stress, N(1))])])"#,
    );
    let (mut g, [ship, _, _, enemy, _]) = table(p, 0);
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship,
            maneuver: Maneuver::straight(1),
        },
    );
    let before = g.s.abilities.clone();
    assert!(before.waiting().is_some());
    let skip = |ship| Action::ManualBatch {
        rows: vec![ManualRow {
            player: GUEST,
            op: SkipAbility { ship },
        }],
    };
    g.err(GUEST, skip(enemy));
    g.ok(GUEST, skip(ship));
    assert!(g.s.abilities.waiting().is_none());
    assert_eq!(g.tok(enemy, Token::Stress), 0);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.abilities, before);
    g.ok(HOST, inp(AbilityInput::Ships(vec![enemy])));
    assert_eq!(g.tok(enemy, Token::Stress), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_must_with_target_blocks_next_phase_until_input() {
    let p = prog(
        r#"(abilities: [(label: "Stress an enemy", when: Event(ManeuverExecuted, This),
            mode: Must, targets: [(side: Enemy)], steps: [Gain(Target(0), Stress, N(1))])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    assert!(ev.iter().any(|e| matches!(e, Event::AbilityWaiting { .. })));
    assert_eq!(
        g.rule(GUEST, Action::NextPhase),
        RuleError::Pending { ship: a }
    );
    // Obowiązku nie da się porzucić.
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::No)),
        AbilityDeny::BadInput
    );
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.tok(c, Token::Stress), 1);
    g.next();
}

#[test]
fn abil_must_without_legal_target_is_skipped() {
    let p = prog(
        r#"(abilities: [(label: "Stress a far enemy", when: Event(ManeuverExecuted, This),
            mode: Must, targets: [(side: Enemy, range: Some((5, 5)))],
            steps: [Gain(Target(0), Stress, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AbilityFinished {
            cancelled: true,
            ..
        }
    )));
    assert!(g.s.abilities.runs.is_empty());
    g.next();
}

/// `Undo` w każdym punkcie czekania (cele, wariant, "then you may") wraca dokładnie do stanu
/// sprzed wejścia; ponowienie daje ten sam wynik.
#[test]
fn abil_undo_at_every_wait_point() {
    let p = prog(
        r#"(abilities: [(label: "Pressure", when: Setup, limit: Unlimited,
            targets: [(side: Enemy)],
            steps: [
                Choose([
                    (label: "Stress", steps: [Gain(Target(0), Stress, N(1))]),
                    (label: "Strain", steps: [Gain(Target(0), Strain, N(1))]),
                ]),
                May("Focus too", [Gain(This, Focus, N(1))]),
            ])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    let steps = [
        use_(a, 0),
        inp(AbilityInput::Ships(vec![c])),
        inp(AbilityInput::Option(1)),
        inp(AbilityInput::Yes),
    ];
    for s in steps {
        let before = norm(&g.s);
        g.ok(HOST, s.clone());
        let after = norm(&g.s);
        assert!(g.undo(HOST), "{s:?}");
        assert_eq!(norm(&g.s), before, "{s:?}");
        g.ok(HOST, s);
        assert_eq!(norm(&g.s), after);
    }
    assert_eq!((g.tok(c, Token::Strain), g.tok(a, Token::Focus)), (1, 1));
    assert!(g.s.abilities.runs.is_empty());
}

/// Zdolność "Action:" to akcja statku: raz na rundę, stres blokuje, czerwona daje stres.
#[test]
fn abil_action_uses_action_economy() {
    let p = prog(
        r#"(abilities: [(label: "Strain: recover charge", when: Action(Red),
            steps: [Gain(This, Strain, N(1)), Recover(This, Charge, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 2);
    g.set(a, Counter::Charges, 0);
    g.ok(HOST, use_(a, 0));
    let s = g.s.ship(a).unwrap();
    assert_eq!(s.counter(Counter::Charges), 1);
    assert_eq!(
        (s.token_count(Token::Strain), s.token_count(Token::Stress)),
        (1, 1)
    );
    assert!(s.actions.contains(&crate::state::ActionKind::Card {
        card: CardSlot::Pilot,
        ability: 0
    }));
    assert_eq!(g.rule(HOST, use_(a, 0)), RuleError::Stressed { ship: a });
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(a).unwrap().counter(Counter::Charges), 0);
}

/// Poza walką karta po neutralizacji jest poza swoim oknem.
#[test]
fn abil_after_neutralize_closed_outside_attack() {
    let p = prog(
        r#"(abilities: [(label: "After neutralize", when: Window(AfterNeutralize),
            steps: [Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
}

/// Partie bez programów nie zapisują momentów (stan silnika zostaje pusty).
#[test]
fn abil_no_programs_no_runtime() {
    let (mut g, [a, ..]) = in_engagement();
    g.give(a, Token::Focus, 1);
    assert_eq!(g.s.abilities, Default::default());
}

// --- Poprawki recenzji P.13.1 ----------------------------------------------------------------

/// Dwa momenty z jednej akcji (dwa żetony naraz) nie przepuszczają obowiązku z limitem rundy
/// dwa razy: limit sprawdzany przy starcie przebiegu.
#[test]
fn abil_must_limit_rechecked_at_start() {
    let p = prog(
        r#"(abilities: [
            (label: "Focus once a round", when: Event(TokenGained, This), mode: Must,
             limit: PerRound, cond: EvToken(Kind(Stress)), steps: [Gain(This, Focus, N(1))]),
            (label: "Double stress", when: Setup, limit: Unlimited,
             steps: [Gain(This, Stress, N(2))]),
        ])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    g.ok(HOST, use_(a, 1));
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Focus)), (2, 1));
}

/// Pas wszystkich statków w walce (kolejka malejąco po inicjatywie: A ma 3).
fn all_engaged(g: &mut G, ids: &[ObjectId]) {
    for id in ids {
        g.ok(g.owner(*id), Action::Pass { ship: *id });
    }
}

/// Obowiązek końca fazy idzie przed skutkami przejścia, a początku fazy końcowej przed
/// zdjęciem okrągłych żetonów (RR END PHASE, rules-notes p. 1): skupienie z obu znika.
#[test]
fn abil_phase_musts_order_around_transition() {
    let p = prog(
        r#"(abilities: [
            (label: "End of engagement", when: Phase(Engagement, End), mode: Must,
             steps: [Gain(This, Focus, N(1))]),
            (label: "Start of end", when: Phase(End, Start), mode: Must,
             steps: [Gain(This, Evade, N(1))]),
        ])"#,
    );
    let (mut g, ids) = table(p, 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    all_engaged(&mut g, &ids);
    let ev = g.ok(HOST, Action::NextPhase);
    let a = ids[0];
    assert_eq!(g.s.phase, Phase::End);
    // Oba obowiązki wykonane (zdarzenia), a żetony zdjęło sprzątanie po nich.
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(
                e,
                Event::AbilityFinished {
                    cancelled: false,
                    ..
                }
            ))
            .count(),
        2
    );
    assert_eq!((g.tok(a, Token::Focus), g.tok(a, Token::Evade)), (0, 0));
    // Użycie obowiązku końca walki zapisane w fazie walki.
    assert!(
        g.s.abilities
            .used
            .iter()
            .any(|u| u.src.ability == 0 && u.phase == Phase::Engagement)
    );
}

#[test]
fn abil_end_start_may_precedes_cleanup_without_a_prompt() {
    let p = prog(
        r#"(abilities:[
            (label:"Cloak", when:Phase(End,Start), cost:[Token(Kind(Evade),1)],
             steps:[Gain(This,Cloak,N(1))]),
            (label:"Mark", when:Phase(End,During), mode:Must,
             cond:HasToken(This,Kind(Focus),Eq,0), steps:[Gain(This,Stress,N(1))]),
            (label:"During", when:Phase(End,During), cond:Stressed(This),
             steps:[Gain(This,Calculate,N(1))]),
            (label:"Early focus", when:Phase(End,Start), mode:Must,
             steps:[Gain(This,Focus,N(1))]),
            (label:"Finish", when:Phase(End,End), mode:Must,
             cond:Stressed(This), steps:[Gain(This,Strain,N(1))]),
        ])"#,
    );
    let (mut g, ids) = table(p, 0);
    let [a, _, _, enemy, _] = ids;
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    all_engaged(&mut g, &ids);
    g.give(a, Token::Evade, 1);
    g.give(enemy, Token::Evade, 1);
    let ev = step_undo(&mut g, HOST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::End);
    assert!(!g.s.abilities.busy());
    assert!(!ev.iter().any(|e| matches!(e, Event::AbilityWaiting { .. })));
    assert_eq!((g.tok(a, Token::Focus), g.tok(a, Token::Evade)), (1, 1));
    assert_eq!(g.tok(a, Token::Stress), 0);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!((g.tok(a, Token::Cloak), g.tok(a, Token::Evade)), (1, 0));
    assert_eq!(g.tok(enemy, Token::Evade), 1);
    // Pierwsze kliknięcie „during” usuwa żetony i uruchamia jego obowiązki.
    step_undo(&mut g, HOST, use_(a, 2));
    assert_eq!((g.tok(a, Token::Focus), g.tok(enemy, Token::Evade)), (0, 0));
    assert_eq!(
        (g.tok(a, Token::Stress), g.tok(a, Token::Calculate)),
        (1, 1)
    );
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    step_undo(&mut g, GUEST, Action::NextPhase);
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Strain)), (1, 1));
    assert_eq!(g.tok(a, Token::Calculate), 1);
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert!(g.undo(HOST));
    // Gracz rezygnuje z obu kliknięć. Ten sam porządek w jednym NextPhase.
    assert_eq!(g.tok(a, Token::Evade), 1);
    step_undo(&mut g, GUEST, Action::NextPhase);
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert_eq!((g.tok(a, Token::Evade), g.tok(enemy, Token::Evade)), (0, 0));
    assert_eq!((g.tok(a, Token::Cloak), g.tok(a, Token::Focus)), (0, 0));
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Strain)), (1, 1));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

/// Obowiązek końca fazy czekający na gracza wstrzymuje zmianę fazy.
#[test]
fn abil_phase_end_must_waiting_holds_next_phase() {
    let p = prog(
        r#"(abilities: [(label: "Mark an enemy", when: Phase(Engagement, End), mode: Must,
            targets: [(side: Enemy)], steps: [Gain(Target(0), Strain, N(1))])])"#,
    );
    let (mut g, ids) = table(p, 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    all_engaged(&mut g, &ids);
    g.ok(GUEST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::Engagement);
    assert_eq!(
        g.rule(GUEST, Action::NextPhase),
        RuleError::Pending { ship: ids[0] }
    );
    g.ok(HOST, inp(AbilityInput::Ships(vec![ids[3]])));
    g.ok(GUEST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::End);
    assert_eq!(g.tok(ids[3], Token::Strain), 1);
}

/// `Choose` bez opłacalnej opcji i `ChooseShips` z za małym zbiorem nie czekają bez wyjścia.
#[test]
fn abil_choose_without_options_does_not_hang() {
    let p = prog(
        r#"(abilities: [(label: "Nothing to pay", when: Setup, limit: Unlimited, steps: [
            Choose([
                (label: "Charge", cost: [Charge(1)], steps: [Gain(This, Focus, N(1))]),
                (label: "Force", cost: [Force(1)], steps: [Gain(This, Evade, N(1))]),
            ]),
            ChooseShips((side: Friendly, other: true, range: Some((1, 1)), count: (2, 2))),
            ForEach(Targets, [Gain(Each, Calculate, N(1))]),
            ChooseShips((side: Enemy, range: Some((5, 5)))),
            Gain(Target(1), Stress, N(1)),
        ])])"#,
    );
    let (mut g, [a, b, ..]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    assert!(!g.s.abilities.busy());
    assert_eq!((g.tok(a, Token::Focus), g.tok(a, Token::Evade)), (0, 0));
    // Jedyny przyjazny w zasięgu 1 wybrany bez okna (mniej kandydatów niż minimum).
    assert_eq!(g.tok(b, Token::Calculate), 1);
    g.next();
}

/// Obowiązki z jednej chwili idą do kolejki i startują po kolei (drugi czeka, aż pierwszy
/// skończy); ponad [`rules::ability::MAX_QUEUE`] = jawne zdarzenie `AbilityOverflow`.
#[test]
fn abil_musts_queue_in_order_and_overflow_is_reported() {
    let p = prog(
        r#"(abilities: [
            (label: "First", when: Event(TokenGained, This), mode: Must,
             cond: EvToken(Kind(Stress)), targets: [(side: Enemy)],
             steps: [Gain(Target(0), Strain, N(1))]),
            (label: "Second", when: Event(TokenGained, This), mode: Must,
             cond: EvToken(Kind(Stress)), targets: [(side: Enemy)],
             steps: [Gain(Target(0), Deplete, N(1))]),
        ])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.give(a, Token::Stress, 1);
    assert_eq!(g.s.abilities.runs.len(), 1);
    assert_eq!(g.s.abilities.queue.len(), 1);
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.tok(c, Token::Strain), 1);
    assert!(g.s.abilities.queue.is_empty());
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.tok(c, Token::Deplete), 1);
    assert!(!g.s.abilities.busy());

    // 5 statków x (8 pilota + 8 ulepszenia) = 80 obowiązków na jeden moment "dowolny statek".
    let eight = (0..8)
        .map(|i| {
            format!(
                r#"(label: "M{i}", when: Event(TokenGained, Any(())), mode: Must,
                   cond: EvToken(Kind(Stress)), steps: [Gain(This, Focus, N(1))])"#
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let p = prog(&format!("(abilities: [{eight}])"));
    let mut c = card(2);
    c.program = p.clone();
    c.upgrades = vec![UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
            xws: "u".into(),
            name: "U".into(),
        },
        slot: "Crew".into(),
        points: 0,
        charges: 0,
        dual: false,
        charge_recover: 0,
        charges_b: 0,
        charge_recover_b: 0,
        attack: None,
        program: p,
        bar: Default::default(),
        program_b: Default::default(),
    }];
    let mut g = G::new();
    let h = g.squad_of(HOST, vec![c.clone(), c.clone(), c.clone()]);
    g.squad_of(GUEST, vec![c.clone(), c]);
    let ev = g.ok(
        HOST,
        Action::AddToken {
            ship: h[0],
            token: Token::Stress,
        },
    );
    let over = ev
        .iter()
        .filter(|e| matches!(e, Event::AbilityOverflow { .. }))
        .count();
    assert_eq!(over, 80 - rules::ability::MAX_QUEUE);
    let focus: u16 =
        g.s.ships
            .values()
            .map(|s| s.token_count(Token::Focus))
            .sum();
    assert_eq!(usize::from(focus), rules::ability::MAX_QUEUE);
}

/// Akcja bez własnego wpisu (`RollReveal`): skutki obowiązku i migawka silnika trafiają do
/// wpisu `RollCommit`, więc jedno `Undo` cofa całość, bez osobnego wpisu z samą migawką.
#[test]
fn abil_reveal_effects_join_roll_entry() {
    let p = prog(
        r#"(abilities: [(label: "Focus when hit", when: Event(DamageSuffered, This),
            mode: Must, steps: [Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    let before = norm(&g.s);
    let stack = g.s.player(HOST).undo.len();
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: a,
            hits: 1,
            crits: 0,
        },
    );
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(g.s.player(HOST).undo.len(), stack + 1);
    assert!(g.undo(HOST));
    assert_eq!(g.tok(a, Token::Focus), 0);
    let mut now = norm(&g.s);
    now.next_roll = before.next_roll;
    now.abilities.next_moment = before.abilities.next_moment;
    assert_eq!(now.ships, before.ships);
    assert_eq!(now.abilities, before.abilities);
}

/// Stan z sieci albo zapisu z czekaniem niepasującym do ramki nie przechodzi `validate`
/// (wejście gracza nie może wtedy wywołać paniki).
#[test]
fn abil_validate_rejects_inconsistent_wait() {
    let (mut g, [a, b, ..]) = table(prog(GIVE_FOCUS_R1), 0);
    g.ok(HOST, use_(a, 0));
    g.s.validate().unwrap();
    let mut bad = g.s.clone();
    bad.abilities.runs[0].targets.clear();
    assert!(bad.validate().is_err());
    let mut bad = g.s.clone();
    bad.abilities.runs[0].wait = Some((
        HOST,
        rules::ability::Wait::Token {
            ship: b,
            sel: crate::ability::TokenSel::Any,
            left: 0,
            pay: false,
            to: None,
        },
    ));
    assert!(bad.validate().is_err());
}

/// "Action:" z celem: koszt koloru i zapis akcji dopiero po wskazaniu celu; rezygnacja nic nie
/// pobiera i akcja zostaje do użycia.
#[test]
fn abil_action_with_target_charges_after_targets() {
    let p = prog(
        r#"(abilities: [(label: "Red mark", when: Action(Red),
            targets: [(side: Enemy)], steps: [Gain(Target(0), Strain, N(1))])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Stress), 0);
    g.ok(HOST, inp(AbilityInput::No));
    assert!(g.s.ship(a).unwrap().actions.is_empty());
    g.ok(HOST, use_(a, 0));
    let ev = g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AbilityStarted {
            action: Some(_),
            ..
        }
    )));
    assert_eq!((g.tok(a, Token::Stress), g.tok(c, Token::Strain)), (1, 1));
}

// --- Krok P.13.2: namierzenia, akcje z kart, obrażenia, rzuty, stany, zastąpienie ------------

/// Akcja z kontrolą cofania: `Undo` wraca do stanu sprzed akcji, ponowienie daje ten sam stan.
fn step_undo(g: &mut G, who: PlayerId, a: Action) -> Vec<Event> {
    let before = norm(&g.s);
    let ev = g.ok(who, a.clone());
    let after = norm(&g.s);
    assert!(g.undo(who), "{a:?}");
    assert_eq!(norm(&g.s), before, "Undo po {a:?}");
    let again = g.ok(who, a);
    assert_eq!(norm(&g.s), after);
    assert_eq!(again.len(), ev.len());
    ev
}

#[test]
fn abil_step_lock_acquire_break_move() {
    let p = prog(
        r#"(abilities: [
            (label: "Lock", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Lock(Acquire(who: This, on: Target(0)))]),
            (label: "Unlock", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Lock(Break(who: This, on: Target(0)))]),
            (label: "Draw locks", when: Setup, limit: Unlimited, targets: [(side: Friendly, other: true)],
             steps: [Lock(MoveAll(held_by: Enemy, on: Target(0), to: This))]),
        ])"#,
    );
    let (mut g, [a, b, _, c, d]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    let ev = step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::TokenAdded {
            token: Token::Lock { .. },
            ..
        }
    )));
    assert_eq!(g.tok(a, Token::Lock { target: c }), 1);
    g.ok(HOST, use_(a, 1));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.tok(a, Token::Lock { target: c }), 0);
    g.give(d, Token::Lock { target: b }, 1);
    g.ok(HOST, use_(a, 2));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![b])));
    assert_eq!(
        (
            g.tok(d, Token::Lock { target: b }),
            g.tok(d, Token::Lock { target: a })
        ),
        (0, 1)
    );
}

#[test]
fn abil_step_perform_and_grant_action() {
    let p = prog(
        r#"(abilities: [
            (label: "Jam", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Perform(who: This, action: Jam, target: Some(Target(0)))]),
            (label: "Coordinate", when: Setup, limit: Unlimited,
             targets: [(side: Friendly, other: true)],
             steps: [Perform(who: This, action: Coordinate, target: Some(Target(0)))]),
            (label: "Red evade", when: Setup, limit: Unlimited,
             steps: [GrantAction(who: This, filter: Kinds([Evade]), color: Some(Red))]),
        ])"#,
    );
    let (mut g, [a, b, _, c, _]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    let ev = step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert!(ev.iter().any(|e| matches!(e, Event::ActionEffect { .. })));
    assert_eq!(g.tok(c, Token::Jam), 1);
    g.ok(HOST, use_(a, 1));
    g.ok(HOST, inp(AbilityInput::Ships(vec![b])));
    let focus = Action::PerformAction {
        ship: b,
        action: crate::action::ShipAction::Focus,
        difficulty: Difficulty::White,
    };
    step_undo(&mut g, HOST, focus);
    assert_eq!(g.tok(b, Token::Focus), 1);
    assert!(!g.s.abilities.busy());
    // Uprawnienie tylko na unik, kolor narzucony: czerwony (stres).
    step_undo(&mut g, HOST, use_(a, 2));
    let evade = Action::PerformAction {
        ship: a,
        action: crate::action::ShipAction::Evade,
        difficulty: Difficulty::White,
    };
    step_undo(&mut g, HOST, evade);
    assert_eq!((g.tok(a, Token::Evade), g.tok(a, Token::Stress)), (1, 1));
    assert!(!g.s.abilities.busy());
}

#[test]
fn abil_step_damage_repair_expose_by_owner_rolls() {
    let p = prog(
        r#"(abilities: [
            (label: "Hurt", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Damage(who: Target(0), crits: N(1))]),
            (label: "Fix", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Repair(who: Target(0), what: Faceup)]),
            (label: "Expose", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Expose(who: Target(0), n: N(1))]),
        ])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.s.abilities.waiting(), Some((a, GUEST)));
    // Inne liczby niż wymagane: odmowa (bez drugiej, ręcznej ścieżki obrażeń; recenzja).
    let mut sec = Secrets::new(GAME);
    let manual = sec.commit_roll(
        RollSpec::Damage {
            ship: c,
            hits: 1,
            crits: 0,
        },
        [3; 32],
    );
    assert_eq!(deny(&mut g, GUEST, manual), AbilityDeny::NotNow);
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: c,
            hits: 0,
            crits: 1,
        },
    );
    assert!(!g.s.abilities.busy());
    let faceup = |g: &G| {
        g.s.ship(c)
            .unwrap()
            .damage
            .iter()
            .filter(|d| d.faceup)
            .count()
    };
    assert_eq!(faceup(&g), 1);
    // Po ujawnieniu rzutu z karty `Undo` jest nieaktualne: znany wynik nie daje nowego rzutu
    // (decyzja 2026-12-04).
    let before = g.s.clone();
    assert!(!g.undo(GUEST));
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.abilities, before.abilities);
    g.ok(HOST, use_(a, 1));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(faceup(&g), 0);
    g.ok(HOST, use_(a, 2));
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    let ev = g.fair_roll(GUEST, RollSpec::ExposeDamage { ship: c });
    assert!(!g.s.abilities.busy());
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::DamageCardExposed { card: Some(_), .. }))
    );
    assert_eq!(g.s.ship(c).unwrap().damage.len(), 1);
}

#[test]
fn xwa_repair_faceup_chooser_is_the_damaged_ships_owner() {
    let p = prog(
        r#"(abilities: [(label: "Repair", when: Setup, targets: [(side: Enemy)],
             steps: [Repair(who: Target(0), what: Faceup), Gain(This, Focus, N(1))])])"#,
    );
    let mut g = G::new();
    let mut source = card(3);
    source.program = p;
    let a = g.squad_of(HOST, vec![source])[0];
    let mut target = card(2);
    target.hull = 18;
    let b = g.squad_of(GUEST, vec![target])[0];
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: b,
            hits: 1,
            crits: 5,
        },
    );
    let before = g.s.ship(b).unwrap().damage.clone();
    let cards: Vec<_> = before
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.faceup.then_some(i as u8))
        .collect();
    assert!(cards.len() >= 2);
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![b])));
    assert_eq!(g.s.abilities.waiting(), Some((a, GUEST)));
    let pick = |i| inp(AbilityInput::Card(CardSlot::Damage(i)));
    let mut invalid = g.s.clone();
    invalid.abilities.runs.last_mut().unwrap().ctx.targets[0][0] = a;
    assert!(invalid.validate().is_err());
    assert_eq!(
        deny(&mut g, HOST, pick(cards[1])),
        AbilityDeny::NotYourInput
    );
    for bad in [
        pick(0),
        pick(255),
        inp(AbilityInput::Done),
        inp(AbilityInput::Card(CardSlot::Pilot)),
    ] {
        assert_eq!(deny(&mut g, GUEST, bad), AbilityDeny::BadInput);
    }
    assert_eq!(
        g.rule(
            GUEST,
            Action::RepairDamage {
                ship: b,
                card: cards[1]
            }
        ),
        RuleError::Pending { ship: b }
    );
    assert_eq!(g.tok(a, Token::Focus), 0);
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    g.s = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .restore()
        .unwrap();
    let ev = step_undo(&mut g, GUEST, pick(cards[1]));
    assert!(ev.iter().any(
        |e| matches!(e, Event::DamageRepaired {card,discarded: false,..} if *card == cards[1])
    ));
    let mut expected = before;
    expected[usize::from(cards[1])].faceup = false;
    assert_eq!(g.s.ship(b).unwrap().damage, expected);
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert!(!g.undo(HOST));
    assert_eq!(g.s.ship(b).unwrap().damage, expected);
    assert!(g.undo(GUEST));
    g.ok(GUEST, pick(cards[0]));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_repair_any_chooses_type_and_draws_only_among_facedown_cards() {
    let p = prog(
        r#"(abilities: [(label: "Repair", when: Setup,
            steps: [Repair(who: This, what: Any), Gain(This, Focus, N(1))])])"#,
    );
    let mut g = G::new();
    let mut pilot = card(3);
    pilot.program = p;
    pilot.hull = 12;
    let a = g.squad_of(HOST, vec![pilot])[0];
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: a,
            hits: 2,
            crits: 1,
        },
    );
    let before = g.s.ship(a).unwrap().damage.clone();
    assert!(before[2].faceup);
    g.ok(HOST, use_(a, 0));
    let pick = |i| inp(AbilityInput::Card(CardSlot::Damage(i)));
    assert_eq!(deny(&mut g, HOST, pick(0)), AbilityDeny::BadInput);
    g.ok(HOST, pick(2));
    assert!(!g.s.ship(a).unwrap().damage[2].faceup);
    assert!(g.undo(HOST));
    let mut sec = Secrets::new(GAME);
    let mut draw = |n| sec.commit_roll(RollSpec::Index { n }, secret(3));
    assert_eq!(deny(&mut g, GUEST, draw(2)), AbilityDeny::NotNow);
    assert_eq!(deny(&mut g, HOST, draw(3)), AbilityDeny::NotNow);
    g.ok(HOST, draw(2));
    assert!(g.undo(HOST));
    let roll = g.s.next_roll;
    g.ok(HOST, draw(2));
    g.ok(GUEST, contribute(roll, secret(4)));
    let mut invalid = g.s.clone();
    invalid.rolls.get_mut(&roll).unwrap().spec = RollSpec::Index { n: 1 };
    assert!(invalid.validate().is_err());
    assert_eq!(g.err(HOST, pick(2)), ActionError::RollPending(roll));
    assert_eq!(g.err(HOST, Action::Undo), ActionError::RollPending(roll));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    g.s = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .restore()
        .unwrap();
    let ev = g.ok(
        HOST,
        Action::RollReveal {
            roll,
            seed_a: secret(3),
        },
    );
    let RollOutcome::Index { n: 2, value } = g.s.roll_results[&roll].outcome else {
        panic!()
    };
    assert!(ev.iter().any(|e| matches!(e, Event::DamageRepaired {card,discarded: true,..} if u32::from(*card) == value)));
    assert_eq!(g.s.ship(a).unwrap().damage, before[1..]);
    assert_eq!(g.cnt(a, Counter::Hull), 10);
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert!(!g.undo(HOST));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_repair_faceup_ship_excludes_pilots_and_facedown() {
    use crate::state::{DamageCard, DamageKind};
    let p = prog(
        r#"(abilities: [(label: "Repair Ship", when: Setup, limit: Unlimited,
            cond: Repairable(This, FaceupShip),
            steps: [Repair(who: This, what: FaceupShip)])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    let damage = |k, faceup| DamageCard {
        kind: Some(k),
        faceup,
    };
    g.s.ships.get_mut(&a).unwrap().damage = vec![
        damage(DamageKind::BlindedPilot, true),
        damage(DamageKind::HullBreach, false),
    ];
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Condition);
    g.s.ships.get_mut(&a).unwrap().damage[1].faceup = true;
    step_undo(&mut g, HOST, use_(a, 0));
    let cards = &g.s.ship(a).unwrap().damage;
    assert!(cards[0].faceup && !cards[1].faceup);
    assert!(!g.s.abilities.busy());
}

#[test]
fn abil_step_roll_waits_for_fair_roll_of_card_owner() {
    let p = prog(
        r#"(abilities: [(label: "Roll", when: Setup, limit: Unlimited,
            steps: [Roll(color: Red, count: N(3)), Gain(This, Focus, Rolled(Hit)),
                    If(Rolled(Blank, Ge, 0), [Gain(This, Evade, N(1))], [])])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    // Zły kolor albo liczba kości: odmowa; gość nie rzuca za hosta.
    let mut sec = Secrets::new(GAME);
    let wrong = sec.commit_roll(
        RollSpec::Ability {
            color: crate::state::DieColor::Green,
            count: 3,
        },
        [1; 32],
    );
    assert_eq!(deny(&mut g, HOST, wrong), AbilityDeny::NotNow);
    let other = sec.commit_roll(
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 3,
        },
        [2; 32],
    );
    assert_eq!(deny(&mut g, GUEST, other), AbilityDeny::NotNow);
    let ev = g.fair_roll(
        HOST,
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 3,
        },
    );
    let hits = ev
        .iter()
        .find_map(|e| match e {
            Event::DiceRolled { faces, .. } => {
                Some(faces.iter().filter(|f| **f == DieFace::Hit).count())
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(usize::from(g.tok(a, Token::Focus)), hits);
    assert_eq!(g.tok(a, Token::Evade), 1);
    assert!(!g.s.abilities.busy());
}

#[test]
fn abil_step_condition_card_tokens_timed_later() {
    let p = prog(
        r#"(abilities: [
            (label: "Prey", when: Setup, limit: Unlimited, targets: [(side: Enemy)],
             steps: [Condition(Assign, "fearfulprey", Target(0))]),
            (label: "Stock", when: Setup, limit: Unlimited,
             steps: [CardToken(Place, Kind(Focus), N(2)), CardToken(Take, Kind(Focus), N(1)),
                     Timed(hook: EngageInitiative, value: 7, who: This, until: EndOfPhase),
                     Later(at: Phase(Planning, Start), steps: [Gain(This, Evade, N(1))])]),
            (label: "Spend card token", when: Setup, limit: Unlimited,
             cost: [CardToken(Kind(Focus), 1)], steps: [Gain(This, Calculate, N(1))]),
        ])"#,
    );
    let (mut g, [a, _, _, c, d]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.s.ship(c).unwrap().conditions.len(), 1);
    // Ta sama karta stanu przechodzi na inny statek.
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![d])));
    assert!(g.s.ship(c).unwrap().conditions.is_empty());
    assert_eq!(g.s.ship(d).unwrap().conditions[0].xws, "fearfulprey");
    step_undo(&mut g, HOST, use_(a, 1));
    let on_card = |g: &G| g.s.ship(a).unwrap().card_state[&CardSlot::Pilot].tokens[&Token::Focus];
    assert_eq!((on_card(&g), g.tok(a, Token::Focus)), (1, 1));
    assert_eq!(g.s.abilities.timed.len(), 1);
    assert_eq!(g.s.abilities.delayed.len(), 1);
    step_undo(&mut g, HOST, use_(a, 2));
    assert!(g.s.ship(a).unwrap().card_state.is_empty());
    assert_eq!(g.tok(a, Token::Calculate), 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 2)), AbilityDeny::CannotPay);
    // Nowa faza: reguła czasowa wygasa, skutek odroczony się wykonuje.
    g.next();
    assert!(g.s.abilities.timed.is_empty() && g.s.abilities.delayed.is_empty());
    assert_eq!(g.tok(a, Token::Evade), 1);
}

#[test]
fn abil_step_replace_event_undoes_jam_gain_and_redirects() {
    let p = prog(
        r#"(abilities: [(label: "Redirect jam", when: Event(TokenGained, This),
            cond: EvToken(Kind(Jam)), targets: [(side: Enemy)],
            steps: [ReplaceEvent(redirect: Some(Target(0)))])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.give(a, Token::Focus, 1);
    g.ok(
        GUEST,
        Action::AddToken {
            ship: a,
            token: Token::Jam,
        },
    );
    assert_eq!(g.s.pending.len(), 1);
    g.ok(HOST, use_(a, 0));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!((g.tok(a, Token::Jam), g.tok(c, Token::Jam)), (0, 1));
    assert!(g.s.pending.is_empty());
    assert_eq!(g.tok(a, Token::Focus), 1);
}

#[test]
fn abil_cost_lock_on() {
    let p = prog(
        r#"(abilities: [(label: "Spend lock", when: Setup, limit: Unlimited,
            targets: [(side: Enemy)], cost: [LockOn(Target(0))],
            steps: [Gain(Target(0), Strain, N(1))])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::Ships(vec![c]))),
        AbilityDeny::CannotPay
    );
    g.ok(HOST, inp(AbilityInput::No));
    g.give(a, Token::Lock { target: c }, 1);
    g.ok(HOST, use_(a, 0));
    let ev = step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![c])));
    assert!(ev.contains(&Event::TokenSpent {
        ship: a,
        token: Token::Lock { target: c }
    }));
    assert_eq!(g.tok(c, Token::Strain), 1);
}

/// Program zdolności statku i karty stanu działa jak pilota (kolejność: pilot, zdolność
/// statku, ulepszenia, stany).
#[test]
fn abil_ship_ability_and_condition_programs_run() {
    let ship_prog = prog(
        r#"(abilities: [(label: "Focus after move", when: Event(ManeuverExecuted, This),
            mode: Must, steps: [Gain(This, Focus, N(1))])])"#,
    );
    let prey = prog(
        r#"(abilities: [(label: "Prey stress", when: Event(ManeuverExecuted, This),
            mode: Must, steps: [Gain(This, Stress, N(1))])])"#,
    );
    let assign = prog(
        r#"(abilities: [(label: "Prey", when: Setup, targets: [(side: Enemy)],
            steps: [Condition(Assign, "prey", Target(0))])])"#,
    );
    let mut g = G::new();
    let mut a = card(3);
    a.program = assign;
    a.ship_program = ship_prog;
    let host_squad = Squad {
        extras: vec![crate::ability::ExtraCard {
            xws: "prey".into(),
            name: "Prey".into(),
            kind: crate::ability::ExtraKind::Condition,
            program: prey,
        }],
        ships: vec![a],
        ..squad(&[])
    };
    let ev = g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: host_squad,
        },
    );
    let h = match ev.last() {
        Some(Event::SquadSpawned { ships, .. }) => ships.clone(),
        _ => panic!(),
    };
    let squad = Squad {
        extras: Vec::new(),
        ships: vec![card(2)],
        ..squad(&[])
    };
    let ev = g.ok(
        GUEST,
        Action::SpawnSquad {
            player: GUEST,
            squad,
        },
    );
    let c = match ev.last() {
        Some(Event::SquadSpawned { ships, .. }) => ships[0],
        _ => panic!(),
    };
    let maneuver = |ship| Action::ExecuteManeuver {
        ship,
        maneuver: Maneuver::straight(1),
    };
    g.ok(HOST, maneuver(h[0]));
    assert_eq!(g.tok(h[0], Token::Focus), 1);
    g.ok(HOST, use_(h[0], 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![c])));
    assert_eq!(g.s.ship(c).unwrap().conditions[0].xws, "prey");
    // Program karty stanu z kart dodatkowych hosta działa na statku gościa.
    g.ok(GUEST, maneuver(c));
    assert_eq!(g.tok(c, Token::Stress), 1);
}

// --- Poprawki recenzji P.13.2 ----------------------------------------------------------------

/// Zdobyty żeton zużyty (`ResolveJam` zdejmuje zagłuszenie): moment zdobycia zamknięty,
/// `ReplaceEvent` nie przenosi żetonu, którego już nie ma.
#[test]
fn abil_replace_event_refused_after_token_used() {
    let p = prog(
        r#"(abilities: [(label: "Redirect jam", when: Event(TokenGained, This),
            cond: EvToken(Kind(Jam)), targets: [(side: Enemy)],
            steps: [Gain(This, Stress, N(1)), ReplaceEvent(redirect: Some(Target(0)))])])"#,
    );
    let (mut g, [a, _, _, c, _]) = table(p, 0);
    g.give(a, Token::Focus, 1);
    g.ok(
        GUEST,
        Action::AddToken {
            ship: a,
            token: Token::Jam,
        },
    );
    g.ok(
        GUEST,
        Action::ResolveJam {
            ship: a,
            token: Some(Token::Focus),
        },
    );
    assert_eq!((g.tok(a, Token::Jam), g.tok(a, Token::Focus)), (0, 0));
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    assert_eq!((g.tok(c, Token::Jam), g.tok(a, Token::Stress)), (0, 0));
}

/// Uprawnienie na dowolną akcję zużywa też ruch z akcji (beczka): kolor narzucony (czerwony =
/// stres), przebieg idzie dalej, momenty zostają.
#[test]
fn abil_grant_consumed_by_action_move() {
    let p = prog(
        r#"(abilities: [(label: "Red action", when: Setup, limit: Unlimited,
            steps: [GrantAction(who: This, filter: Any, color: Some(Red)), Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    g.ok(HOST, use_(a, 0));
    let crate::geometry::Move::Action(roll) = crate::geometry::parse_code("rr").unwrap() else {
        panic!("beczka");
    };
    step_undo(
        &mut g,
        HOST,
        Action::ExecuteActionMove {
            ship: a,
            action_move: roll,
        },
    );
    assert!(!g.s.abilities.busy());
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Focus)), (1, 1));
}

/// Wykonanie akcji z karty w ramach dodatkowej akcji nie zużywa zwykłego kroku
/// po manewrze. Dalsza część zdolności przyznającej akcję rusza dokładnie raz.
#[test]
fn abil_granted_card_resumes_without_spending_regular_action() {
    let mut g = G::new();
    let mut ship = card(1);
    ship.charges = 1;
    ship.program = prog(
        r#"(abilities: [
            (label: "Additional action", when: Event(ManeuverExecuted, This),
             steps: [GrantAction(who: This, filter: Any), Gain(This, Evade, N(1))]),
            (label: "Spend charge", when: Action(White), cost: [Charge(1)],
             steps: [Gain(This, Calculate, N(1))]),
        ])"#,
    );
    let a = g.squad_of(HOST, vec![ship])[0];
    g.squad(GUEST, &[3]);
    g.face_off(180);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(a, Maneuver::straight(1));
    g.activate(a);
    let before = g.s.activation.unwrap();
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Evade), 0);
    let events = step_undo(&mut g, HOST, use_(a, 1));
    assert!(!g.s.abilities.busy());
    assert_eq!(g.s.activation, Some(before));
    assert_eq!(g.cnt(a, Counter::Charges), 0);
    assert_eq!((g.tok(a, Token::Calculate), g.tok(a, Token::Evade)), (1, 1));
    let actions = &g.s.ship(a).unwrap().actions;
    assert_eq!(actions.len(), 1);
    assert!(actions.contains(&crate::state::ActionKind::Card {
        card: CardSlot::Pilot,
        ability: 1,
    }));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ActionPerformed { .. }))
    );
    g.ok(
        HOST,
        Action::PerformAction {
            ship: a,
            action: crate::action::ShipAction::Focus,
            difficulty: Difficulty::White,
        },
    );
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_ne!(g.s.activation, Some(before));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_granted_card_requires_right_ship_and_filter() {
    let mut g = G::new();
    let mut ship = card(1);
    ship.program = prog(
        r#"(abilities: [
            (label: "Grant", when: Setup, targets: [(side: Friendly, other: true)],
             steps: [GrantAction(who: Target(0), filter: Any), Gain(This, Evade, N(1))]),
            (label: "Mark", when: Action(White), steps: [Gain(This, Focus, N(1))]),
            (label: "Only boost", when: Setup,
             steps: [GrantAction(who: This, filter: Kinds([Boost]))]),
        ])"#,
    );
    let ids = g.squad_of(HOST, vec![ship.clone(), ship]);
    let (a, b) = (ids[0], ids[1]);
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![b])));
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::Busy);
    assert_eq!(deny(&mut g, HOST, use_(b, 2)), AbilityDeny::Busy);
    assert!(rules::ability::grant_for(&g.s, b, None).is_some());
    step_undo(&mut g, HOST, use_(b, 1));
    assert_eq!((g.tok(a, Token::Evade), g.tok(b, Token::Focus)), (1, 1));
    assert!(!g.s.abilities.busy());
    g.ok(HOST, use_(a, 2));
    assert_eq!(g.rule(HOST, use_(a, 1)), RuleError::NotGranted { ship: a });
    assert!(rules::ability::grant_for(&g.s, a, Some(crate::squad::BarKind::Boost)).is_some());
    g.ok(HOST, inp(AbilityInput::Done));
    assert_eq!(g.tok(a, Token::Focus), 0);
    assert!(g.s.ship(a).unwrap().actions.is_empty());
}

#[test]
fn abil_granted_card_checks_stress_and_cost_before_consuming_grant() {
    let p = prog(
        r#"(abilities: [
            (label: "Ordinary grant", when: Setup,
             steps: [GrantAction(who: This, filter: Any)]),
            (label: "Even while stressed", when: Setup,
             steps: [GrantAction(who: This, filter: Any, even_stressed: true),
                     Gain(This, Calculate, N(1))]),
            (label: "Red action", when: Action(Red), cost: [Charge(1)],
             steps: [Gain(This, Evade, N(1))]),
            (label: "Too expensive", when: Action(White), cost: [Charge(2)],
             steps: [Gain(This, Focus, N(1))]),
        ])"#,
    );
    let (mut g, [a, ..]) = table(p, 1);
    g.give(a, Token::Stress, 1);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.rule(HOST, use_(a, 2)), RuleError::Stressed { ship: a });
    g.ok(HOST, inp(AbilityInput::Done));
    g.ok(HOST, use_(a, 1));
    assert_eq!(deny(&mut g, HOST, use_(a, 3)), AbilityDeny::CannotPay);
    assert_eq!(g.cnt(a, Counter::Charges), 1);
    assert_eq!(g.tok(a, Token::Calculate), 0);
    step_undo(&mut g, HOST, use_(a, 2));
    assert_eq!(g.cnt(a, Counter::Charges), 0);
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Focus)), (2, 0));
    assert_eq!((g.tok(a, Token::Evade), g.tok(a, Token::Calculate)), (1, 1));
    assert!(!g.s.abilities.busy());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_granted_card_waits_for_targets_and_keeps_grant_on_cancel() {
    let p = prog(
        r#"(abilities: [
            (label: "Red grant", when: Setup, steps: [
                GrantAction(who: This, filter: Any, color: Some(Red)), Gain(This, Focus, N(1))]),
            (label: "Mark enemy", when: Action(White), cost: [Charge(1)],
             targets: [(side: Enemy)], steps: [Gain(Target(0), Strain, N(1))]),
        ])"#,
    );
    let (mut g, [a, b, _, c, _]) = table(p, 1);
    g.ok(HOST, use_(a, 0));
    step_undo(&mut g, HOST, use_(a, 1));
    let choose = |id| inp(AbilityInput::Ships(vec![id]));
    assert_eq!(deny(&mut g, HOST, choose(b)), AbilityDeny::WrongSide);
    step_undo(&mut g, HOST, inp(AbilityInput::No));
    assert!(rules::ability::grant_for(&g.s, a, None).is_some());
    assert!(g.s.ship(a).unwrap().actions.is_empty());
    assert_eq!(g.cnt(a, Counter::Charges), 1);
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Focus)), (0, 0));
    g.ok(HOST, use_(a, 1));
    step_undo(&mut g, HOST, choose(c));
    assert_eq!(g.cnt(a, Counter::Charges), 0);
    assert_eq!((g.tok(a, Token::Stress), g.tok(a, Token::Focus)), (1, 1));
    assert_eq!(g.tok(c, Token::Strain), 1);
    assert!(!g.s.abilities.busy());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

/// Obowiązek końca fazy (bez limitu) czekający na wejście rusza raz na przejście; `SetPhase`
/// z rozstawienia uruchamia obowiązki "Setup:".
#[test]
fn abil_phase_end_must_once_and_set_phase_runs_setup() {
    let p = prog(
        r#"(abilities: [
            (label: "Mark", when: Phase(Engagement, End), mode: Must, limit: Unlimited,
             targets: [(side: Enemy)], steps: [Gain(Target(0), Strain, N(1))]),
            (label: "Setup focus", when: Setup, mode: Must, steps: [Gain(This, Focus, N(1))]),
        ])"#,
    );
    let (mut g, ids) = table(p, 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    assert_eq!(g.tok(ids[0], Token::Focus), 1);
    all_engaged(&mut g, &ids);
    g.ok(GUEST, Action::NextPhase);
    g.ok(HOST, inp(AbilityInput::Ships(vec![ids[3]])));
    g.ok(GUEST, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::End);
    assert_eq!(g.tok(ids[3], Token::Strain), 1);
}

/// Karta stanu ma stały identyfikator: zdjęcie innego stanu nie przesuwa limitu ani żetonów.
#[test]
fn abil_condition_ids_stable_after_other_removed() {
    let assign = prog(
        r#"(abilities: [
            (label: "A", when: Setup, limit: Unlimited, steps: [Condition(Assign, "a", This)]),
            (label: "B", when: Setup, limit: Unlimited, steps: [Condition(Assign, "b", This)]),
            (label: "Drop A", when: Setup, limit: Unlimited, steps: [Condition(Remove, "a", This)]),
        ])"#,
    );
    let b_prog = prog(
        r#"(abilities: [(label: "B once", when: Setup, limit: PerRound,
            steps: [CardToken(Place, Kind(Focus), N(1))])])"#,
    );
    let extra = |xws: &str, program: CardProgram| crate::ability::ExtraCard {
        xws: xws.into(),
        name: xws.into(),
        kind: crate::ability::ExtraKind::Condition,
        program,
    };
    let mut c = card(3);
    c.program = assign;
    let host_squad = Squad {
        extras: vec![extra("a", CardProgram::default()), extra("b", b_prog)],
        ships: vec![c],
        ..squad(&[])
    };
    let mut g = G::new();
    let ev = g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: host_squad,
        },
    );
    let a = match ev.last() {
        Some(Event::SquadSpawned { ships, .. }) => ships[0],
        _ => panic!(),
    };
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, use_(a, 1));
    let b = g.s.ship(a).unwrap().conditions[1].id;
    let use_b = Action::UseCardAbility {
        ship: a,
        card: CardSlot::Condition(b),
        ability: 0,
    };
    g.ok(HOST, use_b.clone());
    g.ok(HOST, use_(a, 2));
    assert_eq!(g.s.ship(a).unwrap().conditions.len(), 1);
    assert_eq!(deny(&mut g, HOST, use_b), AbilityDeny::Limit);
    assert_eq!(
        g.s.ship(a).unwrap().card_state[&CardSlot::Condition(b)].tokens[&Token::Focus],
        1
    );
}

// Krok P.13.5: kod per karta (`rules\cards`).
mod cards_tests;

#[test]
fn abil_engage_initiative_expires_without_a_second_turn() {
    let p = prog(
        r#"(abilities:[(label:"Earlier", when: Phase(Engagement, Start),
        steps:[Timed(hook: EngageInitiative, value: 7, who: This, until: EndOfPhase)])])"#,
    );
    let (mut g, [a, b, f, c, d]) = table(p, 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(rules::queue(&g.s)[0].initiative, 7);
    assert_eq!(g.s.ship(a).unwrap().initiative(), 3);
    all_engaged(&mut g, &[a, b, f, c, d]);
    assert!(rules::queue(&g.s).iter().all(|q| q.done && !q.current));
    step_undo(&mut g, HOST, Action::NextPhase);
    assert!(g.s.abilities.timed.is_empty());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_engagement_step_uses_temporary_initiative_for_simultaneous_fire() {
    let p = prog(r#"(passives:[(hook:EngageInitiative,value:2,cond:Stressed(This))])"#);
    let (mut g, [a, b, f, c, d]) = table(p, 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    assert!(!rules::is_current(&g.s, b));
    g.give(a, Token::Stress, 1);
    assert!(rules::is_current(&g.s, b));
    g.ok(HOST, Action::Pass { ship: a });
    g.set(b, Counter::Hull, 0);
    assert!(g.s.ship(b).is_some());
    all_engaged(&mut g, &[b, f, c, d]);
    assert!(g.s.ship(b).is_none());
}

#[test]
fn abil_destroyed_ship_range_survives_removal_and_undo() {
    let p = prog(
        r#"(abilities: [
            (label:"Focus", when:Event(ShipDestroyed, Friendly((other:true, range:Some((0,1))))),
                steps:[Gain(This, Focus, N(1))]),
            (label:"Stress", mode:Must, when:Event(ShipDestroyed, Friendly((other:true, range:Some((0,1))))),
                steps:[Gain(This, Stress, N(1))]),
        ])"#,
    );
    let (mut g, [a, b, far, enemy, _]) = table(p, 0);
    g.next();
    for ship in [far, enemy] {
        g.set(ship, Counter::Hull, 0);
        assert_eq!(g.tok(a, Token::Stress), 0);
        assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    }
    let before = norm(&g.s);
    g.ok(
        GUEST,
        Action::SetCounter {
            ship: b,
            counter: Counter::Hull,
            value: 0,
        },
    );
    assert!(g.s.ship(b).is_none());
    assert_eq!(g.tok(a, Token::Stress), 1);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), before);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_network_crash_on_damage_roll_once_before_simultaneous_removal() {
    let mut g = G::new();
    let mut source = card(5);
    source.ship_program = prog(
        r#"(abilities:[(label:"Crash", mode:Must, when:Event(ShipDestroyed,This),
            steps:[ForEach(Where((side:Friendly, range:Some((0,2)),
                cond:HasShipAbility(Each,"Networked Calculations"))), [Gain(Each,Stress,N(1))])])])"#,
    );
    let mut ally = card(5);
    ally.ship_ability_name = Some("Networked Calculations".into());
    let h = g.squad_of(HOST, vec![source, ally, card(5)]);
    let enemy = g.squad(GUEST, &[5])[0];
    g.face_off(100);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    g.ok(HOST, Action::Pass { ship: h[2] });
    let before = g.s.clone();
    let damage = RollSpec::Damage {
        ship: h[0],
        hits: 3,
        crits: 0,
    };
    g.fair_roll(HOST, damage.clone());
    assert!(rules::destroyed(g.s.ship(h[0]).unwrap()));
    assert_eq!(g.tok(h[1], Token::Stress), 1);
    assert_eq!(g.tok(h[2], Token::Stress), 0);
    assert!(g.undo(HOST));
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.abilities, before.abilities);
    g.fair_roll(HOST, damage);
    g.ok(HOST, Action::Pass { ship: h[0] });
    g.ok(HOST, Action::Pass { ship: h[1] });
    step_undo(&mut g, GUEST, Action::Pass { ship: enemy });
    assert!(g.s.ship(h[0]).is_none());
    assert_eq!(g.tok(h[1], Token::Stress), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn kylo_whisper_may_replace_a_direct_card_before_the_next_step() {
    use crate::rules::ability::Wait;

    for (x, force, convert) in [(0, 1, true), (0, 1, false), (100, 1, false), (0, 0, false)] {
        let mut g = G::new();
        let mut kylo = card(5);
        kylo.force = force;
        kylo.program = prog(
            r#"(abilities:[(label:"Kylo", when:Window(Damage(DealFaceup)), cost:[Force(1)],
                cond:All([Side(Ev,Enemy),InArc(of:This,target:Ev,arc:Bullseye)]))])"#,
        );
        let mut target = card(1);
        target.shields = 2;
        target.program = prog(
            r#"(abilities:[(label:"Direct card", when:Setup,
                steps:[DealFacedown(This),Gain(This,Focus,N(1))])])"#,
        );
        let k = g.squad_of(HOST, vec![kylo])[0];
        let t = g.squad_of(GUEST, vec![target])[0];
        g.place(k, mm(0, 0, false));
        g.place(t, mm(x, 100, true));
        g.ok(GUEST, use_(t, 0));
        if x == 0 && force > 0 {
            let r = g.s.abilities.damage_review.as_ref().unwrap();
            assert_eq!((r.ship, r.player), (t, Some(HOST)));
            assert_eq!(g.tok(t, Token::Focus), 0);
            assert!(g.s.ships[&t].damage.is_empty());
            g.err(GUEST, inp(AbilityInput::Done));
            if convert {
                g.ok(HOST, use_(k, 0));
                let Some((
                    GUEST,
                    Wait::DealFaceup {
                        ship,
                        n,
                        roll: None,
                    },
                )) = g.s.abilities.runs.last().unwrap().wait
                else {
                    panic!("expected a damage card draw");
                };
                assert_eq!(ship, t);
                assert_eq!(g.tok(t, Token::Focus), 0);
                assert!(g.s.ships[&t].damage.is_empty());
                g.err(HOST, use_(k, 0));
                let draw = |n| Action::RollCommit {
                    spec: RollSpec::Index { n },
                    commit: [1; 32],
                };
                g.err(HOST, draw(n));
                g.err(GUEST, draw(n + 1));
                rules::validate_live(&g.s, GUEST, &draw(n)).unwrap();
                let ev = g.fair_roll(GUEST, RollSpec::Index { n });
                assert!(
                    ev.iter()
                        .any(|e| matches!(e, Event::FaceupDealt { ship, .. } if *ship == t))
                );
            } else {
                g.ok(HOST, inp(AbilityInput::Done));
            }
        }
        assert!(g.s.abilities.damage_review.is_none());
        assert!(g.s.abilities.runs.is_empty());
        assert_eq!(g.tok(t, Token::Focus), 1);
        assert_eq!(
            g.s.ships[&k].counter(Counter::Force),
            force - u16::from(convert)
        );
        let ship = &g.s.ships[&t];
        assert_eq!(ship.counter(Counter::Hull), 2);
        assert_eq!(ship.damage.len(), 1);
        assert_eq!(ship.damage[0].kind.is_some(), convert);
        let extra = ship.damage[0].kind == Some(crate::state::DamageKind::DirectHit);
        assert_eq!(ship.counter(Counter::Shields), 2 - u16::from(extra));
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    }
}

#[test]
fn abil_mandatory_facedown_triggers_destruction_in_the_same_action() {
    let p = prog(
        r#"(abilities:[
            (label:"Damage", mode:Must, when:Event(TokenGained,This), cond:EvToken(Kind(Ion)),
                steps:[DealFacedown(This)]),
            (label:"Crash", mode:Must, when:Event(ShipDestroyed,This),
                steps:[ForEach(Where((side:Friendly,other:true,range:Some((0,1)))),[Gain(Each,Stress,N(1))])]),
        ])"#,
    );
    let (mut g, [a, b, f, ..]) = table(p, 0);
    g.next();
    g.set(a, Counter::Hull, 1);
    step_undo(
        &mut g,
        HOST,
        Action::AddToken {
            ship: a,
            token: Token::Ion,
        },
    );
    assert!(g.s.ship(a).is_none());
    assert_eq!(g.tok(b, Token::Stress), 1);
    assert_eq!(g.tok(f, Token::Stress), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_action_color_and_stress_exception_use_the_same_condition_at_payment() {
    use crate::action::ShipAction;
    let p = prog(
        r#"(passives:[
        (hook:ActWhileStressed(Focus),cond:HasToken(This,Kind(Stress),Le,2)),
        (hook:ActionColor(Focus,Red),cond:Stressed(This))])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    let focus = Action::PerformAction {
        ship: a,
        action: ShipAction::Focus,
        difficulty: Difficulty::Purple,
    };
    g.err(HOST, focus.clone());
    g.give(a, Token::Stress, 2);
    let events = step_undo(&mut g, HOST, focus);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::ActionPerformed {
            difficulty: Difficulty::Red,
            ..
        }
    )));
    assert_eq!(g.tok(a, Token::Stress), 3);
    assert_eq!(g.tok(a, Token::Focus), 1);
}

#[test]
fn abil_bar_additions_follow_active_upgrades_and_undo() {
    use crate::squad::{BarEntry, BarKind::Standard};
    use crate::state::ActionKind::{Calculate, Evade, Focus, Lock};
    let mut g = G::new();
    let mut c = card(2);
    c.bar = Some(vec![BarEntry {
        kind: Standard(Focus),
        color: Difficulty::White,
        linked: false,
    }]);
    let mut u = upgrade("dual", 0, 0, true);
    u.bar[0].push(BarEntry {
        kind: Standard(Lock),
        color: Difficulty::Red,
        linked: false,
    });
    u.program_b = prog(
        r#"(passives:[
        (hook:ActionBarAdd((action:Calculate,color:White,linked:Some((Evade,Red))))),
        (hook:ActionColor(Focus,Red),cond:HasAction(This,Calculate)),
    ])"#,
    );
    c.upgrades.push(u);
    let id = g.squad_of(HOST, vec![c])[0];
    let entries = |g: &G| {
        rules::action_bar(&g.s, id)
            .into_iter()
            .map(|e| (e.kind, e.color, e.linked))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        entries(&g),
        [
            (Standard(Focus), Difficulty::White, false),
            (Standard(Lock), Difficulty::Red, false)
        ]
    );
    step_undo(&mut g, HOST, Action::FlipCard { ship: id, card: 0 });
    assert_eq!(
        entries(&g),
        [
            (Standard(Focus), Difficulty::Red, false),
            (Standard(Calculate), Difficulty::White, false),
            (Standard(Evade), Difficulty::Red, true)
        ]
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_opponent_selects_for_the_source_and_undo_restores_the_choice() {
    let p = prog(
        r#"(abilities: [(label: "Mark", when: Setup, mode: Must, steps: [
        OpponentChoosesShips((side: Enemy)), Gain(Target(0), Strain, N(1)),
        Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, [a, _, _, c, d]) = table(p, 0);
    g.ok(HOST, Action::NextPhase);
    let pick = |id| inp(AbilityInput::Ships(vec![id]));
    assert_eq!(deny(&mut g, HOST, pick(c)), AbilityDeny::NotYourInput);
    assert_eq!(deny(&mut g, GUEST, pick(a)), AbilityDeny::WrongSide);
    let saved = postcard::to_allocvec(&g.s).unwrap();
    g.s = postcard::from_bytes(&saved).unwrap();
    g.s.validate().unwrap();
    g.ok(GUEST, pick(c));
    assert_eq!((g.tok(c, Token::Strain), g.tok(a, Token::Focus)), (1, 1));
    assert!(g.undo(GUEST));
    assert_eq!((g.tok(c, Token::Strain), g.tok(a, Token::Focus)), (0, 0));
    assert_eq!(g.s.abilities.waiting().map(|(_, owner)| owner), Some(GUEST));
    g.ok(GUEST, pick(d));
    g.ok(HOST, Action::NextPhase);
    assert_eq!((g.tok(d, Token::Strain), g.tok(a, Token::Focus)), (1, 1));
    assert_eq!(g.s.phase, Phase::Planning);
    g.s.validate().unwrap();
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_prohibited_spend_is_excluded_from_costs_but_not_removal() {
    let p = prog(
        r#"(passives: [(hook: NoSpend(Focus))], abilities: [
        (label: "Pay", when: Setup, cost: [Token(Color(Green), 1)], steps: [Gain(This, Stress, N(1))]),
        (label: "Remove", when: Setup, steps: [Remove(This, Kind(Focus), N(1))]),
    ])"#,
    );
    let (mut g, [a, ..]) = table(p, 0);
    g.give(a, Token::Focus, 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::CannotPay);
    g.give(a, Token::Evade, 1);
    g.give(a, Token::Calculate, 1);
    g.ok(HOST, use_(a, 0));
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::Token(Token::Focus))),
        AbilityDeny::BadInput
    );
    step_undo(&mut g, HOST, inp(AbilityInput::Token(Token::Calculate)));
    assert_eq!((g.tok(a, Token::Focus), g.tok(a, Token::Stress)), (1, 1));
    g.ok(HOST, use_(a, 1));
    assert_eq!(g.tok(a, Token::Focus), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_bar_rejects_recursive_action_conditions() {
    let program: CardProgram = ron::from_str(
        r#"(passives:[
        (hook:ActionBarAdd((action:Calculate,color:White)),cond:Not(HasAction(This,Calculate)))
    ])"#,
    )
    .unwrap();
    assert!(program.check().is_err());
}

#[test]
fn abil_lock_range_depends_on_target_bar() {
    use crate::action::ShipAction;
    let mut g = G::new();
    let mut c = card(2);
    c.program = prog(r#"(passives:[(hook:LockRange,cond:HasAction(Each,Calculate),value:5)])"#);
    let id = g.squad_of(HOST, vec![c])[0];
    let mut d = card(3);
    d.program = prog(r#"(passives:[(hook:ActionBarAdd((action:Calculate,color:White)))])"#);
    let targets = g.squad_of(GUEST, vec![card(2), d]);
    g.place(id, mm(0, -200, false));
    g.place(targets[0], mm(0, 200, true));
    g.place(targets[1], mm(80, 200, true));
    let lock = |target| Action::PerformAction {
        ship: id,
        action: ShipAction::Lock { target },
        difficulty: Difficulty::White,
    };
    g.err(HOST, lock(targets[0]));
    step_undo(&mut g, HOST, lock(targets[1]));
}

#[test]
fn abil_on_bar_grant_distinguishes_empty_bar_from_any_and_accepts_rolls() {
    use crate::squad::{BarEntry, BarKind};
    let mut g = G::new();
    let mut c = card(3);
    c.program = prog(
        r#"(abilities:[(label:"Share actions",when:Setup,limit:Unlimited,
        steps:[GrantAction(who:This,filter:OnBarOf(This))])])"#,
    );
    let mut other = c.clone();
    c.bar = Some(vec![]);
    other.bar = Some(vec![BarEntry {
        kind: BarKind::BarrelRoll,
        color: Difficulty::White,
        linked: false,
    }]);
    let ids = g.squad_of(HOST, vec![c, other]);
    g.ok(HOST, use_(ids[0], 0));
    assert!(rules::ability::grant_for(&g.s, ids[0], Some(BarKind::Boost)).is_none());
    g.ok(HOST, inp(AbilityInput::Done));
    g.ok(HOST, use_(ids[1], 0));
    assert!(rules::ability::grant_for(&g.s, ids[1], Some(BarKind::Boost)).is_none());
    let crate::geometry::Move::Action(roll) = crate::geometry::parse_code("rr").unwrap() else {
        panic!()
    };
    step_undo(
        &mut g,
        HOST,
        Action::ExecuteActionMove {
            ship: ids[1],
            action_move: roll,
        },
    );
    assert!(!g.s.abilities.busy());
}

#[test]
fn abil_initiative_and_dial_reject_recursive_conditions() {
    for passive in [
        "hook:Initiative, per:Some(Initiative(This))",
        "hook:Initiative, per:Some(Count((cond:Initiative(Each,Eq,N(2)))))",
        "hook:Initiative, cond:Revealed(who:This,color:Some(Blue))",
        "hook:DialDifficulty, cond:HasAction(This,Calculate)",
        "hook:DialColor(to:White), cond:Revealed(who:This,color:Some(Red))",
    ] {
        let p: CardProgram = ron::from_str(&format!("(passives:[({passive})])")).unwrap();
        assert!(p.check().is_err(), "{passive}");
    }
}

#[test]
fn abil_dial_filters_use_printed_color_and_stack_with_other_cards() {
    let mut g = G::new();
    let c = dial_card(|c| {
        c.program = prog(
            r#"(passives:[
        (hook:DialColor(from:Some(Red),to:White)),
        (hook:DialColor(from:Some(White),to:Blue)),
        (hook:DialDifficulty,value:-1,on:Friendly((other:true)))
    ])"#,
        )
    });
    let ids = g.squad_of(
        HOST,
        vec![
            c,
            dial_card(|c| c.program = prog(r#"(passives:[(hook:DialDifficulty,value:-1)])"#)),
        ],
    );
    let red = Maneuver::straight(3);
    assert_eq!(
        rules::maneuver_difficulty(&g.s, ids[0], red),
        Difficulty::White
    );
    assert_eq!(
        rules::maneuver_difficulty(&g.s, ids[1], red),
        Difficulty::Blue
    );
    assert_eq!(
        rules::maneuver_difficulty(&g.s, ids[1], Maneuver::bank(Direction::Left, 2)),
        Difficulty::Purple
    );
}

#[test]
fn xwa_revealed_color_is_printed_even_when_executed_difficulty_changes() {
    let mut g = G::new();
    let c = dial_card(|c| {
        c.program = prog(
            r#"(passives:[
        (hook:Initiative,value:7),
        (hook:DialDifficulty,value:-1,cond:Initiative(This,Eq,N(7)))
    ],abilities:[
        (label:"Reveal",mode:Must,when:Event(DialRevealed,This),
          cond:All([Maneuver(color:Some(Red)),Revealed(who:This,color:Some(Red))]),
          steps:[Gain(This,Focus,N(1))]),
        (label:"Execute",mode:Must,when:Event(ManeuverExecuted,This),
          cond:All([Maneuver(color:Some(White),speed:Some((3,3))),Revealed(who:This,color:Some(Red))]),steps:[Gain(This,Evade,N(1))])
    ])"#,
        )
    });
    let id = g.squad_of(HOST, vec![c])[0];
    g.ok(
        HOST,
        Action::AddToken {
            ship: id,
            token: Token::Stress,
        },
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    let m = Maneuver::straight(3);
    g.dial(id, m);
    g.reveal(id);
    assert_eq!(g.tok(id, Token::Focus), 1);
    step_undo(
        &mut g,
        HOST,
        Action::ExecuteManeuver {
            ship: id,
            maneuver: m,
        },
    );
    assert_eq!(g.tok(id, Token::Evade), 1);
    assert_eq!(g.tok(id, Token::Stress), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_failed_purple_boost_pays_once_without_after_action_trigger() {
    use crate::action::ShipAction;
    use crate::geometry::{Bearing, MoveKind};
    let mut g = G::new();
    let mut c = card(2);
    c.force = 1;
    c.program = prog(
        r#"(abilities:[(label:"After",when:Event(ActionPerformed,This),mode:Must,steps:[Gain(This,Focus,N(1))])])"#,
    );
    let id = g.squad_of(HOST, vec![c])[0];
    let other = g.squad_of(GUEST, vec![card(2)])[0];
    g.place(id, mm(0, 0, false));
    g.place(other, mm(0, 80, true));
    let boost = Action::PerformAction {
        ship: id,
        action: ShipAction::Reposition(ActionMove::Boost {
            bearing: Bearing::Straight,
            direction: None,
            speed: 1,
        }),
        difficulty: Difficulty::Purple,
    };
    let events = step_undo(&mut g, HOST, boost.clone());
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Moved {
            kind: MoveKind::Blocked,
            ..
        }
    )));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ActionPerformed { .. }))
    );
    assert_eq!(g.cnt(id, Counter::Force), 0);
    assert_eq!(g.tok(id, Token::Focus), 0);
    assert!(matches!(
        g.err(HOST, boost),
        ActionError::Rule(rules::RuleError::ActionRepeated { .. })
    ));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_granted_red_roll_uses_color_once_and_resumes() {
    use crate::geometry::RollOffset;
    let mut g = G::new();
    let mut c = card(2);
    c.program = prog(
        r#"(abilities:[(label:"Roll",when:Setup,steps:[
        GrantAction(who:This,filter:Kinds([BarrelRoll]),color:Some(Red)),
        Gain(This,Focus,N(1))
    ])])"#,
    );
    let id = g.squad_of(HOST, vec![c])[0];
    g.ok(HOST, use_(id, 0));
    let action = crate::action::ShipAction::Reposition(ActionMove::BarrelRoll {
        direction: Direction::Left,
        length: 1,
        offset: RollOffset::Center,
    });
    let events = step_undo(
        &mut g,
        HOST,
        Action::PerformAction {
            ship: id,
            action,
            difficulty: Difficulty::White,
        },
    );
    assert!(events.iter().any(|e| matches!(
        e,
        Event::ActionPerformed {
            difficulty: Difficulty::Red,
            ..
        }
    )));
    assert_eq!(g.tok(id, Token::Stress), 1);
    assert_eq!(g.tok(id, Token::Focus), 1);
    assert!(g.s.abilities.runs.is_empty());
}

#[test]
fn abil_forbidden_card_lock_preserves_existing_lock() {
    let (mut g, [id, near, far, ..]) = table(
        prog(
            r#"(passives:[(hook:NoLockAtOne)],abilities:[
        (label:"Acquire",when:Setup,targets:[(side:Friendly,other:true)],steps:[Lock(Acquire(who:This,on:Target(0)))])
    ])"#,
        ),
        0,
    );
    g.ok(
        HOST,
        Action::AddToken {
            ship: id,
            token: Token::Lock { target: far },
        },
    );
    g.ok(HOST, use_(id, 0));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![near])));
    assert_eq!(g.tok(id, Token::Lock { target: far }), 1);
    assert_eq!(g.tok(id, Token::Lock { target: near }), 0);
}

#[test]
fn xwa_death_troopers_prohibit_spending_and_transferring_stress_in_activation() {
    let mut g = G::new();
    let mut ship = card(1);
    ship.program = prog(
        r#"(abilities:[
        (label:"Spend stress",when:Phase(Activation,During),cost:[Token(Kind(Stress),1)],
            steps:[Gain(This,Focus,N(1))]),
        (label:"Transfer red token",when:Phase(Activation,During),targets:[(side:Friendly,other:true)],
            steps:[Transfer(from:This,to:Target(0),sel:Color(Red),n:N(1))]),
    ])"#,
    );
    let mut enemy = card(2);
    enemy.program = prog(
        r#"(passives:[(hook:KeepStress,on:Enemy((range:Some((0,1)))),cond:Phase(Activation))])"#,
    );
    let ids = g.squad_of(HOST, vec![ship, card(2)]);
    let guard = g.squad_of(GUEST, vec![enemy])[0];
    let (a, b) = (ids[0], ids[1]);
    g.place(a, mm(0, 0, false));
    g.place(b, mm(100, 0, false));
    g.place(guard, mm(0, 100, true));
    g.give(a, Token::Stress, 1);
    g.give(a, Token::Strain, 1);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::CannotPay);
    assert_eq!(g.tok(a, Token::Focus), 0);
    step_undo(&mut g, HOST, use_(a, 1));
    step_undo(&mut g, HOST, inp(AbilityInput::Ships(vec![b])));
    assert_eq!((g.tok(a, Token::Stress), g.tok(b, Token::Stress)), (1, 0));
    assert_eq!((g.tok(a, Token::Strain), g.tok(b, Token::Strain)), (0, 1));
}

#[test]
fn xwa_pattern_analyzer_defers_maneuver_triggers_until_difficulty() {
    let mut g = G::new();
    let mut ship = card(1);
    ship.program = prog(
        r#"(abilities:[
        (label:"Early action",when:Window(BeforeDifficulty),limit:Unlimited,
            steps:[FinishReview(None),GrantAction(who:This,filter:Any)]),
        (label:"After the stress",when:Event(ManeuverExecuted,This),mode:Must,
            cond:Stressed(This),steps:[Gain(This,Evade,N(1))]),
        (label:"Check timing",when:Event(ManeuverExecuted,This),mode:Must,
            cond:Not(Stressed(This)),steps:[Gain(This,Calculate,N(1))])
    ])"#,
    );
    let id = g.squad_of(HOST, vec![ship])[0];
    g.place(id, mm(0, 0, false));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    let m = Maneuver::straight(1);
    g.dial(id, m);
    g.reveal(id);
    step_undo(
        &mut g,
        HOST,
        Action::ExecuteManeuverAs {
            ship: id,
            maneuver: m,
            difficulty: crate::squad::Difficulty::Red,
            keep_red: false,
        },
    );
    assert_eq!(g.tok(id, Token::Stress), 0);
    step_undo(&mut g, HOST, use_(id, 0));
    step_undo(
        &mut g,
        HOST,
        Action::PerformAction {
            ship: id,
            action: crate::action::ShipAction::Focus,
            difficulty: crate::squad::Difficulty::White,
        },
    );
    assert_eq!((g.tok(id, Token::Focus), g.tok(id, Token::Stress)), (1, 1));
    assert_eq!(
        (g.tok(id, Token::Evade), g.tok(id, Token::Calculate)),
        (1, 0)
    );
    assert!(!g.s.abilities.busy());
}
