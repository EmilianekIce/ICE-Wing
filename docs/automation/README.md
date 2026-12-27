# Spis kart XWA do automatyzacji zdolności (PLAN.md P.14.0, krok 1: zrzut)

Generator: `scratch\tools\cards_dump.py` (`python -I scratch\tools\cards_dump.py` z korzenia repo; ponowne uruchomienie daje
identyczne pliki). Źródło: dane efektywne `%APPDATA%\ICE-Wing\data\versions\2227f8dd...\data` (`pilots.json`,
`upgrades.json`, `conditions.json`, `damage_deck.json`) oraz klasyfikacja P.11 z `docs\ability-automation.csv`.
CSV: UTF-8 bez BOM, końce linii `\n`, kolumny `xws, typ, nazwa, xwa, same_as, tekst, wstepne, klasa, potrzeby, zdarzenia,
etap_silnika, fala, plik_ron, uwaga, stan`. Kolumny `klasa`..`fala` i `stan` zostają puste do kroku 2.

## Liczba wierszy

| Plik | Wierszy | Zawartość |
|---|---|---|
| `pilots-a.csv` | 357 | piloci: Rebel 135, Empire 131, Republic 91 |
| `pilots-b.csv` | 350 | piloci: Scum 128, Resistance 87, Separatist 68, First Order 67 |
| `upgrades-a.csv` | 275 | strony ulepszeń, sloty: Crew, Talent, Missile, Cannon, Torpedo, Turret, Illicit, Sensor, Team, Command |
| `upgrades-b.csv` | 260 | strony ulepszeń, sloty: Astromech, Modification, Gunner, Title, Configuration, Tech, Force Power, Device, Tactical Relay |
| `other.csv` | 123 | 66 zdolności statków + 43 stany/urządzenia/zdalne (23 condition, 11 device, 9 remote) + 14 kart uszkodzeń |
| **Razem** | **1365** | |

Zgodność z danymi: 707 pilotów (plik `pilots.json`), 535 stron ulepszeń z 518 kart (17 dwustronnych), 43 wpisy
`conditions.json`, 14 różnych kart uszkodzeń (33 sztuki w talii), 66 różnych tekstów zdolności statków.

## Rozbieżności z liczbami z planu

- Wszystkie liczby planu (707 / 66 / 535 / 43 / 14) zgadzają się.
- Zdolność statku to wiersz na różny tekst (66), nie na statek: 440 pilotów ją ma, 78 par (statek, nazwa); w `uwaga` jest lista
  statków i liczba pilotów. Klucz `shipability-<nazwa>` (przy kolizji z przyrostkiem statku; `Heavy Weapon Turret` ma 2 różne
  teksty). Ulepszenia z `ship_ability` (4 strony) mają tę informację w `uwaga`.
- Strona B ulepszenia ma klucz `<xws>-sideb` (jak w P.13.0); sloty podziału liczone po slocie karty.
- `tekst` pilota = pole `ability`. 8 pilotów nie ma ani `ability`, ani `text`, a 132 ma tylko `text` (tekst fabularny
  fluff): oba przypadki dają pusty `tekst` (łącznie 139 pilotów bez tekstu; `uwaga` oznacza fluff). Puste `tekst` nie dostaje `same_as`.
- Urządzenia z ulepszeń (pole `device`, 20 stron) są dopisane do `tekst` jako `[Device <nazwa>: <efekt>]`.
- Karty stanów, urządzeń i zdalnych (`conditions.json`): `typ` wg linii `Types:` w tekście; nowe linie w tekście zastąpione ` // `.
- Karty uszkodzeń: `plik_ron` puste (P.13.0 nie ma dla nich grupy; do decyzji).

## XWA i `rulesets`

- Piloci: wszystkie 707 mają `rulesets = [XWA]`.
- Ulepszenia: 457 kart XWA (`xwa = tak`) oraz **61 kart z pustym `rulesets`** (`xwa = nie_pusty_rulesets`, 61 kart = 61 stron: 32 w
  `upgrades-a`, 29 w `upgrades-b`); nie wyrzucone, tylko oznaczone, zgodnie z założeniem 52 w PLAN.md.
- Stany, urządzenia, uszkodzenia nie mają `rulesets`: `xwa = tak`.
- Pięć kart z P.11 oznaczonych tam jako poza XWA (`*-battleofyavin`) to w danych efektywnych piloci z `rulesets = [XWA]`
  (P.11 liczył to wg `pack\data`); `xwa` w tych plikach jest wg danych efektywnych.

## `same_as`, `wstepne`, `plik_ron`, `uwaga`

- `same_as`: klucz pierwszej karty o identycznym (po normalizacji spacji) tekście, kolejność plików jak w tabeli powyżej; przy
  kolizji klucza między typami z przedrostkiem `typ:`. Wierszy z `same_as`: 48 + 31 + 10 + 14 + 8 = 111.
- `wstepne`: znaczniki z wyrażeń regularnych, rozdzielone `;`: `kosci, namierzenie, ruch, urzadzenie, przeszkoda, setup, stan,
  atak_dodatkowy, dokowanie`. To tylko podpowiedź (szerokie wyrażenia; "ruch" i "kosci" łapią dużo).
- `plik_ron`: grupa z P.13.0 (piloci wg frakcji, ulepszenia wg slotu: `Team` i `Command` do `upgrades-crew-gunner`,
  stany do `conditions`, urządzenia i zdalne do `devices`).
- `uwaga`: dla 264 kart z P.11 wpis `P.11 fala=<fala>/<bazowa> ; may|must ; braki_twarde=... ; braki_miekkie=... ;
  elementy_v2=... ; <uwaga>`; wszystkie 264 przypisane (57 + 86 + 66 + 55). Dla kart dwustronnych klasyfikacja trafia do strony A.

## Skrypty i odtworzenie

Skrypty w `tools\automation\` (uruchamiać z korzenia repo, `python -I tools\automation\<plik>.py`; ścieżki względne do korzenia).
- `cards_dump.py`: krok 1, zrzut danych efektywnych (`%APPDATA%\ICE-Wing\data\versions\2227f8dd...`) do pięciu CSV. **Nadpisuje CSV i kasuje klasyfikację**, więc uruchamiać tylko przed krokiem 2.
- `classify_pilots_a.py`, `classify_pilots_b.py`, `classify_upgrades_a.py`, `classify_upgrades_b_other.py`: krok 2, wpisują `klasa`, `potrzeby`, `zdarzenia`, `etap_silnika`, `fala` do swoich CSV (dopisek `klasyfikacja:` w `uwaga`).
- `summary.py`: krok 3, odświeża sekcję "Podsumowanie" poniżej (między znacznikami HTML); tylko czyta CSV.
- `ability_automation_dump.py`, `ability_automation_classify.py`: pomocnicze skrypty P.11 (wejście `docs\flycasual-cards.csv`, `pack\data`, listy w `scratch`); zachowane dla porządku.

Odtworzenie: `cards_dump.py`, cztery `classify_*.py`, potem `summary.py`. Ręcznych poprawek CSV po klasyfikacji skrypty nie zachowują.

<!-- PODSUMOWANIE:BEGIN -->
## Podsumowanie

Wygenerowane przez `python -I tools\automation\summary.py` (nie edytować ręcznie). Wiersze z `same_as` dziedziczą klasę, falę, etap, potrzeby i powód po kluczu pierwszej karty o tym samym tekście; liczby to **karty** (z dziedziczącymi). Nierozwiązane `same_as`: 0.

### Karty na klasę

| Grupa | D | S | N | Razem |
|---|---|---|---|---|
| XWA (bez uszkodzeń) | 1039 | 77 | 174 | 1290 |
| pusty `rulesets` (poza XWA) | 61 | 0 | 0 | 61 |
| karty uszkodzeń | 0 | 14 | 0 | 14 |
| **Razem** | 1100 | 91 | 174 | 1365 |

Karty uszkodzeń: 14, z tego 9 już w rdzeniu (`etap_silnika` = `-`), 5 do zrobienia (etapy: 13: 1, P.13.5: 4).

### Udział S wśród zdolności XWA

- Zdolności = D + S (bez N). Bez kart uszkodzeń: S = 77 z 1116 = **6.9%**.
- Z kartami uszkodzeń: S = 91 z 1130 = **8.1%**.
- Dla porównania, z N w mianowniku (bez uszkodzeń): 77 z 1290 = 6.0%.

### Fale i etapy silnika

Karty D+S (z dziedziczącymi, razem z kartami uszkodzeń i pustym `rulesets`), bez N.

| Fala | W0 | W1 | W2 | W3 | W4 | W5 | W6 | W7 | W8 | W9 | inne |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Karty | 32 | 131 | 166 | 365 | 137 | 35 | 142 | 83 | 89 | 2 | 9 |

| Etap | P.13.1 | P.13.2 | P.13.3 | P.13.4 | P.13.5 | 13 | 14 | 15 | `-` (w rdzeniu) | inne |
|---|---|---|---|---|---|---|---|---|---|---|
| Karty | 143 | 177 | 370 | 141 | 58 | 39 | 250 | 4 | 9 | 0 |

### Tabela synonimów NEW

Nazwy `NEW:` z plików ujednolicone przed liczeniem (`::` czytane jak `.`, wielkość liter pomijana, argumenty w nawiasie odcięte).

| Nazwa wspólna | Warianty |
|---|---|
| `AttackFlag.NoTokenSpend` | `attackflag.nospendtokens`, `attackflag.notokenspend` |
| `BonusAttack.Arc` | `bonusattack.arc` |
| `Cond.AttackArc` | `arcsel.attackarc`, `cond.attack.arc`, `cond.attackarc` |
| `Cond.AttackHistory` | `attackhistory`, `cond.attackhistory` |
| `Cond.DeviceInRange` | `cond.deviceinrange` |
| `Cond.EvAction` | `cond.actioncolor`, `cond.evaction`, `evactioncolor` |
| `Cond.HasCondition` | `cond.hascondition` |
| `Cond.HasShipAbility` | `cond.hasshipability` |
| `Cond.HasUpgrade` | `cond.hasupgrade` |
| `Cond.Limited` | `cond.limited` |
| `Cond.LockOn` | `cond.haslockon`, `cond.lockedby`, `cond.lockon`, `lockedby`, `lockon` |
| `Cond.MovedThrough` | `cond.movedthrough` |
| `Cond.NumCmp` | `cond.cmp`, `cond.numcmp`, `condcount` |
| `Cond.ObstacleInRange` | `cond.obstacleinrange` |
| `Cond.ObstructedBy` | `cond.obstructedby` |
| `Cond.RevealedManeuver` | `cond.revealedmaneuver`, `revealedmaneuver` |
| `Cond.ShipName` | `cond.hascard`, `cond.shiptype`, `cond.shiptype/name`, `shipname` |
| `DiceReroll.Face` | `dicereroll.face`, `dicereroll.faces`, `rerollface`, `step.dicereroll.face` |
| `Ev.ManeuverSkipped` | `ev.maneuverskipped` |
| `Ev.ShieldLost` | `ev.shieldlost` |
| `Hook.IgnoreAttackReq` | `hook.ignoreattackrequirement` |
| `Hook.RedManeuverWhileStressed` | `hook.redwhilestressed` |
| `Num.DamageCards` | `num.damagecards` |
| `Passive.Aura` | `passive.aura` |
| `Step.Destroy` | `step.destroy`, `step.destroyself` |
| `Step.SetDial` | `setdial`, `step.setdial` |
| `Step.SetManeuver` | `step.setmaneuver` |
| `Timed.ValueNum` | `timed.valuenum`, `timednum` |
| `Window.AfterNeutralize` | `window.afterneutralize` |

### Globalna lista `NEW:*` (liczba kart D+S, malejąco; od 3 kart)

Różnych nazw: 168; kart z co najmniej jednym NEW: 457.

| NEW | Kart | w tym S |
|---|---|---|
| `Cond.NumCmp` | 51 | 0 |
| `Cond.ShipName` | 33 | 0 |
| `Cond.AttackArc` | 28 | 0 |
| `Cond.EvAction` | 28 | 2 |
| `Cond.LockOn` | 21 | 0 |
| `Cond.RevealedManeuver` | 16 | 0 |
| `DiceReroll.Face` | 15 | 0 |
| `Cond.AttackHistory` | 11 | 0 |
| `Passive.Aura` | 11 | 0 |
| `Cond.Limited` | 10 | 1 |
| `BonusAttack.Arc` | 9 | 0 |
| `Cond.Maneuver.extra` | 9 | 0 |
| `Hook.ActionTemplate` | 9 | 0 |
| `Hook.Dock` | 9 | 3 |
| `CardSel.DamageTrait` | 8 | 0 |
| `Cond.MovedThrough` | 8 | 0 |
| `Hook.RedManeuverWhileStressed` | 8 | 0 |
| `Step.SetManeuver` | 8 | 0 |
| `Step.Relocate` | 7 | 0 |
| `Window.AfterNeutralize` | 7 | 0 |
| `Hook.ActionForbid` | 6 | 2 |
| `Hook.IgnoreObstacles` | 6 | 2 |
| `Cond.ObstacleInRange` | 5 | 0 |
| `Hook.AttackWhileDisarmed` | 5 | 0 |
| `Hook.DropTemplate` | 5 | 0 |
| `Import.ReplaceShipAbility` | 5 | 0 |
| `Step.SetDial` | 5 | 1 |
| `AttackFlag.NoTokenSpend` | 4 | 0 |
| `Cond.HasUpgrade` | 4 | 0 |
| `Cond.Maneuver.kind` | 4 | 0 |
| `DamageReplace` | 4 | 0 |
| `Hook.IgnoreAttackReq` | 4 | 0 |
| `Hook.KeepTokens` | 4 | 0 |
| `ManeuverOption` | 4 | 0 |
| `Num.DamageCards` | 4 | 0 |
| `ObjectTarget` | 4 | 0 |
| `Step.ForceReroll` | 4 | 0 |
| `Step.Fuse` | 4 | 0 |
| `Step.ReplaceDamageCard` | 4 | 0 |
| `Step.RotateTurret` | 4 | 0 |
| `Timed.ValueNum` | 4 | 0 |
| `Window.DuringAction` | 4 | 0 |
| `Cond.HasCondition` | 3 | 0 |
| `Cond.HasShipAbility` | 3 | 0 |
| `GrantAction.filter.White` | 3 | 0 |
| `GrantFilter.White` | 3 | 0 |
| `Num.AttackDiceCount` | 3 | 0 |
| `Num.DiceRolled` | 3 | 0 |
| `Step.DealDamageCard` | 3 | 0 |
| `Step.Destroy` | 3 | 0 |
| `Step.RevealDial` | 3 | 0 |
| `TokenSelExcept` | 3 | 0 |
| `Window.BeforeNeutralize` | 3 | 0 |

### NEW z globalnie mniej niż 3 kartami (kandydaci na S)

115 nazw. "Karty D" = karty klasy D, które od nich zależą.

| NEW | Kart | w tym D |
|---|---|---|
| `ActionFilter.Color` | 2 | 2 |
| `AttackFlag.CritsNeutralizedFirst` | 2 | 2 |
| `AttackFlag.SkipDiceAsHit` | 2 | 2 |
| `BonusAttack.IgnoreReqCost` | 2 | 2 |
| `Cond.DamagedThisAttack` | 2 | 2 |
| `Cond.DeviceInArc` | 2 | 2 |
| `Cond.DeviceInRange` | 2 | 2 |
| `Cond.ManeuverPartial` | 2 | 2 |
| `Cond.ObstructedBy` | 2 | 2 |
| `Cond.RerolledFace` | 2 | 2 |
| `DiceChange.fromAny` | 2 | 2 |
| `Ev.ShieldLost` | 2 | 2 |
| `EvCause` | 2 | 2 |
| `GrantAction.filter.EvAction` | 2 | 2 |
| `GrantEvAction` | 2 | 2 |
| `Hook.CannotBeLocked` | 2 | 2 |
| `Hook.CannotRemoveToken` | 2 | 2 |
| `Hook.LockRangeMin` | 2 | 2 |
| `Hook.MaxLocks` | 2 | 2 |
| `Hook.MoveVariant` | 2 | 2 |
| `Hook.NoLockSpend` | 2 | 2 |
| `Hook.NoMoreActions` | 2 | 2 |
| `Hook.WeaponArc` | 2 | 2 |
| `KeepTokenEndPhase` | 2 | 2 |
| `Num.DamageDealtInAttack` | 2 | 2 |
| `Num.Initiative` | 2 | 2 |
| `NumShipStat` | 2 | 2 |
| `Side.Allied` | 2 | 1 |
| `Step.BonusAttack.exclude` | 2 | 2 |
| `Step.RemoveObstacle` | 2 | 2 |
| `Target.ByOpponent` | 2 | 2 |
| `Token.Chosen` | 2 | 2 |
| `WindowOther` | 2 | 2 |
| `ActionKind.DamageCard` | 1 | 1 |
| `AttackFlag.CritsAsIon` | 1 | 1 |
| `AttackFlag.CritsToIon` | 1 | 1 |
| `AttackFlag.CritsUncancellable` | 1 | 1 |
| `AttackFlag.DefenderCannotSpend` | 1 | 1 |
| `AttackFlag.DefenseDiceCapHits` | 1 | 1 |
| `AttackFlag.EvadesNoCancelCrits` | 1 | 1 |
| `AttackFlag.NoAttackMods` | 1 | 1 |
| `AttackFlag.NoRangeBonus` | 1 | 1 |
| `AttackFlag.NoReroll` | 1 | 1 |
| `AttackFlag.NoSpendLock` | 1 | 1 |
| `AttackFlag.OnlyLockMods` | 1 | 1 |
| `BonusAttackCond` | 1 | 1 |
| `CardSel.AttackWeapon` | 1 | 1 |
| `ChooseBy.Opponent` | 1 | 1 |
| `Cond.ActionSource` | 1 | 1 |
| `Cond.Agility` | 1 | 1 |
| `Cond.AllDiceSame` | 1 | 1 |
| `Cond.Attack.modified` | 1 | 1 |
| `Cond.AttackCancelledHits` | 1 | 1 |
| `Cond.AttackedThisRound` | 1 | 1 |
| `Cond.DefendedThisRound` | 1 | 1 |
| `Cond.DeviceUsedThisRound` | 1 | 1 |
| `Cond.Docked` | 1 | 1 |
| `Cond.DroppedThisRound` | 1 | 1 |
| `Cond.EvDamage` | 1 | 1 |
| `Cond.HasUpgradeSlot` | 1 | 1 |
| `Cond.NoDeviceThisRound` | 1 | 1 |
| `Cond.OtherCardSide` | 1 | 1 |
| `Cond.PerformActionStep` | 1 | 1 |
| `Cond.PilotIs` | 1 | 1 |
| `Cond.RolledEqNum` | 1 | 1 |
| `Cond.SizeCmp` | 1 | 1 |
| `Cond.TokenSpentInAttack` | 1 | 1 |
| `Cond.TurretFacing` | 1 | 1 |
| `Cost.LockOf` | 1 | 1 |
| `CostNum` | 1 | 1 |
| `CountDevices` | 1 | 1 |
| `Damage.BypassShields` | 1 | 1 |
| `DealCard` | 1 | 1 |
| `DiceChange.countNum` | 1 | 1 |
| `DiceModNum` | 1 | 1 |
| `DiceReroll.OtherShip` | 1 | 1 |
| `Ev.ManeuverSkipped` | 1 | 1 |
| `EvCard` | 1 | 1 |
| `Hook.ActAfterPartialManeuver` | 1 | 1 |
| `Hook.ActionBarLimit` | 1 | 1 |
| `Hook.AttackDiceMax` | 1 | 1 |
| `Hook.AttackFriendly` | 1 | 1 |
| `Hook.CannotBeCoordinated` | 1 | 1 |
| `Hook.DialColor.kind` | 1 | 1 |
| `Hook.ForceNoRecur` | 1 | 1 |
| `Hook.IgnoreObstruction` | 1 | 1 |
| `Hook.JamRange` | 1 | 1 |
| `Hook.JamTargets` | 1 | 1 |
| `Hook.LockArc` | 1 | 1 |
| `Hook.NoTokenDiceMods` | 1 | 1 |
| `Hook.Range0FocusSpend` | 1 | 1 |
| `Hook.RangeFrom` | 1 | 1 |
| `Hook.RerollLimit` | 1 | 1 |
| `Hook.TreatAsBullseye` | 1 | 1 |
| `Hook.TurretFacings` | 1 | 1 |
| `Num.ChargeMax` | 1 | 1 |
| `Num.DiceCount` | 1 | 1 |
| `Num.EvAmount` | 1 | 1 |
| `Num.Rerolled` | 1 | 1 |
| `Num.TargetCount` | 1 | 1 |
| `ObstacleRange` | 1 | 1 |
| `Passive.valueNum` | 1 | 1 |
| `Repair.Count` | 1 | 1 |
| `Res.MissionPoint` | 1 | 1 |
| `ShipRef.Active` | 1 | 1 |
| `Step.Decloak` | 1 | 1 |
| `Step.Lock.TransferHolder` | 1 | 1 |
| `Step.PlaceObstacle` | 1 | 1 |
| `Step.PreventDamage` | 1 | 1 |
| `Step.ReassignUpgrade` | 1 | 0 |
| `Step.RollExtraDie` | 1 | 1 |
| `TargetSpec.countNum` | 1 | 1 |
| `TurretIndicator` | 1 | 1 |
| `UntilPhase` | 1 | 1 |
| `Window.BeforeDefenseRoll` | 1 | 1 |

Razem kart D zależnych od NEW z listy < 3 kart: 135.

### Lista S z powodami

82 kart S (+9 dziedziczących). Powód = fragment `uwaga` po `klasyfikacja: S:`.

| Klucz | Typ | Etap | Powód |
|---|---|---|---|
| `arvelcrynyd` | pilot | 14 | nieudany boost przez najechanie rozpatrzony jak częściowy manewr: zmiana zasady ruchu (geometria etapu 14), 1 karta; zasięg 0 jak 1 = Passive RangeBonus |
| `bodhirook` | pilot | P.13.5 | zasięg namierzania liczony od dowolnego przyjaznego statku i na obiekty (przeszkody): hak bez źródła w słowniku, 1 karta |
| `coloneljendon` | pilot | P.13.5 | przyjazne statki muszą namierzać poza zasięgiem 3 do końca rundy: przymus zamiast premii, reguła spoza haków |
| `darthvader-tieddefender` | pilot | P.13.5 | zakaz wydawania Mocy poza atakiem (blokada kosztów innych kart): reguła spoza haków, 1 karta; część kości = D |
| `duchess` | pilot | 14 | zmienia zdolność statku Adaptive Ailerons (opcjonalna, mimo stresu): reguła ruchu etapu 14, 1 karta |
| `esegetuketu` | pilot | P.13.5 | inny statek wydaje twoje żetony skupienia jak swoje (zmiana zasady wydawania żetonów) |
| `knack` | pilot | 15 | przekazanie wyposażonego ulepszenia Talent innemu statkowi po zniszczeniu i zwrot na koniec gry (zmiana kart eskadry w trakcie gry, punktacja) |
| `maarekstele` | pilot | P.13.5 | dobranie 3 kart uszkodzeń, wybór 1, odrzucenie reszty: operacja na talii z informacją ukrytą |
| `majorrhymer` | pilot | P.13.5 | zmiana wymagania zasięgu broni (legalność deklaracji ataku), 1 karta |
| `nashwindrider` | pilot | P.13.5 | zniszczony statek, który jeszcze nie strzelał, atakuje przy bieżącej inicjatywie (kolejka walki i usuwanie) |
| `padmeamidala` | pilot | P.13.5 | wróg w łuku może zmodyfikować tylko 1 wynik [Focus]: reguła modyfikacji per wynik, spoza haków, 1 karta |
| `thanekyrell` | pilot | P.13.5 | podgląd zakrytych kart uszkodzeń obrońcy i wybór jednej do odsłonięcia (informacja ukryta) |
| `tychocelchu-battleoverendor` | pilot | P.13.5 | atak [Missile] mimo rozbrojenia i limit 4 kości: dwie reguły spoza haków, 1 karta |
| `vizier` | pilot | 14 | koordynacja po ruchu lotkami i pominięcie kroku akcji (zmiana przebiegu aktywacji), 1 karta |
| `warthog` | pilot | P.13.5 | zniszczony statek zostaje na stole do końca fazy walki (zmiana zasady usuwania) |
| `zeborrelios` | pilot | P.13.5 | kolejność neutralizacji (kryty przed trafieniami): reguła kroku neutralizacji, 1 karta |
| `agentterex` | pilot | 15 | krok2: S: przepina ulepszenia [Illicit] na inne statki w Setup i oddaje je na koniec gry (zmiana eskadry, nie krok slownika) |
| `aurrasing` | pilot | P.13.5 | P.11 fala=X/F2 ; may ; braki_twarde=TWOTGT COUNT / krok2: S: wymiana dowolnej liczby zetonow miedzy dwoma celami (P-D14 pkt 12) |
| `captainnym` | pilot | 14 | krok2: S: zastapienie detonacji urzadzenia (ReplaceEvent tylko dla TokenGained); przeslona przez bombe/mine z etapu 14 |
| `countdooku-siegeofcoruscant` | pilot | P.13.5 | krok2: S: nazwanie wyniku przed rzutem i wymuszona zmiana kosci dowolnego statku po rzucie |
| `durge-separatistalliance` | pilot | P.13.5 | ship_ability: Dead to Rights / krok2: S: zastapienie zniszczenia i operacje na wielu kartach uszkodzen wg cechy |
| `gamutkey` | pilot | P.13.5 | krok2: S: wylaczenie zdejmowania zetonow w End Phase dla jednego statku (zmiana zasady konca rundy) |
| `kyloren-evacuationofdqar` | pilot | P.13.5 | ship_ability: Autothrusters / krok2: S: zastapienie sposobu przydzielenia karty uszkodzen (ReplaceEvent tylko dla TokenGained) |
| `lieutenantgalek` | pilot | P.13.5 | krok2: S: ograniczenie akcji koordynowanego statku do paska Galeka (zmiana przebiegu koordynacji, jak maul) |
| `majorstridan` | pilot | P.13.5 | ship_ability: Linked Battery / krok2: S: zmienia pomiar zasiegu dla koordynacji i wszystkich wlasnych ulepszen (nie jeden hak) |
| `maul` | pilot | P.13.5 | P.11 fala=X/F2 ; may ; braki_twarde=ACT ; modyfikacja akcji koordynacji / krok2: S: zmiana koloru i zakresu trwajacej akcji koordynacji (P-D14 pkt 12) |
| `moraloeval` | pilot | 14 | krok2: S: zastapienie ucieczki z planszy, rezerwa i ponowne ustawienie (geometria) |
| `nashtahpup` | pilot | 14 | ship_ability: Escape Craft / krok2: S: dokowanie i dziedziczenie zdolnosci zniszczonego statku |
| `nomlumb-rogueclassstarfighter` | pilot | P.13.5 | ship_ability: Dead to Rights / krok2: S: Timed z wartoscia liczona z innego statku (Timed.value to stala) |
| `phlacarphoccprototype` | pilot | P.13.5 | P.11 fala=X/F2 ; may ; braki_twarde=LOCK RULE ; podglad tarczy przeciwnika / ship_ability: Networked Calculations / krok2: S: informacja ukryta (tarcza zakryta, commit/ujawnienie jak fair.rs) |
| `r1j5` | pilot | P.13.5 | ship_ability: Explosion with Wings / krok2: S: informacja ukryta (zakryte karty uszkodzen) i zastapienie odsloniecia |
| `sarcoplank` | pilot | P.13.5 | ship_ability: Spacetug Tractor Array / krok2: S: wartosc haka liczona z predkosci manewru tej rundy (Passive.value to stala) |
| `stomeronistarck-evacuationofdqar` | pilot | P.13.5 | ship_ability: Adaptive S-Foils / krok2: S: zamiana tarczy manewrow T-70 na RZ-2 (dane statku przy imporcie, nie silnik zdolnosci) |
| `tapusk` | pilot | P.13.5 | krok2: S: zastapienie odzyskania ladunku/Mocy w End Phase (zdarzenie odzyskania nie istnieje) |
| `teltrevura` | pilot | 14 | krok2: S: zastapienie zniszczenia, odrzucenie kart, rezerwa i ponowne ustawienie |
| `zamwesell` | pilot | P.13.5 | P.11 fala=X/F1 ; may ; braki_twarde=COND ; tajne stany / krok2: S: stan przypisany zakryty, commit/ujawnienie (P-D14 pkt 12) |
| `bazemalbus` | upgrade | P.13.5 | P.11 fala=X/F1 ; may ; braki_twarde=ACT COUNT / slot Crew ; P.14.0: S: zmiana koloru wykonywanej akcji (treat as red), P-D14 pkt 8 |
| `bobafett` | upgrade | 13 | slot Crew ; P.14.0: S: start w rezerwie i rozstawienie z warunkiem geometrii (przeszkoda, zasieg od wrogow) |
| `cassianandor` | upgrade | P.13.5 | slot Crew ; P.14.0: S: podglad tarczy przeciwnika (informacja ukryta, commit tarcz) i zmiana wlasnej tarczy |
| `cikatrovizago` | upgrade | 15 | slot Crew ; P.14.0: S: wymiana kart ulepszen miedzy statkami i zwrot na koniec gry |
| `generalhux` | upgrade | P.13.5 | slot Crew ; P.14.0: S: zmiana koloru trwajacej koordynacji i koordynacja wielu statkow ta sama akcja |
| `generalhux-crew` | upgrade | P.13.5 | slot Crew ; P.14.0: S: jak generalhux (filtr typu statku) |
| `ig11` | upgrade | P.13.5 | dwustronna (strona A) ; slot Crew ; P.14.0: S: zastapienie karty uszkodzen ("before you would be dealt", ReplaceEvent tylko dla TokenGained) |
| `ig88d` | upgrade | P.13.5 | slot Crew ; P.14.0: S: przejecie zdolnosci pilota innych statkow (kopiowanie programow) |
| `initforthemoney` | upgrade | P.13.5 | slot Command ; P.14.0: S: pojecie "allied" i zmiana strony statkow (strona B); dolaczenie do innych frakcji = budowa listy |
| `supremeleadersnoke` | upgrade | P.13.5 | slot Crew ; P.14.0: S: odslona tarcz przeciwnika (informacja ukryta, commit tarcz); koszt = liczba celow |
| `tobiasbeckett` | upgrade | 13 | slot Crew ; P.14.0: S: przestawienie przeszkody z warunkami odleglosci (geometria rozstawienia) |
| `battlemeditation` | upgrade | P.13.5 | slot Force Power ; krok2: S: zmienia przebieg trwającej akcji Coordinate (drugi cel tego samego typu, ta sama akcja, zakaz limited) - jak maul |
| `biohexacryptcodes` | upgrade | P.13.5 | P.11 fala=X/F2 ; may ; braki_twarde=LOCK ACT / slot Tech ; krok2: S: zmienia wybór celu trwającej akcji Coordinate/Jam (cel z namierzenia bez limitu zasięgu) |
| `grapplingstruts` | upgrade | 14 | P.11 fala=M/M ; may / dwustronna (strona A) ; slot Configuration ; krok2: S: typ przeszkody (asteroida/chmura), liczba przyjaznych przy przeszkodzie, pominięcie skutku najechania |
| `grapplingstruts-sideb` | upgrade | 14 | strona B karty grapplingstruts ; slot Configuration ; krok2: S: pominięcie kroku manewru przy przeszkodzie i obrót 90; maneuver_options w abilities.json częściowo |
| `graviticwell-legendsandrelics` | upgrade | P.13.5 | slot Configuration ; krok2: S: podmiana warunku w zdolności pilota ('defender is tractored' -> 'you are tractored'); pierwsza część D |
| `ig2000` | upgrade | P.13.5 | slot Title ; krok2: S: statek ma programy pilotów innych statków z tym tytułem (kopiowanie programu przy imporcie) |
| `kazsfireball` | upgrade | P.13.5 | slot Title ; krok2: S: przeszukanie talii uszkodzeń (wybór karty zamiast losowania) + akcje kart uszkodzeń mimo jonizacji |
| `landingstruts` | upgrade | 14 | dwustronna (strona A) ; slot Configuration ; krok2: S: jak grapplingstruts (typ przeszkody, liczba przyjaznych przy niej) |
| `landosmillenniumfalcon` | upgrade | 14 | slot Title ; krok2: S: tarcze zadokowanego promu liczone jak własne |
| `r1j5` | upgrade | P.13.5 | slot Astromech ; krok2: S: akcje kart uszkodzeń mimo stresu + ponowna naprawa tej samej karty po naprawie |
| `razorcrest` | upgrade | P.13.5 | slot Title ; krok2: S: ukryta karta ulepszenia pod tytułem, wyposażenie w trakcie gry (informacja ukryta) |
| `sense` | upgrade | P.13.5 | slot Force Power ; krok2: S: podgląd zakrytej tarczy przeciwnika tylko dla jednego gracza (informacja ukryta, fair.rs) |
| `tacticalscrambler` | upgrade | 13 | slot Modification ; krok2: S: statek przesłaniający atak (geometria linii ataku przez statek) |
| `shipability-tailgun` | ship_ability | 14 | statki: vcx100lightfreighter ; pilotow: 6 ; krok2: S: broń tylna z wartością przedniej broni zadokowanego statku |
| `shipability-copilot` | ship_ability | 14 | statki: escapecraft ; pilotow: 3 ; krok2: S: nosiciel ma program pilota zadokowanego statku |
| `brokentrust` | condition | P.13.5 | limited=1 ; krok2: S: strona 'allied' zmienia Friendly/Enemy dla statku ze stanem |
| `buzzdroidswarm` | remote | 14 | krok2: S: przestawienie zdalnego do prowadnic statku z warunkiem nachodzenia (geometria) |
| `illshowyouthedarkside` | condition | P.13.5 | limited=1 ; krok2: S: przeszukanie talii uszkodzeń i karta leżąca na stanie zamiast krytu |
| `itstheresistance` | condition | 14 | limited=1 ; krok2: S: statek w rezerwie i rozstawienie w trakcie gry z warunkami geometrii |
| `youdbettermeanbusiness` | condition | P.13.5 | limited=1 ; krok2: S: stan tajny Zam Wesell (SpecialId::ZamWesellSecretCondition, fair.rs) |
| `youshouldthankme` | condition | P.13.5 | limited=1 ; krok2: S: stan tajny Zam Wesell (SpecialId::ZamWesellSecretCondition, fair.rs) |
| `damage-panickedpilot` | damage | - | talia: Pilot x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.1 |
| `damage-blindedpilot` | damage | - | talia: Pilot x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (combat, ModDenied::BlindedPilot) |
| `damage-woundedpilot` | damage | P.13.5 | talia: Pilot x2 ; krok2: S: kod rdzenia rules\damage.rs; rdzeń 12b.5 / P.13.5: ręczna (decyzja 12b-6), automat w P.13.5 |
| `damage-stunnedpilot` | damage | 13 | talia: Pilot x2 ; krok2: S: kod rdzenia rules\damage.rs; rdzeń 12b.5 / P.13.5: ręczna (decyzja 12b-6), automat w P.13.5 (wymaga przeszkód z etapu 13) |
| `damage-consolefire` | damage | P.13.5 | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs; rdzeń 12b.5 / P.13.5: ręczna (decyzja 12b-6), automat w P.13.5 |
| `damage-damagedengine` | damage | - | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (dial_difficulty) |
| `damage-weaponsfailure` | damage | - | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (dice_counts) |
| `damage-hullbreach` | damage | - | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (kolejka obrażeń) |
| `damage-structuraldamage` | damage | - | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (dice_counts) |
| `damage-damagedsensorarray` | damage | - | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (actions::validate) |
| `damage-loosestabilizer` | damage | P.13.5 | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs; rdzeń 12b.5 / P.13.5: 12b.5 robi tylko zakrycie, obrażenie 1 klika właściciel (damage.rs:33) - do dokończenia w P.13.5 |
| `damage-disabledpowerregulator` | damage | P.13.5 | talia: Ship x2 ; krok2: S: kod rdzenia rules\damage.rs; rdzeń 12b.5 / P.13.5: ręczna (decyzja 12b-6), automat w P.13.5 (naprawa po manewrze jonowym) |
| `damage-fuelleak` | damage | - | talia: Ship x4 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.5 (kolejka obrażeń) |
| `damage-directhit` | damage | - | talia: Ship x5 ; krok2: S: kod rdzenia rules\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w 12b.1 |

### Kontrola P-D14 pkt 13: rodzina NEW z 1-2 kartami

Reguła klasyfikacji (w `tools\automation\summary.py`, `family`): nazwa z co najmniej 3 segmentami albo z polem pisanym małą literą (`Step.BonusAttack.exclude`, `DiceChange.fromAny`) = **płaski** (parametr); głowa `Step`/`Ev`/`Window`/`Cost`/`ChooseBy`/`Target`/`ObjectTarget`/`ManeuverOption` = **strukturalny**; nazwy bez kropki: strukturalne tylko z ręcznej listy (`CostNum`, `DealCard`, `GrantEvAction`, `KeepTokenEndPhase`, `Res.MissionPoint`, `WindowOther`); reszta (`Cond`, `Num`, `Hook`, `AttackFlag`, `Passive`, `ShipRef`, `CardSel`, ...) = **płaski**. Karta D zależna od choć jednego strukturalnego `NEW` z mniej niż 3 kartami przechodzi do S (S zostaje S).

- Nazw `NEW` z 1-2 kartami: 115, w tym płaskich 97 (zostają w słowniku, karty D), strukturalnych 18 (kod per karta).
- Kart przeniesionych D -> S: **22** (z dziedziczącymi; w tym kart uszkodzeń: 0).
- Udział S przed: 6.9% (XWA bez uszkodzeń), 8.1% (z uszkodzeniami); po: S = 99 z 1116 = **8.9%**, z uszkodzeniami S = 113 z 1130 = **10.0%**.
- Próg 15%: nie przekroczony.

| Strukturalny NEW (1-2 karty) | Kart | w tym D (-> S) |
|---|---|---|
| `Ev.ShieldLost` | 2 | 2 |
| `GrantEvAction` | 2 | 2 |
| `KeepTokenEndPhase` | 2 | 2 |
| `Step.RemoveObstacle` | 2 | 2 |
| `Target.ByOpponent` | 2 | 2 |
| `WindowOther` | 2 | 2 |
| `ChooseBy.Opponent` | 1 | 1 |
| `Cost.LockOf` | 1 | 1 |
| `CostNum` | 1 | 1 |
| `DealCard` | 1 | 1 |
| `Ev.ManeuverSkipped` | 1 | 1 |
| `Res.MissionPoint` | 1 | 1 |
| `Step.Decloak` | 1 | 1 |
| `Step.PlaceObstacle` | 1 | 1 |
| `Step.PreventDamage` | 1 | 1 |
| `Step.ReassignUpgrade` | 1 | 0 |
| `Step.RollExtraDie` | 1 | 1 |
| `Window.BeforeDefenseRoll` | 1 | 1 |

### Bramka P.14.0

- Próg S: 15% zdolności XWA. Wynik: **6.9%** (bez uszkodzeń), 8.1% (z uszkodzeniami) -> nie przekroczony.
- NEW dotyczące co najmniej 10 kart: 10; poza wyjątkiem (zdarzenie/hak etapów 13-14): **10**.

| NEW | Kart | Wyjątek (Ev/Window/Hook, etapy 13-14) |
|---|---|---|
| `Cond.NumCmp` | 51 | nie |
| `Cond.ShipName` | 33 | nie |
| `Cond.AttackArc` | 28 | nie |
| `Cond.EvAction` | 28 | nie |
| `Cond.LockOn` | 21 | nie |
| `Cond.RevealedManeuver` | 16 | nie |
| `DiceReroll.Face` | 15 | nie |
| `Cond.AttackHistory` | 11 | nie |
| `Passive.Aura` | 11 | nie |
| `Cond.Limited` | 10 | nie |

NEW z 3-9 kartami (do zakresu najbliższego kroku P.13.x): 43 nazw.
<!-- PODSUMOWANIE:END -->
