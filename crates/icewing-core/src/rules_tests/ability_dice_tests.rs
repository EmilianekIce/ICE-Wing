//! Testy kroku P.13.3 (kości i atak w zdolnościach kart, dawne 12b.9; PLAN.md P-D14, nazwy
//! `abil_dice_*`): zmiana, dodanie, przerzut z limitem, anulowanie, wydanie wyniku, flaga
//! `NoDefenseMods`, dodatkowa kość przed rzutem, atak dodatkowy (z odmową drugiego w rundzie),
//! obowiązki okien i zdarzeń ataku, fakty ataku w warunkach; każde z `Undo` i uczciwością
//! (przerzut z karty po ujawnieniu bez `Undo`). Harness `G` i pomocniki z `rules_tests.rs`.

use super::*;
use crate::ability::CardProgram;
use crate::action::{AbilityDeny, AbilityInput};
use crate::rules::ModDenied;
use crate::rules::ability::Wait;
use crate::state::{Attack, ModSource, RollId};

use DieFace::{Blank, Crit, Focus, Hit};

fn prog(ron: &str) -> CardProgram {
    let p: CardProgram = ron::from_str(ron).unwrap_or_else(|e| panic!("{e}: {ron}"));
    p.check().unwrap();
    p
}

fn pose(x: i32, y: i32, guest: bool) -> Pose {
    Pose::new(x * 1000, y * 1000, if guest { 180_000 } else { 0 })
}

/// Host A (inicjatywa 5, atak 3, program `ha`) w (0, 0) przodem do +Y; gość D (inicjatywa 4,
/// zwrotność 2, kadłub 5, program `gd`) w (0, 200): zasięg 2; gość E w (60, 200) (też w łuku,
/// zasięg 2). Faza walki rundy 1. Zwraca `(g, a, d, e)`.
fn fight(ha: CardProgram, gd: CardProgram) -> (G, ObjectId, ObjectId, ObjectId) {
    fight_at(ha, gd, 200)
}

fn fight_at(ha: CardProgram, gd: CardProgram, distance: i32) -> (G, ObjectId, ObjectId, ObjectId) {
    fight_with_agility(ha, gd, distance, 2)
}

fn fight_with_agility(
    ha: CardProgram,
    gd: CardProgram,
    distance: i32,
    agility: u8,
) -> (G, ObjectId, ObjectId, ObjectId) {
    let mut g = G::new();
    let mut a = card(5);
    a.program = ha;
    a.charges = 2;
    a.hull = 5;
    let mut d = card(4);
    d.program = gd;
    d.agility = agility;
    d.hull = 5;
    let mut e = card(4);
    e.hull = 5;
    let h = g.squad_of(HOST, vec![a]);
    let gs = g.squad_of(GUEST, vec![d, e]);
    g.place(h[0], pose(0, 0, false));
    g.place(gs[0], pose(0, distance, true));
    g.place(gs[1], pose(60, 200, true));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    (g, h[0], gs[0], gs[1])
}

fn engage(ship: ObjectId, target: ObjectId) -> Action {
    Action::Engage {
        ship,
        target,
        weapon: Weapon::default(),
    }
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

fn cannot(g: &mut G, actor: PlayerId, a: Action) -> ModDenied {
    match g.rule(actor, a.clone()) {
        RuleError::CannotModify { reason } => reason,
        e => panic!("{a:?}: oczekiwano CannotModify, jest {e:?}"),
    }
}

fn card_src(ability: u8) -> ModSource {
    ModSource::Card {
        card: CardSlot::Pilot,
        ability,
    }
}

fn commit(spec: RollSpec) -> Action {
    Action::RollCommit {
        spec,
        commit: [1; 32],
    }
}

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

impl G {
    fn fight_now(&self) -> Attack {
        self.s.attack.clone().expect("atak w toku")
    }

    fn dice_of(&self, roll: RollId) -> Vec<DieFace> {
        match &self.s.roll_results[&roll].outcome {
            RollOutcome::Dice { faces, .. } => faces.clone(),
            o => panic!("{o:?}"),
        }
    }

    /// Ścianki rzutu ustawione ręcznie (`SetDieFace` hosta), kość po kości.
    fn set_dice(&mut self, roll: RollId, faces: &[DieFace]) {
        for (die, face) in faces.iter().enumerate() {
            let (die, face) = (die as u8, *face);
            self.ok(HOST, Action::SetDieFace { roll, die, face });
        }
    }

    /// Rzut kości ataku (liczba z rdzenia) ze ściankami `faces`; okno obrońcy.
    fn roll_attack(&mut self, faces: &[DieFace]) -> RollId {
        let count = rules::attack_dice(&self.s);
        self.fair_roll(HOST, RollSpec::Attack { count });
        let roll = self.fight_now().attack_roll.expect("rzut ataku");
        self.set_dice(roll, faces);
        roll
    }

    /// Z okna atakującego (kości ataku): rzut obrony ze ściankami `faces`; okno atakującego
    /// przy kościach obrony.
    fn roll_defense(&mut self, faces: &[DieFace]) -> RollId {
        self.ok(HOST, Action::EndDiceStep);
        let count = rules::defense_dice(&self.s);
        self.fair_roll(GUEST, RollSpec::Defense { count });
        let roll = self.fight_now().defense_roll.expect("rzut obrony");
        self.set_dice(roll, faces);
        roll
    }

    /// Okno obrońcy przy kościach obrony: "Apply damage" z wynikiem porównania.
    fn apply_damage(&mut self) -> Vec<Event> {
        self.neutralize();
        let a = self.fight_now();
        let r = rules::outcome(&self.s).unwrap();
        self.fair_roll(
            GUEST,
            RollSpec::Damage {
                ship: a.defender,
                hits: r.hits,
                crits: r.crits,
            },
        )
    }
}

#[test]
fn abil_dice_distinguishes_rolled_dice_from_current_faces_and_hull() {
    let p = prog(
        r#"(abilities: [
        (label:"Add", when:Window(ModifyAttackDice),
         cond:All([NumCmp(AttackDice, Eq, N(3)), NumCmp(DiceCount, Eq, N(3)),
                   NumCmp(DieCount(Blank), Eq, N(2)), NumCmp(DamageCards(Defender), Eq, N(0)),
                   NumCmp(HullRemaining(Defender), Eq, N(5))]), steps:[DiceAdd(Hit)]),
        (label:"Check", when:Window(ModifyAttackDice),
         cond:All([NumCmp(AttackDice, Eq, N(3)), NumCmp(DiceCount, Eq, N(4)),
                   NumCmp(DieCount(Hit), Eq, N(2))]), steps:[Gain(This, Focus, N(1))]),
        (label:"Defense", when:Window(ModifyDefenseDice),
         cond:All([NumCmp(AttackDice, Eq, N(3)), NumCmp(DefenseDice, Eq, N(2)),
                   NumCmp(DieCount(Blank), Eq, N(1))]), steps:[Gain(This, Evade, N(1))]),
    ])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Blank, Hit, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::Condition);
    step_undo(&mut g, HOST, use_(a, 0));
    g.ok(HOST, use_(a, 1));
    g.roll_defense(&[Blank, Focus]);
    step_undo(&mut g, HOST, use_(a, 2));
    assert_eq!(g.s.ship(a).unwrap().token_count(Token::Evade), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_change_in_own_window_with_undo() {
    // Zdolność `May` w oknie kości klika się w swoim oknie modyfikacji (okna wg 12b-1).
    let p = prog(
        r#"(abilities: [(label: "Focus to hit", when: Window(ModifyAttackDice),
            cond: Is(Attacker, This), steps: [DiceChange(from: Focus, to: Hit, count: N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(HOST, engage(a, d));
    // Przed rzutem i w oknie obrońcy: nie teraz.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    let roll = g.roll_attack(&[Focus, Focus, Blank]);
    assert_eq!(g.fight_now().step, AttackStep::DefenderModifiesAttack);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(GUEST, Action::EndDiceStep);
    let mods = g.fight_now().mods;
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.dice_of(roll), [Focus, Focus, Blank]);
    assert_eq!(g.fight_now().mods, mods);
    g.s.validate().unwrap();
    assert_eq!(
        deny(&mut g, GUEST, inp(AbilityInput::Dice(vec![0]))),
        AbilityDeny::NotYourInput
    );
    for dice in [vec![], vec![0, 1], vec![2], vec![3]] {
        assert_eq!(
            deny(&mut g, HOST, inp(AbilityInput::Dice(dice))),
            AbilityDeny::BadInput
        );
    }
    let ev = step_undo(&mut g, HOST, inp(AbilityInput::Dice(vec![1])));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::DiceModified {
            source: ModSource::Card { .. },
            ..
        }
    )));
    assert_eq!(g.dice_of(roll), [Focus, Hit, Blank]);
    let f = g.fight_now();
    assert_eq!((f.mods, f.modified), (mods + 1, [1, 0]));
    // Raz na atak (limit `PerMoment` w oknie ataku).
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_add_cancel_and_spend_result() {
    // Dodanie kości (atakujący), anulowanie wyniku przeciwnika w oknie obrońcy, wydanie wyniku
    // jako koszt (usunięcie kości); każde z `Undo`.
    let ha = prog(
        r#"(abilities: [
            (label: "Add crit", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
             steps: [DiceAdd(Crit)]),
            (label: "Spend focus", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
             cost: [DieResult(Focus, 1)], steps: [Gain(This, Calculate, N(1))]),
        ])"#,
    );
    let gd = prog(
        r#"(abilities: [(label: "Cancel hit", when: Window(ModifyAttackDice),
            cond: Is(Defender, This), steps: [DiceCancel(face: Hit, count: N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(ha, gd);
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Hit, Focus, Hit]);
    // Anulowanie nie jest modyfikacją: licznik strony obrońcy bez zmian.
    step_undo(&mut g, GUEST, use_(d, 0));
    step_undo(&mut g, GUEST, inp(AbilityInput::Dice(vec![2])));
    assert_eq!(g.dice_of(roll), [Hit, Focus]);
    assert_eq!(g.fight_now().modified, [0, 0]);
    g.ok(GUEST, Action::EndDiceStep);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.dice_of(roll), [Hit, Focus, Crit]);
    step_undo(&mut g, HOST, use_(a, 1));
    assert_eq!(g.dice_of(roll), [Hit, Crit]);
    assert_eq!(g.tok(a, Token::Calculate), 1);
    assert_eq!(g.fight_now().modified, [2, 0]);
    // Brak wyniku do wydania: koszt nie do pokrycia (limit nie zużyty).
    g.undo(HOST);
    g.set_dice(roll, &[Hit, Hit, Crit]);
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::CannotPay);
}

#[test]
fn abil_dice_spend_two_selected_results_and_preserve_reroll_mask() {
    let ha = prog(
        r#"(abilities: [
        (label: "Spend two", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
         cost: [DieResult(Hit, 2)], steps: [Gain(This, Calculate, N(1))]),
    ])"#,
    );
    let (mut g, a, d, _) = fight(ha, CardProgram::default());
    g.give(a, Token::Lock { target: d }, 1);
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Hit, Hit, Hit]);
    g.ok(GUEST, Action::EndDiceStep);
    g.fair_roll(
        HOST,
        RollSpec::ModReroll {
            source: ModSource::Token(Token::Lock { target: d }),
            dice: vec![1],
        },
    );
    g.set_dice(roll, &[Hit, Hit, Hit]);
    assert_eq!(g.fight_now().rerolled, [0b010, 0]);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Calculate), 0);
    assert_eq!(
        deny(&mut g, HOST, inp(AbilityInput::Dice(vec![0, 0]))),
        AbilityDeny::BadInput
    );
    step_undo(&mut g, HOST, inp(AbilityInput::Dice(vec![2, 0])));
    assert_eq!(g.dice_of(roll), [Hit]);
    assert_eq!(g.fight_now().rerolled, [0b001, 0]);
    assert_eq!(g.tok(a, Token::Calculate), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_reroll_with_limit_is_sealed_after_reveal() {
    // Przerzut z karty: wyłącznie rzut `ModReroll` ze źródłem karty, najwyżej `max` kości o
    // wynikach z karty, każda kość raz; po ujawnieniu nie ma `Undo` (nowego rzutu po poznaniu
    // wyniku), a kość nie da się przerzucić drugi raz (namierzenie).
    let p = prog(
        r#"(abilities: [(label: "Reroll blank", when: Window(ModifyAttackDice),
            cond: Is(Attacker, This), steps: [DiceReroll(max: N(1), faces: [Blank])])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.give(a, Token::Lock { target: d }, 1);
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Hit, Focus, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    // Przerzut z karty bez przebiegu: nie teraz.
    let spec = |dice: Vec<u8>| RollSpec::ModReroll {
        source: card_src(0),
        dice,
    };
    assert_eq!(
        cannot(&mut g, HOST, commit(spec(vec![2]))),
        ModDenied::WrongStep
    );
    // Źródło karty nie działa przez `ModifyDice` (zmiany kości z karty robi silnik).
    assert_eq!(
        cannot(
            &mut g,
            HOST,
            Action::ModifyDice {
                source: card_src(0),
                dice: vec![]
            }
        ),
        ModDenied::NotAModifier
    );
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.s.abilities.waiting(), Some((a, HOST)));
    assert_eq!(
        cannot(&mut g, HOST, commit(spec(vec![1, 2]))),
        ModDenied::BadDice
    );
    assert_eq!(
        cannot(&mut g, HOST, commit(spec(vec![1]))),
        ModDenied::NoMatchingDie
    );
    assert_eq!(
        cannot(&mut g, GUEST, commit(spec(vec![2]))),
        ModDenied::WrongStep
    );
    // Wcześniej `EndDiceStep` czeka na przebieg (blokada kroku ataku).
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::Pending { ship: a }
    );
    let ev = g.fair_roll(HOST, spec(vec![2]));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::DiceRerolled { of, .. } if *of == roll))
    );
    assert!(!g.s.abilities.busy());
    assert_eq!(g.fight_now().rerolled[0], 0b100);
    assert_eq!(g.fight_now().modified[0], 1);
    let after = norm(&g.s);
    // Uczciwość: wpis rzutu zamknięty, cofnięcie kliku nieaktualne; stan bez zmian.
    assert!(!g.undo(HOST));
    assert!(!g.undo(HOST));
    assert_eq!(norm(&g.s), after);
    // Ta sama kość drugi raz: odmowa (każda kość raz), także namierzeniem.
    let lock = ModSource::Token(Token::Lock { target: d });
    assert_eq!(
        cannot(
            &mut g,
            HOST,
            commit(RollSpec::ModReroll {
                source: lock,
                dice: vec![2]
            })
        ),
        ModDenied::AlreadyRerolled
    );
}

#[test]
fn abil_dice_reroll_declined_and_undo_before_commit() {
    let p = prog(
        r#"(abilities: [(label: "Reroll", when: Window(ModifyAttackDice), cost: [Charge(1)],
            cond: Is(Attacker, This), steps: [DiceReroll(max: N(2))])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Blank, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    // Klik i cofnięcie przed rzutem: ładunek wraca, nic nie wylosowano.
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.cnt(a, Counter::Charges), 1);
    // "Up to": rezygnacja bez przerzutu.
    g.ok(HOST, inp(AbilityInput::Done));
    assert!(!g.s.abilities.busy());
    assert_eq!(g.fight_now().rerolled, [0, 0]);
}

#[test]
fn abil_dice_no_defense_mods_flag() {
    // Moff Gideon: przed rzutem kośćmi ataku flaga `NoDefenseMods`; potem ani żeton obrońcy,
    // ani karta nie zmienia kości obrony.
    let ha = prog(
        r#"(abilities: [(label: "No defense mods", when: Window(BeforeAttackRoll),
            cond: Side(Defender, Enemy), steps: [AttackFlag(NoDefenseMods)])])"#,
    );
    let gd = prog(
        r#"(abilities: [(label: "Focus to evade", when: Window(ModifyDefenseDice),
            cond: Is(Defender, This), steps: [DiceChange(from: Focus, to: Evade, count: N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(ha, gd);
    g.give(d, Token::Focus, 1);
    g.ok(HOST, engage(a, d));
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(
        g.fight_now().flags,
        [crate::ability::AttackFlag::NoDefenseMods]
    );
    g.roll_attack(&[Hit, Hit, Hit]);
    // Po rzucie okno "przed rzutem" zamknięte.
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(GUEST, Action::EndDiceStep);
    g.roll_defense(&[Focus, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    let focus = Action::ModifyDice {
        source: ModSource::Token(Token::Focus),
        dice: vec![],
    };
    assert_eq!(cannot(&mut g, GUEST, focus), ModDenied::Locked);
    assert_eq!(cannot(&mut g, GUEST, use_(d, 0)), ModDenied::Locked);
}

#[test]
fn abil_dice_extra_die_before_roll() {
    // "You may roll 1 additional attack die" (okno przed rzutem): liczba kości z rdzenia rośnie;
    // cofnięcie przed rzutem przywraca liczbę; po rzucie okno zamknięte.
    let p = prog(
        r#"(abilities: [(label: "Extra die", when: Window(BeforeAttackRoll), cond: Is(Attacker, This),
            steps: [AttackDiceMod(N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    assert_eq!(rules::attack_dice(&g.s), 3);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(rules::attack_dice(&g.s), 4);
    assert_eq!(
        g.rule(HOST, commit(RollSpec::Attack { count: 3 })),
        RuleError::WrongDiceCount { expected: 4 }
    );
    g.fair_roll(HOST, RollSpec::Attack { count: 4 });
    let roll = g.fight_now().attack_roll.unwrap();
    assert_eq!(g.dice_of(roll).len(), 4);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
}

#[test]
fn user_late_attack_die_is_a_separate_roll_in_the_same_pool() {
    let p = prog(
        r#"(abilities: [
        (label:"Extra die",when:Window(BeforeAttackRoll),cond:Is(Attacker,This),
          cost:[Charge(1)],steps:[AttackDiceMod(N(1))]),
        (label:"Remove die",when:Window(BeforeAttackRoll),steps:[AttackDiceMod(N(-1))]),
        (label:"Unrelated",when:Window(BeforeAttackRoll),steps:[Gain(This,Focus,N(1))]),
        (label:"Cap",when:Window(BeforeAttackRoll),steps:[AddAttackDieUpTo(4)]),
    ])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.give(a, Token::Deplete, 2);
    g.ok(HOST, engage(a, d));
    let of = g.roll_attack(&[Hit, Focus]);
    assert_eq!(g.s.ship(a).unwrap().token_count(Token::Deplete), 1);
    for ability in [1, 2] {
        assert_eq!(deny(&mut g, HOST, use_(a, ability)), AbilityDeny::NotNow);
    }
    g.ok(GUEST, Action::EndDiceStep);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.cnt(a, Counter::Charges), 1);
    assert_eq!(g.fight_now().step, AttackStep::ExtraAttack(1));
    assert_eq!(rules::attack_dice(&g.s), 1);
    assert_eq!(
        g.rule(HOST, commit(RollSpec::Attack { count: 3 })),
        RuleError::WrongDiceCount { expected: 1 }
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Attack { count: 1 })),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::WrongAttackStep
    );
    let roll = g.s.next_roll;
    let ev = g.fair_roll(HOST, RollSpec::Attack { count: 1 });
    let added = ev
        .iter()
        .find_map(|e| match e {
            Event::DiceAdded {
                roll: id,
                of: base,
                faces,
                ..
            } if (*id, *base) == (roll, of) => Some(faces[0]),
            _ => None,
        })
        .unwrap();
    assert_eq!(g.dice_of(of), [Hit, Focus, added]);
    assert_eq!(g.fight_now().attack_roll, Some(of));
    assert_eq!(g.fight_now().rolled_dice, [3, 0]);
    assert_eq!(g.fight_now().step, AttackStep::DefenderModifiesAttack);
    assert_eq!(g.s.ship(a).unwrap().token_count(Token::Deplete), 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    g.ok(GUEST, Action::EndDiceStep);
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert_eq!(g.dice_of(of), [Hit, Focus]);
    assert_eq!(g.fight_now().step, AttackStep::ExtraAttack(1));
    g.fair_roll(HOST, RollSpec::Attack { count: 1 });
    g.ok(GUEST, Action::EndDiceStep);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, HOST, use_(a, 3)), AbilityDeny::NotNow);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_late_ability_does_not_repeat_roll_effects_or_clear_rerolls() {
    let p = prog(
        r#"(abilities:[
        (label:"Killer",when:Window(BeforeAttackRoll),steps:[AttackDiceMod(N(1)),AttackFlag(DepleteAfterRoll)]),
        (label:"Extra",when:Window(BeforeAttackRoll),steps:[AttackDiceMod(N(1))]),
        (label:"Extra up to four",when:Window(BeforeAttackRoll),cost:[Charge(1)],steps:[AddAttackDieUpTo(4)]),
    ])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.give(a, Token::Lock { target: d }, 1);
    g.ok(HOST, engage(a, d));
    let of = g.roll_attack(&[Blank, Hit, Focus]);
    g.ok(GUEST, Action::EndDiceStep);
    g.fair_roll(
        HOST,
        RollSpec::ModReroll {
            source: ModSource::Token(Token::Lock { target: d }),
            dice: vec![0],
        },
    );
    let previous = g.dice_of(of);
    assert_eq!(g.fight_now().rerolled, [1, 0]);
    for index in 0..2 {
        g.ok(HOST, use_(a, index));
        assert_eq!(
            g.s.ship(a).unwrap().token_count(Token::Deplete),
            u16::from(index)
        );
        g.fair_roll(HOST, RollSpec::Attack { count: 1 });
        assert_eq!(g.s.ship(a).unwrap().token_count(Token::Deplete), 1);
        assert_eq!(g.fight_now().rerolled, [1, 0]);
        assert_eq!(g.dice_of(of)[..3], previous);
        assert_eq!(
            rules::validate_live(&g.s, HOST, &Action::Undo),
            Err(ActionError::Rule(RuleError::RollResolved))
        );
    }
    assert_eq!(deny(&mut g, HOST, use_(a, 2)), AbilityDeny::NotNow);
    assert_eq!(g.cnt(a, Counter::Charges), 2);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_late_kallus_checks_red_modifications_and_can_roll_the_first_green_die() {
    let kallus = prog(
        r#"(abilities:[(label:"Kallus",when:Window(BeforeDefenseRoll),
        cond:All([Is(Defender,This),Attack(attacker_modified:Some(true))]),
        steps:[DefenseDiceMod(N(1))])])"#,
    );
    let (mut g, a, d, _) = fight_with_agility(CardProgram::default(), kallus.clone(), 200, 0);
    g.give(a, Token::Focus, 1);
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Hit, Focus, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.ok(
        HOST,
        Action::ModifyDice {
            source: ModSource::Token(Token::Focus),
            dice: vec![],
        },
    );
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.fight_now().step, AttackStep::AttackerModifiesDefense);
    assert_eq!(g.fight_now().defense_roll, None);
    g.ok(GUEST, use_(d, 0));
    assert_eq!(g.fight_now().step, AttackStep::ExtraDefense(1));
    g.fair_roll(GUEST, RollSpec::Defense { count: 1 });
    let green = g.fight_now().defense_roll.unwrap();
    assert_eq!(g.dice_of(green).len(), 1);
    assert_eq!(g.fight_now().rolled_dice, [3, 1]);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);

    // Zmiana zielonej kości nie zastępuje modyfikacji czerwonej.
    let p = prog(
        r#"(abilities:[(label:"Change green",when:Window(ModifyDefenseDice),
        steps:[DiceChange(from:Evade,to:Blank,count:N(1))])])"#,
    );
    let (mut g, a, d, _) = fight_with_agility(p, kallus, 300, 0);
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Hit, Hit, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    let green = g.roll_defense(&[DieFace::Evade]);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.dice_of(green), [Blank]);
    assert_eq!(g.fight_now().modified[0], 1);
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::Condition);
}

#[test]
fn user_late_defense_dice_respect_cap_and_modification_windows() {
    let gd = prog(
        r#"(abilities:[
        (label:"Extra green",when:Window(BeforeDefenseRoll),cond:Is(Defender,This),steps:[DefenseDiceMod(N(6))]),
        (label:"Second",when:Window(BeforeDefenseRoll),steps:[DefenseDiceMod(N(1))]),
    ])"#,
    );
    let (mut g, a, d, _) = fight(CardProgram::default(), gd);
    g.ok(HOST, engage(a, d));
    let red = g.roll_attack(&[Hit, Hit, Blank]);
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::NotNow);
    g.ok(GUEST, Action::EndDiceStep);
    let green = g.roll_defense(&[DieFace::Evade, Blank]);
    g.ok(GUEST, use_(d, 0));
    assert_eq!(g.fight_now().step, AttackStep::ExtraDefense(4));
    assert_eq!(rules::step_player(&g.s), Some(GUEST));
    assert_eq!(rules::defense_dice(&g.s), 4);
    g.fair_roll(GUEST, RollSpec::Defense { count: 4 });
    assert_eq!(g.fight_now().rolled_dice, [3, 6]);
    assert_eq!(g.dice_of(red), [Hit, Hit, Blank]);
    assert_eq!(&g.dice_of(green)[..2], &[DieFace::Evade, Blank]);
    assert_eq!(g.dice_of(green).len(), 6);
    assert_eq!(deny(&mut g, GUEST, use_(d, 1)), AbilityDeny::NotNow);
    assert_eq!(g.fight_now().step, AttackStep::AttackerModifiesDefense);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.fight_now().step, AttackStep::DefenderModifiesDefense);
    g.neutralize();
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_bonus_attack_once_per_round() {
    // Bossk (załoga): po chybionym ataku bronią główną obowiązek ataku dodatkowego na ten sam
    // cel; `Engage` z uprawnienia nie ustawia `engaged`, inny cel odrzucony; drugi atak
    // dodatkowy w tej rundzie nie przysługuje.
    let p = prog(
        r#"(abilities: [(label: "Bonus after miss", when: Event(AttackMissed, This), mode: Must,
            cond: Attack(weapon: Primary),
            steps: [BonusAttack(who: This, weapon: Primary, target: Some(Defender))])])"#,
    );
    let (mut g, a, d, e) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Blank, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    assert!(g.s.attack.is_none());
    assert!(matches!(
        &g.s.abilities.runs.last().unwrap().wait,
        Some((HOST, Wait::Attack { started: None, .. }))
    ));
    // Przebieg czeka: inny cel odrzucony; `NextPhase` czeka.
    assert_eq!(deny(&mut g, HOST, engage(a, e)), AbilityDeny::BadTarget);
    assert!(matches!(
        g.rule(HOST, Action::NextPhase),
        RuleError::Pending { .. }
    ));
    let before = norm(&g.s);
    g.ok(HOST, engage(a, d));
    assert!(g.fight_now().bonus);
    assert!(matches!(
        &g.s.abilities.runs.last().unwrap().wait,
        Some((
            HOST,
            Wait::Attack {
                started: Some(_),
                ..
            }
        ))
    ));
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    g.ok(HOST, engage(a, d));
    // Atak dodatkowy też chybia: obowiązek drugi raz nie daje ataku (raz na rundę).
    g.roll_attack(&[Blank, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    assert!(g.s.attack.is_none() && !g.s.abilities.busy());
    let rec = &g.s.ship(a).unwrap().attacks_round;
    assert_eq!(
        rec.iter().map(|r| r.bonus).collect::<Vec<_>>(),
        [false, true]
    );
    assert!(matches!(
        g.rule(HOST, engage(a, d)),
        RuleError::NotYourTurn { .. }
    ));
}

#[test]
fn abil_dice_bonus_attack_declined_and_fresh_target() {
    // "Against a ship you have not attacked this round" (`fresh: Target`): ten sam cel
    // odrzucony; rezygnacja `Done`.
    let p = prog(
        r#"(abilities: [(label: "Bonus", when: Event(AttackEnd, This),
            steps: [BonusAttack(who: This, weapon: Primary, fresh: Target)])])"#,
    );
    let (mut g, a, d, e) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Blank, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(deny(&mut g, HOST, engage(a, d)), AbilityDeny::BadTarget);
    step_undo(&mut g, HOST, inp(AbilityInput::Done));
    assert!(!g.s.abilities.busy());
    // Bez uprawnienia statek, który już zaatakował, nie atakuje.
    assert!(matches!(
        g.rule(HOST, engage(a, e)),
        RuleError::NotYourTurn { .. }
    ));
}

#[test]
fn before_attack_must_runs_once_for_attacker_only() {
    // Obie karty mają ten sam program. Tylko atakujący spełnia warunek.
    let p = prog(
        r#"(abilities: [(label: "Focus", when: Window(BeforeAttackRoll), mode: Must,
        cond: Is(Attacker, This), steps: [Gain(This, Focus, N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(p.clone(), p);
    let before = norm(&g.s);
    g.ok(HOST, engage(a, d));
    let first = g.fight_now().seq;
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(g.tok(d, Token::Focus), 0);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    // Ponowiona deklaracja ataku dostaje nowy numer wpisu logu.
    g.ok(HOST, engage(a, d));
    assert!(g.fight_now().seq > first);
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(g.tok(d, Token::Focus), 0);
    g.fair_roll(HOST, RollSpec::Attack { count: 3 });
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(g.tok(d, Token::Focus), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_window_must_after_modify_attack_step() {
    // Heavy Laser Cannon: "After the Modify Attack Dice step, change all [Crit] to [Hit]" -
    // obowiązek okna przed rzutem obrony, w tym samym wpisie co `EndDiceStep` atakującego.
    let p = prog(
        r#"(abilities: [(label: "Crits to hits", when: Window(BeforeDefenseRoll), mode: Must,
            cond: Is(Attacker, This), steps: [DiceChange(from: Crit, to: Hit, count: N(127))])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Crit, Crit, Hit]);
    g.ok(GUEST, Action::EndDiceStep);
    step_undo(&mut g, HOST, Action::EndDiceStep);
    assert_eq!(g.fight_now().step, AttackStep::RollDefense);
    assert_eq!(g.dice_of(roll), [Hit, Hit, Hit]);
}

#[test]
fn abil_dice_attack_hit_must_cancels_and_damage_after_attack() {
    // Mag-Pulse Warheads: obowiązek `AttackHit` przy zamrożeniu wyniku ("Apply damage"),
    // przed zadaniem obrażeń: 1 krytyk z karty po ataku (rzut właściciela obrońcy) i "cancel
    // all results" (atak bez obrażeń z kości).
    let p = prog(
        r#"(abilities: [(label: "Pulse", when: Event(AttackHit, This), mode: Must,
            steps: [Damage(who: Defender, crits: N(1)), Gain(Defender, Deplete, N(1)),
                    AttackFlag(CancelAllResults)])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Hit, Hit, Hit]);
    g.ok(GUEST, Action::EndDiceStep);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    let hull = g.cnt(d, Counter::Hull);
    let ev = g.apply_damage();
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AttackFinished { result, .. } if result.hit && result.hits == 0
    )));
    assert_eq!(g.cnt(d, Counter::Hull), hull);
    assert_eq!(g.tok(d, Token::Deplete), 1);
    // Obrażenia z karty po ataku: obowiązek gracza obrońcy.
    assert_eq!(g.s.abilities.waiting(), Some((a, GUEST)));
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: d,
            hits: 0,
            crits: 1,
        },
    );
    assert_eq!(g.cnt(d, Counter::Hull), hull - 1);
    assert!(!g.s.abilities.busy());
}

#[test]
fn abil_dice_choose_by_in_window_blocks_dice_step() {
    // Suppressive Gunner: wydanie skupienia, obrońca wybiera; dopóki nie wybierze, atakujący
    // nie kończy okna. Obrażenia z wyboru idą po ataku.
    let p = prog(
        r#"(abilities: [(label: "Suppress", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
            cost: [DieResult(Focus, 1)],
            steps: [ChooseBy(Defender, [
                (label: "Deplete", steps: [Gain(Defender, Deplete, N(1))]),
                (label: "Damage", steps: [Damage(who: Defender, hits: N(1))]),
            ])])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Focus, Hit, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.dice_of(roll), [Hit, Blank]);
    assert_eq!(g.s.abilities.waiting(), Some((a, GUEST)));
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::Pending { ship: a }
    );
    g.ok(GUEST, inp(AbilityInput::Option(1)));
    assert!(!g.s.abilities.busy());
    assert_eq!(g.s.abilities.delayed.len(), 1);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    let hull = g.cnt(d, Counter::Hull);
    g.apply_damage();
    assert_eq!(g.cnt(d, Counter::Hull), hull - 1);
    assert_eq!(g.s.abilities.waiting(), Some((a, GUEST)));
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: d,
            hits: 1,
            crits: 0,
        },
    );
    assert_eq!(g.cnt(d, Counter::Hull), hull - 2);
}

#[test]
fn abil_dice_attack_facts_in_conditions() {
    // Fakty ataku z momentu po ataku: broń, zasięg, trafienie, łuk, wydany żeton, historia
    // rundy; `AttackRange` jako liczba.
    let p = prog(
        r#"(abilities: [(label: "After attack", when: Event(AttackEnd, This),
            cond: All([Attack(weapon: Primary, range: Some((2, 2)), hit: Some(false),
                              arc: Some(Front), attacker_modified: Some(true)),
                       SpentInAttack(This, Kind(Focus)),
                       AttackedThisRound(who: This, target: Some(Defender)),
                       Not(Attack(arc: Some(AnyOf([Turret, DoubleTurret]))))]),
            steps: [Gain(This, Calculate, AttackRange)])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.give(a, Token::Focus, 1);
    g.ok(HOST, engage(a, d));
    let roll = g.roll_attack(&[Focus, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.ok(
        HOST,
        Action::ModifyDice {
            source: ModSource::Token(Token::Focus),
            dice: vec![],
        },
    );
    g.set_dice(roll, &[Blank, Blank, Blank]);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Calculate), 2);
}

#[test]
fn abil_dice_attack_arc_set_and_at_initiative_window() {
    // `ArcSel::AttackArc` w zbiorze (statki w łuku ataku) i okno "at initiative 0" (po
    // ataku wszystkich statków o wyższej inicjatywie).
    let ha = prog(
        r#"(abilities: [
            (label: "Count in arc", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
             steps: [Gain(This, Focus, Count((side: Enemy, from: Attacker, arc: Some(AttackArc))))]),
            (label: "At init 0", when: Window(AtInitiative(0)), steps: [Gain(This, Evade, N(1))]),
        ])"#,
    );
    let (mut g, a, d, e) = fight(ha, CardProgram::default());
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::NotNow);
    g.ok(HOST, engage(a, d));
    g.roll_attack(&[Blank, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    g.ok(HOST, use_(a, 0));
    assert_eq!(g.tok(a, Token::Focus), 2);
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::NotNow);
    g.ok(GUEST, Action::Pass { ship: d });
    g.ok(GUEST, Action::Pass { ship: e });
    step_undo(&mut g, HOST, use_(a, 1));
    assert_eq!(g.tok(a, Token::Evade), 1);
    assert_eq!(deny(&mut g, HOST, use_(a, 1)), AbilityDeny::Limit);
}

#[test]
fn abil_dice_history_cleared_at_end_of_round() {
    let (mut g, a, d, e) = fight(CardProgram::default(), CardProgram::default());
    g.ok(HOST, engage(a, d));
    g.resolve_attack(true);
    g.ok(GUEST, Action::Pass { ship: d });
    g.ok(GUEST, Action::Pass { ship: e });
    assert_eq!(g.s.ship(a).unwrap().attacks_round.len(), 1);
    g.next();
    assert_eq!(g.s.phase, Phase::End);
    g.next();
    assert!(g.s.ship(a).unwrap().attacks_round.is_empty());
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(a).unwrap().attacks_round.len(), 1);
}

#[test]
fn abil_closest_checks_bands_not_distance_and_respects_bonus_target() {
    let p = prog(
        r#"(passives: [(hook: MustTargetClosest, cond: Stressed(This))],
        abilities: [(label: "Fixed target", when: Phase(Engagement, During),
          targets: [(side: Enemy)], steps: [BonusAttack(who: This, weapon: Primary, target: Some(Target(0)))])])"#,
    );
    let (mut tied, a, _, e) = fight_at(p.clone(), CardProgram::default(), 160);
    tied.give(a, Token::Stress, 1);
    assert!(rules::declare(&tied.s, a, e, Weapon::default()).is_ok());
    let (mut g, a, _, e) = fight_at(p, CardProgram::default(), 100);
    assert!(rules::declare(&g.s, a, e, Weapon::default()).is_ok());
    g.give(a, Token::Stress, 1);
    assert_eq!(
        g.rule(HOST, engage(a, e)),
        RuleError::CloserTargetRequired { ship: a }
    );
    g.ok(HOST, use_(a, 0));
    g.ok(HOST, inp(AbilityInput::Ships(vec![e])));
    let before = norm(&g.s);
    g.ok(HOST, engage(a, e));
    assert!(g.fight_now().bonus);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
}

#[test]
fn abil_passive_dice_range_aura_and_count_at_declaration_and_roll() {
    let p = prog(
        r#"(passives: [
        (hook: RangeBonus, value: 0, cond: Stressed(This)),
        (hook: AttackDice, value: 1, per: Some(Count((side: Enemy, from: Attacker, arc: Some(AttackArc))))),
        (hook: DefenseDice, value: -1, on: Enemy((range: Some((0,1)))), cond: Is(Affected, Defender)),
    ])"#,
    );
    for (y, stress, expected) in [
        (200, false, (5, 2)),
        (100, false, (6, 1)),
        (100, true, (5, 1)),
        (40, true, (3, 2)),
    ] {
        let (mut g, a, d, _) = fight_at(p.clone(), CardProgram::default(), y);
        if stress {
            g.give(a, Token::Stress, 1);
        }
        let dice = rules::declare(&g.s, a, d, Weapon::default())
            .unwrap()
            .unwrap();
        assert_eq!((dice.attack, dice.defense), expected);
        g.ok(HOST, engage(a, d));
        assert_eq!(
            (rules::attack_dice(&g.s), rules::defense_dice(&g.s)),
            expected
        );
        assert!(g.undo(HOST));
    }
}

#[test]
fn abil_unmodifiable_dice_checks_the_owner_for_both_players_at_each_change() {
    let p = prog(
        r#"(passives: [(hook: UnmodifiableDice, value: 0, on: Enemy(()),
            cond: All([Is(This, Defender), Is(Affected, Attacker), Stressed(Attacker)]))])"#,
    );
    let (mut g, a, d, _) = fight(CardProgram::default(), p);
    g.ok(HOST, engage(a, d));
    for by in [0, 1] {
        assert!(rules::may_modify(&g.s, 0, by).is_ok());
    }
    g.give(a, Token::Stress, 1);
    for by in [0, 1] {
        assert_eq!(rules::may_modify(&g.s, 0, by), Err(ModDenied::Locked));
        assert!(rules::may_modify(&g.s, 1, by).is_ok());
    }
    assert!(g.undo(HOST));
    assert!(rules::may_modify(&g.s, 0, 0).is_ok());
}

#[test]
fn abil_timed_no_mods_blocks_only_the_affected_side_until_attack_end() {
    let p = prog(
        r#"(abilities: [(label: "Lock", when: Window(BeforeAttackRoll),
        steps: [Timed(hook: NoDiceMods, value: 0, who: Attacker, until: EndOfAttack)])])"#,
    );
    let (mut g, a, d, _) = fight(p, CardProgram::default());
    g.give(a, Token::Focus, 1);
    g.ok(HOST, engage(a, d));
    assert!(rules::may_modify(&g.s, 0, 0).is_ok());
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(rules::may_modify(&g.s, 0, 0), Err(ModDenied::Locked));
    assert!(rules::may_modify(&g.s, 0, 1).is_ok());
    g.roll_attack(&[Focus, Blank, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    assert_eq!(
        cannot(
            &mut g,
            HOST,
            Action::ModifyDice {
                source: ModSource::Token(Token::Focus),
                dice: vec![]
            }
        ),
        ModDenied::Locked
    );
    g.roll_defense(&[Blank, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    g.apply_damage();
    assert!(g.s.abilities.timed.is_empty());
}

#[test]
fn abil_conditional_extra_engagement_does_not_repeat_regular_turn() {
    let p = prog(
        r#"(passives: [(hook: ExtraEngageStep, value: 0, cond: Stressed(This))],
        abilities: [(label: "Extra", when: Window(AtInitiative(0)), steps: [Gain(This, Evade, N(1))])])"#,
    );
    let (mut g, a, d, e) = fight(p, CardProgram::default());
    for (who, ship) in [(HOST, a), (GUEST, d), (GUEST, e)] {
        g.ok(who, Action::Pass { ship });
    }
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.give(a, Token::Stress, 1);
    step_undo(&mut g, HOST, use_(a, 0));
    assert!(!rules::is_current(&g.s, a));
    assert_eq!(g.tok(a, Token::Evade), 1);
}

#[test]
fn xwa_before_neutralize_cancels_final_evade_without_modifying_rolls() {
    let att = prog(
        r#"(abilities:[(label:"Cancel evade",when:Window(BeforeNeutralize),
        cond: NumCmp(RemainingEvades, Ge, N(1)),
        cost:[Charge(1)],steps:[DiceCancel(face:Evade,count:N(1))])])"#,
    );
    let def = prog(
        r#"(abilities:[
            (label:"Cancel hit",when:Window(BeforeNeutralize),
             steps:[DiceCancel(face:Hit,count:N(1))]),
            (label:"Change crit",when:Window(Neutralize),
             steps:[DiceChange(from:Crit,to:Hit,count:N(1))]),
        ])"#,
    );
    let (mut g, a, d, _) = fight(att, def);
    g.give(d, Token::Evade, 1);
    g.give(d, Token::ReinforceFore, 1);
    g.ok(HOST, engage(a, d));
    let red = g.roll_attack(&[Hit, Crit, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    let green = g.roll_defense(&[Blank, Blank]);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    g.ok(HOST, Action::EndDiceStep);
    g.ok(
        GUEST,
        Action::ModifyDice {
            source: ModSource::Token(Token::Evade),
            dice: vec![0],
        },
    );
    step_undo(&mut g, GUEST, Action::EndDiceStep);
    let modified = g.fight_now().modified;
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::NotNow);
    assert_eq!(rules::outcome(&g.s).unwrap().reinforced, 0);
    let saved = SaveFile::new(g.s.clone(), vec![]);
    let restored = SaveFile::from_bytes(&saved.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(restored, g.s);
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(g.cnt(a, Counter::Charges), 1);
    assert_eq!(g.fight_now().modified, modified);
    assert_eq!(g.fight_now().result.unwrap().evades, 0);
    assert_eq!(rules::outcome(&g.s).unwrap().reinforced, 1);
    assert_eq!(
        g.rule(
            HOST,
            Action::SetDieFace {
                roll: green,
                die: 0,
                face: Blank
            }
        ),
        RuleError::WrongAttackStep
    );
    step_undo(&mut g, HOST, Action::EndDiceStep);
    step_undo(&mut g, GUEST, use_(d, 0));
    assert_eq!(g.fight_now().modified, modified);
    step_undo(&mut g, GUEST, use_(d, 1));
    assert_eq!(g.fight_now().step, AttackStep::DefenderNeutralizing);
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::NotNow);
    assert_eq!(g.dice_of(red), [Hit, Crit, Blank]);
    assert_eq!(g.dice_of(green), [DieFace::Evade, Blank]);
    step_undo(&mut g, GUEST, Action::EndDiceStep);
    let result = g.fight_now().result.unwrap();
    assert_eq!((result.hits, result.crits, result.reinforced), (1, 0, 0));
    g.resolve_attack(false);
    assert_eq!(g.cnt(d, Counter::Hull), 4);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn abil_dice_after_neutralize_preserves_rolls_and_undo() {
    let att = prog(
        r#"(abilities:[(label:"Split",when:Window(AfterNeutralize),
        cost:[DieResult(Crit,1)],steps:[DiceAdd(Hit),DiceAdd(Hit)])])"#,
    );
    let def = prog(
        r#"(abilities:[(label:"Cancel",when:Window(AfterNeutralize),
        steps:[DiceCancel(face:Hit,count:N(1))])])"#,
    );
    let (mut g, a, d, _) = fight(att, def);
    g.ok(HOST, engage(a, d));
    let red = g.roll_attack(&[Hit, Crit, Blank]);
    g.ok(GUEST, Action::EndDiceStep);
    let green = g.roll_defense(&[DieFace::Evade, Blank]);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    step_undo(&mut g, GUEST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::NotNow);
    step_undo(&mut g, HOST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::NotNow);
    step_undo(&mut g, GUEST, Action::EndDiceStep);
    assert_eq!(deny(&mut g, GUEST, use_(d, 0)), AbilityDeny::NotNow);
    assert_eq!(
        g.rule(
            HOST,
            Action::SetDieFace {
                roll: red,
                die: 0,
                face: Blank
            }
        ),
        RuleError::WrongAttackStep
    );
    step_undo(&mut g, HOST, use_(a, 0));
    assert_eq!(rules::outcome(&g.s).unwrap().hits, 2);
    assert_eq!(deny(&mut g, HOST, use_(a, 0)), AbilityDeny::Limit);
    step_undo(&mut g, HOST, Action::EndDiceStep);
    step_undo(&mut g, GUEST, use_(d, 0));
    let result = rules::outcome(&g.s).unwrap();
    assert_eq!((result.hits, result.crits, result.evades), (1, 0, 1));
    assert_eq!(g.dice_of(red), [Hit, Crit, Blank]);
    assert_eq!(g.dice_of(green), [DieFace::Evade, Blank]);
    let saved = SaveFile::new(g.s.clone(), vec![]);
    assert_eq!(
        SaveFile::from_bytes(&saved.to_bytes())
            .unwrap()
            .checked_restore()
            .unwrap(),
        g.s
    );
    g.attack_step(false);
    assert_eq!(g.cnt(d, Counter::Hull), 4);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}
