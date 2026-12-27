# FlyCasual i inne źródła logiki (rozpoznanie 2026-11-29)

## FlyCasual (github.com/Sandrem/FlyCasual)
- Licencja MIT (copyright Sandrem 2018), więc zgodna z GPL-3.0-only. Prawie dosłownie przepisana funkcja wymaga noty MIT i copyright w pliku albo w NOTICE.
- Ostatni commit na `development`: "VERSION 2.5", 2023-04-30. To wersja samej gry, nie zasad XWA. Zasady AMG 2.0/2.5 do kwietnia 2023, bez XWA. Sieć według README niestabilna.
- Zdolności to kod C# per karta (ok. 601 pilotów, 366 ulepszeń w `Assets/Scripts/Model/Content/SecondEdition/`), bez danych o skutkach. Maszynowo da się wyciągnąć tylko metadane z konstruktorów: koszt, `charges`, `force`, ikony.
- Silnik jest sprzężony z Unity: statyczne singletony, callbacki, podfazy będące ekranami, losowość przez `System.Random`. Nie przenosimy go 1:1. Służy jako wzór kolejności zdarzeń i przypadków brzegowych.
- Lokalna kopia tylko do odczytu (sparse clone, commit c5ed93ae): `scratch\ref\flycasual` (poza gitem, niczego nie uruchamiać).

Punkty wejścia (względem `Assets/Scripts/Model/`):
1. `Tools/Triggers.cs`: kolejka triggerów, `TriggerTypes`, kolejność "aktywny gracz najpierw".
2. `Phases/Phases.cs`, `Phases/MainPhases/*.cs`, `Phases/SubPhases/`.
3. `Content/Core/Ship/GenericShipEvents.cs`: katalog haków, w które wpinają się karty.
4. `Content/Core/Ability/` (`GenericAbility`).
5. `Combat/Combat.cs`, `Combat/DiceModifications/DiceModificationsManager.cs`, `Steps/`: kolejność modyfikacji kości.
6. `Rules/RulesList/`: ok. 30 zasad po jednej na plik (Stress, Force, Charge, TargetLocks, Collision, Obstacles, Destruction, Initiative, Strain, Jam, Ion, Tractor, WinConditions...). To najbardziej przenośna część.
7. `Tokens/GenericToken.cs` i 22 żetony.
8. `GameController/GameCommands/`: komendy sieciowe, model podobny do naszego logu akcji.
9. Wzorce kart: `.../Upgrades/ForcePower/InstinctiveAim.cs`, `.../Pilots/Rebel/T65XWing/LukeSkywalker.cs`, `.../BiggsDarklighter.cs`.

## 4GG
- Projekt z Patreona (patreon.com/4GGCreations), uproszczony X-Wing online. Bez publicznego kodu i licencji. Nic do wzięcia, dopóki autor czegoś nie opublikuje.

## Inne
- **SogeMoge/xwing-data2** (MIT): żywy fork xwing-data2 (`pushed_at` 2026-10-31). My bierzemy zamrożone `xwingtmg/xwing-data2` (2025-01). Do sprawdzenia: czy ten fork ma XWA i czy warto na niego przejść jako bazę.
- Francespo/xwing-unified-data: zbiór podmodułów (xwing-data2, legacy, historia punktów), licencja nieustalona.
- Żadne źródło nie ma maszynowego opisu skutków zdolności. Automaty zdolności piszemy sami (poziomy z PLAN.md 10c), a FlyCasual służy za ściągę: na jakim haku/momencie działa dana karta.

## Forki xwing-data2 (sprawdzone 2026-11-29)
- SogeMoge/xwing-data2 = `xwing-data2-legacy`: Legacy 2.0 (X2PO), skala punktów Legacy, bez kart BoE/L&R w wersji AMG. Już używany tylko przy `--legacy`. NIE przechodzić.
- jchurchman/xwing-data2 (MIT, 2026-11): karty XWA skonwertowane z YASB skryptem – ta sama informacja co nasz YASB, bez wartości dodanej.
- Francespo/xwing-data2 (MIT, 2026-10, wersja 4.0): punkty XWA z YASB przez CI, repo nieuporządkowane.
- Wniosek: zostajemy przy YASB jako głównym źródle i zamrożonym xwingtmg/xwing-data2 jako bazie uzupełniającej. Nic nie zmieniamy.
