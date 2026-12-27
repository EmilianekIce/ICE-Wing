//! Kod per karta: piloci (krok P.13.5, PLAN.md P-D14 pkt 8): Aurra Sing, Maul.
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`):
//! `Content\SecondEdition\Standard\Pilots\Separatists\FiresprayClassPatrolCraft\AurraSing.cs`,
//! `Content\SecondEdition\Standard\Pilots\Scum\GauntletFighter\Maul.cs`; kodu C# nie kopiujemy.
//!
//! Obie karty budują w chwili wykonania listę zwykłych kroków słownika i wykonują ją jako
//! przebieg potomny (`Flow::Push`): pytania tak/nie (`May`), przeniesienia żetonów, wybór
//! statku, skutek koordynacji. Dzięki temu czekanie na gracza, zapis i `Undo` są tymi samymi
//! mechanizmami co w programach z danych; kod per karta czyta tylko `GameState` i przebieg.

use crate::ability::{
    Cmp, Cond, Ev, LockOp, MAX_LIST, Num, Res, ShipRef, ShipSet, Side, Step, TokenSel, TokenType,
};
use crate::geometry::ObjectId;
use crate::squad::Difficulty;
use crate::state::{ActionKind, GameState, Token};

use super::super::ability::eval::Env;
use super::super::ability::run::child;
use super::super::ability::steps_basic::Flow;
use super::super::tokens::{TokenColor, color};

/// Rodzaj żetonu programu dla żetonu stanu (namierzenie osobno: ma cel).
fn token_type(t: Token) -> Option<TokenType> {
    Some(match t {
        Token::Focus => TokenType::Focus,
        Token::Evade => TokenType::Evade,
        Token::Stress => TokenType::Stress,
        Token::Strain => TokenType::Strain,
        Token::Deplete => TokenType::Deplete,
        Token::Calculate => TokenType::Calculate,
        Token::Ion => TokenType::Ion,
        Token::Jam => TokenType::Jam,
        Token::Tractor => TokenType::Tractor,
        Token::Disarm => TokenType::Disarm,
        Token::Cloak => TokenType::Cloak,
        Token::ReinforceFore => TokenType::ReinforceFore,
        Token::ReinforceAft => TokenType::ReinforceAft,
        Token::Lock { .. } => return None,
    })
}

fn name(state: &GameState, id: ObjectId) -> String {
    state
        .ship(id)
        .map_or_else(|| format!("ship {id}"), |s| s.name.clone())
}

/// Aurra Sing (pilot): "Before you engage, you may spend 1 [Force] to choose 2 enemy ships at
/// range 0-1. Transfer any number of orange and red tokens between those two ships."
///
/// Cele i koszt są w danych; tu przeniesienia. Jak w FlyCasual (`AurraSing.cs`,
/// `SetupTokenDecisions`/`AskTransferToken`): migawka pomarańczowych i czerwonych żetonów obu
/// statków przed pierwszym przeniesieniem, najpierw pierwszego celu, potem drugiego; o każdy
/// żeton jedno pytanie tak/nie ("Transfer"/"Do Not Transfer"), więc pętli bez końca nie ma.
/// Czerwona połówka namierzenia (`RedTargetLockToken` w FC) leży u nas jako `Lock { target }`
/// na statku namierzającym: przeniesienie = jego namierzenie przechodzi na drugi cel (zerwanie
/// i zdobycie, jak przy `Lock(MoveAll ..)`); statku namierzającego nie trzeba wskazywać, jest
/// dopisywany jako kolejna grupa celów przebiegu.
pub(super) fn aurra_sing(state: &mut GameState, i: usize) -> Flow {
    let f = state.abilities.runs[i].clone();
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let (Some(a), Some(b)) = (env.ship(ShipRef::Target(0)), env.ship(ShipRef::Target(1))) else {
        return Flow::Next;
    };
    let mut targets = f.ctx.targets.clone();
    let mut steps = Vec::new();
    for (from, to, fi, ti) in [(a, b, 0u8, 1u8), (b, a, 1, 0)] {
        let Some(ship) = state.ship(from) else {
            continue;
        };
        for (&t, &n) in &ship.tokens {
            if !matches!(color(t), TokenColor::Orange | TokenColor::Red) {
                continue;
            }
            let Some(tt) = token_type(t) else {
                continue;
            };
            for _ in 0..n {
                let label = format!("Move {tt:?}: {} -> {}", name(state, from), name(state, to));
                steps.push(Step::May(
                    label,
                    vec![Step::Transfer {
                        from: ShipRef::Target(fi),
                        to: ShipRef::Target(ti),
                        sel: TokenSel::Kind(tt),
                        n: Num::N(1),
                    }],
                ));
            }
        }
        // Namierzenia na `from` (czerwone połówki), rosnąco po statku namierzającym.
        let lock = Token::Lock { target: from };
        for (&holder, h) in &state.ships {
            if holder == to || h.token_count(lock) == 0 {
                continue;
            }
            // Limit stanu: grupy celów przebiegu najwyżej `MAX_LIST`.
            let Ok(k) = u8::try_from(targets.len()) else {
                continue;
            };
            if targets.len() >= MAX_LIST {
                continue;
            }
            targets.push(vec![holder]);
            let label = format!(
                "Move lock of {}: {} -> {}",
                name(state, holder),
                name(state, from),
                name(state, to)
            );
            steps.push(Step::May(
                label,
                vec![
                    Step::Lock(LockOp::Break {
                        who: ShipRef::Target(k),
                        on: ShipRef::Target(fi),
                    }),
                    Step::Lock(LockOp::Acquire {
                        who: ShipRef::Target(k),
                        on: ShipRef::Target(ti),
                    }),
                ],
            ));
        }
    }
    if steps.is_empty() {
        return Flow::Next;
    }
    let mut c = child(&f, Vec::new(), chunked(steps));
    c.ctx.targets = targets;
    Flow::Push(Box::new(c))
}

/// Lista kroków w ramkach po najwyżej `MAX_LIST` (limit stanu `Frame::steps`): ostatni krok
/// ramki to `If(True, reszta)`, czyli kolejna ramka potomna.
fn chunked(mut steps: Vec<Step>) -> Vec<Step> {
    if steps.len() <= MAX_LIST {
        return steps;
    }
    let rest = steps.split_off(MAX_LIST - 1);
    steps.push(Step::If(Cond::True, chunked(rest), Vec::new()));
    steps
}

/// Maul (pilot): "While you perform a [Coordinate] action, if you choose a ship with an
/// initiative lower than yours, you may spend 1 [Force]. If you do, treat the action as white
/// and you may coordinate 1 additional friendly ship with an initiative lower than yours; each
/// friendly ship you coordinate this way gains 1 strain token."
///
/// Wyzwalacz (moment `Coordinated` statku karty), warunek inicjatywy i koszt Mocy są w danych.
/// Tu (FlyCasual `Maul.cs`: `TreatThisCoordinateActionAsWhite`, `SetCustomCoordinateMode`,
/// `AssignStrain`):
/// - "treat the action as white": koszt koloru koordynacji wraca (czerwona: -1 stres,
///   fioletowa: +1 Moc). Kolor z otwartego momentu `ActionPerformed` tej koordynacji; skutek
///   koordynacji z karty (bez akcji) nie ma koloru do zwrotu;
/// - "may coordinate 1 additional": pytanie tak/nie, wybór innego własnego statku w zasięgu
///   1-2 (RR COORDINATE) o niższej inicjatywie, skutek koordynacji (`Perform`, statek wykonuje
///   akcję albo rezygnuje) i 1 strain;
/// - koordynowany pierwszy statek dostaje 1 strain na końcu (FC po wykonaniu akcji).
///
/// Ponowne użycie na momencie koordynacji dodatkowej blokuje limit `PerRound` we wpisie karty
/// (koordynacja i tak jest raz na rundę, ACT-1).
pub(super) fn maul(state: &mut GameState, i: usize) -> Flow {
    let f = state.abilities.runs[i].clone();
    let me = f.src.ship;
    let color = state
        .abilities
        .moments
        .iter()
        .rev()
        .filter(|m| m.ev == Ev::ActionPerformed && m.subject == me)
        .find_map(|m| match m.action {
            Some((ActionKind::Coordinate, d)) => Some(d),
            _ => None,
        });
    let mut steps = Vec::new();
    match color {
        Some(Difficulty::Red) => {
            steps.push(Step::Remove(
                ShipRef::This,
                TokenSel::Kind(TokenType::Stress),
                Num::N(1),
            ));
        }
        Some(Difficulty::Purple) => {
            steps.push(Step::Recover(ShipRef::This, Res::Force, Num::N(1)));
        }
        _ => {}
    }
    let k = u8::try_from(f.ctx.targets.len()).unwrap_or(u8::MAX);
    let extra = ShipSet {
        side: Side::Friendly,
        other: true,
        range: Some((1, 2)),
        cond: Cond::All(vec![
            Cond::Initiative(ShipRef::Each, Cmp::Lt, Num::Initiative(ShipRef::This)),
            Cond::Not(Box::new(Cond::Is(ShipRef::Each, ShipRef::EvOther))),
        ]),
        ..ShipSet::default()
    };
    steps.push(Step::May(
        "Coordinate 1 more ship".into(),
        vec![
            Step::ChooseShips(extra),
            Step::Perform {
                who: ShipRef::This,
                action: ActionKind::Coordinate,
                target: Some(ShipRef::Target(k)),
                ignore_range: false,
            },
            Step::Gain(ShipRef::Target(k), TokenType::Strain, Num::N(1)),
        ],
    ));
    steps.push(Step::Gain(ShipRef::EvOther, TokenType::Strain, Num::N(1)));
    Flow::Push(Box::new(child(&f, Vec::new(), steps)))
}
