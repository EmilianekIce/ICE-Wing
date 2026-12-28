//! Skrypty RON dla `host --script` i `join --script`: lista kroków wykonywanych po kolei.
//!
//! Atak (krok 12b.6): `AttackRoll`, `DefenseRoll`, `EndDice`, `Modify(source: Token(Focus),
//! dice: [])`, `Reroll(source: Token(Lock(target: 2)), dice: [1])`, `SetFace(die: 0, face:
//! Crit)` / `SetAllFaces(Blank)` (ścianki rzutu bieżącego okna, żeby wynik nie zależał od
//! losu), `ApplyDamage` (obrażenia z `rules::outcome`), `Damage(ship: 2, hits: 1, crits: 0)`,
//! `Expose(ship)` oraz czekanie `WaitPhase(Activation)`, `WaitActivated(1)`,
//! `WaitAttack(RollDefense)`, `WaitNoAttack`. Liczby kości i obrażeń bierze rdzeń.
//!
//! Zdolności kart (krok P.13.1): `UseCard(ship: 1, card: Pilot, ability: 0)` (klik karty) i
//! `AbilityInput(Ships([2]))` (odpowiedź dla czekającego przebiegu: `Ships`, `Option(n)`,
//! `Number(n)`, `Card(..)`, `Token(..)`, `Yes`, `No`, `Done`).
//!
//! Przed każdym krokiem program czeka, aż sesja jest zgodna z peerem (`Live`), wszystkie
//! własne propozycje mają `Commit` i żaden własny rzut nie jest w toku. Dzięki temu
//! skrypt może odsłonić tarczę zaraz po jej zakryciu, a rzut kończy się przed kolejnym krokiem.
//!
//! ```ron
//! [
//!     Act(SpawnTestShip(owner: Host, size: Small, pose: (x: 0, y: -300000, heading: 0), name: "A")),
//!     WaitShips(2),
//!     Move(ship: 1, code: "s3"),
//!     Dial(ship: 1, code: "bl2"),
//!     Reveal(ship: 1),
//!     Roll(color: Red, count: 3),
//!     Index(n: 33),
//!     FirstPlayer,
//!     Act(NextPhase),
//!     Chat("gg"),
//!     WaitSeq(40),
//!     Sleep(200),
//!     Signal(Arrow(from: 1, to: 2)),
//! ]
//! ```

use icewing_core::action::{AbilityInput, Action};
use icewing_core::geometry::{Move, ObjectId, parse_code};
use icewing_core::signal::{CardSlot, Signal};
use icewing_core::state::{AttackStep, DieColor, DieFace, ModSource, Phase, PlayerId, RollSpec};
use serde::Deserialize;

/// Krok skryptu.
#[derive(Debug, Clone, Deserialize)]
pub enum Step {
    /// Dowolna akcja rdzenia w zapisie RON (`icewing_core::action::Action`).
    Act(Action),
    /// Manewr albo ruch z akcji z kodu modu (`s3`, `bl2`, `k4`, `r1l2` ...).
    Move {
        ship: ObjectId,
        code: String,
    },
    /// Zakrycie tarczy manewrem z kodu (sekret w `*.icesecret`).
    Dial {
        ship: ObjectId,
        code: String,
    },
    /// Odsłonięcie własnej tarczy.
    Reveal {
        ship: ObjectId,
    },
    /// Rzut kośćmi (wkład przeciwnika i ujawnienie automatycznie).
    Roll {
        color: DieColor,
        count: u8,
    },
    /// Losowy indeks `0..n`.
    Index {
        n: u32,
    },
    /// Host losuje misję po odkryciu obu eskadr, przed rzutem o pierwszeństwo.
    Mission,
    /// Rzut o pierwszego gracza rundy (krok 10c.1; wkład przeciwnika i ujawnienie automatycznie).
    FirstPlayer,
    Chat(String),
    /// Czekaj, aż `seq` stanu osiągnie wartość.
    WaitSeq(u64),
    /// Pierwszy gracz może być inny w każdej rundzie.
    WaitTurn(ObjectId),
    /// Czekaj, aż na macie będzie co najmniej tyle statków.
    WaitShips(u32),
    /// Pauza w milisekundach (sesja dalej działa).
    Sleep(u64),
    /// Wskazanie przeciwnikowi (`icewing_core::signal::Signal`, poza logiem).
    Signal(Signal),
    /// Czekaj, aż faza stanu będzie `phase`.
    WaitPhase(Phase),
    /// Czekaj, aż statek będzie zaktywowany (wykonał manewr albo pasował).
    WaitActivated(ObjectId),
    /// Czekaj, aż bieżący atak będzie w kroku `step`.
    WaitAttack(AttackStep),
    /// Czekaj, aż nie będzie ataku w toku.
    WaitNoAttack,
    /// Rzut kośćmi ataku bieżącego ataku (liczba z `rules::attack_dice`).
    AttackRoll,
    /// Rzut kośćmi obrony bieżącego ataku (liczba z `rules::defense_dice`).
    DefenseRoll,
    /// "Done" w oknie modyfikacji kości (`Action::EndDiceStep`).
    EndDice,
    /// Modyfikacja kości żetonem albo Mocą. Podaj indeks jednej kości albo pustą listę
    /// dla żetonu skupienia zmieniającego wszystkie oczy.
    Modify {
        source: ModSource,
        dice: Vec<u8>,
    },
    /// Przerzut kości z modyfikacji, np. z namierzenia (`RollSpec::ModReroll`).
    Reroll {
        source: ModSource,
        dice: Vec<u8>,
    },
    /// Ręczne ustawienie ścianki kości `die` rzutu modyfikowanego w tym oknie (`SetDieFace`;
    /// do skryptów, które mają dać znany wynik mimo losowych kości).
    SetFace {
        die: u8,
        face: DieFace,
    },
    /// To samo dla wszystkich kości rzutu okna.
    SetAllFaces(DieFace),
    /// "Apply damage" obrońcy: obrażenia z `rules::outcome` (kończy atak).
    ApplyDamage,
    /// Obrażenia poza atakiem: rzut `RollSpec::Damage` własnego statku.
    Damage {
        ship: ObjectId,
        hits: u8,
        crits: u8,
    },
    /// Odkrycie losowej zakrytej karty uszkodzeń własnego statku (`RollSpec::ExposeDamage`).
    Expose(ObjectId),
    /// Klik karty: zdolność `ability` karty `card` statku `ship` (`Action::UseCardAbility`).
    UseCard {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
    },
    /// Odpowiedź dla czekającego przebiegu zdolności (`Action::AbilityInput`).
    AbilityInput(AbilityInput),
    /// Rzut z karty (`RollSpec::Ability`; krok P.13.2): przebieg czeka na rzut właściciela.
    AbilityRoll {
        color: DieColor,
        count: u8,
    },
    /// Czekaj, aż przebieg zdolności będzie czekał na tego gracza (`Some`) albo na nikogo.
    WaitAbility(Option<PlayerId>),
    /// Każda strona skryptu czeka na swoją kolej po rzucie o rozstawienie.
    WaitObstacleTurn,
    AssignSecret(String),
    RevealCondition,
}

/// Co zrobić w sesji dla kroku.
pub enum Do {
    Propose(Action),
    Roll(RollSpec),
    Dial(ObjectId, icewing_core::geometry::Maneuver),
    Reveal(ObjectId),
    WaitSeq(u64),
    WaitTurn(ObjectId),
    WaitShips(u32),
    Sleep(u64),
    Signal(Signal),
    WaitPhase(Phase),
    WaitActivated(ObjectId),
    WaitAttack(AttackStep),
    WaitNoAttack,
    WaitAbility(Option<PlayerId>),
    WaitObstacleTurn,
    /// Kroki zależne od stanu w chwili wykonania (po `idle`).
    Combat(Step),
    AssignSecret(String),
    RevealCondition,
}

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    ron::from_str(text).map_err(|e| e.to_string())
}

impl Step {
    pub fn to_do(&self) -> Result<Do, String> {
        Ok(match self {
            Step::Act(a) => Do::Propose(a.clone()),
            Step::Move { ship, code } => match parse_code(code) {
                Ok(Move::Maneuver(maneuver)) => Do::Propose(Action::ExecuteManeuver {
                    ship: *ship,
                    maneuver,
                }),
                Ok(Move::Action(action_move)) => Do::Propose(Action::ExecuteActionMove {
                    ship: *ship,
                    action_move,
                }),
                Err(e) => return Err(format!("zły kod ruchu {code}: {e:?}")),
            },
            Step::Dial { ship, code } => match parse_code(code) {
                Ok(Move::Maneuver(m)) => Do::Dial(*ship, m),
                Ok(Move::Action(_)) => return Err(format!("{code} to nie manewr z tarczy")),
                Err(e) => return Err(format!("zły kod manewru {code}: {e:?}")),
            },
            Step::Reveal { ship } => Do::Reveal(*ship),
            Step::Roll { color, count } => Do::Roll(RollSpec::Dice {
                color: *color,
                count: *count,
            }),
            Step::Index { n } => Do::Roll(RollSpec::Index { n: *n }),
            Step::Mission => Do::Roll(RollSpec::Mission),
            Step::FirstPlayer => Do::Roll(RollSpec::FirstPlayer),
            Step::Chat(text) => Do::Propose(Action::Chat { text: text.clone() }),
            Step::WaitSeq(n) => Do::WaitSeq(*n),
            Step::WaitTurn(id) => Do::WaitTurn(*id),
            Step::WaitShips(n) => Do::WaitShips(*n),
            Step::Sleep(ms) => Do::Sleep(*ms),
            Step::Signal(s) => Do::Signal(*s),
            Step::WaitPhase(p) => Do::WaitPhase(*p),
            Step::WaitActivated(ship) => Do::WaitActivated(*ship),
            Step::WaitAttack(a) => Do::WaitAttack(*a),
            Step::WaitNoAttack => Do::WaitNoAttack,
            Step::EndDice => Do::Propose(Action::EndDiceStep),
            Step::Modify { source, dice } => Do::Propose(Action::ModifyDice {
                source: *source,
                dice: dice.clone(),
            }),
            Step::Reroll { source, dice } => Do::Roll(RollSpec::ModReroll {
                source: *source,
                dice: dice.clone(),
            }),
            Step::Damage { ship, hits, crits } => Do::Roll(RollSpec::Damage {
                ship: *ship,
                hits: *hits,
                crits: *crits,
            }),
            Step::Expose(ship) => Do::Roll(RollSpec::ExposeDamage { ship: *ship }),
            Step::UseCard {
                ship,
                card,
                ability,
            } => Do::Propose(Action::UseCardAbility {
                ship: *ship,
                card: *card,
                ability: *ability,
            }),
            Step::AssignSecret(key) => Do::AssignSecret(key.clone()),
            Step::RevealCondition => Do::RevealCondition,
            Step::AbilityInput(input) => Do::Propose(Action::AbilityInput {
                input: input.clone(),
            }),
            Step::AbilityRoll { color, count } => Do::Roll(RollSpec::Ability {
                color: *color,
                count: *count,
            }),
            Step::WaitAbility(p) => Do::WaitAbility(*p),
            Step::WaitObstacleTurn => Do::WaitObstacleTurn,
            Step::AttackRoll
            | Step::DefenseRoll
            | Step::ApplyDamage
            | Step::SetFace { .. }
            | Step::SetAllFaces(_) => Do::Combat(self.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mission_uses_a_shared_roll_before_first_player() {
        let steps = parse("[Mission, FirstPlayer]").unwrap();
        assert!(matches!(steps[0].to_do(), Ok(Do::Roll(RollSpec::Mission))));
        assert!(matches!(
            steps[1].to_do(),
            Ok(Do::Roll(RollSpec::FirstPlayer))
        ));
    }

    #[test]
    fn parses_combat_steps() {
        let steps = parse(
            r#"[
                WaitPhase(Engagement),
                WaitActivated(2),
                Act(Engage(ship: 1, target: 2)),
                AttackRoll,
                WaitAttack(AttackerModifiesAttack),
                Reroll(source: Token(Lock(target: 2)), dice: [1]),
                SetFace(die: 0, face: Focus),
                SetAllFaces(Blank),
                Modify(source: Token(Focus), dice: []),
                Modify(source: Force, dice: [0]),
                EndDice,
                DefenseRoll,
                ApplyDamage,
                Damage(ship: 2, hits: 1, crits: 0),
                Expose(2),
                WaitNoAttack,
                UseCard(ship: 1, card: Pilot, ability: 0),
                AbilityInput(Ships([2])),
                AbilityInput(Option(1)),
                AbilityInput(Yes),
                AbilityRoll(color: Red, count: 2),
                WaitAbility(Some(Guest)),
            ]"#,
        )
        .unwrap();
        assert_eq!(steps.len(), 22);
        for s in &steps {
            s.to_do().unwrap();
        }
    }

    #[test]
    fn parses_example() {
        let steps = parse(
            r#"[
                Act(SpawnTestShip(owner: Host, size: Small, pose: (x: 0, y: -300000, heading: 0), name: "A")),
                Act(SetPhase(phase: Planning, round: 1)),
                WaitShips(2),
                Move(ship: 1, code: "s3"),
                Move(ship: 1, code: "r1l2"),
                Dial(ship: 1, code: "bl2"),
                Reveal(ship: 1),
                Roll(color: Red, count: 3),
                Index(n: 33),
                FirstPlayer,
                Act(NextPhase),
                Act(Engage(ship: 1, target: 2)),
                Act(Pass(ship: 1)),
                Chat("gg"),
                WaitSeq(40),
                Sleep(200),
                Signal(Spot(x: 1000, y: -2000)),
                Signal(Ship(ship: 1)),
                Signal(Arrow(from: 1, to: 2)),
                Signal(Card(ship: 1, card: Upgrade(0))),
                Signal(Card(ship: 1, card: Pilot)),
                Signal(Segment(ax: 0, ay: 0, bx: 100000, by: 0)),
            ]"#,
        )
        .unwrap();
        assert_eq!(steps.len(), 22);
        for s in &steps {
            s.to_do().unwrap();
        }
        assert!(
            Step::Dial {
                ship: 1,
                code: "r1l2".into()
            }
            .to_do()
            .is_err()
        );
    }
}
