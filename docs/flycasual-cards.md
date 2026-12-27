# Spis kart FlyCasual (krok 10c.4a)

Tekstowy spis plików `.cs` kart z `scratch\ref\flycasual\Assets\Scripts\Model\Content\SecondEdition\` (commit `c5ed93ae`): `docs\flycasual-cards.csv`. Spis jest **przybliżony** (wyrażenia regularne, bez parsera C#): kolumna `level` wskazuje kandydatów do zapisu danymi, nie zwalnia z przeczytania karty (PLAN.md, 10c.4 i ryzyko 26).

## Jak uruchomić

Skrypt: `scratch\tools\flycasual_cards.py` (poza gitem, sam Python, niczego z kopii nie uruchamia). Statystyki: `scratch\tools\flycasual_stats.py`.

```
python -I scratch\tools\flycasual_cards.py scratch\ref\flycasual pack\data docs\flycasual-cards.csv
python -I scratch\tools\flycasual_stats.py docs\flycasual-cards.csv pack\data
```

Argumenty: korzeń kopii FlyCasual, katalog z efektywnymi `pilots.json` i `upgrades.json` (tu `pack\data`, czyli dane z ostatniego `build-data`; nie `versions\<hash>\data`, bo zawartość jest ta sama), plik wyjściowy.

## Kolumny CSV

`file` (ścieżka względem `...\SecondEdition\`), `edition` (Standard, Extended, DamageDeck), `type` (pilot, upgrade, damage, ship), `class`, `name`, `caption` (podpis pilota), `faction` (z folderu), `xws`, `xws_candidates` (przy braku jednoznaczności albo uwaga `przedruki:`), `charges`, `force`, `regens` (z konstruktora; tekst argumentu), `level`, `no_ability` (1 = brak `abilityType`, zdarzeń i operacji), `asks_player` i `ask_patterns`, `events` (podpięte `+=`, bez prefiksu `On`; `After...`/`Before...` zostają w pełnej nazwie), `ops_token`, `ops_charge`, `ops_force`, `ops_dice`, `ops_move`, `ops_target`, `ops_other` (nazwy użytych wywołań, po `|`), `foreign_ops` (ile wywołań żetonu/ładunku/Mocy idzie na coś innego niż `HostShip`/`HostUpgrade`), `ability_classes`, `ability_external` (ile klas zdolności wzięto z innego pliku).

## Użyte wzorce (po usunięciu komentarzy)

- Nazwa i parametry: `PilotCardInfo25|PilotCardInfo|UpgradeCardInfo|ShipCardInfo...(` do zamykającego nawiasu; pierwszy napis = nazwa, drugi (tylko pilot) = podpis; `charges:`, `force:`, `regensCharges:` na pierwszym poziomie argumentów. Karty uszkodzeń: `Name = "..."` (pierwsze bez `#`).
- Zdolność: `abilityType: typeof(X)`; klasa z innego pliku jest dołączana (treść klasy, index po `class X` w `Assets\Scripts`).
- Zdarzenia: `((On|After|Before)[A-Z]\w*)\s*\+=`.
- Żetony (wywołanie): `AssignTokens?|RemoveTokens?|SpendTokens?|TransferTokens?|GainToken|ReassignToken|RemoveAllTokensByType|RemoveTokenByType|AssignCalculateToken|AssignTractorBeamToken|GainStrainToken` oraz klasy `new ...Action` z `Token` w nazwie (np. `AssignTokenAction`, nowy styl AbilityPart).
- Ładunki: `SpendCharges?|RestoreCharges?|LoseCharges?|RemoveCharge|RecoverCharge|RecoverUpgradeCharge|RecoverPilotCharge|...` oraz `new ...Charge...Action`. Moc: `SpendForce|RestoreForce|RecoverForce|PayForce...` oraz `new SpendForceAction`.
- Kości: `\w*DiceModification\w*|AddDiceAndShow|AddDice|RollExtraDice|ChangeFace\w*|...NumberOfAttackDice`. Ruch: `\w*(Reposition|BarrelRoll|Boost|Maneuver)\w*`. Cel: `SelectShipSubPhase|\w*TargetShip\w*|AskSelectShip|AskToSelectShip|GetShipsAtRange|GetShipsInArc...`.
- `ops_other` (rozszerzenie względem planu, wyklucza poziom 2): obrażenia (`DealDamage`, `Suffer*Damage`), tarcze, naprawy, akcje (`PerformAction`, `AskPerformFreeAction`, `AddAvailableAction`, `ActionsList`), zmiany statystyk, bomby, przeszkody, łuki, rzut kością (`RollDice`, `PerformDiceCheck`), niszczenie, każde inne `new ...Action`.
- Pyta gracza: `AskToUseAbility|DecisionSubPhase|StartQuestionSubphase|AskToUse\w*|StartSelectShipSubphase|AskSelectShip|ShowDecision|AddDecision`.
- `level`: `2` = co najmniej jedna operacja na żetonach, ładunkach albo Mocy i nic z kości, ruchu, celu, `ops_other` ani `foreign_ops`; `2k` = jak `2`, ale z modyfikacją kości; `3` = reszta (w tym karty bez żadnej zdolności i bez operacji: `no_ability = 1`).
- `xws`: `canonicalize(nazwa)` (małe litery, `a-z0-9`) względem `name` (i `sides[].title` ulepszeń) w danych efektywnych; przy wielu trafieniach zawężenie po podpisie, statku (folder) albo slocie (folder). Gdy zostaje klucz bazowy i przedruki `<baza>-<sufiks>`, wybierana jest baza, a przedruki wpisane w `xws_candidates` jako `przedruki:...`. W pozostałych niejednoznacznych przypadkach `xws` zostaje puste.

## Liczby

| Co | Liczba |
|---|---|
| Wierszy (plików `.cs`) | 1066 |
| piloci (w tym 3 `Remotes`) / ulepszenia / karty uszkodzeń / opisy statków | 604 / 366 / 14 / 82 |
| Standard / Extended (piloci+ulepszenia) | 875 / 95 |
| Kart z poziomem (piloci+ulepszenia+uszkodzenia) | 984 |
| Pilotów i ulepszeń z `xws` | 953 z 970 (w tym 58 wybranych z przedruków; 7 niejednoznacznych, 10 bez dopasowania) |
| Poziom `2` | 55 (piloci 38, ulepszenia 16, uszkodzenia 1); z `xws`: 54 |
| Poziom `2k` | 27 (piloci 15, ulepszenia 12); z `xws`: 26 |
| Poziom `3` | 902 (w tym 160 kart bez żadnej zdolności) |
| Kart pytających gracza (`asks_player`) | 280; wśród poziomu `2`: 38 |
| Kart z `charges` albo `force` w konstruktorze | 194 |
| Pilotów XWA z naszych danych bez odpowiednika w FlyCasual (po nazwie) | 31 z 707 |
| Ulepszeń XWA z naszych danych bez odpowiednika (po nazwie) | 99 z 471 |

Uwaga do dwóch ostatnich wierszy: porównanie po nazwie, więc część to literówki albo inne zapisy (np. `Alexsandr Kallus`, `Kar? Kun`), nie brak karty. Wpisy naszych danych bez wiersza po `xws`: 119 pilotów i 117 ulepszeń, głównie przedruki o kluczach z sufiksem.

Ilu kandydatów do prostych operacji "koszt -> żeton/licznik na własnym statku" (definicja planu: tylko żetony, ładunki, Moc, własny statek): **55 kart poziomu 2** (54 z kluczem `xws`), do tego 27 poziomu 2k (kości, etap 12). Przy 38 z 55 FlyCasual pyta gracza, u nas to zwykły przycisk na karcie (plan 10c.4). To górne oszacowanie dla samej struktury: przed wpisem do `abilities.json` trzeba przeczytać kartę (warunki użycia, "raz na rundę", kolejność).

## Najczęstsze zdarzenia (wszystkie karty z poziomem)

`ActionIsPerformed` 58, `CombatPhaseStart_Triggers` 46, `MovementFinishSuccessfully` 38, `AfterGotNumberOfAttackDice` 37, `GenerateDiceModifications` 37, `AttackStartAsAttacker` 34, `BeforeActionIsPerformed` 31, `AttackFinishAsAttacker` 28, `ManeuverIsRevealed` 27, `GenerateActions` 26, `MovementFinish` 24, `AfterGotNumberOfDefenceDice` 24, `AttackFinishAsDefender` 24, `CombatActivation` 22, `CombatCheckExtraAttack` 21, `EndPhaseStart_Triggers` 20.

Poziom `2`: `AttackStartAsAttacker` 10, `AttackFinishAsDefender` 5, `AttackMissedAsAttacker` 5, `TokenIsAssigned` 4, `TryDamagePreventionGlobal` 4, `ShipIsDestroyedGlobal` 4, `CombatCheckExtraAttack` 4, `EndPhaseStart_Triggers` 3.

## Najczęstsze operacje (liczba kart)

- Żetony: `AssignToken` 159, `RemoveToken` 50, `SpendToken` 37, `AssignTokens` 25 (kart z jakimkolwiek żetonem: 267).
- Ładunki: `SpendCharge` 86, `SpendCharges` 21, `RestoreCharge` 15, `LoseCharge` 11 (127 kart).
- Moc: `SpendForce` 63, `RestoreForce` 16 (76 kart).
- Kości 208 kart (w kolumnie są też nazwy typów i metod pomocniczych, np. `DiceModificationType`, `IsDiceModificationAvailable`); ruch 178; cel 168 (`TargetShip` 133, `SelectShipSubPhase` 108); `ops_other` 532 (głównie `ActionsList`, `Arcs`, `AskPerformFreeAction`).
- Poziom `2`: `AssignToken` 24, `SpendCharge` 11, `RemoveToken` 10, `SpendForce` 6, `RestoreForce` 4.

## Kontrola ręczna 20 losowych wierszy

Losowanie `random.seed(1129)` z 984 kart; porównanie wiersza z kodem pliku. Wynik: **19 zgodnych, 1 błędny** (przekracza próg 17).

Zgodne: Cutthroat, Jyn Erso, Boba Fett (Firespray), Bodhi Rook, Passive Sensors, Lieutenant Rivas, R2-A6, False Transponder Codes, "Fives", Kashyyyk Defender, Gold Squadron Veteran, Saw Gerrera, GNK Gonk Droid, Count Dooku (SoC), Omega Squadron Ace, Taka Jamoreesa, R4-P17, Onyx Squadron Ace, R2-D2 (BoY).
Błędny: Gideon Hask: kolumna `events` była pusta, bo wzorzec `On...` pomijał `HostShip.AfterGotNumberOfAttackDice +=`; poprawione (wzorzec obejmuje `After`/`Before`), a `xws` zostaje puste, bo nasze dane mają Gideona na dwóch statkach (nazwa statku w FlyCasual `TIEInterceptor` vs nasz `tieininterceptor`).

Przed tą kontrolą pierwsza próbka (inne losowanie, 10 plików obejrzane na początku) wykryła trzy błędy wzorców, już naprawione: zdolności w stylu `AbilityPart` (`new AssignTokenAction`) nie były liczone jako operacje; `PerformDiceCheck` (rzut kością przez kartę) było liczone jako modyfikacja kości (`2k`); definicje metod (`private void RecoverForce`) były liczone jako użycie.

## Ograniczenia

- Wyrażenia regularne, nie parser: operacje to nazwy wywołań w pliku zdolności, bez analizy warunków, kolejności, ani tego, czy wywołanie jest na własnym statku. Własny statek to tylko `foreign_ops` (odbiornik inny niż `HostShip`/`HostUpgrade`/`Host`/`this`); wywołania przez zmienne pomocnicze, bez odbiornika albo przez delegaty mogą być pominięte lub źle ocenione.
- Zdolność z innego pliku jest doczytywana tylko dla `abilityType: typeof(...)` (jeden poziom; klasy bazowe zdolności nie).
- `level = 2` nie sprawdza, czy zdolność ma warunek użycia, limit "raz na rundę" ani stan pośredni; nie odróżnia kosztu od skutku (np. `AssignToken` jako koszt albo jako nagroda).
- Nazwy w `ops_dice`, `ops_move`, `ops_other` zawierają szum (nazwy typów, właściwości, `OnManeuverIsRevealed` jako "ruch"); to liczy się do `level` (konserwatywnie w stronę `3`).
- `xws` puste dla niejednoznacznych (7) i bez dopasowania (10) pilotów i ulepszeń; wiersze `ship` (82) nie są kartami, mają pusty `level`.
- Kopia FlyCasual to wydanie z 2023 (AMG), a nasze dane to XWA: przy różnicy wygrywa tekst karty z naszych danych (plan 10c.4).
