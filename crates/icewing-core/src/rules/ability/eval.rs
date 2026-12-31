//! Wartościowanie wyrażeń programu karty (`Cond`, `Num`, `ShipSet`, koszty) na stanie gry
//! (krok P.13.1, P-D14 pkt 3). Zasięg i łuki przez [`crate::rules::measure`] (baza-baza, bez
//! przeszkód), kolejność zbiorów rosnąco po `ObjectId` (`BTreeMap`), bez float w stanie.
//!
//! Pochodzenie: odpowiednik `ConditionsBlock` i pomocników zasięgu/łuku z FlyCasual
//! (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`):
//! `Abilities\TemplateAbilities\Conditions\*.cs`, `Board\BoardTools.cs` (zasięg między bazami);
//! kodu C# nie kopiujemy.
//!
//! Warianty spoza zakresu kroku (atak, kości, namierzenia, stany) odrzuca wcześniej
//! [`super::supported`]; tu dają fałsz albo 0 (nigdy panika).

use crate::ability::{
    ArcSel, CardFace, CardSel, ChargeSel, Cmp, Cond, Cost, Num, Res, ShipRef, ShipSet, ShipSize,
    Side, TokenColor as TCol, TokenSel, TokenType,
};
use crate::geometry::{BaseSize, ManeuverExtra, ObjectId};
use crate::signal::CardSlot;
use crate::squad::UpgradeCard;
use crate::state::{Counter, GameState, PlayerId, Ship, Token};

use super::super::destruction::destroyed;
use super::super::targeting::{ArcKind, Sector, Weapon, has_turret, measure, weapon, weapons};
use super::super::tokens::{TokenColor, color, ionized};
use super::{AbilityRef, RunCtx};
use crate::ability::WeaponSel;
use crate::state::Attack;

/// Kontekst wartościowania: stan, źródło zdolności, właściciel karty, kontekst przebiegu.
pub(crate) struct Env<'a> {
    pub st: &'a GameState,
    pub src: AbilityRef,
    pub owner: PlayerId,
    pub ctx: &'a RunCtx,
}

/// Żeton stanu odpowiadający rodzajowi z programu (`None` dla namierzenia: wymaga celu).
pub(crate) fn token_of(t: TokenType) -> Option<Token> {
    Some(match t {
        TokenType::Focus => Token::Focus,
        TokenType::Evade => Token::Evade,
        TokenType::Stress => Token::Stress,
        TokenType::Strain => Token::Strain,
        TokenType::Deplete => Token::Deplete,
        TokenType::Calculate => Token::Calculate,
        TokenType::Ion => Token::Ion,
        TokenType::Jam => Token::Jam,
        TokenType::Tractor => Token::Tractor,
        TokenType::Disarm => Token::Disarm,
        TokenType::Cloak => Token::Cloak,
        TokenType::ReinforceFore => Token::ReinforceFore,
        TokenType::ReinforceAft => Token::ReinforceAft,
        TokenType::Lock => return None,
    })
}

/// RR BEARING. Lewy i prawy symbol są różne. Pozycja końcowa Tallona
/// nie zmienia symbolu na tarczy, a stop ma inny symbol niż prosta.
pub(crate) fn same_bearing(a: crate::geometry::Maneuver, b: crate::geometry::Maneuver) -> bool {
    let (a, b) = (a.on_dial(), b.on_dial());
    a.bearing == b.bearing
        && a.extra == b.extra
        && a.direction == b.direction
        && (a.speed == 0) == (b.speed == 0)
}

/// RR BEARING. Każdy manewr poza podstawowymi (prosta, łuk, skręt do przodu z prędkością > 0),
/// czyli Koiogran, Segnor, Talon, wsteczny, ślizg boczny i stop.
pub(crate) fn advanced(m: crate::geometry::Maneuver) -> bool {
    m.extra != ManeuverExtra::None || m.speed == 0
}

pub(crate) fn cmp(a: i32, op: Cmp, b: i32) -> bool {
    match op {
        Cmp::Lt => a < b,
        Cmp::Le => a <= b,
        Cmp::Eq => a == b,
        Cmp::Ne => a != b,
        Cmp::Ge => a >= b,
        Cmp::Gt => a > b,
    }
}

fn token_color(c: TCol) -> TokenColor {
    match c {
        TCol::Green => TokenColor::Green,
        TCol::Orange => TokenColor::Orange,
        TCol::Red => TokenColor::Red,
        TCol::Blue => TokenColor::Blue,
    }
}

/// Licznik ładunków karty `slot` statku i jego wartość z karty (aktywna strona).
pub(crate) fn charge_slot(ship: &Ship, slot: CardSlot) -> Option<(Counter, u16)> {
    let card = ship.card.as_ref()?;
    match slot {
        // Zdolności statku (np. Fire Convergence) wydają ładunki z karty pilota.
        CardSlot::Pilot | CardSlot::ShipAbility => Some((Counter::Charges, card.charges)),
        CardSlot::Upgrade(i) => {
            let u = card.upgrades.get(usize::from(i))?;
            Some((
                Counter::UpgradeCharges(i),
                u.charges_on(ship.flipped.contains(&i)),
            ))
        }
        CardSlot::Condition(_)
        | CardSlot::Damage(_)
        | CardSlot::Obstacle(_)
        | CardSlot::Device(_)
        | CardSlot::Tractor => None,
    }
}

/// Licznik zasobu na statku i jego wartość z karty.
pub(crate) fn res_counter(ship: &Ship, card: Option<CardSlot>, r: &Res) -> Option<(Counter, u16)> {
    let c = ship.card.as_ref()?;
    match r {
        Res::Force => Some((Counter::Force, c.force)),
        Res::Shield => Some((Counter::Shields, c.shields)),
        Res::Charge | Res::ChargeOf(_) => charge_slot(ship, card?),
    }
}

impl Env<'_> {
    fn src_ship(&self) -> Option<&Ship> {
        self.st.ship(self.src.ship)
    }

    fn referenced_id(&self, r: ShipRef) -> Option<ObjectId> {
        match r {
            ShipRef::This => Some(self.src.ship),
            ShipRef::Target(i) => self
                .ctx
                .targets
                .get(usize::from(i))
                .and_then(|g| g.first().copied()),
            ShipRef::Each => self.ctx.each,
            ShipRef::Ev => self.ctx.ev,
            ShipRef::EvOther => self.ctx.ev_other,
            ShipRef::GrantedTarget => self.ctx.granted_target,
            // Krok P.13.3: najpierw atak momentu (zdarzenie ataku albo po ataku), potem atak w
            // toku (okna ataku).
            ShipRef::Attacker => self.ctx.attack.map(|a| a.0).or(self
                .st
                .attack
                .as_ref()
                .map(|a| a.attacker)),
            ShipRef::Defender => self.ctx.attack.map(|a| a.1).or(self
                .st
                .attack
                .as_ref()
                .map(|a| a.defender)),
            ShipRef::Affected => self.ctx.affected,
        }
    }

    /// Statek z odwołania (`None`: brak celu albo statek zszedł ze stołu).
    pub fn ship(&self, r: ShipRef) -> Option<ObjectId> {
        self.referenced_id(r).filter(|&id| {
            self.st.ships.contains_key(&id)
                || self.fight().is_some_and(|a| {
                    a.attacker == self.src.ship
                        && a.defender == id
                        && self.st.devices.remote(id).is_some()
                })
        })
    }

    /// Przy pomiarach i namierzeniach atakujący może być też oddziałem.
    /// Sam żeton nie spełnia warunków dotyczących wrogiego statku.
    pub(super) fn object(&self, r: ShipRef) -> Option<ObjectId> {
        if matches!(r, ShipRef::Target(_) | ShipRef::Each) {
            return self
                .referenced_id(r)
                .filter(|&id| self.st.ships.contains_key(&id) || self.non_ship_object(id));
        }
        if r == ShipRef::EvOther
            && let Some(Token::Lock { target }) = self.ctx.ev_token
            && self
                .ctx
                .action
                .is_some_and(|(k, _)| k == crate::state::ActionKind::Lock)
        {
            return self.st.lock_target(target).then_some(target);
        }
        if r == ShipRef::Attacker
            && let Some(a) = self.fight()
            && self
                .st
                .devices
                .remote(a.attacker)
                .is_some_and(|d| d.kind.is_team())
        {
            return Some(a.attacker);
        }
        self.ship(r)
    }

    /// Atak, którego dotyczy zdolność (krok P.13.3): z momentu, inaczej atak w toku.
    pub fn fight(&self) -> Option<&Attack> {
        self.ctx.fight.as_deref().or(self.st.attack.as_ref())
    }

    fn get(&self, r: ShipRef) -> Option<(ObjectId, &Ship)> {
        let id = self.ship(r)?;
        Some((id, self.st.ship(id)?))
    }

    /// Ta sama ocena z innym statkiem `Each`.
    fn with_each<T>(&self, each: ObjectId, f: impl FnOnce(&Env) -> T) -> T {
        let mut ctx = self.ctx.clone();
        ctx.each = Some(each);
        f(&Env {
            st: self.st,
            src: self.src,
            owner: self.owner,
            ctx: &ctx,
        })
    }

    /// Karta z wyboru (`This` = karta zdolności na statku zdolności).
    pub fn card(&self, c: &CardSel) -> Option<(ObjectId, CardSlot)> {
        match c {
            CardSel::This => Some((self.src.ship, self.src.card)),
            CardSel::Chosen => self.ctx.card,
            CardSel::RecurringPilot => {
                let ship = self.st.ship(self.src.ship)?;
                (ship.card.as_ref()?.charge_recover > 0).then_some((self.src.ship, CardSlot::Pilot))
            }
            CardSel::Named(key) => {
                let ship = self.src.ship;
                let card = self.st.ship(ship)?.card.as_ref()?;
                if card.pilot.xws == *key {
                    return Some((ship, CardSlot::Pilot));
                }
                let index = card.upgrades.iter().position(|u| u.card.xws == *key)?;
                Some((ship, CardSlot::Upgrade(u8::try_from(index).ok()?)))
            }
            CardSel::Weapon => {
                let attack = self.fight()?;
                match attack.weapon {
                    Weapon::Card { card } => Some((attack.attacker, CardSlot::Upgrade(card))),
                    _ => None,
                }
            }
            CardSel::Upgrade { .. } | CardSel::RecoverableCharge(_) => None,
        }
    }

    /// Kandydaci `ChooseCard(Upgrade{..})`: ulepszenia statku `of` ze slotu i ładunkami.
    pub fn card_candidates(&self, c: &CardSel) -> Option<(ObjectId, Vec<CardSlot>)> {
        if let CardSel::RecoverableCharge(who) = c {
            let (id, mut list) = self.card_candidates(&CardSel::Upgrade {
                of: *who,
                slot: None,
                charge: ChargeSel::RecoverableNonRecurring,
            })?;
            let ship = self.st.ship(id)?;
            let card = ship.card.as_ref()?;
            if card.charge_recover <= 0 && ship.counter(Counter::Charges) < card.charges {
                list.insert(0, CardSlot::Pilot);
            }
            return Some((id, list));
        }
        let CardSel::Upgrade { of, slot, charge } = c else {
            return self.card(c).map(|(s, c)| (s, vec![c]));
        };
        let (id, ship) = self.get(*of)?;
        let card = ship.card.as_ref()?;
        let list = card
            .upgrades
            .iter()
            .enumerate()
            .filter_map(|(i, u)| {
                let i = u8::try_from(i).ok()?;
                let ok = !u.assigned_away()
                    && slot.as_ref().is_none_or(|s| *s == u.slot)
                    && charge_ok(ship, i, u, *charge);
                ok.then_some(CardSlot::Upgrade(i))
            })
            .collect();
        Some((id, list))
    }

    /// Licznik zasobu `r` statku `who` (dla ładunków: karta zdolności albo wybrana).
    pub fn res(&self, who: ObjectId, r: &Res) -> Option<(ObjectId, Counter, u16)> {
        let (id, slot) = match r {
            Res::Charge => (self.src.ship, Some(self.src.card)),
            Res::ChargeOf(c) => {
                let (s, slot) = self.card(c)?;
                (s, Some(slot))
            }
            Res::Force | Res::Shield => (who, None),
        };
        let ship = self.st.ship(id)?;
        let (counter, max) = res_counter(ship, slot, r)?;
        Some((id, counter, max))
    }

    pub fn tokens_match(&self, sel: &TokenSel, t: Token) -> bool {
        match sel {
            TokenSel::Kind(TokenType::Lock) => matches!(t, Token::Lock { .. }),
            TokenSel::Missing(r) => self.get(*r).is_some_and(|(_, ship)| match t {
                Token::Lock { .. } => !ship
                    .tokens
                    .iter()
                    .any(|(token, _)| matches!(token, Token::Lock { .. })),
                _ => ship.token_count(t) == 0,
            }),
            TokenSel::LockOn(r) => {
                matches!(t, Token::Lock { target } if self.object(*r) == Some(target))
            }
            TokenSel::Kind(k) => token_of(*k) == Some(t),
            TokenSel::Color(c) => color(t) == token_color(*c),
            TokenSel::AnyOf(v) => v.iter().any(|s| self.tokens_match(s, t)),
            TokenSel::Ev => self.ctx.ev_token == Some(t),
            TokenSel::Any => true,
        }
    }

    /// Pasujące żetony statku (rodzaj, liczba), rosnąco.
    pub fn matching(&self, ship: &Ship, sel: &TokenSel) -> Vec<(Token, u16)> {
        ship.tokens
            .iter()
            .filter(|(t, _)| self.tokens_match(sel, **t))
            .map(|(t, n)| (*t, *n))
            .collect()
    }

    fn count_tokens(&self, ship: &Ship, sel: &TokenSel) -> i32 {
        self.matching(ship, sel)
            .iter()
            .map(|(_, n)| i32::from(*n))
            .sum()
    }

    pub fn num(&self, n: &Num) -> i32 {
        let v = match n {
            Num::N(v) => i32::from(*v),
            Num::Count(s) => i32::try_from(self.set(s).len()).unwrap_or(i32::MAX),
            Num::Tokens(r, sel) => self.get(*r).map_or(0, |(_, s)| self.count_tokens(s, sel)),
            Num::Counter(r, res) => self
                .ship(*r)
                .and_then(|id| self.res(id, res))
                .and_then(|(id, c, _)| self.st.ship(id).map(|s| i32::from(s.counter(c))))
                .unwrap_or(0),
            Num::Chosen => self.ctx.chosen.map_or(0, i32::from),
            Num::Rolled(face) => self.rolled(*face),
            Num::EngagementStep => {
                let queue = crate::rules::queue(self.st);
                queue
                    .iter()
                    .filter(|q| q.done)
                    .map(|q| q.initiative)
                    .min()
                    .or_else(|| queue.first().map(|q| q.initiative))
                    .map_or(0, i32::from)
            }
            Num::RolledCount => self.ctx.rolled.len() as i32,
            Num::EvCount => i32::from(self.ctx.event_count),
            Num::AttackResults(face) => self.fight().map_or(0, |attack| {
                i32::from(super::super::combat::attack_results(self.st, attack, *face))
            }),
            Num::Agility(who) => self.get(*who).map_or(0, |(id, ship)| {
                let base = super::super::targeting::base_agility(self.st, id, ship);
                let cloaked = super::super::tokens::cloaked(ship);
                // RR AGILITY. Structural Damage odejmuje kość tylko przy obronie.
                base.saturating_add(2 * i32::from(cloaked)).max(0)
            }),
            Num::FriendlyBombs(r) | Num::FriendlyDevicesInArc(r) => {
                self.ship(*r).map_or(0, |ship| {
                    self.st
                        .devices
                        .tokens
                        .iter()
                        .filter(|d| {
                            d.owner == self.owner
                                && if matches!(n, Num::FriendlyBombs(_)) {
                                    d.kind.is_bomb()
                                        && self.range(ship, d.id).is_some_and(|range| range <= 1)
                                } else {
                                    d.kind.is_device()
                                        && self.in_arc(ship, d.id, &ArcSel::AttackArc)
                                }
                        })
                        .count() as i32
                })
            }
            Num::FriendlyLocks(r) => self.object(*r).map_or(0, |target| {
                self.st
                    .ships
                    .iter()
                    .filter(|(id, _)| super::hooks::friendly(self.st, self.src.ship, **id))
                    .map(|(_, s)| i32::from(s.token_count(Token::Lock { target })))
                    .sum()
            }),
            Num::DamageCards(r) => self.get(*r).map_or(0, |(_, s)| s.damage.len() as i32),
            Num::HullRemaining(r) => self
                .get(*r)
                .map_or(0, |(_, s)| i32::from(s.counter(Counter::Hull))),
            Num::AttackDice | Num::DefenseDice => self.fight().map_or(0, |a| {
                i32::from(a.rolled_dice[usize::from(matches!(n, Num::DefenseDice))])
            }),
            Num::Rerollable => i32::from(super::super::combat::rerollable(
                self.st,
                self.src.ship,
                &[],
            )),
            Num::DiceCount | Num::DieCount(_) => {
                let dice = super::super::combat::current_faces(self.st);
                match n {
                    Num::DieCount(face) => dice.iter().filter(|v| *v == face).count() as i32,
                    _ => dice.len() as i32,
                }
            }
            Num::AttackRange => self.fight().map_or(0, |a| i32::from(a.range)),
            Num::Add(a, b) => self.num(a).saturating_add(self.num(b)),
            Num::Min(a, b) => self.num(a).min(self.num(b)),
            Num::Max(a, b) => self.num(a).max(self.num(b)),
            Num::RemainingHits | Num::RemainingCrits => self
                .fight()
                .filter(|a| a.step.unpaired() || a.step.after_neutralize())
                .and_then(|a| a.result)
                .map_or(0, |r| {
                    i32::from(if matches!(n, Num::RemainingHits) {
                        r.hits
                    } else {
                        r.crits
                    })
                }),
            Num::RemainingEvades => self
                .fight()
                .filter(|a| a.step.unpaired())
                .and_then(|a| a.result)
                .map_or(0, |r| i32::from(r.evades)),
            Num::Initiative(r) => self.get(*r).map_or(0, |(id, _)| {
                i32::from(super::super::initiative(self.st, id))
            }),
            // Brak odsłoniętego manewru = 0 (decyzja kierownika 2026-12-03); "if revealed"
            // zapisuje się warunkiem `Revealed`.
            Num::RevealedSpeed(r) => self.revealed(*r).map_or(0, |m| i32::from(m.speed)),
        };
        v.clamp(-10_000, 10_000)
    }

    /// Manewr odsłonięty przez statek w tej rundzie (tarcze zdejmuje koniec rundy).
    fn revealed(&self, r: ShipRef) -> Option<crate::geometry::Maneuver> {
        let id = self.ship(r)?;
        self.st.dials.get(&id).and_then(|d| d.revealed)
    }

    /// Pasmo zasięgu baza-baza (`None` = poza zasięgiem 5).
    pub fn range(&self, a: ObjectId, b: ObjectId) -> Option<u8> {
        let (ship, target) = match (self.st.ship(a), self.st.ship(b)) {
            (Some(sa), Some(sb)) => {
                return measure((sa.pose, sa.size), (sb.pose, sb.size), &[], &[]).base_range;
            }
            (Some(s), None) => (s, b),
            (None, Some(s)) => (s, a),
            (None, None) => return None,
        };
        super::super::range_band(super::super::devices::lock_distance(self.st, target, ship)?)
    }

    /// Zmiana zasięgu dotyczy tylko odległości do źródła efektu.
    fn range_matches(&self, a: ObjectId, b: ObjectId, lo: u8, hi: u8) -> bool {
        let Some(band) = self.range(a, b) else {
            return false;
        };
        if (lo..=hi).contains(&band) {
            return true;
        }
        if !matches!(self.src.card, CardSlot::Upgrade(_))
            || lo > 1
            || !(2..=3).contains(&band)
            || (self.src.ship != a && self.src.ship != b)
            || !super::hooks::friendly(self.st, a, b)
        {
            return false;
        }
        self.src_ship().is_some_and(|s| {
            super::hooks::last(self.st, self.src.ship, s, |h| {
                (*h == crate::ability::Hook::CloseAlliesForUpgrades).then_some(())
            })
            .is_some()
        })
    }

    pub(super) fn sectors(
        &self,
        of: ObjectId,
        ship: &Ship,
        arc: &ArcSel,
        out: &mut Vec<Sector>,
    ) -> bool {
        match arc {
            ArcSel::Front => out.push(Sector::Front),
            ArcSel::Rear => out.push(Sector::Rear),
            ArcSel::Left => out.push(Sector::Left),
            ArcSel::Right => out.push(Sector::Right),
            ArcSel::FullFront => out.push(Sector::FullFront),
            ArcSel::FullRear => out.push(Sector::FullRear),
            ArcSel::Bullseye => out.push(Sector::Bullseye),
            ArcSel::Turret if has_turret(ship) => {
                out.extend(ArcKind::SingleTurret.sectors(ship.turret));
            }
            ArcSel::DoubleTurret if has_turret(ship) => {
                out.extend(ArcKind::DoubleTurret.sectors(ship.turret));
            }
            ArcSel::Turret | ArcSel::DoubleTurret => {}
            ArcSel::Firing => {
                for (_, w) in weapons(ship) {
                    out.extend(w.arc.sectors(ship.turret));
                }
            }
            ArcSel::AnyOf(v) => {
                for a in v {
                    if !self.sectors(of, ship, a, out) {
                        return false;
                    }
                }
            }
            // Krok P.13.3: łuk broni ataku (tylko od atakującego).
            ArcSel::AttackArc => {
                let Some(attack) = self.fight().filter(|a| a.attacker == of) else {
                    return false;
                };
                if let Some(arc) = attack.arc.as_ref() {
                    if matches!(arc, ArcSel::AttackArc | ArcSel::AnyOf(_)) {
                        return false;
                    }
                    return self.sectors(of, ship, arc, out);
                }
                let Some(w) = weapon(ship, attack.weapon) else {
                    return false;
                };
                out.extend(w.arc.sectors(ship.turret));
            }
        }
        true
    }

    /// Statek `target` w łuku `arc` statku `of`.
    pub fn in_arc(&self, of: ObjectId, target: ObjectId, arc: &ArcSel) -> bool {
        let Some(a) = self.st.ship(of) else {
            let front = match arc {
                ArcSel::Front | ArcSel::Firing => true,
                ArcSel::AttackArc => self.fight().is_some_and(|a| a.attacker == of),
                ArcSel::AnyOf(arcs) => return arcs.iter().any(|a| self.in_arc(of, target, a)),
                _ => false,
            };
            return front
                && of != target
                && super::super::targeting::team_shot(self.st, of, target, false)
                    .is_some_and(|s| s.in_arc);
        };
        let mut sectors = Vec::new();
        if of == target || !self.sectors(of, a, arc, &mut sectors) || sectors.is_empty() {
            return false;
        }
        if sectors.contains(&Sector::Bullseye)
            && super::super::targeting::close_bullseye(self.st, of, a, target)
        {
            return true;
        }
        super::super::targeting::measure_unit(self.st, a, target, &sectors, &[], false)
            .is_some_and(|s| s.in_arc)
    }

    fn side_ok(&self, id: ObjectId, side: Side) -> bool {
        if self.st.devices.remote(id).is_some() {
            return side != Side::Friendly
                && self
                    .fight()
                    .is_some_and(|a| a.attacker == self.src.ship && a.defender == id);
        }
        let Some(s) = self.st.ship(id) else {
            return false;
        };
        match side {
            Side::Friendly => super::hooks::friendly(self.st, self.src.ship, id),
            Side::Enemy => s.owner != self.owner,
            Side::Any => true,
        }
    }

    // R2 i Target Assist Algorithm widzą również bomby i miny. Samą
    // możliwość namierzenia sprawdzają Lockable i czynność namierzania.
    fn non_ship_object(&self, id: ObjectId) -> bool {
        self.st.obstacles.on_table(id) || self.st.devices.on_table(id)
    }

    /// Powód, dla którego statek nie należy do zbioru (`None` = należy). Kolejność: strona,
    /// zasięg i łuk, reszta.
    pub fn why_not(&self, s: &ShipSet, id: ObjectId) -> Option<SetMiss> {
        if self.st.ships.contains_key(&id) {
            if !self.side_ok(id, s.side) {
                return Some(SetMiss::Side);
            }
        } else if !s.objects || !self.non_ship_object(id) {
            return Some(SetMiss::Other);
        } else if s.side != Side::Any
            && !self
                .st
                .devices
                .token(id)
                .is_some_and(|d| (s.side == Side::Friendly) == (d.owner == self.owner))
        {
            // RR Enemy/Friendly: dotyczy także urządzeń, ale nie przeszkód.
            return Some(SetMiss::Side);
        }
        if s.other && id == self.src.ship {
            return Some(SetMiss::Other);
        }
        let from = self.object(s.from);
        if let Some((lo, hi)) = s.range {
            let Some(from) = from else {
                return Some(SetMiss::Range);
            };
            let allowed = |band: Option<u8>| band.is_some_and(|b| (lo..=hi).contains(&b));
            if !(self.range_matches(from, id, lo, hi)
                || (s.via_probe
                    && self.st.ship(from).is_some_and(|ship| {
                        super::super::devices::via_probe(self.st, ship.owner, id, allowed)
                    })))
            {
                return Some(SetMiss::Range);
            }
        }
        if let Some(arc) = &s.arc {
            let Some(from) = from else {
                return Some(SetMiss::Range);
            };
            if !self.in_arc(from, id, arc) {
                return Some(SetMiss::Range);
            }
        }
        if !self.with_each(id, |e| e.cond(&s.cond)) {
            return Some(SetMiss::Other);
        }
        None
    }

    /// Statki zbioru, rosnąco po identyfikatorze.
    pub fn set(&self, s: &ShipSet) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self
            .st
            .ships
            .keys()
            .copied()
            .filter(|id| self.why_not(s, *id).is_none())
            .collect();
        if s.objects {
            ids.extend(
                self.st
                    .obstacles
                    .tokens
                    .iter()
                    .map(|t| t.id)
                    .chain(self.st.devices.tokens.iter().map(|t| t.id))
                    .filter(|id| self.why_not(s, *id).is_none()),
            );
            ids.sort_unstable();
        }
        ids
    }

    fn size_of(ship: &Ship) -> ShipSize {
        match ship.size {
            BaseSize::Small => ShipSize::Small,
            BaseSize::Medium => ShipSize::Medium,
            BaseSize::Large => ShipSize::Large,
        }
    }

    pub fn cond(&self, c: &Cond) -> bool {
        match c {
            Cond::True => true,
            Cond::Not(x) => !self.cond(x),
            Cond::All(v) => v.iter().all(|x| self.cond(x)),
            Cond::Any(v) => v.iter().any(|x| self.cond(x)),
            Cond::Removable(r,sel) => self.get(*r).is_some_and(|(id,ship)| {
                self.matching(ship,sel).into_iter().any(|(token,_)|super::hooks::can_remove(self.st,id,token))
            }),
            Cond::HasToken(r, sel, op, n) => self
                .get(*r)
                .is_some_and(|(_, s)| cmp(self.count_tokens(s, sel), *op, i32::from(*n))),
            Cond::Stressed(r) => self
                .get(*r)
                .is_some_and(|(_, s)| s.token_count(Token::Stress) > 0),
            Cond::Ionized(r) => self.get(*r).is_some_and(|(_, s)| ionized(s)),
            Cond::FriendlyBomb => self.ctx.bomb_owner == Some(self.owner),
            Cond::Marked(who) => self.ship(*who).is_some_and(|id| {
                self.st.abilities.timed.iter().any(|r| {
                    r.ship == id && r.hook == crate::ability::Hook::AbilityMarker
                        && r.src.ship == self.src.ship && r.src.card == self.src.card
                })
            }),
            Cond::HasDamageAction => !super::steps_action::damage_actions(self.st,self.src.ship).is_empty(),
            Cond::CanRepairAgain => self.st.ship(self.src.ship)
                .and_then(|s|s.damage.get(usize::from(self.ctx.event_count)))
                .is_some_and(|c|!c.faceup && c.kind.is_some_and(|k|!k.is_pilot())),
            Cond::NoDeviceThisRound => !self.st.devices.dropped(self.src.ship),
            Cond::ChosenObstacle => self.ctx.each.is_some_and(|id| super::super::obstacle::shapes(self.st).any(|(n,_)| n == id)),
            Cond::ChosenDevice => self.ctx.each.and_then(|id| self.st.devices.token(id)).is_some_and(|d| d.kind.is_device()),
            Cond::CoordinatedTeam => self.ctx.ev_other.and_then(|id| self.st.devices.remote(id)).is_some_and(|d| d.kind.is_team() && d.owner == self.owner),
            Cond::DeviceRoll => self.st.abilities.runs.last().is_some_and(|f| f.ctx.device_reviewer == Some(self.src.ship)),
            Cond::ObstructedByExplosive => self.fight().is_some_and(|a| {
                let Some(attacker) = self.st.ship(a.attacker) else {return false;};
                let Some(arc) = a.arc.as_ref() else {return false;};
                let mut sectors = Vec::new();
                self.sectors(a.attacker, attacker,arc,&mut sectors)
                    && super::super::targeting::explosive_in_line(self.st,attacker,a,&sectors)
            }),
            Cond::DroppedBomb => self.ctx.device.and_then(|id| self.st.devices.token(id)).is_some_and(|d| d.kind.is_bomb()),
            Cond::BeforeTurn(r, w) => self.ship(*r).is_some_and(|id| super::moments::window_open(self.st, id, *w)),
            Cond::Tie(who) => self.get(*who).and_then(|(_, ship)| ship.card.as_ref())
                .is_some_and(|c| c.ship.xws.starts_with("tie")),
            Cond::Lockable(who, on) => self.ship(*who).zip(self.object(*on))
                .is_some_and(|(id, target)| super::super::actions::can_acquire_lock(self.st, id, target)),
            Cond::TurretFacing(who, facing) => self.get(*who)
                .is_some_and(|(_, s)| s.turret == *facing && super::super::targeting::has_turret(s)),
            Cond::OnObstacle(r) => self
                .get(*r)
                .is_some_and(|(_, s)| super::super::obstacle::at_zero(self.st, s, None)),
            Cond::ObstacleRange {
                who,
                min,
                max,
                kind,
            } => self.get(*who).is_some_and(|(_, s)| {
                super::super::obstacle::in_range_at(self.st, s.pose, s.size, *kind, *min, *max)
            }),
            Cond::ViaProbe(who, min, max) => self.ship(*who).is_some_and(|target| {
                super::super::devices::via_probe(self.st, self.owner, target, |band| {
                    band.is_some_and(|r| (*min..=*max).contains(&r))
                })
            }),
            Cond::NearFriendlyBuoy(who) => self.get(*who).is_some_and(|(_, s)| {
                self.st.devices.tokens.iter().any(|d| {
                    d.owner == self.owner
                        && d.kind.is_buoy()
                        && crate::geometry::device::ship_distance_um(d.kind, d.pose, s.pose, s.size)
                            <= super::super::RANGE_BAND_UM
                })
            }),
            Cond::NearbyExplosive(who) => self
                .get(*who)
                .is_some_and(|(_, s)| self.st.devices.tokens.iter().any(|d| d.nearby_explosive(s))),
            Cond::RemoteRange(who, side, min, max) => self.get(*who).is_some_and(|(_, s)| {
                self.st.devices.tokens.iter().any(|d| {
                    let distance = crate::geometry::device::ship_distance_um(d.kind, d.pose, s.pose, s.size);
                    d.kind.is_remote()
                        && (*side == Side::Any || (*side == Side::Friendly) == (d.owner == self.owner))
                        && super::super::range_band(distance).is_some_and(|r| (*min..=*max).contains(&r))
                })
            }),
            Cond::ObjectiveRange(who, min, max) => self.get(*who).is_some_and(|(_, s)| {
                let mission = &self.st.mission;
                (0..mission.satellites().len())
                    .filter_map(|i| mission.objective_pose(i))
                    .any(|pose| {
                        let distance = super::super::mission::satellite_distance(s, pose);
                        super::super::range_band(distance).is_some_and(|r| (*min..=*max).contains(&r))
                    })
            }),
            Cond::DeviceRange {
                who,
                side,
                min,
                max,
            } => self.get(*who).is_some_and(|(_, s)| {
                self.st.devices.tokens.iter().any(|d| {
                    if !d.kind.is_device()
                        || (*side != Side::Any
                            && (*side == Side::Friendly) != (d.owner == self.owner))
                    {
                        return false;
                    }
                    let distance =
                        crate::geometry::device::ship_distance_um(d.kind, d.pose, s.pose, s.size);
                    let band = super::super::RANGE_BAND_UM;
                    (*min == 0 || distance > (i64::from(*min) - 1) * band)
                        && distance <= i64::from(*max) * band
                })
            }),
            Cond::Damaged(r) => self.get(*r).is_some_and(|(_, s)| !s.damage.is_empty()),
            Cond::CritDamaged(r) => self
                .get(*r)
                .is_some_and(|(_, s)| s.damage.iter().any(|d| d.faceup)),
            Cond::Repairable(r, what) => self
                .ship(*r)
                .is_some_and(|id| !super::repair_choices(self.st, id, *what).is_empty()),
            Cond::Destroyed(r) => self.referenced_id(*r).is_some_and(|id| {
                self.ctx.destroyed == Some(id) || self.st.ship(id).is_some_and(destroyed)
            }),
            Cond::Counter(r, res, op, n) => {
                let v = self.num(&Num::Counter(*r, res.clone()));
                cmp(v, *op, self.num(n))
            }
            Cond::BelowCapacity(r, res) => self
                .ship(*r)
                .and_then(|id| self.res(id, res))
                .is_some_and(|(id, counter, max)| {
                    self.st.ship(id).is_some_and(|s| s.counter(counter) < max)
                }),
            Cond::InArc { of, target, arc } => match (self.object(*of), self.object(*target)) {
                (Some(a), Some(b)) => self.in_arc(a, b, arc),
                _ => false,
            },
            Cond::Range { a, b, min, max } => match (self.object(*a), self.object(*b)) {
                (Some(a), Some(b)) => self.range_matches(a,b,*min,*max),
                _ => false,
            },
            Cond::Side(r, side) => self.ship(*r).is_some_and(|id| self.side_ok(id, *side)),
            Cond::SameSide(a, b) => match (self.get(*a), self.get(*b)) {
                (Some((a, _)), Some((b, _))) => super::hooks::friendly(self.st, a, b),
                _ => false,
            },
            Cond::Is(a, b) => match (self.ship(*a), self.ship(*b)) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
            Cond::Initiative(r, op, n) => self.get(*r).is_some_and(|(id, _)| {
                cmp(
                    i32::from(super::super::initiative(self.st, id)),
                    *op,
                    self.num(n),
                )
            }),
            Cond::WouldRecover(r) => self.ship(*r).is_some_and(|id| {
                self.st.abilities.deferred_end &&
                super::super::end_phase::recovery_plan(self.st, id).iter().any(|&(_, _, n)| n > 0)
            }),
            Cond::ExecutedManeuver(r) => self.ship(*r).is_some_and(|id| {
                self.st.abilities.timed.iter().any(|r| r.ship==id && r.hook==crate::ability::Hook::ExecutedSpeed)
            }),
            Cond::HasRedOrOrange(r) => self.get(*r).is_some_and(|(id,s)|{
                use super::super::tokens::{color, TokenColor};
                s.tokens.keys().any(|t| matches!(color(*t), TokenColor::Orange|TokenColor::Red) && super::hooks::can_remove(self.st,id,*t))
                    || self.st.ships.values().any(|holder| holder.token_count(Token::Lock{target:id})>0)
            }),
            Cond::HasEngaged(r) => self.get(*r).is_some_and(|(_,ship)|ship.engaged),
            Cond::Droid(r) => self.get(*r).and_then(|(_, s)| s.card.as_ref()).is_some_and(|c| c.droid),
            Cond::Size(r, size) => self.get(*r).is_some_and(|(_, s)| Self::size_of(s) == *size),
            Cond::Direction(dir) => self
                .ctx
                .maneuver
                .is_some_and(|m| m.maneuver.direction == Some(*dir)),
            Cond::HasEvAction(who) => {
                self.ship(*who)
                    .zip(self.ctx.action)
                    .is_some_and(|(id, (kind, _))| {
                        super::super::actions::has_action(self.st, id, kind)
                    })
            }
            Cond::ActionFromUpgrade(slot) => {
                let Some((kind, color)) = self.ctx.action else {
                    return false;
                };
                let Some((id, ship)) = self.get(ShipRef::Ev) else {
                    return false;
                };
                ship.card
                    .iter()
                    .flat_map(|c| &c.upgrades)
                    .enumerate()
                    .any(|(i, u)| {
                        let side = usize::from(ship.flipped.contains(&(i as u8)));
                        u.slot == *slot
                            && u.bar[side].iter().any(|b| {
                                b.kind == crate::squad::BarKind::from(kind)
                                    && super::super::actions::action_difficulty(
                                        self.st, id, kind, b.color,
                                    ) == color
                            })
                    })
            }
            Cond::Activating(who) => self.ship(*who).is_some_and(|id| super::super::activation::activating(self.st, id)),
            Cond::LinkedIg(id)=>self.st.ship(*id).is_some_and(|s|s.owner==self.owner && *id!=self.src.ship && s.card.as_ref().is_some_and(|c|c.upgrades.iter().any(|u|u.card.xws=="ig2000"))),
            Cond::AfterForces => self.st.phase==crate::state::Phase::Setup && self.st.obstacles.ready() && super::super::deployment::ready(self.st).is_ok(),
            Cond::BeforeForces => self.st.phase==crate::state::Phase::Setup && self.st.deployed.is_empty(),
            Cond::Fleeing => super::super::reserve::fleeing(self.st,self.src.ship),
            Cond::HasStash=>self.st.abilities.illicit.contains_key(&self.src.ship),
            Cond::CanReceive(r) => self.ship(*r).is_some_and(|id|super::equipment::available(self.st,self.src.ship,id)),
            Cond::Allied(r) => self.get(*r).is_some_and(|(_,s)|self.src_ship().is_some_and(|src| super::hooks::allied(src,s))),
            Cond::HasDial(r)=>self.ship(*r).is_some_and(|id|self.st.dials.contains_key(&id)),
            Cond::CarrierLock(r) => self.ctx.moment.zip(self.ship(*r)).is_some_and(|(id,ship)|self.st.abilities.moments.iter().any(|m|m.id==id && m.carrier_locks.contains(&ship))),
            Cond::CanLand => self.ctx.maneuver.is_some() && self.ctx.obstacle.is_some_and(|id|
                super::super::obstacle_effects::can_land(self.st,self.src.ship,id)),
            Cond::PassedObstacle => self.ctx.moment.is_some_and(|id|self.st.abilities.moments.iter().any(|m| m.id==id && m.passed_obstacle)),
            Cond::Deployed | Cond::CrossedObstacle => self.ctx.moment.is_some_and(|id|self.st.abilities.moments.iter().any(|m| m.id==id && if matches!(c,Cond::Deployed){m.deployed}else{m.crossed_obstacle})),
            Cond::MovedThrough(r) => {
                self.ctx
                    .moment
                    .zip(self.ship(*r))
                    .is_some_and(|(id, ship)| {
                        self.st
                            .abilities
                            .moments
                            .iter()
                            .any(|m| m.id == id && m.crossed.contains(&ship))
                    })
            }
            Cond::ReplacingAction => super::run::replacement(self.st)
                .is_some_and(|src| src.ship == self.src.ship && src.card == self.src.card),
            Cond::PurpleAction(kind) | Cond::WhiteAction(kind) => {
                use crate::squad::Difficulty::{White,Purple};
                let expected=if matches!(c,Cond::PurpleAction(_)) {Purple} else {White};
                match super::grant_for(self.st, self.src.ship, Some((*kind).into())).and_then(|(c, _)| c) {
                    Some(c) => c == expected,
                    None => crate::rules::action_bar(self.st, self.src.ship).iter().any(|entry| {
                        !entry.linked && entry.kind == (*kind).into() && entry.color == expected
                    }),
                }
            }
            Cond::AttemptedAction => self.ctx.attempted,
            Cond::CoordinateAllowed(who) => self.ship(*who).is_some_and(|id| {
                super::super::actions::coordinate_target(self.st, self.src.ship, id)
            }),
            Cond::SameChassis(a, b) => self.get(*a).zip(self.get(*b)).is_some_and(|((_, sa), (_, sb))| {
                sa.card.as_ref().zip(sb.card.as_ref()).is_some_and(|(x, y)| x.ship.xws == y.ship.xws)
            }),
            Cond::GrantedKind(kind) => self.ctx.granted.is_some_and(|(k, _)| k == *kind),
            Cond::GrantedAction => self.ctx.granted.is_some(),
            Cond::AttackPoolAtMost(n) => self.fight().is_some() && super::super::combat::attack_dice(self.st) <= *n,
            Cond::GrantedOffBar => self.ctx.granted.is_some_and(|(_, on_bar)| !on_bar),
            Cond::PartialManeuver => self.ctx.maneuver.is_some_and(|m| !m.full)
                && self.ctx.moment.is_some_and(|id| self.st.abilities.moments.iter().any(|m| {
                    m.id == id && m.ev == crate::ability::Ev::ManeuverExecuted
                })),
            Cond::PerformActionStep(who) => self.ship(*who).is_some_and(|id| {
                self.st.phase == crate::state::Phase::Activation
                    && super::super::activation::open(self.st, id)
                    && !self.st.abilities.runs.iter().any(|f| {
                        matches!(f.wait, Some((_, super::Wait::Action { ship, .. })) if ship == id)
                    })
            }),
            Cond::DefendedThisRound(who) => self.ship(*who).is_some_and(|id| {
                self.st.ships.values().any(|s| s.attacks_round.iter().any(|r| r.target == id))
            }),
            Cond::NonRecurringForce(who) => self.get(*who).is_some_and(|(id, ship)| {
                ship.card.as_ref().is_some_and(|c| c.force > 0
                    && super::hooks::force_recovery(self.st, id, ship) <= 0)
            }),
            Cond::AttackFlagged(flag) => self.fight().is_some_and(|a| a.flags.contains(flag)),
            Cond::PilotDamageDealt => self.ctx.moment.is_some_and(|id| {
                self.st.abilities.moments.iter().any(|m| m.id == id && m.pilot_damage)
            }),
            Cond::ActedStressed => self.ctx.moment.is_some_and(|id| {
                self.st.abilities.moments.iter().any(|m| m.id == id && m.acted_stressed)
            }),
            Cond::InActionStep => self.ctx.moment.is_some_and(|id| {
                self.st
                    .abilities
                    .moments
                    .iter()
                    .any(|m| m.id == id && m.in_action_step)
            }),
            Cond::Extra(extra) => self.ctx.maneuver.is_some_and(|m| {
                m.maneuver.extra == *extra
                    || (*extra == ManeuverExtra::Talon
                        && m.maneuver.on_dial().extra == ManeuverExtra::Talon)
            }),
            Cond::Maneuver {
                color,
                bearing,
                speed,
                full,
                advanced: adv,
            } => self.ctx.maneuver.is_some_and(|m| {
                color.is_none_or(|c| c == m.difficulty)
                    && bearing.is_none_or(|b| b == m.maneuver.bearing)
                    && speed.is_none_or(|(lo, hi)| (lo..=hi).contains(&m.maneuver.speed))
                    && (!*full || m.full)
                    && adv.is_none_or(|a| a == advanced(m.maneuver))
            }),
            Cond::Revealed {
                who,
                color,
                bearing,
                speed,
                advanced: adv,
            } => self.get(*who).is_some_and(|(id, ship)| {
                let Some(m) = self.st.dials.get(&id).and_then(|d| d.revealed) else {
                    return false;
                };
                color.is_none_or(|c| c == super::super::maneuver::printed_difficulty(ship, m))
                    && bearing.is_none_or(|b| b == m.bearing)
                    && speed.is_none_or(|(lo, hi)| (lo..=hi).contains(&m.speed))
                    && adv.is_none_or(|a| a == advanced(m))
            }),
            // Brak odsłoniętego manewru u któregokolwiek = fałsz (decyzja kierownika).
            Cond::SameBearing(a, b) => match (self.revealed(*a), self.revealed(*b)) {
                (Some(a), Some(b)) => same_bearing(a, b),
                _ => false,
            },
            Cond::EvToken(sel) => self.ctx.ev_token.is_some_and(|t| self.tokens_match(sel, t)),
            Cond::CardSide(face) => {
                let b = match self.src.card {
                    CardSlot::Upgrade(i) => self.src_ship().is_some_and(|s| s.flipped.contains(&i)),
                    CardSlot::Pilot
                    | CardSlot::ShipAbility
                    | CardSlot::Condition(_)
                    | CardSlot::Obstacle(_)
                    | CardSlot::Device(_) | CardSlot::Tractor
                    | CardSlot::Damage(_) => false,
                };
                b == (*face == CardFace::B)
            }
            Cond::CanPay(v) => self.can_pay(v),
            Cond::Phase(p) => self.st.phase == *p,
            Cond::EvAction { kind, color } => self
                .ctx
                .action
                .is_some_and(|(k, c)| kind.is_none_or(|x| x == k) && color.is_none_or(|x| x == c)),
            Cond::NumCmp(a, op, b) => cmp(self.num(a), *op, self.num(b)),
            Cond::ShipType(r, key) => self
                .get(*r)
                .and_then(|(_, s)| s.card.as_ref())
                .is_some_and(|c| c.ship.xws == *key),
            Cond::CardName(r, name) => {
                self.get(*r)
                    .and_then(|(_, s)| s.card.as_ref())
                    .is_some_and(|c| {
                        c.pilot.name == *name || c.upgrades.iter().any(|u| u.card.name == *name)
                    })
            }
            Cond::HasCard(c) => self
                .card_candidates(c)
                .is_some_and(|(_, cards)| !cards.is_empty()),
            Cond::ObstructsAttack(r) => self.fight().is_some_and(|attack| {
                let Some((id, blocker)) = self.get(*r) else { return false };
                let Some(attacker) = self.st.ship(attack.attacker) else { return false };
                let Some(arc) = attack.arc.as_ref() else { return false };
                let mut sectors = Vec::new();
                if id == attack.attacker || id == attack.defender
                    || !self.sectors(attack.attacker, attacker, arc, &mut sectors)
                {
                    return false;
                }
                super::super::targeting::obstructs_attack(self.st, attacker, attack, blocker, &sectors)
            }),
            Cond::EquippedSide(r, xws, side_b) => self.get(*r).is_some_and(|(_,ship)| {
                ship.card.as_ref().is_some_and(|c| c.upgrades.iter().enumerate().any(|(i,u)| {
                    u.card.xws == *xws && ship.flipped.contains(&(i as u8)) == *side_b
                }))
            }),
            Cond::Equipped(r, xws) => self.get(*r).and_then(|(_, ship)| ship.card.as_ref())
                .is_some_and(|c| c.upgrades.iter().any(|u| u.card.xws == *xws)),
            Cond::HasUpgrade(r, slot) => self
                .get(*r)
                .and_then(|(_, s)| s.card.as_ref())
                .is_some_and(|c| c.upgrades.iter().any(|u| u.slot == *slot)),
            Cond::Limited(r) => self
                .get(*r)
                .and_then(|(_, s)| s.card.as_ref())
                .is_some_and(|c| c.limited > 0),
            // Krok P.13.2.
            Cond::Rolled(face, op, n) => cmp(self.rolled(*face), *op, i32::from(*n)),
            Cond::HasDie(face) => super::super::combat::has_die(self.st, *face),
            Cond::CanReroll(face) => super::super::combat::rerollable(self.st, self.src.ship, &[*face]) > 0,
            Cond::Fuses(op,n)=>cmp(
                i32::from(super::steps_card::card_tokens(self.st,self.src.ship,self.src.card).fuses),
                *op,i32::from(*n)),
            Cond::CardTokens(op, n) => cmp(self.card_tokens(), *op, i32::from(*n)),
            Cond::HasLock { who, on } => match (self.get(*who), self.object(*on)) {
                (Some((_, s)), Some(on)) => s.token_count(Token::Lock { target: on }) > 0,
                _ => false,
            },
            Cond::HasCondition(r, xws) => self
                .get(*r)
                .is_some_and(|(_, s)| s.conditions.iter().any(|c| c.xws == *xws)),
            // Krok P.13.3: fakty ataku (z momentu albo atak w toku).
            Cond::BonusFromThisCard => super::attack_grant(self.st, self.src.ship)
                .is_some_and(|(source, _)| source.ship == self.src.ship && source.card == self.src.card)
                || self.st.abilities.runs.iter().any(|frame| {
                    frame.src.ship == self.src.ship && frame.src.card == self.src.card &&
                        matches!(&frame.wait, Some((_, super::Wait::Attack { started: Some(seq), .. }))
                            if self.fight().is_some_and(|a| a.seq == *seq))
                }),
            Cond::WeaponChargeSpent | Cond::AttackRequiresLock | Cond::RangeBonusAttack => self
                .fight()
                .and_then(|a| {
                    if let Some(s) = self.st.ship(a.attacker) {
                        weapon(s, a.weapon)
                    } else {
                        self.st
                            .devices
                            .remote(a.attacker)
                            .filter(|d| d.kind.is_team())
                            .map(|_| super::super::targeting::WeaponStats::commando())
                    }
                })
                .is_some_and(|w| {
                    if matches!(c, Cond::WeaponChargeSpent) {
                        w.charge_cost > 0 && !self.fight().is_some_and(|a|
                            super::steps_dice::prepaid(self.st, a.attacker, a.weapon, Some(a.seq)))
                    } else if matches!(c, Cond::AttackRequiresLock) {
                        w.requires.lock
                    } else {
                        w.range_bonus
                    }
                }),
            Cond::Attack {
                weapon: wsel,
                range,
                bullseye,
                obstructed,
                hit,
                faceup_dealt,
                arc,
                attacker_modified,
                card_dealt,
            } => {
                let moment = faceup_dealt.is_none_or(|b| b == self.ctx.faceup)
                    && card_dealt.is_none_or(|b| b == self.ctx.dealt);
                let need = *wsel != WeaponSel::Any
                    || range.is_some()
                    || bullseye.is_some()
                    || obstructed.is_some()
                    || hit.is_some()
                    || arc.is_some()
                    || attacker_modified.is_some();
                if !need {
                    return moment;
                }
                let Some(a) = self.fight() else {
                    return false;
                };
                moment
                    && self.weapon_is(a, wsel)
                    && range.is_none_or(|(lo, hi)| (lo..=hi).contains(&a.range))
                    && bullseye.is_none_or(|b| b == a.bullseye)
                    && obstructed.is_none_or(|b| b == a.obstructed)
                    && hit
                        .is_none_or(|b| !a.step.unpaired() && a.result.is_some_and(|r| r.hit == b))
                    && arc
                        .as_ref()
                        .is_none_or(|s| a.arc.as_ref().is_some_and(|x| arc_is(s, x)))
                    && attacker_modified.is_none_or(|b| b == (a.modified[0] > 0))
            }
            Cond::SpentInAttack(r, sel) => match (self.ship(*r), self.fight()) {
                (Some(id), Some(a)) => a
                    .spent
                    .iter()
                    .any(|(s, t)| *s == id && self.tokens_match(sel, *t)),
                _ => false,
            },
            Cond::AttackedThisRound { who, target } => {
                let t = target.map(|t| self.ship(t));
                self.get(*who).is_some_and(|(_, s)| {
                    s.attacks_round
                        .iter()
                        .any(|r| t.is_none_or(|t| t == Some(r.target)))
                })
            }
            Cond::HasAction(ShipRef::Each, _)
                if self.ctx.each.is_none() && self.ctx.assume_target_bar =>
            {
                true
            }
            Cond::HasAction(who, kind) => self
                .ship(*who)
                .is_some_and(|id| crate::rules::actions::has_action(self.st, id, *kind)),
            Cond::HasShipAbility(r, name) => {
                if name == "Networked Calculations"
                    && self.cond(&Cond::Equipped(*r, "independentcalculations".into())) {
                    return false;
                }
                self.get(*r)
                    .and_then(|(_, s)| s.card.as_ref())
                    .and_then(|c| c.ship_ability_name.as_ref())
                    == Some(name)
            }
            Cond::Special(id) => super::super::cards::cond(self.st, self.src, self.owner, *id),
        }
    }

    /// Przy kliknięciu wystarcza zasób na jeden cel. Po selekcji i przy płatności
    /// koszt musi dokładnie odpowiadać liczbie wskazanych statków.
    pub fn target_cost(&self, c: &Cost) -> Cost {
        let n = u8::try_from(self.ctx.targets.iter().flatten().count())
            .unwrap_or(u8::MAX)
            .max(1);
        if matches!(c, Cost::ForcePerTarget) {
            Cost::Force(n)
        } else {
            Cost::Charge(n)
        }
    }

    /// Statek płacący koszt i liczba dostępna; `None` = koszt poza zakresem.
    fn cost_have(&self, c: &Cost) -> Option<(i32, i32)> {
        let spendable = |r: ShipRef, sel: &TokenSel| -> Option<i32> {
            let (id, ship) = self.get(r)?;
            Some(
                self.matching(ship, sel)
                    .into_iter()
                    .filter(|(t, _)| super::hooks::can_spend(self.st, id, *t))
                    .map(|(_, n)| i32::from(n))
                    .sum::<i32>()
                    + super::hooks::shared_sources(self.st, id)
                        .iter()
                        .map(|source| source.count_matching(|t| self.tokens_match(sel, t)))
                        .sum::<i32>(),
            )
        };
        Some(match c {
            Cost::ChargePerTarget | Cost::ForcePerTarget => {
                return self.cost_have(&self.target_cost(c));
            }
            Cost::Charge(n) => {
                let s = self.src_ship()?;
                let (counter, _) = charge_slot(s, self.src.card)?;
                (i32::from(s.counter(counter)), i32::from(*n))
            }
            Cost::ChargeOf(sel @ CardSel::Upgrade { .. }, n) => {
                let (id, cards) = self.card_candidates(sel)?;
                let s = self.st.ship(id)?;
                let best = cards
                    .iter()
                    .filter_map(|c| charge_slot(s, *c).map(|(k, _)| s.counter(k)))
                    .max()
                    .unwrap_or(0);
                (i32::from(best), i32::from(*n))
            }
            Cost::ChargeOf(sel, n) => {
                let (id, slot) = self.card(sel)?;
                let s = self.st.ship(id)?;
                let (counter, _) = charge_slot(s, slot)?;
                (i32::from(s.counter(counter)), i32::from(*n))
            }
            Cost::Force(n) => (
                i32::from(super::hooks::spendable_force(
                    self.st,
                    self.src.ship,
                    self.src_ship()?,
                )),
                i32::from(*n),
            ),
            Cost::Shield(n) => (
                i32::from(self.src_ship()?.counter(Counter::Shields)),
                i32::from(*n),
            ),
            Cost::Token(sel, n) => (spendable(ShipRef::This, sel)?, i32::from(*n)),
            Cost::TokenOf(r, sel, n) => (spendable(*r, sel)?, i32::from(*n)),
            Cost::LockOn(r) => {
                let on = self.object(*r)?;
                let s = self.src_ship()?;
                let lock = Token::Lock { target: on };
                if !super::hooks::can_spend(self.st, self.src.ship, lock) {
                    return None;
                }
                (i32::from(s.token_count(lock)), 1)
            }
            Cost::CardToken(sel, n) => {
                let have = self
                    .src_ship()?
                    .card_state
                    .get(&self.src.card)
                    .map_or(0, |cs| {
                        cs.tokens
                            .iter()
                            .filter(|(t, _)| self.tokens_match(sel, **t))
                            .map(|(_, n)| i32::from(*n))
                            .sum()
                    });
                (have, i32::from(*n))
            }
            // Krok P.13.3: wyniki kości bieżącego okna, które strona karty może wydać.
            Cost::DieResult(face, n) => (
                i32::from(super::super::combat::spendable(
                    self.st,
                    self.src.ship,
                    *face,
                )),
                i32::from(*n),
            ),
        })
    }

    /// Broń ataku `a` pasuje do wyboru (krok P.13.3).
    pub fn weapon_is(&self, a: &Attack, w: &WeaponSel) -> bool {
        match (w, a.weapon) {
            (WeaponSel::Any, _) => true,
            (WeaponSel::Primary, Weapon::Primary { .. }) => true,
            (WeaponSel::Special, Weapon::Card { .. }) => true,
            (WeaponSel::Slot(slot), Weapon::Card { card }) => self
                .st
                .ship(a.attacker)
                .and_then(|s| s.card.as_ref())
                .and_then(|c| c.upgrades.get(usize::from(card)))
                .is_some_and(|u| u.slot == *slot),
            (WeaponSel::ThisCard, Weapon::Card { card }) => {
                a.attacker == self.src.ship && self.src.card == CardSlot::Upgrade(card)
            }
            _ => false,
        }
    }

    /// Wyniki `face` w rzucie kroku `Roll` tego przebiegu.
    fn rolled(&self, face: crate::state::DieFace) -> i32 {
        i32::try_from(self.ctx.rolled.iter().filter(|f| **f == face).count()).unwrap_or(0)
    }

    /// Żetony leżące na tej karcie.
    fn card_tokens(&self) -> i32 {
        self.src_ship()
            .and_then(|s| s.card_state.get(&self.src.card))
            .map_or(0, |cs| cs.tokens.values().map(|n| i32::from(*n)).sum())
    }

    /// Wszystkie koszty do pokrycia (każdy osobno; koszty tego samego zasobu sumowane nie są,
    /// bo dane nie łączą dwóch kosztów jednego żetonu).
    pub fn can_pay(&self, v: &[Cost]) -> bool {
        v.iter()
            .all(|c| self.cost_have(c).is_some_and(|(have, need)| have >= need))
    }
}

/// Dlaczego statek nie należy do zbioru.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetMiss {
    Side,
    Range,
    Other,
}

fn charge_ok(ship: &Ship, i: u8, u: &UpgradeCard, sel: ChargeSel) -> bool {
    let have = ship.counter(Counter::UpgradeCharges(i));
    let side_b = ship.flipped.contains(&i);
    match sel {
        ChargeSel::Any => true,
        ChargeSel::Has => have > 0,
        ChargeSel::BelowMax => have < u.charges_on(side_b),
        ChargeSel::HasNonRecurring => have > 0 && u.charge_recover_on(side_b) <= 0,
        ChargeSel::RecoverableNonRecurring => {
            have < u.charges_on(side_b)
                && u.charge_recover_on(side_b) <= 0
                && !super::super::devices::cannot_reload(&u.card.xws)
        }
    }
}

/// Łuk broni ataku `used` pasuje do wyboru `sel` (krok P.13.3): ten sam łuk, któryś z
/// `AnyOf`, `Firing`/`AttackArc` = dowolny.
pub(crate) fn arc_is(sel: &ArcSel, used: &ArcSel) -> bool {
    match sel {
        ArcSel::AnyOf(v) => v.iter().any(|s| arc_is(s, used)),
        ArcSel::Firing | ArcSel::AttackArc => true,
        s => s == used,
    }
}
