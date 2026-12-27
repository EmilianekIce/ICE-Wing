//! Testy kroku 12a: akcje statku (`PerformAction`), namierzenie, zagłuszenie (`ResolveJam`),
//! jonizacja i manewr jonowy, sprzątanie żetonów z akcji, cofanie każdej nowej akcji.
//! Gałęzie FlyCasual `fc_*`, odstępstwa `xwa_*` (docs/rules-notes.md p. 10 i 15, RR v1.4.6).
//! Harness `G` i pomocniki z `rules_tests.rs`.

use super::*;
use crate::action::ShipAction;
use crate::geometry::{ManeuverExtra, final_pose};
use crate::state::{ActionKind, ChoiceKind};

/// Statek małej bazy w `(x, y)` mm, kurs 0 (+Y), albo 180 stopni dla gościa.
fn at(x: i32, y: i32, guest: bool) -> Pose {
    Pose::new(x * 1000, y * 1000, if guest { 180_000 } else { 0 })
}

/// Rozstawienie: statki hosta i gościa w podanych pozach (karty z tarczą `dial_card`), potem
/// `NextPhase` do planowania rundy 1. Zwraca identyfikatory w kolejności list.
fn arena(host: &[(ShipCard, Pose)], guest: &[(ShipCard, Pose)]) -> (G, Vec<ObjectId>) {
    let mut g = G::new();
    let mut ids = g.squad_of(HOST, host.iter().map(|(c, _)| c.clone()).collect());
    if !guest.is_empty() {
        ids.extend(g.squad_of(GUEST, guest.iter().map(|(c, _)| c.clone()).collect()));
    }
    for (id, (_, pose)) in ids.clone().into_iter().zip(host.iter().chain(guest)) {
        g.place(id, *pose);
    }
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
    (g, ids)
}

/// Host 1 w (0, 0); gość 2 w zasięgu 1 przed nim (y = 140: 100 mm między bazami); gość 3
/// w zasięgu 3 (y = 300); host 4 w zasięgu 2 obok (x = 200, 160 mm).
fn four() -> (G, [ObjectId; 4]) {
    let c = dial_card(|_| {});
    let (g, ids) = arena(
        &[(c.clone(), at(0, 0, false)), (c.clone(), at(200, 0, false))],
        &[(c.clone(), at(0, 140, true)), (c, at(0, 300, true))],
    );
    (g, [ids[0], ids[2], ids[3], ids[1]])
}

fn act(ship: ObjectId, action: ShipAction, difficulty: Difficulty) -> Action {
    Action::PerformAction {
        ship,
        action,
        difficulty,
    }
}

fn white(ship: ObjectId, action: ShipAction) -> Action {
    act(ship, action, Difficulty::White)
}

/// Statek dostaje żeton akcją `AddToken` gracza `by`.
fn add(g: &mut G, by: PlayerId, ship: ObjectId, token: Token) -> Vec<Event> {
    g.ok(by, Action::AddToken { ship, token })
}

#[test]
fn undo_spawn_clears_opponents_jam_and_prevents_its_return() {
    for resolved in [false, true] {
        let mut g = G::new();
        let ship = g.squad(GUEST, &[2])[0];
        add(&mut g, HOST, ship, Token::Focus);
        add(&mut g, HOST, ship, Token::Jam);
        assert_eq!(g.s.pending.len(), 1);
        if resolved {
            g.ok(
                HOST,
                Action::ResolveJam {
                    ship,
                    token: Some(Token::Focus),
                },
            );
        }
        assert!(g.undo(GUEST));
        if resolved {
            assert!(!g.undo(HOST));
        }
        assert!(g.s.pending.is_empty());
        g.ok(HOST, Action::NextPhase);
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    }
}

#[test]
fn undo_jam_resolution_cannot_overfill_pending_queue() {
    let mut g = G::new();
    let ship = g.squad(GUEST, &[2])[0];
    add(&mut g, HOST, ship, Token::Focus);
    add(&mut g, HOST, ship, Token::Jam);
    g.ok(
        HOST,
        Action::ResolveJam {
            ship,
            token: Some(Token::Focus),
        },
    );
    add(&mut g, GUEST, ship, Token::Evade);
    for _ in 0..crate::state::MAX_PENDING {
        add(&mut g, GUEST, ship, Token::Jam);
    }
    assert_eq!(
        g.err(
            GUEST,
            Action::AddToken {
                ship,
                token: Token::Jam
            }
        ),
        ActionError::TooManyChanges
    );
    assert!(!g.undo(HOST));
    assert_eq!(g.tok(ship, Token::Focus), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn failed_token_gain_does_not_spend_the_action_or_apply_stress() {
    let (mut g, [ship, ..]) = four();
    g.s.ships
        .get_mut(&ship)
        .unwrap()
        .tokens
        .insert(Token::Focus, u16::MAX);
    assert_eq!(
        g.err(HOST, act(ship, ShipAction::Focus, Difficulty::Red)),
        ActionError::TooManyTokens {
            ship,
            token: Token::Focus
        }
    );
}

/// Z planowania rundy przez wszystkie fazy do planowania następnej (tarcze s2, pasy).
fn next_round(g: &mut G, ships: &[ObjectId]) {
    assert_eq!(g.s.phase, Phase::Planning);
    for &s in ships {
        g.dial(s, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    while let Some(&s) = g.current().first() {
        g.activate(s);
    }
    g.next();
    while let Some(&s) = g.current().first() {
        g.ok(g.owner(s), Action::Pass { ship: s });
    }
    g.next();
    assert_eq!(g.s.phase, Phase::End);
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
}

#[test]
fn fc_jam_range_two_needs_bullseye() {
    // FlyCasual: RL\JamRule.cs:34-60 (JAM-1): zasięg 1 albo zasięg 2 w łuku bullseye
    // zagłuszającego (łuk i zasięg z `rules\targeting.rs`, etap 11).
    let c = dial_card(|_| {});
    let (mut g, ids) = arena(
        &[(c.clone(), at(0, 0, false))],
        &[
            (c.clone(), at(0, 200, true)), // prosto przed nosem: zasięg 2, bullseye
            (c.clone(), at(150, 180, true)), // zasięg 2 z boku, poza bullseye
            (c, at(0, 400, true)),         // zasięg 4
        ],
    );
    let (h, ahead, side, far) = (ids[0], ids[1], ids[2], ids[3]);
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Jam { target: side })),
        RuleError::ActionOutOfRange {
            ship: h,
            target: side
        }
    );
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Lock { target: far })),
        RuleError::ActionOutOfRange {
            ship: h,
            target: far
        }
    );
    g.ok(HOST, white(h, ShipAction::Jam { target: ahead }));
    assert_eq!(g.tok(ahead, Token::Jam), 1);
    // Namierzenie z boku na zasięgu 2 nie potrzebuje łuku.
    g.ok(HOST, white(h, ShipAction::Lock { target: side }));
}

#[test]
fn fc_act_once_per_round_and_reset_at_round_end() {
    // FlyCasual: RL\ActionsRule.cs:18, GS\GenericShipActions.cs:365-400 (ACT-1);
    // RL\EndPhaseCleanupRule.cs:52 (END-4).
    let (mut g, [h, _, _, h2]) = four();
    let ev = g.ok(HOST, white(h, ShipAction::Focus));
    assert!(matches!(ev[0], Event::ActionPerformed { ship, .. } if ship == h));
    assert_eq!(g.tok(h, Token::Focus), 1);
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Focus)),
        RuleError::ActionRepeated { ship: h }
    );
    // Inna akcja tego statku i ta sama akcja innego statku: wolno.
    g.ok(HOST, white(h, ShipAction::Evade));
    g.ok(HOST, white(h2, ShipAction::Focus));
    // Obie strony wzmocnienia to ta sama akcja.
    g.ok(HOST, white(h, ShipAction::Reinforce { aft: false }));
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Reinforce { aft: true })),
        RuleError::ActionRepeated { ship: h }
    );
    assert_eq!(
        g.s.ship(h)
            .unwrap()
            .actions
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [ActionKind::Focus, ActionKind::Evade, ActionKind::Reinforce]
    );
    // Akcję wykonuje tylko właściciel statku.
    assert_eq!(
        g.err(GUEST, white(h, ShipAction::Calculate)),
        ActionError::NotOwner(h)
    );
    let ids = g.s.ships.keys().copied().collect::<Vec<_>>();
    next_round(&mut g, &ids);
    assert!(g.s.ship(h).unwrap().actions.is_empty());
    g.ok(HOST, white(h, ShipAction::Focus));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_act_stress_blocks_actions() {
    // FlyCasual: RL\StressRule.cs:66-72 (STR-5); RR STRESS: "cannot ... perform actions".
    let (mut g, [h, x, ..]) = four();
    g.give(h, Token::Stress, 1);
    for a in [ShipAction::Focus, ShipAction::Lock { target: x }] {
        assert_eq!(g.rule(HOST, white(h, a)), RuleError::Stressed { ship: h });
    }
    assert!(g.s.ship(h).unwrap().actions.is_empty());
}

#[test]
fn fc_act_red_action_gives_stress() {
    // FlyCasual: RL\ActionsRule.cs:23-42, 56-59 (ACT-3); RR ACTIONS: stres to koszt próby.
    let (mut g, [h, x, ..]) = four();
    let ev = g.ok(
        HOST,
        act(h, ShipAction::Lock { target: x }, Difficulty::Red),
    );
    assert_eq!(g.tok(h, Token::Stress), 1);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    // Kolejność: akcja, koszt (stres), skutek (namierzenie).
    let i_stress = ev
        .iter()
        .position(|e| {
            matches!(
                e,
                Event::TokenAdded {
                    token: Token::Stress,
                    ..
                }
            )
        })
        .unwrap();
    let i_lock = ev
        .iter()
        .position(|e| {
            matches!(
                e,
                Event::TokenAdded {
                    token: Token::Lock { .. },
                    ..
                }
            )
        })
        .unwrap();
    assert!(i_stress < i_lock);
    // Ze stresem kolejna akcja jest zablokowana (także biała).
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Focus)),
        RuleError::Stressed { ship: h }
    );
}

#[test]
fn xwa_purple_action_costs_force_on_attempt() {
    // FlyCasual: RL\ActionsRule.cs:20 (ACT-2), :44-53, 61-64 (ACT-4); XWA (ACT-8, RR ACTIONS
    // FAQ): Moc płacona przy próbie.
    let c = dial_card(|c| c.force = 1);
    let (mut g, ids) = arena(&[(c, at(0, 0, false))], &[]);
    let h = ids[0];
    g.set(h, Counter::Force, 0);
    let purple = act(h, ShipAction::Evade, Difficulty::Purple);
    assert_eq!(g.rule(HOST, purple.clone()), RuleError::NoForce { ship: h });
    g.set(h, Counter::Force, 1);
    g.ok(HOST, purple);
    assert_eq!(g.cnt(h, Counter::Force), 0);
    assert_eq!(g.tok(h, Token::Evade), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(h, Counter::Force), 1);
    assert_eq!(g.tok(h, Token::Evade), 0);
}

#[test]
fn fc_lock_pairs_with_target_and_replaces_previous() {
    // FlyCasual: RL\TargetLocksRule.cs:36-47 (TL-1: zasięg 0-3), Actions\Actions.cs:135-220
    // (TL-2: jedno namierzenie), TargetLockAction.cs:225-230 (TL-3: u nas odrzucenie).
    let c = dial_card(|_| {});
    let (mut g, ids) = arena(
        &[
            (c.clone(), at(0, 0, false)),
            (c.clone(), at(0, -100, false)),
        ],
        &[(c.clone(), at(0, 140, true)), (c, at(0, 400, true))],
    );
    let (h, own, x, far) = (ids[0], ids[1], ids[2], ids[3]);
    // Poza zasięgiem 3 (360 mm): odrzucone i akcja nie jest zużyta.
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Lock { target: far })),
        RuleError::ActionOutOfRange {
            ship: h,
            target: far
        }
    );
    assert!(g.s.ship(h).unwrap().actions.is_empty());
    assert_eq!(
        g.err(HOST, white(h, ShipAction::Lock { target: h })),
        ActionError::InvalidLockTarget(h)
    );
    // Namierzenie to para: żeton na statku namierzającym wskazuje cel.
    g.ok(HOST, white(h, ShipAction::Lock { target: x }));
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    assert_eq!(g.tok(x, Token::Lock { target: h }), 0);
    // Następna runda: nowe namierzenie (także na własny statek) zdejmuje poprzednie.
    let all = ids.clone();
    next_round(&mut g, &all);
    assert_eq!(
        g.tok(h, Token::Lock { target: x }),
        1,
        "namierzenie nie znika"
    );
    g.ok(HOST, white(h, ShipAction::Lock { target: own }));
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    assert_eq!(g.tok(h, Token::Lock { target: own }), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    assert_eq!(g.tok(h, Token::Lock { target: own }), 0);
}

#[test]
fn fc_jam_range_and_choice_of_jammer() {
    // FlyCasual: RL\JamRule.cs:34-60 (JAM-1), :79-87, 97-117 (JAM-2: wybiera zagłuszający),
    // SecondEdition.cs:259-262 (JAM-4: promień nie jest zagłuszalny).
    let (mut g, [h, x, far, h2]) = four();
    assert_eq!(
        g.err(HOST, white(h, ShipAction::Jam { target: h2 })),
        ActionError::InvalidActionTarget(h2),
        "własny statek"
    );
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Jam { target: far })),
        RuleError::ActionOutOfRange {
            ship: h,
            target: far
        }
    );
    add(&mut g, GUEST, x, Token::Focus);
    add(&mut g, GUEST, x, Token::Tractor);
    let ev = g.ok(HOST, white(h, ShipAction::Jam { target: x }));
    assert!(ev.contains(&Event::Jammed { ship: x, by: HOST }));
    assert_eq!(g.tok(x, Token::Jam), 1);
    assert_eq!(
        g.s.pending,
        [Pending {
            owner: HOST,
            ship: x,
            kind: PendingKind::Choice {
                choice: ChoiceKind::Jam
            }
        }]
    );
    // Zobowiązanie wstrzymuje przejście fazy; wybiera zagłuszający, nie właściciel celu.
    assert_eq!(
        g.rule(GUEST, Action::NextPhase),
        RuleError::Pending { ship: x }
    );
    let pick = |token| Action::ResolveJam { ship: x, token };
    assert_eq!(
        g.err(GUEST, pick(Some(Token::Focus))),
        ActionError::NoJamChoice { ship: x }
    );
    assert_eq!(
        g.err(HOST, pick(Some(Token::Tractor))),
        ActionError::InvalidJamChoice { ship: x },
        "promień nie jest zagłuszalny"
    );
    assert_eq!(
        g.err(HOST, pick(None)),
        ActionError::InvalidJamChoice { ship: x },
        "jest co zdjąć"
    );
    g.ok(HOST, pick(Some(Token::Focus)));
    assert_eq!(g.tok(x, Token::Focus), 0);
    assert_eq!(g.tok(x, Token::Jam), 0);
    assert_eq!(g.tok(x, Token::Tractor), 1);
    assert!(g.s.pending.is_empty());
    // Cofnięcie wyboru: żetony i zobowiązanie wracają.
    assert!(g.undo(HOST));
    assert_eq!((g.tok(x, Token::Focus), g.tok(x, Token::Jam)), (1, 1));
    assert_eq!(g.s.pending.len(), 1);
    // Namierzenie celu też jest zagłuszalne.
    g.ok(HOST, pick(Some(Token::Focus)));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_jam_without_tokens_stays_and_xwa_gained_token_is_lost() {
    // JAM-5 (Tokens\JamToken.cs:14): bez zielonych żetonów i namierzeń zagłuszenie zostaje.
    // XWA (RR JAM, JAM-3): zagłuszony statek, który zdobywa zielony żeton albo namierzenie,
    // od razu je traci i zdejmuje 1 zagłuszenie (FlyCasual :88-94 otwiera wybór).
    let (mut g, [h, x, ..]) = four();
    let ev = g.ok(HOST, white(h, ShipAction::Jam { target: x }));
    assert!(!ev.iter().any(|e| matches!(e, Event::Jammed { .. })));
    assert!(g.s.pending.is_empty());
    assert_eq!(g.tok(x, Token::Jam), 1);
    g.ok(GUEST, white(x, ShipAction::Lock { target: h }));
    assert_eq!(g.tok(x, Token::Lock { target: h }), 0);
    assert_eq!(g.tok(x, Token::Jam), 0);
    assert!(g.s.ship(x).unwrap().actions.contains(&ActionKind::Lock));
    // Bez zagłuszenia kolejny żeton zostaje.
    g.ok(GUEST, white(x, ShipAction::Focus));
    assert_eq!(g.tok(x, Token::Focus), 1);
    // Zagłuszenie spoza akcji (`AddToken`) też daje wybór temu, kto dał żeton.
    add(&mut g, HOST, x, Token::Jam);
    assert_eq!(g.s.pending[0].owner, HOST);
    // Statek stracił żeton, zanim zagłuszający wybrał: `None` zamyka zobowiązanie.
    g.ok(
        GUEST,
        Action::RemoveToken {
            ship: x,
            token: Token::Focus,
        },
    );
    g.ok(
        HOST,
        Action::ResolveJam {
            ship: x,
            token: None,
        },
    );
    assert!(g.s.pending.is_empty());
    assert_eq!(g.tok(x, Token::Jam), 1);
}

#[test]
fn fc_ion_threshold_by_base_size() {
    // FlyCasual: RL\IonizationRule.cs:83-87, SecondEdition.cs:69-81 (ION-1).
    assert_eq!(rules::ion_threshold(BaseSize::Small), 1);
    assert_eq!(rules::ion_threshold(BaseSize::Medium), 2);
    assert_eq!(rules::ion_threshold(BaseSize::Large), 3);
    let medium = dial_card(|c| c.size = BaseSize::Medium);
    let (mut g, ids) = arena(&[(medium, at(0, 0, false))], &[]);
    let m = ids[0];
    g.give(m, Token::Ion, 1);
    assert!(!rules::ionized(g.s.ship(m).unwrap()));
    g.give(m, Token::Ion, 1);
    assert!(rules::ionized(g.s.ship(m).unwrap()));
}

#[test]
fn xwa_ion_breaks_locks_and_allows_only_focus() {
    // RR ION: zjonizowany nie zdobywa ani nie utrzymuje namierzeń, zjonizowanie zrywa jego
    // namierzenia; wykonuje tylko skupienie (ION-5, SecondEdition.cs:199-228).
    let (mut g, [h, x, ..]) = four();
    g.ok(HOST, white(h, ShipAction::Lock { target: x }));
    add(&mut g, GUEST, h, Token::Ion);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    // Namierzenie dane z zewnątrz (zdolność) też od razu znika.
    add(&mut g, HOST, h, Token::Lock { target: x });
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Evade)),
        RuleError::Ionized { ship: h }
    );
    g.ok(HOST, white(h, ShipAction::Focus));
    // Undo `AddToken` jonu przywraca namierzenie.
    assert!(g.undo(HOST)); // skupienie
    assert!(g.undo(HOST)); // namierzenie z zewnątrz (skasowane w tym samym wpisie)
    assert!(g.undo(GUEST)); // jon
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    assert_eq!(g.tok(h, Token::Ion), 0);
}

#[test]
fn xwa_ionized_ship_still_needs_dial() {
    // XWA (RR ION: "The ionized ship reveals its dial as normal"; docs/rules-notes.md p. 15,
    // ION-2 "zmienić"): bez wyjątku dla zjonizowanych w warunku tarcz (FlyCasual PH-4/ION-2
    // nie daje im tarczy).
    let (mut g, [h, x, far, h2]) = four();
    g.give(x, Token::Ion, 1);
    for id in [h, far, h2] {
        g.dial(id, Maneuver::straight(2));
    }
    assert_eq!(
        rules::can_advance(&g.s),
        Err(RuleError::DialsMissing { count: 1 })
    );
    g.dial(x, Maneuver::straight(2));
    g.first_player(HOST);
    g.next();
}

#[test]
fn fc_ion_maneuver_shape() {
    // RR ION: prędkość 1, prosto albo łuk w kierunku z tarczy; stop jako prosto 1.
    use Direction::*;
    assert_eq!(
        rules::ion_maneuver(Maneuver::straight(0)),
        Maneuver::straight(1)
    );
    assert_eq!(
        rules::ion_maneuver(Maneuver::straight(4).with_extra(ManeuverExtra::Koiogran)),
        Maneuver::straight(1)
    );
    assert_eq!(
        rules::ion_maneuver(Maneuver::turn(Right, 3)),
        Maneuver::bank(Right, 1)
    );
    assert_eq!(
        rules::ion_maneuver(Maneuver::bank(Left, 2).with_extra(ManeuverExtra::Segnor)),
        Maneuver::bank(Left, 1)
    );
}

#[test]
fn xwa_ion_maneuver_from_dial_then_ions_removed() {
    // ION-3 (XWA: kierunek z odsłoniętej tarczy, niebieski), ION-4 (IonizationRule.cs:53-81:
    // jony znikają po manewrze), ION-5 (do końca aktywacji tylko skupienie).
    let (mut g, [h, x, far, h2]) = four();
    for id in [h, x, far, h2] {
        g.dial(id, Maneuver::straight(2));
    }
    // Statek 1 wybiera fioletowy łuk w lewo 2 (bez Mocy byłby biały prosty 2).
    g.dial(h, PURPLE);
    g.first_player(HOST);
    g.next();
    g.next();
    g.give(h, Token::Ion, 2);
    g.give(h, Token::Stress, 1);
    let start = g.s.ship(h).unwrap().pose;
    g.reveal(h);
    let before = g.s.clone();
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: h,
            maneuver: PURPLE,
        },
    );
    let run = ev.iter().find_map(|e| match e {
        Event::Moved { maneuver, .. } => *maneuver,
        _ => None,
    });
    assert_eq!(
        run,
        Some(rules::ManeuverRun {
            maneuver: Maneuver::bank(Direction::Left, 1),
            difficulty: Difficulty::Blue,
            replaced: Some(rules::Replaced::Ion),
        })
    );
    let want = final_pose(start, Maneuver::bank(Direction::Left, 1), BaseSize::Small).unwrap();
    let ship = g.s.ship(h).unwrap();
    assert_eq!(ship.pose, want);
    assert_eq!(ship.token_count(Token::Ion), 0, "ION-4");
    assert_eq!(
        ship.token_count(Token::Stress),
        0,
        "niebieski zdejmuje stres"
    );
    assert!(ship.ion_maneuver && ship.activated && g.s.dials[&h].executed);
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Evade)),
        RuleError::Ionized { ship: h }
    );
    g.ok(HOST, white(h, ShipAction::Focus));
    // Undo: skupienie, potem manewr razem z jonami i znacznikiem.
    assert!(g.undo(HOST));
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    g.activate(h);
    g.activate(h2);
    // Statek niezjonizowany wykonuje swój manewr normalnie.
    g.activate(x);
    assert!(!g.s.ship(x).unwrap().ion_maneuver);
    // Znacznik schodzi z końcem rundy.
    g.activate(far);
    g.next();
    for s in [h, h2, x, far] {
        g.ok(g.owner(s), Action::Pass { ship: s });
    }
    g.next();
    g.next();
    assert!(!g.s.ship(h).unwrap().ion_maneuver);
    assert!(g.undo(HOST));
    assert!(g.s.ship(h).unwrap().ion_maneuver, "cofnięcie końca rundy");
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_cleanup_keeps_square_tokens_from_actions() {
    // END-5, TOK-3 z akcjami: skupienie, unik, kalkulacja, wzmocnienie i rozbrojenie z
    // przeładowania znikają; namierzenie, peleryna i stres z czerwonej akcji zostają.
    let mut torpedo = upgrade("torp", 2, 0, false);
    torpedo.slot = "Torpedo".into();
    let c = dial_card(|c| c.upgrades = vec![torpedo]);
    let (mut g, ids) = arena(&[(c.clone(), at(0, 0, false))], &[(c, at(0, 140, true))]);
    let (h, x) = (ids[0], ids[1]);
    for a in [
        ShipAction::Evade,
        ShipAction::Calculate,
        ShipAction::Reinforce { aft: true },
        ShipAction::Cloak,
        ShipAction::Lock { target: x },
    ] {
        g.ok(HOST, white(h, a));
    }
    assert_eq!(
        g.err(HOST, white(h, ShipAction::Reload { card: 0 })),
        ActionError::CannotReload { ship: h, card: 0 },
        "pełne ładunki"
    );
    g.set(h, Counter::UpgradeCharges(0), 1);
    g.ok(HOST, white(h, ShipAction::Reload { card: 0 }));
    assert_eq!(g.cnt(h, Counter::UpgradeCharges(0)), 2);
    assert_eq!(g.tok(h, Token::Disarm), 1);
    assert!(rules::disarmed(g.s.ship(h).unwrap()));
    g.ok(HOST, act(h, ShipAction::Focus, Difficulty::Red));
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Cloak)),
        RuleError::Stressed { ship: h }
    );
    next_round(&mut g, &[h, x]);
    let ship = g.s.ship(h).unwrap();
    for t in [
        Token::Focus,
        Token::Evade,
        Token::Calculate,
        Token::ReinforceAft,
        Token::Disarm,
    ] {
        assert_eq!(ship.token_count(t), 0, "{t:?}");
    }
    // Stres zszedł niebieskim? Nie: prosta 2 jest biała, więc zostaje.
    for t in [Token::Cloak, Token::Lock { target: x }, Token::Stress] {
        assert_eq!(ship.token_count(t), 1, "{t:?}");
    }
    assert!(ship.actions.is_empty());
}

#[test]
fn xwa_cloaked_ship_cannot_cloak_and_coordinate_range() {
    // RR CLOAK: peleryna raz; RR COORDINATE: inny własny statek w zasięgu 1-2.
    let (mut g, [h, x, _, h2]) = four();
    g.give(h, Token::Cloak, 1);
    assert_eq!(
        g.rule(HOST, white(h, ShipAction::Cloak)),
        RuleError::Cloaked { ship: h }
    );
    assert_eq!(
        g.err(HOST, white(h, ShipAction::Coordinate { target: x })),
        ActionError::InvalidActionTarget(x)
    );
    assert_eq!(
        g.err(HOST, white(h, ShipAction::Coordinate { target: h })),
        ActionError::InvalidActionTarget(h)
    );
    let ev = g.ok(HOST, white(h, ShipAction::Coordinate { target: h2 }));
    assert_eq!(ev.len(), 1, "koordynacja nie zmienia żetonów");
}

#[test]
fn undo_reverts_every_new_action() {
    // Każda nowa akcja kroku 12a cofa się jednym `Undo` do stanu sprzed niej.
    let mut torpedo = upgrade("torp", 2, 0, false);
    torpedo.slot = "Missile".into();
    let c = dial_card(|c| {
        c.force = 2;
        c.upgrades = vec![torpedo];
    });
    let (mut g, ids) = arena(
        &[(c.clone(), at(0, 0, false)), (c.clone(), at(200, 0, false))],
        &[(c, at(0, 140, true))],
    );
    let (h, h2, x) = (ids[0], ids[1], ids[2]);
    g.set(h, Counter::UpgradeCharges(0), 0);
    add(&mut g, GUEST, x, Token::Evade);
    let actions = [
        act(h, ShipAction::Focus, Difficulty::Red),
        act(h, ShipAction::Evade, Difficulty::Purple),
        white(h, ShipAction::Calculate),
        white(h, ShipAction::Lock { target: x }),
        white(h, ShipAction::Jam { target: x }),
        white(h, ShipAction::Reinforce { aft: false }),
        white(h, ShipAction::Cloak),
        white(h, ShipAction::Reload { card: 0 }),
        white(h, ShipAction::Coordinate { target: h2 }),
    ];
    for a in actions {
        let before = g.s.clone();
        g.ok(HOST, a.clone());
        assert_ne!(norm(&g.s), norm(&before), "{a:?}");
        assert!(g.undo(HOST), "{a:?}");
        assert_eq!(norm(&g.s), norm(&before), "{a:?}");
    }
    // Zagłuszenie z wyborem: `AddToken` dodaje zobowiązanie, `ResolveJam` je rozwiązuje.
    let before = g.s.clone();
    add(&mut g, HOST, x, Token::Jam);
    assert_eq!(g.s.pending.len(), 1);
    let mid = g.s.clone();
    g.ok(
        HOST,
        Action::ResolveJam {
            ship: x,
            token: Some(Token::Evade),
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&mid));
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn rules_12a_save_round_trip() {
    // Format zapisu 10: akcje rundy, znacznik manewru jonowego i zobowiązanie wyboru w stanie.
    let (mut g, [h, x, ..]) = four();
    g.ok(HOST, white(h, ShipAction::Focus));
    add(&mut g, GUEST, x, Token::Focus);
    g.ok(HOST, white(h, ShipAction::Jam { target: x }));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(back.format, crate::save::SAVE_FORMAT);
    let restored = back.restore().unwrap();
    assert_eq!(restored, g.s);
    restored.validate().unwrap();
    let mid = SaveFile::new(g.s.clone(), Vec::new());
    assert_eq!(
        SaveFile::from_bytes(&mid.to_bytes())
            .unwrap()
            .restore()
            .unwrap(),
        g.s
    );
}

#[test]
fn user_coordinate_and_front_arc_measure_from_base_edges() {
    // Środki są w R3. Od małej płytki odejmujemy 20 mm, od dużej
    // 40 mm albo 40√2 mm, jeśli najbliższy jest narożnik.
    for (heading, y, gap, band) in [
        (0, 260_000, 200_000, 2),
        (0, 260_001, 200_001, 3),
        (45_000, 276_568, 199_999, 2),
        (45_000, 276_570, 200_001, 3),
    ] {
        let from = at(0, 0, false);
        let to = Pose::new(0, y, heading);
        let small = (from, BaseSize::Small);
        let large = (to, BaseSize::Large);
        let shot = rules::measure(small, large, &[rules::Sector::Front], &[]);
        assert_eq!(shot.base_distance_um, gap);
        assert_eq!(shot.base_range, Some(band));
        assert_eq!(shot.range, Some(band));
        assert_eq!(rules::measure(large, small, &[], &[]).base_distance_um, gap);

        let mut big = card(2);
        big.size = BaseSize::Large;
        let (mut g, ids) = arena(&[(card(2), from), (big, to)], &[]);
        let (ship, target) = (ids[0], ids[1]);
        let coordinate = white(ship, ShipAction::Coordinate { target });
        if band == 2 {
            g.ok(HOST, coordinate);
        } else {
            assert_eq!(
                g.rule(HOST, coordinate),
                RuleError::ActionOutOfRange { ship, target }
            );
        }
    }
}
