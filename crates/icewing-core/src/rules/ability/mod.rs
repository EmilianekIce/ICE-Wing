//! Silnik zdolności kart v2: wykonanie programów kart (krok P.13.1, PLAN.md P-D14 pkt 4-6, 9).
//!
//! Pochodzenie: słownik wyzwalaczy, warunków i części zdolności wzorowany na systemie
//! parametrycznym FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c)
//! 2018 Sandrem; `NOTICE`): `Abilities\TemplateAbilities\TriggeredAbility.cs`, `Triggers\*.cs`,
//! `AbilityParts\*.cs`, `Abilities\GenericAbility.cs`; kodu C# nie kopiujemy. Różnice (P-D14):
//! zdolność w trakcie rozpatrywania leży w stanie gry jako stos przebiegów (`AbilityRuntime`),
//! gracz nie jest o nic pytany, dopóki nie kliknie karty (`May`), a okna otwiera tylko
//! przebieg, który czeka na jego wejście.
//!
//! Podmoduły: [`moments`] zapis i zamykanie momentów, chwile (`When`), obowiązki `Must`;
//! [`eval`] wyrażenia; [`run`] stos przebiegów, wejścia graczy; [`steps_basic`] kroki i koszty
//! zakresu P.13.1. Zakres P.13.1 sprawdza [`supported`]: zdolność spoza zakresu daje
//! `AbilityDeny::NotImplemented` (klik) albo jest pomijana (obowiązek); karta zostaje ręczna.
//!
//! Format: wszystkie typy w stanie (postcard), nowe warianty i pola tylko na końcu.

pub(crate) mod equipment;
pub(crate) mod eval;
pub(crate) mod hooks;
pub(crate) mod moments;
pub(crate) mod run;
pub(crate) mod steps_action;
pub(crate) mod steps_basic;
pub(crate) mod steps_card;
pub(crate) mod steps_damage;
pub(crate) mod steps_dice;
pub(crate) mod steps_lock;
pub(crate) mod steps_move;

use serde::{Deserialize, Serialize};

use crate::ability::{
    AbilitySpec, CardProgram, CardSel, Cond, Cost, Ev, Limit, Mode, Num, Opt, Res, SetRef, ShipRef,
    ShipSet, Step, TokenSel, TokenType, When, Window,
};
use crate::action::{AbilityDeny, AbilityInput, Action, ActionError};
use crate::geometry::{Maneuver, ObjectId};
use crate::signal::CardSlot;
use crate::squad::Difficulty;
use crate::state::{ActionKind, GameState, Phase, PlayerId, Ship, Token};

use super::Effects;

pub use hooks::shared_tokens;
pub use moments::closes_moments;
pub(crate) use run::{
    action_done, bonus_engaged, reroll_source, reroll_wait, roll_allowed, roll_committed,
    roll_revealed,
};
pub use run::{attack_grant, blocks_attack, grant_for};
pub use steps_damage::{RepairChoices, repair_choices};
pub use steps_dice::only_bonus_weapon;
pub use steps_move::{bank_decloak, decloak_options, pending_decloak};

/// Najwięcej ramek na stosie przebiegów (P-D14 pkt 4).
pub const MAX_RUNS: usize = 16;
/// Najwięcej otwartych momentów (P-D14 pkt 4; najstarsze odpadają).
pub const MAX_MOMENTS: usize = 64;
/// Najwięcej zapisów limitów użyć.
pub const MAX_USED: usize = 256;
/// Najwięcej obowiązków w kolejce (P-D14 pkt 6; nadmiar = `Event::AbilityOverflow`).
pub const MAX_QUEUE: usize = 64;

/// Zdolność: statek, karta i indeks w `CardProgram::abilities` aktywnej strony karty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AbilityRef {
    pub ship: ObjectId,
    pub card: CardSlot,
    pub ability: u8,
}

/// Manewr momentu (`DialRevealed`, `ManeuverExecuted`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MomentManeuver {
    pub maneuver: Maneuver,
    pub difficulty: Difficulty,
    /// Wykonany w pełni (przy odsłonięciu: `false`).
    pub full: bool,
}

/// Zdarzenie zapisane jako moment (P-D14 pkt 5): zdolność `May` z `When::Event` da się
/// kliknąć, dopóki moment jest otwarty i nieużyty przez tę zdolność.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    /// Numer kolejny momentu w partii.
    pub id: u32,
    pub ev: Ev,
    /// Podmiot zdarzenia (`ShipRef::Ev`).
    pub subject: ObjectId,
    /// Drugi statek zdarzenia (`ShipRef::EvOther`).
    pub other: Option<ObjectId>,
    pub token: Option<Token>,
    /// Łączna liczba obrażeń lub żetonów jednego rodzaju w zdarzeniu.
    pub event_count: u16,
    pub maneuver: Option<MomentManeuver>,
    pub action: Option<(ActionKind, Difficulty)>,
    /// Zdolności, które już użyły tego momentu (limit liczy zdolność, nie kartę).
    pub used: Vec<AbilityRef>,
    /// Odkryta karta uszkodzeń w zdarzeniu (`DamageCardDealt`; przy `AttackEnd`/`Defended`:
    /// obrońca dostał odkrytą kartę w tym ataku; krok P.13.2).
    pub faceup: bool,
    /// Atak zdarzenia (`AttackDeclared`, `AttackHit`, `AttackMissed`, `AttackEnd`,
    /// `Defended`): stan ataku z chwili zdarzenia (fakty dla `Cond::Attack`; krok P.13.3).
    pub fight: Option<Box<crate::state::Attack>>,
    /// Obrońca dostał w tym ataku kartę uszkodzeń (`Cond::Attack::card_dealt`; krok P.13.3).
    pub dealt: bool,
    /// Urządzenie położone przez statek. Nie jest drugim statkiem zdarzenia.
    pub device: Option<ObjectId>,
    /// Bombę przypisujemy graczowi nawet po usunięciu jej nosiciela.
    pub bomb_owner: Option<PlayerId>,
    /// Statek zniszczony w chwili zdarzenia (również obrońca na końcu ataku).
    pub destroyed: Option<ObjectId>,
    /// Karty pasujące do zniszczonego podmiotu tuż przed zdjęciem statku.
    /// Po zdjęciu nie da się już zmierzyć odległości ani ustalić strony.
    pub destroyed_for: Vec<AbilityRef>,
    /// Akcja zdarzenia była akcją kroku Perform Action.
    pub in_action_step: bool,
    pub acted_stressed: bool,
    pub pilot_damage: bool,
    /// Namierzenia nosiciela w chwili startu, także przed zdjęciem nosiciela.
    pub carrier_locks: Vec<ObjectId>,
    pub deployed: bool,
    pub crossed_obstacle: bool,
    pub passed_obstacle: bool,
    /// Przelot zapisany w chwili ruchu, przed kolejnymi zmianami pozycji.
    pub crossed: Vec<ObjectId>,
}

/// Zapis użycia zdolności dla limitów `PerPhase`/`PerRound`/`PerGame`/`PerMoment` (poza
/// zdarzeniami: okno albo faza to jedno wystąpienie w fazie).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub src: AbilityRef,
    pub limit: Limit,
    pub round: u16,
    pub phase: Phase,
    /// Atak (numer wpisu `Engage`), w którego oknie użyto zdolności; 0 = poza atakiem
    /// (krok P.13.3: `PerMoment` w oknie ataku = raz na atak).
    pub attack: u64,
}

/// Kontekst przebiegu: cele, dane momentu, wybory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCtx {
    /// Tylko na czas obliczania reguły biernej. Nie jest częścią zapisu przebiegu.
    #[serde(skip)]
    pub(crate) affected: Option<ObjectId>,
    /// Wyłącznie pomiar przed wyborem celu. Drugi obrys zakłada spełnienie
    /// warunku paska celu, bez odpytywania konkretnych statków.
    #[serde(skip)]
    pub(crate) assume_target_bar: bool,
    /// Odległość do wybuchu sprawdzamy przed zdjęciem żetonu.
    pub device_reviewer: Option<ObjectId>,
    /// Grupy celów: `targets` zdolności, potem kolejne `ChooseShips`; `Target(i)` = pierwszy
    /// statek grupy `i`, `ForEach(Targets)` = wszystkie.
    pub targets: Vec<Vec<ObjectId>>,
    pub ev: Option<ObjectId>,
    pub ev_other: Option<ObjectId>,
    pub ev_token: Option<Token>,
    pub event_count: u16,
    pub maneuver: Option<MomentManeuver>,
    pub action: Option<(ActionKind, Difficulty)>,
    /// Rodzaj i obecność na pasku ostatniej udanej akcji z GrantAction.
    pub granted: Option<(ActionKind, bool)>,
    pub attempted: bool,
    pub obstacle: Option<ObjectId>,
    pub granted_target: Option<ObjectId>,
    pub group_action: Option<(ObjectId, crate::squad::BarKind)>,
    /// Bieżący element `ForEach`.
    pub each: Option<ObjectId>,
    /// Liczba z `ChooseNumber`.
    pub chosen: Option<u8>,
    pub guess: Option<Maneuver>,
    /// Karta z `ChooseCard`.
    pub stored_card: Option<(ObjectId, u8)>,
    pub card: Option<(ObjectId, CardSlot)>,
    /// Moment, z którego wyszła zdolność (zapis "użyte" przy rozpoczęciu).
    pub moment: Option<u32>,
    /// Ścianki rzutu kroku `Roll` (krok P.13.2).
    pub rolled: Vec<crate::state::DieFace>,
    /// Odkryta karta uszkodzeń w zdarzeniu momentu (`Cond::Attack { faceup_dealt }`).
    pub faceup: bool,
    /// (atakujący, obrońca) ataku z momentu (`AttackEnd`/`Defended`, krok P.13.2; zdarzenia
    /// ataku, krok P.13.3): `Attacker` i `Defender` także po ataku.
    pub attack: Option<(ObjectId, ObjectId)>,
    /// Stan ataku z momentu (krok P.13.3; `Cond::Attack` i `ArcSel::AttackArc` po ataku).
    pub fight: Option<Box<crate::state::Attack>>,
    /// Obrońca dostał w ataku z momentu kartę uszkodzeń (krok P.13.3).
    pub dealt: bool,
    /// Urządzenie położone przez statek. Nie jest drugim statkiem zdarzenia.
    pub device: Option<ObjectId>,
    /// Bombę przypisujemy graczowi nawet po usunięciu jej nosiciela.
    pub bomb_owner: Option<PlayerId>,
    /// Utrwalony wynik zniszczenia z momentu, także po zdjęciu obrońcy.
    pub destroyed: Option<ObjectId>,
}

/// Zwykłą przyznaną akcję można pominąć. Przy Pinpoint Tractor Array gracz
/// zapłacił już koszt i musi dokończyć obrót przed ewentualnym ruchem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grant {
    Optional,
    Pinpoint { move_after: bool },
}

/// Na co czeka przebieg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    /// Cel zdolności (`Frame::targets[0]`).
    Targets,
    /// `ChooseShips`.
    Ships(ShipSet),
    /// `Choose`/`ChooseBy`.
    Option(Vec<Opt>),
    /// `May`: tak/nie, kroki po "tak".
    YesNo(Vec<Step>),
    /// `ChooseNumber`: 0..=max.
    Number(u8),
    /// `ChooseCard`: karta statku `ship` z listy.
    Card {
        ship: ObjectId,
        cards: Vec<CardSlot>,
    },
    /// Żeton do zdjęcia (`Remove`, `Transfer` do `to`) albo wydania (`pay`), gdy pasuje kilka
    /// rodzajów; `left` = ile jeszcze.
    Token {
        ship: ObjectId,
        sel: TokenSel,
        left: u8,
        pay: bool,
        to: Option<ObjectId>,
    },
    /// Akcja przyznana statkowi (`GrantAction`, koordynacja z `Perform`): właściciel statku
    /// wykonuje pasującą `PerformAction` albo `Done` (krok P.13.2). `None` = dowolna, `Some([])` = brak pasujących akcji.
    Action {
        ship: ObjectId,
        kinds: Option<Vec<crate::squad::BarKind>>,
        color: Option<Difficulty>,
        even_stressed: bool,
        gain_on_attempt: Option<TokenType>,
        grant: Grant,
    },
    /// Rzut z karty: `RollCommit(RollSpec::Ability)` właściciela karty; `roll` = rzut w toku.
    Roll {
        color: crate::state::DieColor,
        count: u8,
        roll: Option<crate::state::RollId>,
    },
    /// Obrażenia z karty: rzut `RollSpec::Damage` właściciela statku z tymi liczbami.
    Damage {
        ship: ObjectId,
        hits: u8,
        crits: u8,
        roll: Option<crate::state::RollId>,
    },
    /// Odkrycie kart uszkodzeń: `left` rzutów `RollSpec::ExposeDamage` właściciela statku.
    Expose {
        ship: ObjectId,
        left: u8,
        roll: Option<crate::state::RollId>,
    },
    /// Koszt `ChargeOf(Upgrade{..})` przy kilku pasujących kartach: wybiera właściciel statku.
    PayCard {
        ship: ObjectId,
        cards: Vec<CardSlot>,
        n: u8,
    },
    /// Przerzut z karty (krok P.13.3, `Step::DiceReroll`): właściciel karty wysyła
    /// `RollCommit(RollSpec::ModReroll { source: ModSource::Card { .. }, dice })` z najwyżej
    /// `max` kośćmi bieżącego okna o wynikach z `faces` (puste = dowolne) albo `Done`; `roll`
    /// = przerzut w toku.
    Reroll {
        min: u8,
        max: u8,
        faces: Vec<crate::state::DieFace>,
        roll: Option<crate::state::RollId>,
    },
    /// Atak dodatkowy (krok P.13.3, `Step::BonusAttack`): właściciel statku `ship` wysyła
    /// `Engage` zgodne z ograniczeniami (broń, cel, łuk, `fresh`) albo `Done`; `started` = numer
    /// wpisu `Engage` ataku w toku (przebieg idzie dalej po jego końcu).
    Attack {
        ship: ObjectId,
        weapon: crate::ability::WeaponSel,
        target: Option<ObjectId>,
        arc: Option<crate::ability::ArcSel>,
        fresh: crate::ability::Fresh,
        started: Option<u64>,
    },
    /// Wejście dla kodu per karta (krok P.13.5, `rules\cards`): statek i dana karty (np.
    /// identyfikator karty stanu).
    Special {
        id: crate::rules::cards::SpecialId,
        ship: ObjectId,
        data: u32,
    },
    /// Odkrytą kartę wskazuje właściciel statku. Wśród kilku zakrytych
    /// losuje przez `RollSpec::Index`, także gdy ma wybór obu rodzajów.
    Repair {
        ship: ObjectId,
        what: crate::ability::RepairSel,
        roll: Option<crate::state::RollId>,
    },
    /// Właściciel tarczy potwierdza jej treść zwykłym DialReveal.
    ShowDial {
        ship: ObjectId,
    },
    /// Potwierdzenie wyniku przed wykonaniem pozostałych kroków karty.
    DiceReview {
        ship: ObjectId,
        color: crate::state::DieColor,
        /// Kość przerzucona już przez Grudge. Kolejny zwykły przerzut
        /// (Lando) jej nie obejmuje, ponowienie rzutu Hana obejmuje.
        rerolled: Option<u8>,
    },
    Inspect {
        ship: ObjectId,
        n: u32,
        roll: Option<crate::state::RollId>,
    },
    DevicePosition(crate::geometry::device::DeviceKind),
    MoveReview {
        ship: ObjectId,
        obstacle: Option<ObjectId>,
    },
    StartingDamage {
        ship: ObjectId,
    },
    Illicit {
        reveal: bool,
    },
    GuessDial {
        ship: ObjectId,
    },
    Recommit {
        ship: ObjectId,
    },
    /// Karta dotyczy tylko części pasujących kości. Gracz wskazuje ich indeksy.
    Dice {
        face: crate::state::DieFace,
        count: u8,
    },
    /// Odkryty zamiennik karty rozdawanej bezpośrednio. Tożsamość
    /// ustalamy z obu wkładów dopiero po decyzji o zastąpieniu karty.
    DealFaceup {
        ship: ObjectId,
        n: u32,
        roll: Option<crate::state::RollId>,
    },
}

/// Ramka stosu przebiegów: płaska lista kosztów i kroków z licznikiem (P-D14 pkt 4). Listy
/// zagnieżdżone (`If`, `ForEach`, `Choose`, `May`) to ramki potomne; ramka `root` to początek
/// jednej zdolności.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub src: AbilityRef,
    /// Właściciel karty.
    pub owner: PlayerId,
    pub root: bool,
    pub mode: Mode,
    pub ctx: RunCtx,
    /// Cele zdolności jeszcze do wskazania (tylko ramka `root`, przed kosztem).
    pub targets: Vec<ShipSet>,
    /// Koszt opłacony (sprawdzony w całości) i użycie zapisane (ramka `root`).
    pub started: bool,
    pub cost: Vec<Cost>,
    pub steps: Vec<Step>,
    /// Pozycja: `cost[pc]`, potem `steps[pc - cost.len()]`.
    pub pc: u8,
    /// Pozostałe elementy `ForEach` (ramka pętli).
    pub each: Vec<ObjectId>,
    /// Gracz, na którego czeka ramka, i na co.
    pub wait: Option<(PlayerId, Wait)>,
}

impl Frame {
    pub(super) fn current_step(&self) -> Option<&Step> {
        self.steps
            .get(usize::from(self.pc).checked_sub(self.cost.len())?)
    }

    /// Odróżnia ruch za żeton od obrotu właściciela oraz od zwykłej akcji.
    pub fn tractor_move(&self) -> bool {
        self.root
            && (self.src.card == CardSlot::Tractor || self.steps == [Step::PinpointTractorArray])
            && matches!(self.wait, Some((_, Wait::Option(_))))
    }
}

/// Stan silnika zdolności w `GameState::abilities` (P-D14 pkt 4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityRuntime {
    pub(crate) loans: Vec<equipment::Loan>,
    pub illicit: std::collections::BTreeMap<ObjectId, crate::state::Digest>,
    /// Stos przebiegów; wierzch na końcu.
    pub runs: Vec<Frame>,
    /// Otwarte momenty, najstarszy pierwszy.
    pub moments: Vec<Moment>,
    pub used: Vec<Used>,
    /// Faza świeżo rozpoczęta: żaden krok przebiegu gry jej jeszcze nie zamknął ("at the start
    /// of the ... Phase").
    pub phase_start: bool,
    /// Następny numer momentu.
    pub next_moment: u32,
    /// Obowiązki czekające na start, w kolejności (startują po kolei, gdy stos jest pusty).
    pub queue: Vec<Queued>,
    /// Sprzątanie początku fazy końcowej odłożone do rozpatrzenia obowiązków "at the start of
    /// the End Phase" (RR END PHASE: zdolności przed zdjęciem żetonów; rules-notes p. 1).
    pub deferred_end: bool,
    /// Reguły czasowe (`Step::Timed`, krok P.13.2: zapis i wygaśnięcie; haki liczy P.13.4).
    pub timed: Vec<TimedRule>,
    /// Skutki odroczone (`Step::Later`), uruchamiane w swojej chwili jak obowiązki.
    pub delayed: Vec<Delayed>,
    /// Następny identyfikator przypisania karty stanu (`ShipCondition::id`).
    pub next_condition: u32,
    pub damage_review: Option<super::review::Review>,
    /// (runda, faza), w której obowiązki końca fazy już ruszyły (raz na przejście).
    pub phase_end_done: Option<(u16, Phase)>,
    /// RR TRACTOR: liczy się pierwsze osiągnięcie progu w rundzie, nawet
    /// jeżeli żeton został później zdjęty albo przekazany.
    pub(crate) tractored_this_round: std::collections::BTreeSet<ObjectId>,
}

/// Obowiązek w kolejce: zdolność, właściciel, kontekst z chwili zdarzenia; `steps` = skutek
/// odroczony (`Later`) zamiast programu karty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queued {
    pub src: AbilityRef,
    pub owner: PlayerId,
    pub ctx: RunCtx,
    pub steps: Option<Vec<Step>>,
}

/// Reguła czasowa w toku (`Step::Timed`): hak, wartość (już przemnożona przez `per`), statek,
/// koniec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimedRule {
    pub src: AbilityRef,
    pub ship: ObjectId,
    pub hook: crate::ability::Hook,
    pub value: i32,
    pub until: crate::ability::Until,
}

/// Skutek odroczony (`Step::Later`): chwila i kroki z kontekstem przebiegu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delayed {
    pub src: AbilityRef,
    pub owner: PlayerId,
    pub ctx: RunCtx,
    pub at: When,
    pub steps: Vec<Step>,
}

/// Najwięcej reguł czasowych i skutków odroczonych naraz.
pub const MAX_TIMED: usize = 64;

impl AbilityRuntime {
    pub(crate) fn resetting_dial(&self, ship: ObjectId) -> bool {
        self.runs
            .last()
            .is_some_and(|f| matches!(f.wait,Some((_,Wait::Recommit{ship:id})) if id==ship))
    }

    pub(crate) fn showing_dial(&self, ship: ObjectId) -> bool {
        self.runs
            .last()
            .is_some_and(|f| matches!(f.wait, Some((_, Wait::ShowDial{ship:id})) if id==ship))
    }

    pub(crate) fn repair_target(&self) -> Option<ObjectId> {
        match self.runs.last()?.wait.as_ref()? {
            (_, Wait::Repair { ship, .. }) => Some(*ship),
            _ => None,
        }
    }

    pub(crate) fn repair_roll(&self) -> Option<crate::state::RollId> {
        match self.runs.last()?.wait.as_ref()? {
            (_, Wait::Repair { roll, .. }) => *roll,
            _ => None,
        }
    }

    /// Stan bieżącej decyzji po odczycie zapisu i po przeplatanym Undo.
    pub(crate) fn repair_valid(&self, state: &GameState) -> bool {
        let Some(frame) = self.runs.last() else {
            return true;
        };
        let Some((owner, Wait::Repair { ship, what, roll })) = frame.wait.as_ref() else {
            return true;
        };
        let Some(Step::Repair {
            who,
            what: expected,
        }) = frame.current_step()
        else {
            return false;
        };
        let env = eval::Env {
            st: state,
            src: frame.src,
            owner: frame.owner,
            ctx: &frame.ctx,
        };
        if expected != what || env.ship(*who) != Some(*ship) {
            return false;
        }
        let cards = repair_choices(state, *ship, *what);
        state.ship(*ship).is_some_and(|s| s.owner == *owner)
            && !state.rolls.values().any(|p| {
                matches!(
                    p.spec,
                    crate::state::RollSpec::Damage { ship: target, .. }
                    | crate::state::RollSpec::ExposeDamage { ship: target } if target == *ship
                )
            })
            && cards.faceup.len() + cards.facedown.len() > 1
            && roll.is_none_or(|id| {
                cards.facedown.len() > 1
                    && state.rolls.get(&id).is_some_and(|p| {
                        p.owner == *owner
                            && matches!(p.spec, crate::state::RollSpec::Index { n }
                        if n as usize == cards.facedown.len())
                    })
            })
    }

    /// Odkrytej karty nie można zakryć, zanim rozliczy własny skutek.
    pub(crate) fn damage_pending(&self, ship: ObjectId, card: u8) -> bool {
        self.runs
            .iter()
            .map(|f| f.src)
            .chain(self.queue.iter().map(|q| q.src))
            .chain(self.timed.iter().map(|t| t.src))
            .chain(self.delayed.iter().map(|d| d.src))
            .any(|src| src.ship == ship && src.card == CardSlot::Damage(card))
    }

    /// Przebieg w toku albo obowiązek w kolejce.
    pub fn busy(&self) -> bool {
        !self.runs.is_empty() || !self.queue.is_empty()
    }

    /// Indeksy kart za usuniętą kartą przesuwają się razem z nią w historii użyć
    /// i w oczekujących efektach. Samo zakrycie karty nie przesuwa indeksów.
    pub(crate) fn damage_removed(&mut self, ship: ObjectId, card: u8) {
        let shift = |src: &mut AbilityRef| {
            if src.ship == ship
                && let CardSlot::Damage(i) = &mut src.card
            {
                if *i == card {
                    return false;
                }
                if *i > card {
                    *i -= 1;
                }
            }
            true
        };
        self.used.retain_mut(|u| shift(&mut u.src));
        for moment in &mut self.moments {
            moment.used.retain_mut(shift);
            moment.destroyed_for.retain_mut(shift);
        }
        for src in self
            .runs
            .iter_mut()
            .map(|f| &mut f.src)
            .chain(self.queue.iter_mut().map(|q| &mut q.src))
            .chain(self.timed.iter_mut().map(|t| &mut t.src))
            .chain(self.delayed.iter_mut().map(|d| &mut d.src))
        {
            shift(src);
        }
    }

    /// Statek przebiegu czekającego na gracza.
    pub fn waiting(&self) -> Option<(ObjectId, PlayerId)> {
        self.runs
            .iter()
            .rev()
            .find_map(|f| f.wait.as_ref().map(|(p, _)| (f.src.ship, *p)))
    }
}

/// Wyłącznie publiczne dane eskadry. Wybrany klucz nie wychodzi poza
/// plik sekretów gracza do chwili wyposażenia karty.
pub fn illicit_options(
    state: &GameState,
    id: ObjectId,
) -> impl Iterator<Item = &crate::squad::UpgradeCard> {
    state
        .ship(id)
        .and_then(|s| s.card.as_ref())
        .into_iter()
        .flat_map(|card| {
            card.upgrades
                .iter()
                .filter(|u| u.card.xws == "razorcrest")
                .flat_map(|u| u.illicit_options.iter())
                .filter(|o| !card.upgrades.iter().any(|u| u.card.xws == o.card.xws))
        })
}

/// Program aktywnej strony karty `slot` statku; karta stanu bierze program z kart dodatkowych
/// gracza, który ją przypisał (`PlayerState::extras`).
pub fn program<'a>(
    state: &'a GameState,
    ship: &'a Ship,
    slot: CardSlot,
) -> Option<&'a CardProgram> {
    let card = ship.card.as_ref();
    match slot {
        CardSlot::Pilot => Some(&card?.program),
        // Te programy działają na nosicielu. Samodzielny prom ich nie używa.
        CardSlot::ShipAbility
            if matches!(
                card?.ship_ability_name.as_deref(),
                Some("Comms Shuttle" | "Locked and Loaded")
            ) =>
        {
            None
        }
        CardSlot::ShipAbility => Some(&card?.ship_program),
        CardSlot::Upgrade(i) => {
            let u = card?.upgrades.get(usize::from(i))?;
            Some(if ship.flipped.contains(&i) {
                &u.program_b
            } else {
                &u.program
            })
        }
        CardSlot::Condition(id) => {
            let c = ship.conditions.iter().find(|c| c.id == id)?;
            state
                .player(c.from)
                .extras
                .iter()
                .find(|x| x.xws == c.xws)
                .map(|x| &x.program)
        }
        // Krok P.13.5: odkryta karta uszkodzeń (zakryta nie działa).
        CardSlot::Damage(i) => {
            let c = ship.damage.get(usize::from(i)).filter(|c| c.faceup)?;
            Some(super::damage::program(c.kind?))
        }
        CardSlot::Obstacle(_) | CardSlot::Device(_) | CardSlot::Tractor => None,
    }
}

/// Źródło okna przed rozliczeniem ruchu. Bez sprawdzania dostępności
/// i kosztu – gracz decyduje o kliknięciu karty, jak w oknach walki.
pub(super) fn movement_window(st: &GameState, id: ObjectId, window: Window) -> Option<AbilityRef> {
    let ship = st.ship(id)?;
    iter_slots(ship).find_map(|card| {
        let i = program(st, ship, card)?
            .abilities
            .iter()
            .position(|a| a.when == When::Window(window))?;
        Some(AbilityRef {
            ship: id,
            card,
            ability: i as u8,
        })
    })
}

/// Zdolność ze stanu.
pub(crate) fn spec(state: &GameState, r: AbilityRef) -> Option<&AbilitySpec> {
    program(state, state.ship(r.ship)?, r.card)?
        .abilities
        .get(usize::from(r.ability))
}

/// Karty statku z programem, w stałej kolejności (P-D14 pkt 6): pilot, zdolność statku,
/// ulepszenia po indeksie, karty stanu po indeksie, odkryte karty uszkodzeń z programem po
/// indeksie (krok P.13.5).
pub fn slots(ship: &Ship) -> Vec<CardSlot> {
    iter_slots(ship).collect()
}

fn iter_slots(ship: &Ship) -> impl Iterator<Item = CardSlot> + '_ {
    let base = ship.card.iter().flat_map(|card| {
        [CardSlot::Pilot, CardSlot::ShipAbility].into_iter().chain(
            card.upgrades
                .iter()
                .enumerate()
                .filter(|(_, u)| !u.assigned_away())
                .filter_map(|(i, _)| u8::try_from(i).ok().map(CardSlot::Upgrade)),
        )
    });
    let conditions = ship.conditions.iter().map(|c| CardSlot::Condition(c.id));
    let damage = ship.damage.iter().enumerate().filter_map(|(i, c)| {
        (c.faceup
            && c.kind
                .is_some_and(|k| !super::damage::program(k).is_empty()))
        .then(|| u8::try_from(i).ok().map(CardSlot::Damage))
        .flatten()
    });
    base.chain(conditions).chain(damage)
}

/// IG-2000 i IG-88D. Kopiujemy wyłącznie programy pilotów z kart
/// wejściowych. Każda kopia wymaga obecności dawcy na stole.
/// Indeksy na karcie odbiorcy nie zmieniają się po utracie sojusznika.
pub(crate) fn link_ig(state: &mut GameState, ids: &[ObjectId]) -> Result<(), ActionError> {
    use crate::ability::{Cond, Hook};
    let donors: Vec<_> = ids
        .iter()
        .filter_map(|&id| {
            let c = state.ship(id)?.card.as_ref()?;
            c.upgrades
                .iter()
                .any(|u| u.card.xws == "ig2000")
                .then(|| (id, c.program.clone()))
        })
        .collect();
    if donors.is_empty() {
        return Ok(());
    }
    for &id in ids {
        let Some(c) = state.ships.get_mut(&id).and_then(|s| s.card.as_mut()) else {
            continue;
        };
        for u in &mut c.upgrades {
            if !u
                .program
                .passives
                .iter()
                .any(|p| p.hook == Hook::ShareIgPilot)
            {
                continue;
            }
            for (source, program) in &donors {
                if *source == id {
                    continue;
                }
                let linked = |cond: Cond| Cond::All(vec![Cond::LinkedIg(*source), cond]);
                for mut a in program.abilities.clone() {
                    a.cond = linked(a.cond);
                    u.program.abilities.push(a);
                }
                for mut p in program.passives.clone() {
                    p.cond = linked(p.cond);
                    u.program.passives.push(p);
                }
            }
        }
        c.check().map_err(|_| ActionError::InvalidSquad)?;
    }
    Ok(())
}

/// Czy w partii jest jakikolwiek program albo stan silnika (inaczej silnik nic nie robi i
/// nie zapisuje momentów: partie bez programów zachowują się jak przed P.13.1).
pub(crate) fn active(state: &GameState) -> bool {
    state.abilities != AbilityRuntime::default()
        || state.players.iter().any(|p| !p.extras.is_empty())
        || state.ships.values().any(|s| {
            // Także bez programów kart zapamiętujemy chwilę koordynacji i pierwszą
            // część akcji łączonej. Okno zamyka kolejny krok gry, odtwarza je Undo.
            super::printed_bar(s).any(|b| b.linked || b.kind == ActionKind::Coordinate.into())
                || iter_slots(s).any(|c| {
                    program(state, s, c).is_some_and(|p| {
                        !p.abilities.is_empty()
                            || p.passives.iter().any(|b| {
                                matches!(
                                    &b.hook, crate::ability::Hook::ActionBarAdd(a)
                                        if a.linked.is_some() || a.action == ActionKind::Coordinate
                                )
                            })
                    })
                })
        })
}

// --- Zakres P.13.1 ---------------------------------------------------------------------------

fn ship_ok(_: ShipRef) -> bool {
    true
}

fn sel_ok(_: &TokenSel) -> bool {
    true
}

fn set_ok(s: &ShipSet) -> bool {
    ship_ok(s.from) && s.arc.as_ref().is_none_or(arc_ok) && cond_ok(&s.cond)
}

fn arc_ok(a: &crate::ability::ArcSel) -> bool {
    use crate::ability::ArcSel;
    match a {
        ArcSel::AnyOf(v) => v.iter().all(arc_ok),
        _ => true,
    }
}

fn card_ok(c: &CardSel) -> bool {
    !matches!(c, CardSel::Upgrade { .. } | CardSel::RecoverableCharge(_))
}

/// Koszt z kartą: także wybór ulepszenia (`ChargeOf(Upgrade{..})`, krok P.13.2).
fn cost_card_ok(_: &CardSel) -> bool {
    true
}

fn res_ok(r: &Res) -> bool {
    match r {
        Res::ChargeOf(c) => card_ok(c),
        _ => true,
    }
}

fn num_ok(n: &Num) -> bool {
    match n {
        Num::N(_)
        | Num::RolledCount
        | Num::EngagementStep
        | Num::Chosen
        | Num::Initiative(_)
        | Num::RevealedSpeed(_)
        | Num::FriendlyBombs(_)
        | Num::FriendlyDevicesInArc(_)
        | Num::FriendlyLocks(_) => true,
        Num::Count(s) => set_ok(s),
        Num::Tokens(_, t) => sel_ok(t),
        Num::Counter(_, r) => res_ok(r),
        Num::Add(a, b) | Num::Min(a, b) | Num::Max(a, b) => num_ok(a) && num_ok(b),
        Num::Rolled(_)
        | Num::DamageCards(_)
        | Num::HullRemaining(_)
        | Num::AttackDice
        | Num::DefenseDice
        | Num::Rerollable
        | Num::DiceCount
        | Num::EvCount
        | Num::AttackResults(_)
        | Num::Agility(_)
        | Num::DieCount(_)
        | Num::AttackRange
        | Num::RemainingHits
        | Num::RemainingCrits
        | Num::RemainingEvades => true,
    }
}

fn cond_ok(c: &Cond) -> bool {
    match c {
        Cond::True
        | Cond::Stressed(_)
        | Cond::OnObstacle(_)
        | Cond::TurretFacing(..)
        | Cond::BeforeTurn(..)
        | Cond::CanReroll(_)
        | Cond::Marked(_)
        | Cond::Lockable(..)
        | Cond::Tie(_)
        | Cond::CanRepairAgain
        | Cond::HasDamageAction
        | Cond::NoDeviceThisRound
        | Cond::ObstructedByExplosive
        | Cond::ChosenDevice
        | Cond::ChosenObstacle
        | Cond::CoordinatedTeam
        | Cond::DeviceRoll
        | Cond::DroppedBomb
        | Cond::ObstacleRange { .. }
        | Cond::ObjectiveRange(..)
        | Cond::DeviceRange { .. }
        | Cond::ObstructsAttack(_)
        | Cond::EquippedSide(..)
        | Cond::Equipped(_, _)
        | Cond::NonRecurringForce(_)
        | Cond::PilotDamageDealt
        | Cond::AttackFlagged(_)
        | Cond::ActedStressed
        | Cond::AttemptedAction
        | Cond::ReplacingAction
        | Cond::PurpleAction(_)
        | Cond::WhiteAction(_)
        | Cond::BonusFromThisCard
        | Cond::AttackPoolAtMost(_)
        | Cond::Droid(_)
        | Cond::HasEngaged(_)
        | Cond::HasRedOrOrange(_)
        | Cond::ExecutedManeuver(_)
        | Cond::WouldRecover(_)
        | Cond::WeaponChargeSpent
        | Cond::SameChassis(_, _)
        | Cond::CoordinateAllowed(_)
        | Cond::GrantedKind(_)
        | Cond::GrantedAction
        | Cond::GrantedOffBar
        | Cond::PerformActionStep(_)
        | Cond::DefendedThisRound(_)
        | Cond::PartialManeuver
        | Cond::FriendlyBomb
        | Cond::HasDie(_)
        | Cond::Ionized(_)
        | Cond::Damaged(_)
        | Cond::CritDamaged(_)
        | Cond::NearFriendlyBuoy(_)
        | Cond::RemoteRange(..)
        | Cond::ViaProbe(..)
        | Cond::NearbyExplosive(_)
        | Cond::Repairable(..)
        | Cond::Destroyed(_)
        | Cond::Side(..)
        | Cond::SameSide(..)
        | Cond::Is(..)
        | Cond::Size(..)
        | Cond::Maneuver { .. }
        | Cond::Extra(_)
        | Cond::Direction(_)
        | Cond::AttackRequiresLock
        | Cond::RangeBonusAttack
        | Cond::HasEvAction(_)
        | Cond::ActionFromUpgrade(_)
        | Cond::Activating(_)
        | Cond::InActionStep
        | Cond::LinkedIg(_)
        | Cond::HasStash
        | Cond::AfterForces
        | Cond::BeforeForces
        | Cond::Fleeing
        | Cond::Deployed
        | Cond::CanLand
        | Cond::PassedObstacle
        | Cond::CrossedObstacle
        | Cond::CanReceive(_)
        | Cond::Allied(_)
        | Cond::HasDial(_)
        | Cond::CarrierLock(_)
        | Cond::MovedThrough(_)
        | Cond::CardSide(_)
        | Cond::Phase(_)
        | Cond::EvAction { .. }
        | Cond::ShipType(..)
        | Cond::CardName(..)
        | Cond::HasUpgrade(..)
        | Cond::HasCard(..)
        | Cond::Limited(_)
        | Cond::Revealed { .. }
        | Cond::SameBearing(..)
        | Cond::Range { .. } => true,
        Cond::Not(x) => cond_ok(x),
        Cond::All(v) | Cond::Any(v) => v.iter().all(cond_ok),
        Cond::Removable(_, t) | Cond::HasToken(_, t, ..) | Cond::EvToken(t) => sel_ok(t),
        Cond::Counter(_, r, _, n) => res_ok(r) && num_ok(n),
        Cond::BelowCapacity(_, r) => res_ok(r),
        Cond::InArc { arc, .. } => arc_ok(arc),
        Cond::Initiative(_, _, n) => num_ok(n),
        Cond::CanPay(v) => v.iter().all(cost_ok),
        Cond::NumCmp(a, _, b) => num_ok(a) && num_ok(b),
        // Krok P.13.5: kod per karta (`rules\cards`).
        Cond::Special(_) => true,
        // Krok P.13.2.
        Cond::Fuses(..)
        | Cond::Rolled(..)
        | Cond::CardTokens(..)
        | Cond::HasLock { .. }
        | Cond::HasCondition(..) => true,
        // Krok P.13.3: fakty ataku, historia rundy.
        Cond::Attack { arc, .. } => arc.as_ref().is_none_or(arc_ok),
        Cond::SpentInAttack(_, t) => sel_ok(t),
        Cond::AttackedThisRound { .. } => true,
        Cond::HasAction(..) | Cond::HasShipAbility(..) => true,
    }
}

fn cost_ok(c: &Cost) -> bool {
    match c {
        Cost::ChargePerTarget
        | Cost::ForcePerTarget
        | Cost::Charge(_)
        | Cost::Force(_)
        | Cost::Shield(_) => true,
        Cost::ChargeOf(c, _) => cost_card_ok(c),
        Cost::Token(t, _) | Cost::TokenOf(_, t, _) | Cost::CardToken(t, _) => sel_ok(t),
        Cost::LockOn(_) | Cost::DieResult(..) => true,
    }
}

fn opts_ok(v: &[Opt]) -> bool {
    v.iter()
        .all(|o| o.cost.iter().all(cost_ok) && steps_ok(&o.steps))
}

fn steps_ok(v: &[Step]) -> bool {
    v.iter().all(|s| match s {
        Step::RotateTurret(_)
        | Step::RotateShip(..)
        | Step::SetTurret(..)
        | Step::FaceTurret(..) => true,
        Step::Reposition(ActionKind::Boost | ActionKind::BarrelRoll | ActionKind::Cloak)
        | Step::PinpointTractorArray
        | Step::MirrorDial => true,
        Step::Destroy(_)
        | Step::ChangeDial(..)
        | Step::ChangeSpeed(_)
        | Step::AdjacentSpeed(_)
        | Step::FasterBasic(_)
        | Step::Navigate(_)
        | Step::InspectDamage(_)
        | Step::ChooseDamage(_)
        | Step::AdjustFuses(_)
        | Step::DurgeRepair
        | Step::DiscardAllDamage
        | Step::WithdrawPlayerEdge
        | Step::WithdrawAtEdge
        | Step::ClaimMissionPoint
        | Step::StashIllicit
        | Step::RevealIllicit
        | Step::AssignUpgrade(_)
        | Step::StoreCard
        | Step::EquipSwitch(_)
        | Step::ExchangeIllicits
        | Step::InspectDial(_)
        | Step::GuessDial(_)
        | Step::ResetOnMatch(_)
        | Step::ShowDial => true,
        Step::Reposition(_) => false,
        Step::Gain(_, t, n) => *t != TokenType::Lock && num_ok(n),
        Step::Remove(_, t, n) | Step::Transfer { sel: t, n, .. } => sel_ok(t) && num_ok(n),
        Step::Recover(_, r, n) | Step::Lose(_, r, n) => res_ok(r) && num_ok(n),
        Step::Flip(c) => card_ok(c),
        Step::If(c, a, b) => cond_ok(c) && steps_ok(a) && steps_ok(b),
        Step::ForEach(set, v) => {
            let set = match set {
                SetRef::Targets => true,
                SetRef::Where(s) => set_ok(s),
            };
            set && steps_ok(v)
        }
        Step::Choose(o) | Step::OpponentChooses(o) | Step::ChooseBy(_, o) => opts_ok(o),
        Step::May(_, v) => steps_ok(v),
        Step::ChooseUpTo(t, n) => set_ok(t) && num_ok(n),
        Step::ChooseShips(t) | Step::OpponentChoosesShips(t) => set_ok(t),
        Step::ChooseNumber(n) => num_ok(n),
        Step::ChooseCard(_) => true,
        // Krok P.13.2.
        Step::ReviewMotion
        | Step::FinishReview(_)
        | Step::CheckRedDifficulty
        | Step::SkipManeuver
        | Step::CoordinateGroup(_)
        | Step::Lock(_)
        | Step::GrantAction { .. }
        | Step::Repair { .. } => true,
        Step::Perform { action, .. } => matches!(
            action,
            ActionKind::Coordinate
                | ActionKind::Cloak
                | ActionKind::Jam
                | ActionKind::Lock
                | ActionKind::Focus
                | ActionKind::Evade
                | ActionKind::Calculate
        ),
        Step::Damage { hits, crits, .. } => num_ok(hits) && num_ok(crits),
        Step::UnshieldedHits(_, n) => num_ok(n),
        Step::Expose { n, .. } | Step::Roll { count: n, .. } | Step::RepairMany { n, .. } => {
            num_ok(n)
        }
        Step::Condition(..) | Step::ReplaceEvent { .. } => true,
        Step::CardToken(_, t, n) => sel_ok(t) && num_ok(n),
        Step::Timed { per, .. } => per.as_ref().is_none_or(num_ok),
        Step::Later { at, steps } => matches!(at, When::Phase(..)) && steps_ok(steps),
        // Krok P.13.3: kości i atak.
        Step::DiceChange { count: n, .. }
        | Step::DiceCancel { count: n, .. }
        | Step::DiceReroll { max: n, .. }
        | Step::RollBy { count: n, .. }
        | Step::AttackDiceMod(n)
        | Step::DefenseDiceMod(n) => num_ok(n),
        Step::AcceptHit(_)
        | Step::AddAttackDieUpTo(_)
        | Step::RerollMatching(..)
        | Step::RollAgain
        | Step::RepeatAbilityRoll(_)
        | Step::ResolveNamedResult
        | Step::MatchAgilityToManeuver
        | Step::SharedToken(..)
        | Step::RememberMatchedAction
        | Step::RemoveRedOrOrange(_)
        | Step::RemoveRed(_)
        | Step::StraightBoost
        | Step::PreventRecovery(_)
        | Step::DiceChangeAny(_)
        | Step::DiceChangeFirst { .. }
        | Step::RerollChosen
        | Step::RerollRequired { .. }
        | Step::DiceAdd(_)
        | Step::AttackFlag(_)
        | Step::SufferToCancel(_)
        | Step::DealFacedown(_) => true,
        Step::BonusAttack { arc, .. } => arc.as_ref().is_none_or(arc_ok),
        Step::DamageRemote(n) => num_ok(n),
        Step::DropCommando { .. }
        | Step::LaunchSwarm(_)
        | Step::AlignSwarm(_)
        | Step::DeployProbe(_)
        | Step::Drop { .. }
        | Step::Launch { .. }
        | Step::LaunchBomb(_)
        | Step::SelectStartingDamage
        | Step::DestroyedStraight
        | Step::RepairAgain
        | Step::RepairOwnDamage
        | Step::DropEquipment(_)
        | Step::PlaceProbe
        | Step::RemoveDevice
        | Step::RelocateTeam
        | Step::RepeatDeviceDie
        | Step::PreventDetonation
        | Step::FinishActivation
        | Step::FuseDevice
        | Step::AdjustDevice { .. }
        | Step::PlaceObstacle { .. } => true,
        Step::Special(_) => true,
    })
}

/// Czy zdolność mieści się w zakresie wykonania (P.13.1 i P.13.2 "Zakres słownika").
pub fn supported(a: &AbilitySpec) -> bool {
    let when = match &a.when {
        When::Action(_) => a.mode == Mode::May,
        When::Setup | When::Phase(..) => true,
        When::Window(Window::SelectExposure) => a.mode == Mode::May,
        When::Window(Window::Damage(effect)) => {
            (a.mode == Mode::Must) == (*effect == crate::ability::DamageChange::ChooseThree)
                && a.steps.is_empty()
                && a.targets.is_empty()
                && matches!(a.cost.as_slice(), [] | [Cost::Charge(_) | Cost::Force(_)])
        }
        When::Window(Window::BeforeActivate | Window::BeforeEngage) => true,
        When::Window(
            Window::ReplaceAction(_)
            | Window::StartingDamage
            | Window::AfterActivate
            | Window::BeforeDrop
            | Window::BeforeDetonation
            | Window::BeforeDifficulty
            | Window::ObstacleReview
            | Window::AfterAbilityRoll
            | Window::AttackerChoice
            | Window::DeclareAttack
            | Window::AtInitiative(_)
            | Window::Neutralize,
        ) => a.mode == Mode::May,
        // Krok P.13.3: okna ataku; `Must` rusza przy wejściu ataku w okno.
        When::Window(
            Window::BeforeAttackRoll
            | Window::ModifyAttackDice
            | Window::BeforeDefenseRoll
            | Window::ModifyDefenseDice
            | Window::BeforeNeutralize
            | Window::AfterNeutralize,
        ) => true,
        When::Event(ev, s) => {
            matches!(
                ev,
                Ev::DialRevealed
                    | Ev::ManeuverExecuted
                    | Ev::Deployed
                    | Ev::ShipAbilityMove
                    | Ev::Repositioned
                    | Ev::SecretRevealedAtEnd
                    | Ev::Overlapped
                    | Ev::ManeuverSkipped
                    | Ev::ObstacleToken
                    | Ev::ObstacleHit
                    | Ev::Bumped
                    | Ev::DeviceDropped
                    | Ev::DeviceDroppedOnly
                    | Ev::FaceupShipRepaired
                    | Ev::DamageRepaired
                    | Ev::RedTurnTemplate
                    | Ev::Detonated
                    | Ev::Decloaked
                    | Ev::ActionPerformed
                    | Ev::ActionFailed
                    | Ev::TokenGained
                    | Ev::TokenSpent
                    | Ev::JammedGreenRemoved
                    | Ev::TokenRemoved
                    | Ev::NearbyDetonation
                    | Ev::TokenCleared
                    | Ev::AttackEnd
                    | Ev::Defended
                    | Ev::DamageSuffered
                    | Ev::ShieldLost
                    | Ev::ForceSpent
                    | Ev::CriticalDamageSuffered
                    | Ev::Coordinated
                    | Ev::MatchingAction
                    | Ev::Jammed
                    | Ev::LockAcquired
                    | Ev::DamageCardDealt
                    | Ev::WouldBeDestroyed
                    | Ev::ShipDestroyed
                    | Ev::BeforeRemoval
                    | Ev::AttackDeclared
                    | Ev::CombatRoll
                    | Ev::CombatReroll
                    | Ev::AttackHit
                    | Ev::AttackMissed
            ) && match s {
                crate::ability::Subject::This => true,
                crate::ability::Subject::Friendly(x)
                | crate::ability::Subject::Enemy(x)
                | crate::ability::Subject::Any(x) => set_ok(x),
            }
        }
    };
    when && cond_ok(&a.cond)
        && a.targets.iter().all(set_ok)
        && a.cost.iter().all(cost_ok)
        && steps_ok(&a.steps)
}

fn deny(reason: AbilityDeny) -> ActionError {
    ActionError::AbilityDenied { reason }
}

/// Czy każda ścieżka wymaga modyfikacji bieżącego rzutu? Przy wyborze
/// wyniku do zmiany (np. Alpha-3B) blokadę trzeba sprawdzić przed wydaniem
/// namierzenia. Oddzielny efekt opcjonalny `May` nie blokuje całej karty.
fn modifies_dice(cost: &[Cost], steps: &[Step]) -> bool {
    cost.iter().any(|c| matches!(c, Cost::DieResult(..)))
        || steps.iter().any(|s| match s {
            Step::RollAgain
            | Step::RerollMatching(..)
            | Step::DiceChangeAny(_)
            | Step::DiceChange { .. }
            | Step::DiceChangeFirst { .. }
            | Step::DiceAdd(_)
            | Step::DiceReroll { .. }
            | Step::RerollChosen
            | Step::RerollRequired { .. } => true,
            Step::If(_, yes, no) => modifies_dice(&[], yes) && modifies_dice(&[], no),
            Step::Choose(opts) | Step::OpponentChooses(opts) | Step::ChooseBy(_, opts) => {
                !opts.is_empty() && opts.iter().all(|o| modifies_dice(&o.cost, &o.steps))
            }
            _ => false,
        })
}

/// Kroki używają żetonu momentu jako rzeczy (`ReplaceEvent`, `CardToken(Place, Ev)`).
fn uses_ev_token(v: &[Step]) -> bool {
    use crate::ability::CardTokenOp;
    v.iter().any(|s| match s {
        Step::ReplaceEvent { .. } | Step::CardToken(CardTokenOp::Place, TokenSel::Ev, _) => true,
        Step::If(_, a, b) => uses_ev_token(a) || uses_ev_token(b),
        Step::ForEach(_, v) | Step::May(_, v) | Step::Later { steps: v, .. } => uses_ev_token(v),
        Step::Choose(o) | Step::OpponentChooses(o) | Step::ChooseBy(_, o) => {
            o.iter().any(|o| uses_ev_token(&o.steps))
        }
        _ => false,
    })
}

// --- Wejścia z reducera ----------------------------------------------------------------------

// Keep the window if any ship can respond, including allies and abilities
// printed on the opposing card but controlled by this player.
pub fn empty_dice_step(st: &GameState, me: PlayerId, live: bool) -> bool {
    use crate::rules;
    use crate::state::{ModSource, Token};
    let legal = |candidate: &Action| {
        (!live || rules::validate_live(st, me, candidate).is_ok())
            && rules::check(st, me, candidate).is_ok()
    };
    let Some(attack) = &st.attack else {
        return false;
    };
    let advance = if attack.step == crate::state::AttackStep::DefenderAfterNeutralize {
        let Some(r) = rules::outcome(st) else {
            return false;
        };
        Action::RollCommit {
            spec: crate::state::RollSpec::Damage {
                ship: attack.defender,
                hits: r.hits,
                crits: r.crits,
            },
            commit: [0; 32],
        }
    } else {
        Action::EndDiceStep
    };
    if st.abilities.damage_review.is_some()
        || rules::step_player(st) != Some(me)
        || !legal(&advance)
    {
        return false;
    }
    let sources = [
        ModSource::Token(Token::Focus),
        ModSource::Token(Token::Calculate),
        ModSource::Token(Token::Evade),
        ModSource::Token(Token::Lock {
            target: attack.defender,
        }),
        ModSource::Force,
        ModSource::AncientKnowledge,
        ModSource::Commando,
    ];
    for i in 0..super::combat::current_faces(st).len() {
        if sources
            .iter()
            .any(|&source| super::combat::can_modify(st, me, source, &[i as u8]).is_ok())
        {
            return false;
        }
    }
    for (&ship, s) in &st.ships {
        for card in slots(s) {
            let Some(p) = program(st, s, card) else {
                continue;
            };
            for (index, a) in p.abilities.iter().enumerate() {
                if a.mode != Mode::May || !matches!(a.when, When::Window(_) | When::Event(..)) {
                    continue;
                }
                let Ok(ability) = u8::try_from(index) else {
                    continue;
                };
                let src = AbilityRef {
                    ship,
                    card,
                    ability,
                };
                if click_context(st, src).is_ok()
                    && legal(&Action::UseCardAbility {
                        ship,
                        card,
                        ability,
                    })
                {
                    return false;
                }
            }
        }
    }
    true
}

/// Erratic and Fine-Tuned Controls share the same maneuver timing. Keep
/// the mandatory target choice underneath the optional action on the stack.
pub fn before_erratic(state: &GameState) -> Option<AbilityRef> {
    let f = state.abilities.runs.last()?;
    let CardSlot::Upgrade(i) = f.src.card else {
        return None;
    };
    let ship = state.ship(f.src.ship)?;
    let card = ship.card.as_ref()?;
    if !matches!(f.wait, Some((_, Wait::Targets)))
        || !ship.flipped.contains(&i)
        || card.upgrades.get(usize::from(i))?.card.xws != "c110p"
        || !card
            .ship_ability_name
            .as_deref()
            .is_some_and(|name| name.eq_ignore_ascii_case("Fine-Tuned Controls"))
    {
        return None;
    }
    let src = AbilityRef {
        ship: f.src.ship,
        card: CardSlot::ShipAbility,
        ability: 0,
    };
    let a = spec(state, src)?;
    let ctx = moments::open_ctx(state, src, a).ok()?;
    (ctx.moment.is_some() && ctx.moment == f.ctx.moment).then_some(src)
}

/// Resolve the same timing and usage limit as a card click, without copying
/// the table. The caller still needs a full rules check for targets and costs.
pub fn click_context(state: &GameState, src: AbilityRef) -> Result<RunCtx, ActionError> {
    let a = spec(state, src).ok_or(deny(AbilityDeny::NoAbility))?;
    if run::click_blocked(state, src.ship, &a.when) && before_erratic(state) != Some(src) {
        return Err(deny(AbilityDeny::Busy));
    }
    let ctx = moments::open_ctx(state, src, a)?;
    if !moments::limit_ok(state, src, a, ctx.moment) {
        return Err(deny(AbilityDeny::Limit));
    }
    Ok(ctx)
}

/// Klik karty (`Action::UseCardAbility`): kontrola i założenie przebiegu (P-D14 pkt 4).
pub(crate) fn use_card(
    state: &mut GameState,
    actor: PlayerId,
    ship: ObjectId,
    card: CardSlot,
    ability: u8,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    state.ship(ship).ok_or(ActionError::UnknownObject(ship))?;
    let src = AbilityRef {
        ship,
        card,
        ability,
    };
    let a = spec(state, src)
        .ok_or(deny(AbilityDeny::NoAbility))?
        .clone();
    let modifier = if matches!(a.when, When::Window(Window::AttackerChoice)) {
        let attack = state.attack.as_ref().ok_or(deny(AbilityDeny::NotNow))?;
        if attack.attacker != ship && attack.defender != ship {
            return Err(deny(AbilityDeny::NotNow));
        }
        attack.attacker
    } else {
        ship
    };
    if state.unit_owner(modifier) != Some(actor) {
        return Err(ActionError::NotOwner(ship));
    }
    if a.mode == Mode::Must {
        return Err(deny(AbilityDeny::Mandatory));
    }
    if !supported(&a) {
        return Err(deny(AbilityDeny::NotImplemented));
    }
    let ctx = click_context(state, src)?;
    let env = eval::Env {
        st: state,
        src,
        owner: actor,
        ctx: &ctx,
    };
    if !env.cond(&a.cond) {
        return Err(deny(AbilityDeny::Condition));
    }
    // Krok P.13.3: zdolność modyfikująca kości okna, których nie wolno modyfikować (flaga z
    // karty, zasięg 0, Blinded Pilot) - odmowa z powodem zamiast pustego przebiegu.
    let side = if matches!(a.when, When::Window(Window::AfterNeutralize))
        && a.cost
            .iter()
            .any(|c| matches!(c, Cost::DieResult(crate::state::DieFace::Focus, _)))
    {
        Some(super::combat::side_of(state, modifier))
    } else {
        super::combat::modification_side(state)
    };
    let modifies = modifies_dice(&a.cost, &a.steps);
    if modifies
        && let Some(side) = side
        && !super::combat::weapon_allows(
            state,
            side,
            modifier,
            crate::state::ModSource::Card { card, ability },
        )
    {
        return Err(ActionError::Rule(super::RuleError::CannotModify {
            reason: super::ModDenied::Locked,
        }));
    }
    if modifies
        && let Some(side) = side
        && let Err(reason) = super::combat::may_modify_card(
            state,
            side,
            super::combat::side_of(state, modifier),
            Some(src),
        )
    {
        return Err(ActionError::Rule(super::RuleError::CannotModify { reason }));
    }
    // Samodzielna zdolność nie powinna zużyć kosztu ani limitu w pustym
    // przebiegu. Przerzut będący tylko częścią szerszego efektu wolno pominąć.
    if modifies && steps_dice::focus_change_blocked(&env, modifier, &a.steps) {
        return Err(ActionError::Rule(super::RuleError::CannotModify {
            reason: super::ModDenied::Locked,
        }));
    }
    if let [Step::DiceReroll { max, faces }] = a.steps.as_slice() {
        if a.targets.is_empty() && env.num(max) <= 0 {
            return Err(deny(AbilityDeny::Condition));
        }
        super::combat::check_rerollable(state, modifier, faces, Some(src))
            .map_err(|reason| ActionError::Rule(super::RuleError::CannotModify { reason }))?;
    }
    if let [
        Step::BonusAttack {
            who: ShipRef::This, ..
        },
    ] = a.steps.as_slice()
        && state
            .ship(ship)
            .is_some_and(|s| s.attacks_round.iter().any(|r| r.bonus))
    {
        return Err(deny(AbilityDeny::Limit));
    }
    // Koszt i obrót karty można rozliczyć tylko, jeżeli gracz naprawdę
    // może wykonać wymagany przerzut. Dotyczy też limitów z cudzych kart.
    for step in &a.steps {
        // Przed zapłatą za zmianę tarczy wymagamy innego pasującego manewru.
        if matches!(
            step,
            Step::ChangeDial(..)
                | Step::ChangeSpeed(_)
                | Step::AdjacentSpeed(_)
                | Step::FasterBasic(_)
                | Step::Navigate(_)
        ) && steps_move::dial_choice(&env, step, 0).is_none()
        {
            return Err(deny(AbilityDeny::Condition));
        }
        if let Step::SharedToken(token, from) = step {
            let token = eval::token_of(*token).ok_or_else(|| deny(AbilityDeny::CannotPay))?;
            super::combat::check_shared(state, actor, ship, token, *from).map_err(|reason| {
                match reason {
                    super::ModDenied::CannotSpend | super::ModDenied::NoToken => {
                        deny(AbilityDeny::CannotPay)
                    }
                    _ => ActionError::Rule(super::RuleError::CannotModify { reason }),
                }
            })?;
        }
        if let Step::RerollRequired { min, .. } = step {
            let available = super::combat::rerollable(state, ship, &[]);
            if available == 0 || (*min != 127 && available < *min) {
                return Err(deny(AbilityDeny::Condition));
            }
        }
    }
    if a.targets.is_empty() && !env.can_pay(&a.cost) {
        return Err(deny(AbilityDeny::CannotPay));
    }
    if a.steps == [Step::PinpointTractorArray]
        && state.ships[&ship].token_count(Token::Tractor) == u16::MAX
    {
        return Err(deny(AbilityDeny::CannotPay));
    }
    // Zastąpienie albo przełożenie żetonu momentu wymaga, żeby statek nadal go miał.
    if uses_ev_token(&a.steps)
        && !ctx
            .ev
            .zip(ctx.ev_token)
            .is_some_and(|(s, t)| state.ship(s).is_some_and(|s| s.token_count(t) > 0))
    {
        return Err(deny(AbilityDeny::NotNow));
    }
    if let Some(t) = a.targets.first()
        && env.set(t).len() < usize::from(t.count.0.max(1))
    {
        return Err(deny(AbilityDeny::NoTarget));
    }
    super::devices::check_steps(state, src, &ctx, &a.steps)?;
    // "Action:" liczy się jako akcja statku (ekonomia akcji z 12a): blokady teraz, koszt
    // koloru i zapis akcji przy rozpoczęciu (po celach; rezygnacja przy celach nic nie pobiera).
    if let When::Action(d) = a.when {
        moments::card_action_check(state, src, d)?;
    } else {
        fx.events.push(crate::action::Event::AbilityStarted {
            ship,
            card,
            ability,
            owner: actor,
            action: None,
        });
    }
    // Pierwsza karta obrońcy „during” zamyka jego „before”. Bez takiej karty
    // jedno Done nadal wystarcza do rozliczenia uników.
    if matches!(a.when, When::Window(Window::Neutralize)) {
        super::combat::card_attack(state, fx, |attack| {
            attack.step = crate::state::AttackStep::DefenderNeutralizing;
        });
    }
    // Suspend the picker, not the obligation. drive() will evaluate the
    // target set again after the reposition (including a failed attempt).
    if before_erratic(state) == Some(src)
        && let Some(parent) = state.abilities.runs.last_mut()
    {
        parent.wait = None;
    }
    run::push_root(state, src, actor, &a, ctx);
    run::drive(state, fx);
    steps_action::check_single_grant(state, src, &a.steps)?;
    if a.steps == [Step::PinpointTractorArray] {
        // Sprawdzamy już z uprawnieniem do białego obrotu. Jeśli obrót jest
        // niemożliwy, reducer odrzuca cały klik razem z kosztem i limitem.
        super::actions::check_pinpoint(state, actor, ship)?;
    }
    Ok(())
}

/// Odpowiedź gracza (`Action::AbilityInput`).
pub(crate) fn input(
    state: &mut GameState,
    actor: PlayerId,
    input: &AbilityInput,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    // Po opłaceniu karty z kilkoma możliwościami (np. Alpha-3B) gracz
    // nadal może wybrać pusty wynik, jeśli nie wolno już zmienić skupienia.
    if let AbilityInput::Option(index) = input
        && let Some(f) = state.abilities.runs.last()
        && let Some((who, Wait::Option(choices))) = &f.wait
        && *who == actor
        && let Some(choice) = choices.get(usize::from(*index))
    {
        let env = eval::Env {
            st: state,
            src: f.src,
            owner: f.owner,
            ctx: &f.ctx,
        };
        if steps_dice::focus_change_blocked(&env, f.src.ship, &choice.steps)
            && choices
                .iter()
                .any(|o| !steps_dice::focus_change_blocked(&env, f.src.ship, &o.steps))
        {
            return Err(ActionError::Rule(super::RuleError::CannotModify {
                reason: super::ModDenied::Locked,
            }));
        }
    }
    if matches!(input, AbilityInput::Done)
        && let Some(id) = super::tel::pending(state)
        && state.ship(id).is_some_and(|s| s.owner == actor)
    {
        super::tel::confirm(state, id, fx);
    } else {
        run::input(state, actor, input, fx)?;
    }
    run::drive(state, fx);
    Ok(())
}

/// Zdolności `May` karty, które silnik przyjąłby teraz od właściciela statku (P-D14 pkt 10:
/// tylko do rozstrzygnięcia kliknięcia; niczego nie podświetla).
pub fn usable(state: &GameState, ship: ObjectId, card: CardSlot) -> Vec<u8> {
    let Some(s) = state.ship(ship) else {
        return Vec::new();
    };
    let owner = s.owner;
    let n = program(state, s, card).map_or(0, |p| p.abilities.len());
    (0..n)
        .filter_map(|i| u8::try_from(i).ok())
        .filter(|&ability| {
            super::check(
                state,
                owner,
                &Action::UseCardAbility {
                    ship,
                    card,
                    ability,
                },
            )
            .is_ok()
        })
        .collect()
}

/// Zatwierdzony cel, którego właściciel odpowiada teraz na pytanie karty.
/// Odtwarzamy go z bieżącego kroku również po ponownym połączeniu.
pub fn choice_target(st: &GameState, player: PlayerId) -> Option<ObjectId> {
    let f = st.abilities.runs.last()?;
    let (who, Wait::Option(_)) = f.wait.as_ref()? else {
        return None;
    };
    if *who != player {
        return None;
    }
    let Step::ChooseBy(target @ ShipRef::Target(_), _) = f.current_step()? else {
        return None;
    };
    eval::Env {
        st,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    }
    .ship(*target)
}

/// Specyfikacja i środek pomiaru dla bieżącego wyboru, bez filtrowania celów.
pub struct TargetMeasure {
    pub ship: ObjectId,
    pub sectors: Vec<super::Sector>,
    pub range: Option<(u8, u8)>,
}

pub fn target_measure(st: &GameState) -> Option<TargetMeasure> {
    let f = st.abilities.runs.last()?;
    let set = match &f.wait.as_ref()?.1 {
        Wait::Targets => f.targets.first()?,
        Wait::Ships(set) => set,
        _ => return None,
    };
    let env = eval::Env {
        st,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let ship = env.ship(set.from)?;
    let mut sectors = Vec::new();
    if let Some(arc) = &set.arc {
        if !env.sectors(ship, st.ship(ship)?, arc, &mut sectors) {
            return None;
        }
        sectors.sort_unstable();
        sectors.dedup();
    }
    Some(TargetMeasure {
        ship,
        sectors,
        range: set.range,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::DieFace;

    #[test]
    fn dice_restrictions_apply_to_all_nested_alternatives_but_allow_other_effects() {
        let spend = Opt {
            label: "Spend focus result".into(),
            cost: vec![Cost::DieResult(DieFace::Focus, 1)],
            steps: vec![Step::Gain(ShipRef::This, TokenType::Focus, Num::N(1))],
        };
        let add = Opt {
            label: "Add hit".into(),
            cost: vec![],
            steps: vec![Step::DiceAdd(DieFace::Hit)],
        };
        let both = Step::ChooseBy(ShipRef::This, vec![spend.clone(), add.clone()]);
        let branch = Step::If(Cond::HasDie(DieFace::Focus), vec![both], add.steps.clone());
        assert!(modifies_dice(&[], &[branch]));
        let optional = Step::May("Add?".into(), add.steps.clone());
        assert!(!modifies_dice(&[], &[optional]));
        let token = Opt {
            cost: vec![],
            label: "Take focus".into(),
            ..spend
        };
        let mixed = Step::Choose(vec![token, add]);
        assert!(!modifies_dice(&[], &[mixed]));
    }
}
