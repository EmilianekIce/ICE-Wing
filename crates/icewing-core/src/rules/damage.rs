//! Obrażenia, karty uszkodzeń i talia (krok 12b.1; PLAN.md "Etap 12b", R1, R7, R8, R11).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Content\Core\Ship\GenericShipCombat.cs`
//! (513-556, 636-647), `Content\Core\Ship\Damage\Damage.cs` (85-117),
//! `Content\Core\DamageDeck\DamageDecks.cs`, `Editions\SecondEdition.cs:45-67`,
//! `Content\SecondEdition\DamageDeck\DirectHit.cs`, `PanickedPilot.cs`, `HullBreach.cs`,
//! `FuelLeak.cs`, `LooseStabilizer.cs`, `WeaponsFailure.cs`, `StructuralDamage.cs`,
//! `DamagedEngine.cs`, `DamagedSensorArray.cs`, `BlindedPilot.cs` (gałęzie DMG-1..DMG-7 w
//! docs/flycasual-port.md, sekcje 7 i 16; RR DAMAGE, DAMAGE CARDS w docs/rules-notes.md p. 13).
//!
//! Wszystko, co tu się dzieje, jest skutkiem ujawnienia rzutu `RollSpec::Damage` albo
//! `RollSpec::ExposeDamage` (klik właściciela statku, "Apply damage"; USER U6) i idzie do wpisu
//! cofania tego rzutu; losowania biorą kolejne wartości ze strumienia rzutu
//! ([`RollStream`]): jedno `next_index` na każdą kartę odkrywaną, w kolejności rozdawania.
//!
//! Gałęzie:
//! - DMG-1 (`GenericShipCombat.cs:513-536`, `Damage.cs:159-215`): obrażenia po jednym, najpierw
//!   wszystkie zwykłe, potem krytyczne; trafienie dołożone przez skutek karty (Direct Hit!)
//!   wchodzi do tej samej kolejki przed pozostałymi krytykami.
//! - DMG-2 (`:538-543, 636-647`): jest tarcza -> -1 tarcza (zwykłe i krytyczne).
//! - DMG-3 (`:546-556`): brak tarcz -> karta; zwykłe zakryta, krytyczne odkryta. Talia
//!   gracza-właściciela statku (`DamageDecks.DrawDamageCard(Owner.PlayerNo, ..)`).
//! - DMG-4 (`DirectHit.cs:21-48`, `PanickedPilot.cs:19-33`): skutki kart klasy (a) z kroku
//!   12b.1: Direct Hit! = +1 trafienie i zakrycie, Panicked Pilot = +2 stres i zakrycie
//!   ("repair this card": odkryta -> zakryta, tożsamość zostaje).
//! - Krok 12b.5 (tabela R8; `HullBreach.cs`, `FuelLeak.cs`, `LooseStabilizer.cs`): Hull Breach
//!   i Fuel Leak w kolejce obrażeń ([`run`]), obowiązkowe obrażenie i naprawa Loose Stabilizer
//!   po manewrze innym niż prosty ([`build`]). Pozostałe skutki liczą inne moduły z [`crit_active`]:
//!   Weapons Failure i Structural Damage (liczba kości, `targeting::dice_counts`), Damaged
//!   Engine (`maneuver::dial_difficulty`), Damaged Sensor Array (`actions::validate`), Blinded
//!   Pilot (modyfikacje kości w `combat`).
//! - Krok P.13.5 (`ConsoleFire.cs:16-57, 117-164`, `WoundedPilot.cs:20-100`,
//!   `DisabledPowerRegulator.cs:19-65`): karty z rzutem albo chwilą "before you engage" to
//!   programy silnika zdolności ([`program`], karta `CardSlot::Damage`), wykonywane jako
//!   obowiązki na przebiegach (rzut z karty i obrażenia klika właściciel statku; okno otwiera
//!   się samo). Console Fire: przed walką statku rzut 1 kością ataku, [Hit] = 1 trafienie
//!   (tylko trafienie, jak FC `:134` i tekst XWA). Wounded Pilot: po każdej akcji statku rzut
//!   1 kością ataku, [Hit] albo [Crit] = 1 stres. Disabled Power Regulator: przed walką 1 jon
//!   (obowiązek bez wyboru), naprawa po manewrze jonowym automatem w [`after_maneuver`].
//!   "Action: Repair this card" zostaje akcją `RepairDamage`. Stunned Pilot po manewrze
//!   przez przeszkodę lub na nią rozlicza jedno trafienie na moment `ObstacleHit`.
//! - DMG-5 (`:615-623`): każda karta to `Counter::Hull` -1 (nie poniżej 0; karty ponad kadłub
//!   dalej się rozdaje); zniszczenie i zdjęcie liczy `rules\destruction.rs` po akcji.
//! - DMG-6 (`SecondEdition.cs:45-67`): talia 14 rodzajów, 33 karty ([`DamageKind::copies`]).
//! - DMG-7 (`Damage.cs:85-117`): odkrycie losowej zakrytej karty statku; skutek jak przy
//!   rozdaniu.
//!
//! Talia leniwa (R8, USER/TECH): tożsamość karty losuje się dopiero przy jej odkryciu, z puli
//! [`pool`] = kopie minus karty o znanej tożsamości na statkach gracza stojących na stole.
//! Karty zakryte bez tożsamości nie zmniejszają puli (są losową częścią tego, co zostało),
//! więc rozkład jest taki jak przy prawdziwej talii; karty statku zdjętego ze stołu wracają do
//! puli same.
//!
//! Odstępstwo od zdania R8 "gdy pula minus zakryte bez tożsamości = 0, kryt jest zakryty bez
//! tożsamości": kryt dostaje tożsamość, dopóki pula nie jest pusta; zakryty bez tożsamości jest
//! dopiero przy pustej puli (33 znane karty na stole). Powód: inaczej test składu talii z
//! planu (33 kryty w jeden statek) jest niespełnialny, bo dodatkowe trafienia Direct Hit!
//! zajmują miejsca w talii; RR (pusta talia: tasuje się zakryte karty, rules-notes p. 13)
//! i FlyCasual (`DamageDecks.cs` `ReCreateDeck`) też dają w tej sytuacji prawdziwą kartę.

use std::sync::LazyLock;

use crate::ability::{
    AbilitySpec, CardProgram, Cmp, Cond, Ev, Limit, Mode, Num, ShipRef, Step, Subject, TokenType,
    When, Window,
};
use crate::action::{ActionError, Event};
use crate::fair::RollStream;
use crate::geometry::{Bearing, ObjectId};
use crate::reducer::set_counter;
use crate::state::{
    Counter, DamageCard, DamageKind, DieColor, DieFace, GameState, MAX_DAMAGE_CARDS, PlayerId,
    RollId, RollSpec, Ship, Token, UndoOp,
};

use super::tokens::{gain, gained};
use super::{Effects, ManeuverRun, Replaced};

/// Rzut obrażeń albo odkrycia karty w toku (commit bez ujawnienia), dowolnego gracza. Naraz
/// czeka najwyżej jeden (kolejny `RollCommit` takiego rzutu = `RollPending`), więc żadne inne
/// ujawnienie obrażeń nie zmienia puli talii ani tarcz przed jego ujawnieniem.
pub(crate) fn damage_roll_pending(state: &GameState) -> Option<RollId> {
    state
        .rolls
        .iter()
        .find(|(_, p)| {
            matches!(
                p.spec,
                RollSpec::Damage { .. }
                    | RollSpec::ExposeDamage { .. }
                    | RollSpec::FriendlyOverlap { .. }
            )
        })
        .map(|(id, _)| *id)
}

/// Okno ujawnienia rzutu obrażeń (poprawka po recenzji 12b.1-12b.3): rzut `RollSpec::Damage`
/// albo `ExposeDamage` po wkładzie przeciwnika, przed ujawnieniem. Skutki tych rzutów liczą się
/// ze stanu w chwili ujawnienia (tarcze, karty statku, pula talii gracza ze statków na stole),
/// a rzucający zna już wynik strumienia (host-sekwencer widzi też ujawnienie gościa, zanim je
/// zapisze). Dlatego w tym oknie reducer przyjmuje tylko `RollReveal`, `RollContribute`
/// i `Chat` (inne akcje: `ActionError::RollPending`): nikt nie zmieni wejścia skutków
/// (naprawa, licznik tarcz, cofnięcie wcześniejszych obrażeń, zdjęcie statku) pod znany wynik.
/// Wybrane zamiast zamrażania wejścia przy commicie: jedna kontrola zamiast migawki puli, tarcz
/// i kart w opisie rzutu, a w zwykłej grze okno trwa jedną wymianę ramek (ujawnienie wysyła
/// automat sesji zaraz po wkładzie).
pub(crate) fn reveal_window(state: &GameState) -> Option<RollId> {
    state
        .rolls
        .iter()
        .find(|(_, p)| {
            p.contribution.is_some()
                && matches!(
                    p.spec,
                    RollSpec::Damage { .. }
                        | RollSpec::ExposeDamage { .. }
                        | RollSpec::FriendlyOverlap { .. }
                )
        })
        .map(|(id, _)| *id)
}

/// Pula talii gracza `player`: dla każdego rodzaju ([`DamageKind::index`]) liczba kart bez
/// znanej tożsamości na jego statkach stojących na stole (nie mniej niż 0).
pub fn pool(state: &GameState, player: PlayerId) -> [u8; 14] {
    let mut pool = DamageKind::ALL.map(DamageKind::copies);
    let known = state
        .ships
        .values()
        .chain(state.reserve.ships().map(|(_, s)| s))
        .filter(|s| s.owner == player)
        .flat_map(|s| {
            s.damage
                .iter()
                .filter_map(|c| c.kind)
                .chain(s.conditions.iter().filter_map(|c| c.pilot_damage))
        });
    for k in known {
        pool[k.index()] = pool[k.index()].saturating_sub(1);
    }
    pool
}

/// Tożsamość nowo odkrywanej karty z puli gracza: jedno `next_index` z sumy puli. `None`
/// (bez losowania), gdy pula jest pusta.
fn draw_kind(state: &GameState, player: PlayerId, stream: &mut RollStream) -> Option<DamageKind> {
    draw_from(&pool(state, player), stream)
}

fn draw_from(pool: &[u8; 14], stream: &mut RollStream) -> Option<DamageKind> {
    let n: u32 = pool.iter().map(|c| u32::from(*c)).sum();
    if n == 0 {
        return None;
    }
    let mut i = stream.next_index(n);
    for k in DamageKind::ALL {
        let c = u32::from(pool[k.index()]);
        if i < c {
            return Some(k);
        }
        i -= c;
    }
    None
}

/// Przebieg jednego rozpatrywania: strumień rzutu, skutki żetonów, rozdane karty, tarcze.
struct Deal<'a> {
    stream: &'a mut RollStream,
    review: Option<super::review::Review>,
    /// Zdarzenia i odwrócenia żetonów ze skutków kart (liczniki i karty zapisuje [`record`]).
    tokens: Effects,
    dealt: Vec<DamageCard>,
    shields_lost: u16,
    replaced: u8,
}

/// Karta uszkodzeń rodzaju `kind` leży na statku odkryta, więc działa (krok 12b.5: skutki
/// trwałe kart z tabeli R8 działają tylko odkryte; zakryta po naprawie nie działa).
pub fn crit_active(ship: &Ship, kind: DamageKind) -> bool {
    ship.damage.iter().any(|c| c.faceup && c.kind == Some(kind))
}

/// Każda odkryta kopia z modyfikatorem liczbowym działa osobno.
pub(super) fn crit_count(ship: &Ship, kind: DamageKind) -> usize {
    ship.damage
        .iter()
        .filter(|c| c.faceup && c.kind == Some(kind))
        .count()
}

/// Indeksy odkrytych kart rodzaju `kind` statku (kolejność kart na statku).
fn faceup_cards(ship: &Ship, kind: DamageKind) -> Vec<usize> {
    (0..ship.damage.len())
        .filter(|i| ship.damage[*i].faceup && ship.damage[*i].kind == Some(kind))
        .collect()
}

/// Naprawa karty `index` przez jej własny skutek (Fuel Leak i Disabled Power Regulator):
/// odkryta -> zakryta, tożsamość zostaje. Zdarzenie `DamageRepaired` do
/// `events`; odwrócenie daje wspólne `UndoOp::DamageCards` wołającego. `false`: karta nie była
/// odkryta.
fn self_repair(ship: &mut Ship, id: ObjectId, index: usize, events: &mut Vec<Event>) -> bool {
    let Some(card) = ship.damage.get_mut(index).filter(|c| c.faceup) else {
        return false;
    };
    card.faceup = false;
    let kind = card.kind;
    if let Ok(card) = u8::try_from(index) {
        events.push(Event::DamageRepaired {
            ship: id,
            card,
            kind,
            discarded: false,
        });
    }
    true
}

/// Kolejka obrażeń statku `id` (DMG-1..DMG-3): po jednym, najpierw trafienia, potem kryty.
///
/// Skutki kart odkrytych przed danym obrażeniem (krok 12b.5, tabela R8):
/// - Hull Breach (`HullBreach.cs:28-35`, XWA "Before you would suffer 1 or more [Hit] damage,
///   suffer that much [Critical Hit] damage instead"): zwykłe obrażenie staje się krytycznym,
///   także w tarczę i także trafienie dołożone przez Direct Hit! albo Fuel Leak; kolejność
///   kolejki się nie zmienia.
/// - Fuel Leak (`FuelLeak.cs:21-63`, XWA "After you suffer 1 [Critical Hit] damage, suffer
///   1 [Hit] damage and repair this card"): po obrażeniu krytycznym (tarcza albo karta) każda
///   karta Fuel Leak odkryta **przed** tym obrażeniem zakrywa się i dokłada 1 trafienie na
///   początek kolejki. Kryt, który sam rozdał Fuel Leak, go nie wyzwala (FlyCasual
///   `IgnoredSelf`, `:12, 33-36`). Karta zakrywa się przed dołożeniem trafienia, więc pętli
///   nie ma: każde dołożone trafienie zużywa odkrytą kartę albo tożsamość z puli.
fn run(state: &mut GameState, id: ObjectId, hits: u16, crits: u16, d: &mut Deal) {
    let (mut hits, mut crits) = (hits, crits);
    // Heroic Sacrifice nadal zadaje obrażenia. Zachowujemy reakcje, Hull Breach
    // i losowanie uszkodzeń. Dodatkowe trafienia z talii mają zwykłe osłony.
    let pierced = state.abilities.runs.last().is_some_and(|frame|
        matches!(frame.current_step(), Some(Step::UnshieldedHits(..)))
        && matches!(frame.wait, Some((_, super::ability::Wait::Damage { ship, .. })) if ship == id));
    use super::review::Answer;
    use crate::ability::DamageChange::*;
    if let Some(review) = &mut d.review {
        match review.ask(
            state,
            &[PreventAll, PreventOne, PreventObstacleOrBomb],
            Vec::new(),
        ) {
            Answer::Card(PreventAll) => return,
            Answer::Card(PreventOne | PreventObstacleOrBomb) => {
                if hits > 0 {
                    hits -= 1;
                } else {
                    crits = crits.saturating_sub(1);
                }
            }
            _ => {}
        }
    }
    let mut unshielded = if pierced { hits } else { 0 };
    loop {
        let bypass = unshielded > 0 && hits == unshielded;
        if bypass {
            unshielded -= 1;
        }
        let crit = if hits > 0 {
            hits -= 1;
            false
        } else if crits > 0 {
            crits -= 1;
            true
        } else {
            break;
        };
        let Some(ship) = state.ships.get_mut(&id) else {
            return;
        };
        // FlyCasual: HullBreach.cs:28-35 (`OnSufferDamageDecidingSeverity`, przed tarczami).
        let crit = crit || crit_active(ship, DamageKind::HullBreach);
        // Odkryta karta Kylo zastępuje krytyczne obrażenie. Omija osłony
        // i nie uruchamia Fuel Leak ani skutków otrzymania krytyka.
        if crit
            && let Some((index, kind)) = ship
                .conditions
                .iter()
                .enumerate()
                .find_map(|(i, c)| c.pilot_damage.map(|kind| (i, kind)))
        {
            let mut list = ship.conditions.clone();
            let condition = list.remove(index);
            super::ability::steps_card::set_conditions(state, id, list, &mut d.tokens);
            d.tokens.events.push(Event::ConditionChanged {
                ship: id,
                xws: condition.xws,
                assigned: false,
            });
            d.replaced = d.replaced.saturating_add(1);
            hits = hits.saturating_add(deal_card(state, id, true, Some(kind), false, d));
            continue;
        }
        // FlyCasual: FuelLeak.cs:33-36 - tylko karty odkryte przed tym obrażeniem.
        let leaks = if crit {
            faceup_cards(ship, DamageKind::FuelLeak)
        } else {
            Vec::new()
        };
        let shields = ship.counter(Counter::Shields);
        if !bypass && state.reserve.take_shield(id, &mut d.tokens) {
            d.shields_lost = d.shields_lost.saturating_add(1);
        } else if !bypass && shields > 0 {
            set_counter(ship, Counter::Shields, shields - 1);
            d.shields_lost = d.shields_lost.saturating_add(1);
        } else {
            hits = hits.saturating_add(deal_card(state, id, crit, None, false, d));
        }
        if leaks.is_empty() {
            continue;
        }
        let Some(ship) = state.ships.get_mut(&id) else {
            return;
        };
        for i in leaks {
            // FlyCasual: FuelLeak.cs:39-48 (`DiscardEffect`, potem +1 trafienie).
            if self_repair(ship, id, i, &mut d.tokens.events) {
                hits = hits.saturating_add(1);
            }
        }
    }
}

/// IG-11 zastępuje samą odkrytą kartę (nie obrażenie w osłony).
/// Obrót jest natychmiastowy. Trzecia karta z tego samego źródła
/// przechodzi już zwykłe rozliczenie.
fn fuse_instead(state: &mut GameState, id: ObjectId, fx: &mut Effects) -> bool {
    use crate::signal::CardSlot;
    let Some(ship) = state.ship(id) else {
        return false;
    };
    let owner = ship.owner;
    let Some(CardSlot::Upgrade(i)) = super::ability::slots(ship).into_iter().find(|&slot| {
        matches!(slot, CardSlot::Upgrade(_))
            && super::ability::program(state, ship, slot).is_some_and(|p| {
                p.passives
                    .iter()
                    .any(|h| h.hook == crate::ability::Hook::CriticalToFuse)
            })
    }) else {
        return false;
    };
    let count = super::ability::steps_card::adjust_fuses(state, id, CardSlot::Upgrade(i), 1, fx);
    if gain(state.ships.get_mut(&id).unwrap(), id, Token::Calculate, fx) {
        gained(state, owner, id, Token::Calculate, fx);
    }
    if count >= 2 {
        crate::reducer::flip_card(
            state.ships.get_mut(&id).unwrap(),
            id,
            i,
            &mut fx.events,
            &mut fx.ops,
        );
    }
    true
}

/// Karta uszkodzeń dla statku bez tarcz: kadłub -1, karta zakryta (trafienie) albo odkryta
/// z tożsamością z puli (kryt) i jej skutek. Zwraca trafienia dołożone przez skutek.
fn deal_card(
    state: &mut GameState,
    id: ObjectId,
    crit: bool,
    selected: Option<DamageKind>,
    direct: bool,
    d: &mut Deal,
) -> u16 {
    let Some(ship) = state.ships.get(&id) else {
        return 0;
    };
    let (owner, full) = (ship.owner, ship.damage.len() >= MAX_DAMAGE_CARDS);
    use super::review::Answer;
    use crate::ability::DamageChange::*;
    let mut crit = crit;
    let mut kind = selected;
    if crit && !full && fuse_instead(state, id, &mut d.tokens) {
        return 0;
    }
    if let Some(r) = &mut d.review
        && !full
        && selected.is_none()
    {
        if !direct
            && r.asks(DiscardForStrain)
            && r.ask(state, &[DiscardForStrain], vec![]) == Answer::Card(DiscardForStrain)
        {
            return 0;
        }
        if !crit && r.ask(state, &[DealFaceup], vec![]) == Answer::Card(DealFaceup) {
            if fuse_instead(state, id, &mut d.tokens) {
                return 0;
            }
            crit = true;
        }
        if crit {
            match r.ask(state, &[DealFacedown, Discard], vec![]) {
                Answer::Card(DealFacedown) => crit = false,
                Answer::Card(Discard) => return 0,
                _ => {}
            }
        }
        if crit {
            let mut deck = pool(state, owner);
            for k in &r.discarded {
                deck[k.index()] = deck[k.index()].saturating_sub(1);
            }
            let mut draw = Vec::new();
            for _ in 0..if r.asks(ChooseThree) { 3 } else { 1 } {
                let Some(k) = draw_from(&deck, d.stream) else {
                    break;
                };
                deck[k.index()] -= 1;
                draw.push(k);
            }
            kind = draw.first().copied();
            if draw.len() > 1
                && let Answer::Draw(k) = r.ask(state, &[ChooseThree], draw.clone())
            {
                kind = Some(k);
                if let Some(i) = draw.iter().position(|v| *v == k) {
                    draw.remove(i);
                }
                r.discarded.extend(draw);
            }
            if let Some(k) = kind {
                let effect = if k.is_pilot() {
                    Compassion
                } else {
                    DiscardShip
                };
                if r.ask(state, &[effect], vec![]) == Answer::Card(effect) {
                    r.discarded.push(k);
                    return 0;
                }
            }
        }
    } else if crit && !full {
        kind = selected.or_else(|| draw_kind(state, owner, d.stream));
    }
    if d.review.as_ref().is_some_and(|r| r.player.is_some()) {
        return 0;
    }
    let Some(ship) = state.ships.get_mut(&id) else {
        return 0;
    };
    let hull = ship.counter(Counter::Hull);
    set_counter(ship, Counter::Hull, hull.saturating_sub(1));
    // Limit stanu: karty ponad limit nie są rozdawane (kadłub i tak spada).
    if full {
        return 0;
    }
    let card = DamageCard {
        kind,
        faceup: kind.is_some(),
    };
    let index = ship.damage.len();
    ship.damage.push(card);
    d.dealt.push(card);
    if card.faceup {
        card_effect(state, id, index, d)
    } else {
        0
    }
}

/// Skutek karty odkrytej `index` w chwili odkrycia (klasa (a) z kroku 12b.1; DMG-4). Zwraca
/// trafienia dołożone do kolejki obrażeń.
fn card_effect(state: &mut GameState, id: ObjectId, index: usize, d: &mut Deal) -> u16 {
    let Some(ship) = state.ships.get_mut(&id) else {
        return 0;
    };
    let owner = ship.owner;
    let Some(card) = ship.damage.get_mut(index) else {
        return 0;
    };
    match card.kind {
        // FlyCasual: DirectHit.cs:21-48 ("Suffer 1 [Hit] damage. Then repair this card.").
        Some(DamageKind::DirectHit) => {
            card.faceup = false;
            1
        }
        // FlyCasual: PanickedPilot.cs:19-33 ("Gain 2 stress tokens. Then repair this card.").
        Some(DamageKind::PanickedPilot) => {
            card.faceup = false;
            for _ in 0..2 {
                let Some(ship) = state.ships.get_mut(&id) else {
                    return 0;
                };
                if gain(ship, id, Token::Stress, &mut d.tokens) {
                    gained(state, owner, id, Token::Stress, &mut d.tokens);
                }
            }
            0
        }
        _ => 0,
    }
}

/// Stan statku przed rozpatrywaniem: karty, tarcze, kadłub.
type Snapshot = (Vec<DamageCard>, u16, u16);

fn snapshot(state: &GameState, id: ObjectId) -> Option<Snapshot> {
    let s = state.ships.get(&id)?;
    Some((
        s.damage.clone(),
        s.counter(Counter::Shields),
        s.counter(Counter::Hull),
    ))
}

/// Odwrócenia i zdarzenia zmian statku od `before`: tarcze, kadłub, karty, potem żetony.
fn record(state: &GameState, id: ObjectId, before: Snapshot, tokens: Effects, fx: &mut Effects) {
    let Some(after) = snapshot(state, id) else {
        return;
    };
    for (counter, from, to) in [
        (Counter::Shields, before.1, after.1),
        (Counter::Hull, before.2, after.2),
    ] {
        if from != to {
            fx.ops.push(UndoOp::Counter {
                ship: id,
                counter,
                from,
                to,
            });
            fx.events.push(Event::CounterChanged {
                ship: id,
                counter,
                from,
                to,
            });
        }
    }
    if before.0 != after.0 {
        fx.ops.push(UndoOp::DamageCards {
            ship: id,
            before: before.0,
            after: after.0,
        });
    }
    fx.events.extend(tokens.events);
    fx.ops.extend(tokens.ops);
}

/// Bezpośrednie rozdanie zakrytej karty (m.in. Concussion Bomb) omija
/// osłony i efekty obrażeń. Tożsamość wylosuje dopiero ExposeDamage.
pub(super) fn deal_facedown(st: &mut GameState, id: ObjectId, fx: &mut Effects) {
    deal_selected(st, id, None, fx);
}

/// Odkryty zamiennik bezpośrednio rozdawanej zakrytej karty omija
/// osłony. Dopiero dodatkowe trafienie z Direct Hit! jest obrażeniem.
pub(super) fn direct_faceup(
    state: &mut GameState,
    id: ObjectId,
    roll: crate::state::RollId,
    stream: &mut RollStream,
    fx: &mut Effects,
) {
    let Some(before) = snapshot(state, id) else {
        return;
    };
    let mut d = Deal {
        review: state.abilities.damage_review.take(),
        stream,
        tokens: Effects {
            events: vec![],
            ops: vec![],
        },
        dealt: vec![],
        shields_lost: 0,
        replaced: 0,
    };
    let extra = deal_card(state, id, true, None, true, &mut d);
    if let Some(card) = d.dealt.pop() {
        fx.events.push(match card.kind {
            Some(kind) => Event::FaceupDealt { ship: id, kind },
            None => Event::FacedownDealt { ship: id },
        });
    }
    if extra > 0 {
        run(state, id, extra, 0, &mut d);
        fx.events.push(Event::DamageSuffered {
            roll,
            ship: id,
            hits: extra as u8,
            crits: 0,
            shields_lost: d.shields_lost,
            cards: d.dealt,
            replaced: d.replaced,
        });
    }
    state.abilities.damage_review = d.review.filter(|r| r.player.is_some());
    record(state, id, before, d.tokens, fx);
}

/// Wybór z talii pozostawia kartę zakrytą. Pula automatycznie odejmuje
/// znaną tożsamość. Kolejne losowania są równomierne z pozostałej puli.
pub(super) fn deal_selected(
    st: &mut GameState,
    id: ObjectId,
    kind: Option<DamageKind>,
    fx: &mut Effects,
) {
    let Some(before) = snapshot(st, id) else {
        return;
    };
    let Some(ship) = st.ships.get_mut(&id) else {
        return;
    };
    let hull = ship.counter(Counter::Hull);
    set_counter(ship, Counter::Hull, hull.saturating_sub(1));
    if ship.damage.len() < MAX_DAMAGE_CARDS {
        ship.damage.push(DamageCard {
            faceup: false,
            kind,
        });
        fx.events.push(Event::FacedownDealt { ship: id });
    }
    record(
        st,
        id,
        before,
        Effects {
            events: vec![],
            ops: vec![],
        },
        fx,
    );
}

/// Wynik [`suffer`]: tarcze zdjęte i karty rozdane (w postaci z chwili rozdania).
pub(crate) struct Suffered {
    pub replaced: u8,
    pub shields_lost: u16,
    pub cards: Vec<DamageCard>,
}

/// Obrażenia statku `id` (R7, DMG-1..DMG-5): `hits` zwykłych i `crits` krytycznych. Zmiany
/// i odwrócenia (liczniki, `UndoOp::DamageCards`, żetony) idą do `fx`. Statku nie ma: nic.
pub(crate) fn suffer(
    state: &mut GameState,
    id: ObjectId,
    hits: u16,
    crits: u16,
    stream: &mut RollStream,
    fx: &mut Effects,
) -> Suffered {
    if state.devices.remote(id).is_some() {
        let n = hits.saturating_add(crits);
        if n > 0 {
            super::devices::hit_remote(state, id, n, fx);
        }
        return Suffered {
            replaced: 0,
            shields_lost: 0,
            cards: vec![
                DamageCard {
                    kind: None,
                    faceup: false
                };
                usize::from(n)
            ],
        };
    }
    let Some(before) = snapshot(state, id) else {
        return Suffered {
            replaced: 0,
            shields_lost: 0,
            cards: Vec::new(),
        };
    };
    let mut d = Deal {
        review: state.abilities.damage_review.take(),
        stream,
        tokens: Effects {
            events: Vec::new(),
            ops: Vec::new(),
        },
        dealt: Vec::new(),
        shields_lost: 0,
        replaced: 0,
    };
    run(state, id, hits, crits, &mut d);
    state.abilities.damage_review = d.review.take();
    let Deal {
        tokens,
        dealt,
        shields_lost,
        ..
    } = d;
    record(state, id, before, tokens, fx);
    Suffered {
        replaced: d.replaced,
        shields_lost,
        cards: dealt,
    }
}

/// Liczba pozostałych kart do ustalenia tożsamości przed przeglądem.
pub(crate) fn inspection(st: &GameState, id: ObjectId) -> Option<u32> {
    let s = st.ship(id)?;
    if !s.damage.iter().any(|c| !c.faceup && c.kind.is_none()) {
        return None;
    }
    draw_count(st, id)
}

pub(super) fn draw_count(st: &GameState, id: ObjectId) -> Option<u32> {
    let s = st.ship(id)?;
    let n = pool(st, s.owner).into_iter().map(u32::from).sum();
    (n > 0).then_some(n)
}

/// Poznanie tożsamości kart nie jest ich odkryciem. Skutki zadziałają
/// dopiero po osobnej decyzji o odsłonięciu wybranej karty.
pub(crate) fn inspect(st: &mut GameState, id: ObjectId, stream: &mut RollStream, fx: &mut Effects) {
    let Some(s) = st.ship(id) else { return };
    let owner = s.owner;
    let before = s.damage.clone();
    for (i, c) in before.iter().enumerate() {
        if !c.faceup && c.kind.is_none() {
            let kind = draw_kind(st, owner, stream);
            st.ships.get_mut(&id).unwrap().damage[i].kind = kind;
        }
    }
    let after = st.ships[&id].damage.clone();
    if before != after {
        fx.ops.push(UndoOp::DamageCards {
            ship: id,
            before,
            after,
        });
    }
}

/// Odkrycie losowej zakrytej karty statku `id` (DMG-7): jedno `next_index` wśród zakrytych
/// (kolejność kart na statku), potem tożsamość z puli, jeśli karta jej nie ma; skutek jak przy
/// rozdaniu (karta znana, np. zakryty Direct Hit!, działa ponownie). Zwraca indeks karty
/// i tożsamość (`(None, None)`: statek bez zakrytych kart albo nieobecny).
pub(crate) fn expose(
    state: &mut GameState,
    id: ObjectId,
    roll: crate::state::RollId,
    stream: &mut RollStream,
    fx: &mut Effects,
) -> (Option<u8>, Option<DamageKind>) {
    let Some(before) = snapshot(state, id) else {
        return (None, None);
    };
    let facedown: Vec<usize> = (0..before.0.len())
        .filter(|i| !before.0[*i].faceup)
        .collect();
    let Ok(n) = u32::try_from(facedown.len()) else {
        return (None, None);
    };
    if n == 0 {
        return (None, None);
    }
    let selected = state.abilities.runs.last().and_then(|f| {
        let (target, crate::signal::CardSlot::Damage(index)) = f.ctx.card? else {
            return None;
        };
        let index = usize::from(index);
        (target == id
            && facedown.contains(&index)
            && matches!(f.wait, Some((_,super::ability::Wait::Expose{roll:Some(r),..})) if roll==r))
        .then_some(index)
    });
    let pick =
        selected.unwrap_or_else(|| facedown[usize::try_from(stream.next_index(n)).unwrap_or(0)]);
    let owner = state.ships[&id].owner;
    let mut d = Deal {
        review: state.abilities.damage_review.take(),
        stream,
        tokens: Effects {
            events: Vec::new(),
            ops: Vec::new(),
        },
        dealt: Vec::new(),
        shields_lost: 0,
        replaced: 0,
    };
    let kind = match before.0[pick].kind {
        Some(k) => Some(k),
        None => draw_kind(state, owner, d.stream),
    };
    if let Some(k) = kind
        && let Some(ship) = state.ships.get_mut(&id)
    {
        ship.damage[pick] = DamageCard {
            kind: Some(k),
            faceup: true,
        };
        let extra = card_effect(state, id, pick, &mut d);
        if extra > 0 {
            run(state, id, extra, 0, &mut d);
            // Samo odkrycie karty nie jest obrażeniem. Dodatkowe trafienie
            // z Direct Hit wyzwala obowiązki tak jak trafienie z rzutu.
            fx.events.push(Event::DamageSuffered {
                roll,
                ship: id,
                hits: extra as u8,
                crits: 0,
                shields_lost: d.shields_lost,
                cards: d.dealt,
                replaced: d.replaced,
            });
        }
    }
    let tokens = d.tokens;
    record(state, id, before, tokens, fx);
    (u8::try_from(pick).ok(), kind)
}

/// Krok P.13.5: Disabled Power Regulator (`DisabledPowerRegulator.cs:28-34`, XWA "After you
/// execute an ion maneuver, repair this card") - po manewrze jonowym (`Replaced::Ion`) każda
/// odkryta karta zakrywa się.
pub(crate) fn after_maneuver(
    state: &mut GameState,
    id: ObjectId,
    run: &ManeuverRun,
    fx: &mut Effects,
) {
    if run.replaced != Some(Replaced::Ion) {
        return;
    }
    let Some(ship) = state.ships.get_mut(&id) else {
        return;
    };
    let cards = faceup_cards(ship, DamageKind::DisabledPowerRegulator);
    if cards.is_empty() {
        return;
    }
    let before = ship.damage.clone();
    for i in cards {
        self_repair(ship, id, i, &mut fx.events);
    }
    fx.ops.push(UndoOp::DamageCards {
        ship: id,
        before,
        after: ship.damage.clone(),
    });
}

/// Program odkrytej karty uszkodzeń rodzaju `kind` (krok P.13.5; pusty: skutek liczony gdzie
/// indziej albo karta bez skutku). Karty z rzutem i chwilą "before you engage" wykonuje silnik
/// zdolności jak obowiązki kart (`Must`), więc mają zapis, `Undo` i okna jak inne karty.
pub(crate) fn program(kind: DamageKind) -> &'static CardProgram {
    static PROGRAMS: LazyLock<[CardProgram; 14]> = LazyLock::new(|| DamageKind::ALL.map(build));
    &PROGRAMS[kind.index()]
}

/// Indeks akcji na karcie. Uwzględnia wcześniejszy obowiązkowy skutek.
pub fn repair_action(kind: DamageKind) -> Option<u8> {
    program(kind)
        .abilities
        .iter()
        .position(|a| matches!(a.when, When::Action(_)))
        .map(|i| i as u8)
}

/// Zdolność obowiązkowa karty uszkodzeń.
fn must(label: &str, when: When, steps: Vec<Step>) -> AbilitySpec {
    AbilitySpec {
        label: label.into(),
        when,
        mode: Mode::Must,
        limit: Limit::PerMoment,
        cond: Cond::True,
        targets: Vec::new(),
        cost: Vec::new(),
        steps,
    }
}

/// Rzut 1 kością ataku z karty (`RollSpec::Ability`, klika właściciel statku).
fn roll_one() -> Step {
    Step::Roll {
        color: DieColor::Red,
        count: Num::N(1),
    }
}

fn rolled(face: DieFace) -> Cond {
    Cond::Rolled(face, Cmp::Ge, 1)
}

fn build(kind: DamageKind) -> CardProgram {
    let mut abilities = match kind {
        // StunnedPilot.cs:19-51. Jedno obrażenie na manewr za każdą odkrytą
        // kopię karty, niezależnie od liczby przeszkód.
        DamageKind::StunnedPilot => vec![must(
            "Stunned Pilot",
            When::Event(Ev::ObstacleHit, Subject::This),
            vec![Step::Damage {
                who: ShipRef::This,
                hits: Num::N(1),
                crits: Num::N(0),
            }],
        )],
        // FlyCasual: ConsoleFire.cs:16-57 (wariant SE: przed walką statku), rzut :117-164
        // (`:134` tylko `Success`). XWA: "Before you engage, roll 1 attack die. On a [Hit]
        // result, suffer 1 [Hit] damage."
        DamageKind::ConsoleFire => vec![must(
            "Console Fire",
            When::Window(Window::BeforeEngage),
            vec![
                roll_one(),
                Step::If(
                    rolled(DieFace::Hit),
                    vec![Step::Damage {
                        who: ShipRef::This,
                        hits: Num::N(1),
                        crits: Num::N(0),
                    }],
                    Vec::new(),
                ),
            ],
        )],
        // FlyCasual: WoundedPilot.cs:20-61, rzut :69-100 (`:91-92` Success i Crit). XWA:
        // "After you perform an action, roll 1 attack die. On a [Hit] or [Critical Hit]
        // result, gain 1 stress token."
        DamageKind::WoundedPilot => vec![must(
            "Wounded Pilot",
            When::Event(Ev::ActionPerformed, Subject::This),
            vec![
                roll_one(),
                Step::If(
                    Cond::Any(vec![rolled(DieFace::Hit), rolled(DieFace::Crit)]),
                    vec![Step::Gain(ShipRef::This, TokenType::Stress, Num::N(1))],
                    Vec::new(),
                ),
            ],
        )],
        // FlyCasual: DisabledPowerRegulator.cs:19-27 (`CombatActivation` -> `AssignToken`).
        // XWA: "Before you engage, gain 1 ion token." (naprawa: [`after_maneuver`]).
        DamageKind::DisabledPowerRegulator => vec![must(
            "Disabled Power Regulator",
            When::Window(Window::BeforeEngage),
            vec![Step::Gain(ShipRef::This, TokenType::Ion, Num::N(1))],
        )],
        _ => Vec::new(),
    };
    // Akcja naprawy występuje na ośmiu kartach z damage_deck.json.
    // Pozostałe polecenia "repair this card" są skutkami, nie akcjami.
    if matches!(
        kind,
        DamageKind::BlindedPilot
            | DamageKind::WoundedPilot
            | DamageKind::ConsoleFire
            | DamageKind::WeaponsFailure
            | DamageKind::HullBreach
            | DamageKind::DamagedSensorArray
            | DamageKind::LooseStabilizer
            | DamageKind::FuelLeak
    ) {
        abilities.push(AbilitySpec {
            label: "Repair this card".into(),
            when: When::Action(crate::squad::Difficulty::White),
            mode: Mode::May,
            limit: Limit::Unlimited,
            cond: Cond::True,
            targets: vec![],
            cost: vec![],
            steps: vec![Step::RepairOwnDamage],
        });
    }
    // LooseStabilizer.cs:50-74. Zachowujemy indeks 0 akcji naprawy w zapisach.
    // O rozstrzygnięciu decyduje manewr faktycznie wykonany, po ewentualnej
    // zamianie. Koiogran, stop i lot wsteczny są manewrami zaawansowanymi.
    if kind == DamageKind::LooseStabilizer {
        let mut trigger = must(
            "Loose Stabilizer",
            When::Event(Ev::ManeuverExecuted, Subject::This),
            vec![
                Step::Damage {
                    who: ShipRef::This,
                    hits: Num::N(1),
                    crits: Num::N(0),
                },
                Step::RepairOwnDamage,
            ],
        );
        trigger.cond = Cond::Not(Box::new(Cond::Maneuver {
            bearing: Some(Bearing::Straight),
            advanced: Some(false),
            color: None,
            speed: None,
            full: false,
        }));
        abilities.push(trigger);
    }
    CardProgram {
        abilities,
        passives: Vec::new(),
    }
}

/// `RepairDamage` (właściciela sprawdza reducer): karta odkryta -> zakryta (tożsamość
/// zostaje); zakryta -> zdjęta, kadłub +1 do wartości z karty (wyższy, ustawiony ręcznie,
/// zostaje). Skutek główny wpisu: `UndoOp::DamageCards`.
pub(crate) fn repair(
    state: &mut GameState,
    id: ObjectId,
    card: u8,
) -> Result<(Vec<Event>, Vec<UndoOp>), ActionError> {
    let ship = state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))?;
    let unknown = ActionError::UnknownDamageCard { ship: id, card };
    let target = *ship.damage.get(usize::from(card)).ok_or(unknown)?;
    let before = ship.damage.clone();
    let discarded = !target.faceup;
    if discarded {
        ship.damage.remove(usize::from(card));
        state.abilities.damage_removed(id, card);
    } else {
        ship.damage[usize::from(card)].faceup = false;
    }
    let mut events = vec![Event::DamageRepaired {
        ship: id,
        card,
        kind: target.kind,
        discarded,
    }];
    let mut ops = vec![UndoOp::DamageCards {
        ship: id,
        before,
        after: ship.damage.clone(),
    }];
    if discarded {
        // Indeksy akcji odrzuconej karty nie mogą zablokować następnej.
        let mut removed = Vec::new();
        let mut shifted = Vec::new();
        ship.actions.retain(|kind| {
            if let crate::state::ActionKind::Card {
                card: crate::signal::CardSlot::Damage(i),
                ability,
            } = *kind
                && i >= card
            {
                removed.push(*kind);
                if i > card {
                    shifted.push(crate::state::ActionKind::Card {
                        card: crate::signal::CardSlot::Damage(i - 1),
                        ability,
                    });
                }
                return false;
            }
            true
        });
        if !removed.is_empty() {
            ops.push(UndoOp::RoundActionsCleared {
                ship: id,
                kinds: removed,
                ion_maneuver: false,
            });
            for kind in shifted {
                ship.actions.insert(kind);
                ops.push(UndoOp::ActionPerformed { ship: id, kind });
            }
        }
        let from = ship.counter(Counter::Hull);
        let max = ship.card.as_ref().map_or(u16::MAX, |c| c.hull);
        let to = from.saturating_add(1).min(max.max(from));
        if to != from {
            set_counter(ship, Counter::Hull, to);
            ops.push(UndoOp::Counter {
                ship: id,
                counter: Counter::Hull,
                from,
                to,
            });
            events.push(Event::CounterChanged {
                ship: id,
                counter: Counter::Hull,
                from,
                to,
            });
        }
    }
    Ok((events, ops))
}
