//! Łączenie modyfikatorów kości. Odmowy nie zmieniają stanu ani logu.
use super::*;
use crate::action::{AbilityDeny, AbilityInput};

fn click(ship: ObjectId, ability: u8) -> Action {
    Action::UseCardAbility {
        ship,
        card: CardSlot::Pilot,
        ability,
    }
}

fn program(text: &str) -> crate::ability::CardProgram {
    let p: crate::ability::CardProgram = ron::from_str(text).unwrap();
    p.check().unwrap();
    p
}

#[test]
fn padme_preserves_a_paid_conversion_and_undo_reopens_it() {
    let mut attacker = pilot(5, 3, 2, 4);
    attacker.program = program(
        r#"(abilities: [(
        label: "R2-C4", when: Window(ModifyAttackDice),
        cond: All([Is(This, Attacker), HasDie(Focus)]),
        cost: [Token(Kind(Evade), 1)],
        steps: [DiceChange(from: Focus, to: Hit, count: N(1))],
    )])"#,
    );
    let mut padme = pilot(4, 3, 2, 4);
    padme.program = program(
        r#"(passives: [(
        hook: OneFocusResult, on: Enemy(()), cond: InArc(of: This, target: Affected, arc: Front),
    )])"#,
    );
    let (mut g, h, x) = duel_at_range_2(attacker, padme);
    g.give(h, Token::Evade, 1);
    g.give(h, Token::Calculate, 1);
    g.ok(HOST, engage(h, x));
    let r = g.attacker_window(&[Focus, Blank, Focus]);
    let before = norm(&g.s);
    g.modify(HOST, CALC, &[0]);
    assert_eq!(g.denied(HOST, click(h, 0)), ModDenied::Locked);
    assert_eq!(g.faces(r), [Hit, Blank, Focus]);
    assert_eq!(g.tok(h, Token::Evade), 1);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    g.ok(HOST, click(h, 0));
    g.ok(
        HOST,
        Action::AbilityInput {
            input: AbilityInput::Dice(vec![2]),
        },
    );
    assert_eq!(g.faces(r), [Focus, Blank, Hit]);
    assert_eq!(g.tok(h, Token::Evade), 0);
    assert_eq!(g.denied(HOST, modify(CALC, &[0])), ModDenied::Locked);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn free_and_charged_rerolls_share_a_mask_across_save_and_undo() {
    let mut defender = pilot(4, 3, 2, 4);
    defender.charges = 1;
    defender.program = program(
        r#"(abilities: [
        (label: "C-3PO", when: Window(ModifyDefenseDice),
            cond: All([Is(This, Defender), HasToken(This, Kind(Calculate), Ge, 1)]),
            steps: [DiceReroll(max: N(1))]),
        (label: "Elusive", when: Window(ModifyDefenseDice),
            cond: Is(This, Defender), cost: [Charge(1)],
            steps: [RerollRequired(min: 1, max: 1)]),
    ])"#,
    );
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 4), defender);
    g.give(x, Token::Calculate, 1);
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Hit, Blank]);
    g.defense_roll_with(&[Blank, Blank]);
    let source = |ability| ModSource::Card {
        card: CardSlot::Pilot,
        ability,
    };
    g.ok(GUEST, click(x, 0));
    g.fair_roll(
        GUEST,
        RollSpec::ModReroll {
            source: source(0),
            dice: vec![0],
        },
    );
    assert_eq!(g.tok(x, Token::Calculate), 1);
    assert_eq!(g.attack().rerolled, [0, 1]);
    let first = norm(&g.s);
    g.ok(GUEST, click(x, 1));
    assert_eq!(g.cnt(x, Counter::Charges), 0);
    let saved = SaveFile::new(GameState::new(GAME), g.log.clone());
    g.s = SaveFile::from_bytes(&saved.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(
        g.denied(GUEST, reroll(source(1), &[0])),
        ModDenied::AlreadyRerolled
    );
    assert_eq!(
        g.denied(GUEST, reroll(source(0), &[1])),
        ModDenied::WrongStep
    );
    assert!(matches!(
        g.err(
            GUEST,
            Action::AbilityInput {
                input: AbilityInput::Done
            }
        ),
        ActionError::AbilityDenied {
            reason: AbilityDeny::BadInput
        }
    ));
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), first);
    g.ok(GUEST, click(x, 1));
    g.fair_roll(
        GUEST,
        RollSpec::ModReroll {
            source: source(1),
            dice: vec![1],
        },
    );
    assert_eq!(g.attack().rerolled, [0, 3]);
    assert_eq!(g.cnt(x, Counter::Charges), 0);
    assert_eq!(g.tok(x, Token::Calculate), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}
