//! Dodatkowe kombinacje kart. Kolejność stosuje się za każdym razem
//! od nowa po zmianie jawnych wyników. Ostatnie słowo ma silnik.
use super::*;
use crate::tactics::cards;
use icewing_core::ability::{Hook, LockOp, Window};

/// Wybory konwersji bez kolejnych kosztów, np. Fearless, Vermeil
/// i Feroph. Nie uruchamiamy arbitralnego programu z nieznanym skutkiem.
fn changes(steps: &[Step], dice: &[DieFace]) -> Option<bool> {
    match steps {
        [Step::DiceChange { from, to, .. }] => {
            Some(dice.contains(from) && face_rank(*to) > face_rank(*from))
        }
        [Step::If(_, yes, no)] => Some(changes(yes, dice)? | changes(no, dice)?),
        [Step::Choose(options)] => {
            let mut good = false;
            for o in options {
                if !o.cost.is_empty() {
                    return None;
                }
                good |= changes(&o.steps, dice)?;
            }
            Some(good)
        }
        _ => None,
    }
}

fn usable_blank(st: &GameState, a: &Attack, s: &Ship, attack: bool) -> bool {
    if attack && s.token_count(Token::Lock { target: a.defender }) > 0
        || !attack && s.token_count(Token::Evade) > 0
    {
        return true;
    }
    // Finn: dodaj pustą, jeśli w tym samym oknie można ją zmienić
    // np. Mocą Rey. Sprawdzenie warunku InArc pozostaje po stronie karty.
    rules::ability::slots(s).into_iter().any(|slot| {
        rules::ability::program(st, s, slot).is_some_and(|p| {
            p.abilities.iter().any(|spec| {
                matches!(spec.steps.as_slice(), [Step::DiceChange { from: DieFace::Blank, to, .. }]
                if *to == if attack { DieFace::Hit } else { DieFace::Evade })
                    && matches!(spec.cost.as_slice(), [Cost::Force(1)])
                    && s.counter(Counter::Force) > 0
            })
        })
    })
}

/// None pozostawia ocenę ogólną, Some(0) pomija wydanie zasobu.
pub(super) fn priority(
    st: &GameState,
    a: &Attack,
    s: &Ship,
    attack: bool,
    spec: &AbilitySpec,
    action: &Action,
) -> Option<u8> {
    if spec.mode != Mode::May || spec.limit == Limit::Unlimited {
        return Some(0);
    }
    let steps = spec.steps.as_slice();
    let cost = spec.cost.as_slice();
    let dice = faces(st);
    let mine = if attack { a.attacker } else { a.defender };
    let own_roll = matches!(
        a.step,
        AttackStep::AttackerModifiesAttack | AttackStep::DefenderModifiesDefense
    );
    let green = matches!(
        a.step,
        AttackStep::AttackerModifiesDefense | AttackStep::DefenderModifiesDefense
    );
    let blank = dice.contains(&DieFace::Blank);
    let eyes = dice.iter().filter(|&&d| d == DieFace::Focus).count();
    let score = |condition, rank| Some(if condition { rank } else { 0 });
    let is_self = matches!(action, Action::UseCardAbility { ship, .. } if *ship == mine);
    if let When::Event(Ev::CombatRoll, _) = spec.when
        && is_self
        && spec.targets.is_empty()
        && cost.is_empty()
        && a.step.is_modify()
        && attack != green
    {
        return match steps {
            [
                Step::Lock(LockOp::Acquire {
                    who: ShipRef::This,
                    on: ShipRef::Defender,
                }),
            ] => {
                // Vessery korzysta z namierzenia innego statku.
                score(
                    attack && s.token_count(Token::Lock { target: a.defender }) == 0,
                    100,
                )
            }
            [Step::RollAgain] => {
                let worth = (attack || rules::outcome(st)?.hit)
                    && odds::repeat_worthwhile(s, a, dice, attack);
                score(worth, 99)
            }
            _ => None,
        };
    }
    let When::Window(window) = spec.when else {
        return None;
    };
    if attack && a.step == AttackStep::RollAttack && window == Window::BeforeAttackRoll {
        let room = rules::attack_dice(st) < rules::MAX_ATTACK_DICE && a.range > 0;
        match (cost, steps) {
            (
                [],
                [
                    Step::Recover(ShipRef::This, Res::Charge, _),
                    Step::AttackDiceMod(Num::N(1)),
                ],
            ) => return Some(85),
            (
                [],
                [
                    Step::Gain(ShipRef::This, TokenType::Stress, Num::N(1)),
                    Step::AttackDiceMod(Num::N(1)),
                ],
            ) => {
                let clear = s.card.as_ref().is_some_and(|c| {
                    c.dial
                        .iter()
                        .any(|d| d.difficulty == icewing_core::squad::Difficulty::Blue)
                });
                return score(
                    room && (clear || st.round == rules::mission::LAST_ROUND),
                    60,
                );
            }
            (_, [Step::AttackDiceMod(Num::N(n))]) if *n > 0 && !room => return Some(0),
            _ => {}
        }
    }
    if attack
        && a.step == AttackStep::RollDefense
        && window == Window::BeforeDefenseRoll
        && let (
            [
                Cost::ChargeOf(
                    CardSel::Upgrade {
                        slot: Some(slot), ..
                    },
                    1,
                ),
            ],
            [Step::DefenseDiceMod(Num::N(-1))],
        ) = (cost, steps)
        && slot == "Torpedo"
    {
        return score(
            rules::defense_dice(st) > 0 && rules::outcome(st)?.hit && !enough_hits(st, a, dice),
            62,
        );
    }
    if attack && a.step == AttackStep::AttackerAfterNeutralize && window == Window::AfterNeutralize
    {
        let result = rules::outcome(st)?;
        let net = usize::from(result.hits) + usize::from(result.crits);
        let more = st
            .ship(a.defender)
            .is_some_and(|target| net < odds::health(target));
        match (cost, steps) {
            // Bossk: wymień krytyk na dwa trafienia jedynie, jeśli
            // przeciwnik może jeszcze przyjąć dodatkowe obrażenie.
            (
                [Cost::DieResult(DieFace::Crit, 1)],
                [Step::DiceAdd(DieFace::Hit), Step::DiceAdd(DieFace::Hit)],
            ) => {
                return score(more && result.crits > 0, 92);
            }
            ([Cost::Force(2)], [Step::DiceAdd(DieFace::Crit)]) => {
                return score(more && result.hit, 65);
            }
            (
                [Cost::DieResult(DieFace::Focus, 1)],
                [Step::AttackFlag(AttackFlag::StrainAfterDefense)],
            ) => return score(more, 65),
            _ => {}
        }
    }
    if !a.step.is_modify() || rules::step_player(st) != Some(s.owner) {
        return None;
    }
    if !own_roll {
        if matches!(
            (cost, steps),
            ([], [Step::RerollRequired { min: 1, max: 1 }])
        ) {
            let good = dice.iter().enumerate().any(|(i, face)| {
                a.rerolled[usize::from(green)] & (1 << i) == 0 && face_rank(*face) >= 2
            });
            return score(good, 80);
        }
        return None;
    }
    if attack
        && (!cost.is_empty() || matches!(steps, [Step::DiceReroll { .. }]))
        && enough_hits(st, a, dice)
    {
        return Some(0);
    }
    if !spec.targets.is_empty() {
        if eyes > 0
            && odds::conversions(s) == 0
            && spec.targets.len() == 1
            && matches!(
                cost,
                [Cost::TokenOf(
                    ShipRef::Target(0),
                    TokenSel::Kind(TokenType::Calculate),
                    1
                )]
            )
            && matches!(
                steps,
                [Step::DiceChange {
                    from: DieFace::Focus,
                    to: DieFace::Hit | DieFace::Evade,
                    ..
                }]
            )
        {
            return score(cards::can_borrow(st, s.owner, action), 25);
        }
        return Some(0);
    }
    match (cost, steps) {
        ([], [Step::DiceAdd(DieFace::Blank)]) if is_self => {
            score(usable_blank(st, a, s, attack), 95)
        }
        (
            [],
            [
                Step::RerollRequired { min: 1, max: 1 },
                Step::Timed {
                    hook: Hook::NoSpend(TokenType::Lock),
                    ..
                },
            ],
        ) if attack => {
            // Fire-Control System jest silniejszy od wydania namierzenia
            // przy jednym pudle. Przy kilku nie blokuj przerzutu całej puli.
            let misses = failures(dice, a.rerolled[0], odds::conversions(s));
            score(misses.len() == 1, 52)
        }
        (
            [Cost::Token(TokenSel::Kind(TokenType::Stress), 1)],
            [
                Step::DiceChange {
                    from: DieFace::Focus,
                    to: DieFace::Hit | DieFace::Evade,
                    ..
                },
            ],
        ) => score(eyes > 0, 90),
        (
            [Cost::Token(TokenSel::Kind(TokenType::Focus), 1)],
            [
                Step::DiceChange {
                    from: DieFace::Blank,
                    to: DieFace::Hit,
                    ..
                },
            ],
        ) if attack => {
            // Advanced Optics: nie oddawaj konwersji kilku oczu za jedno
            // trafienie. Najpierw darmowe przerzuty lub przerzut wielu pustych.
            let other = usize::from(s.token_count(Token::Calculate))
                + usize::from(s.counter(Counter::Force));
            let reroll = failures(dice, a.rerolled[0], odds::conversions(s));
            let multi_lock =
                reroll.len() > 1 && s.token_count(Token::Lock { target: a.defender }) > 0;
            score(
                blank && !multi_lock && (eyes <= other || s.token_count(Token::Focus) > 1),
                32,
            )
        }
        ([Cost::Force(1)], [change, Step::AttackFlag(AttackFlag::Malice)]) if attack => {
            let penetrates = st.ship(a.defender).is_some_and(|target| {
                dice.iter().filter(|d| face_rank(**d) >= 2).count()
                    > usize::from(target.counter(Counter::Shields))
            });
            score(
                changes(std::slice::from_ref(change), dice)? && (eyes > 0 || penetrates),
                48,
            )
        }
        ([], [Step::Choose(options)]) if blank && options.iter().any(spend_blank) => {
            let target = if attack { a.defender } else { a.attacker };
            score(s.token_count(Token::Lock { target }) == 0, 15)
        }
        ([], [Step::Choose(_) | Step::If(_, _, _)]) => score(changes(steps, dice)?, 85),
        _ => None,
    }
}

pub(in crate::tactics) fn spend_blank(o: &icewing_core::ability::Opt) -> bool {
    matches!(o.cost.as_slice(), [Cost::DieResult(DieFace::Blank, 1)])
        && matches!(
            o.steps.as_slice(),
            [Step::Lock(LockOp::Acquire {
                who: ShipRef::This,
                ..
            })]
        )
}

/// Munitions Failsafe dopiero po dostępnych konwersjach i przerzutach.
pub(super) fn failsafe(st: &GameState, me: PlayerId, a: &Attack) -> Option<Decision> {
    if a.step != AttackStep::AttackerModifiesAttack
        || !matches!(a.weapon, rules::Weapon::Card { .. })
        || faces(st).iter().any(|&d| face_rank(d) >= 2)
    {
        return None;
    }
    let s = st.ship(a.attacker)?;
    for card in rules::ability::slots(s) {
        let Some(program) = rules::ability::program(st, s, card) else {
            continue;
        };
        for (i, spec) in program.abilities.iter().enumerate() {
            if spec.mode == Mode::May
                && spec.limit != Limit::Unlimited
                && spec.cost.is_empty()
                && spec.targets.is_empty()
                && matches!(
                    spec.steps.as_slice(),
                    [
                        Step::DiceCancel { .. },
                        Step::DiceCancel { .. },
                        Step::DiceCancel { .. },
                        Step::DiceCancel { .. },
                        Step::Recover(ShipRef::This, Res::ChargeOf(CardSel::Weapon), Num::N(1))
                    ]
                )
            {
                let action = Action::UseCardAbility {
                    ship: a.attacker,
                    card,
                    ability: i as u8,
                };
                if legal(st, me, &action) {
                    return Some(Decision::Play(action));
                }
            }
        }
    }
    None
}
