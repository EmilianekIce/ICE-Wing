> **Źródła i aktualność**. W miejscach oznaczonych [SPRAWDZIĆ XWA] pierwszeństwo mają ustalenia w [rules-notes.md](rules-notes.md), zwłaszcza w punkcie 15. Stan etapu 13 z 26 grudnia 2026 opisuje sekcja 20. Reguły gazu OBS-3 i MOD-6 z FlyCasual zostały wykluczone.

# Spis zasad FlyCasual do portu (krok 10c.F0)

Sporządzono 2026-11-29. Źródło: kopia FlyCasual tylko do odczytu `scratch\ref\flycasual`, commit `c5ed93ae` (MIT, Copyright (c) 2018 Sandrem). Kod C# tylko czytany; cytaty skrócone do kilku linii, reszta własnymi słowami.

Z tego dokumentu kroki 10c.1b, 10c.2 i etapy 11-15 biorą przypadki testowe (`fc_*`) i odstępstwa (`xwa_*`, `user_*`), żeby nikt nie czytał FlyCasual drugi raz.

## 0. Jak czytać

**Ścieżki** są względem `Assets\Scripts\Model\`. Skróty: `RL\` = `Rules\RulesList\`, `GS\` = `Content\Core\Ship\`, `SP\` = `Phases\SubPhases\`, `ED\` = `Editions\`. Zapis `plik:12-20` to linie w kopii lokalnej.

**Klasy hybrydy** (sekcja "Port zasad z FlyCasual" w `PLAN.md`):
- **(a)** silnik liczy sam, jako skutek kliknięcia gracza, w tym samym wpisie logu, cofany jednym `Undo`;
- **(b)** silnik pilnuje legalności kliknięcia (przepuszcza albo odrzuca z powodem); tu też **zobowiązania** `Pending::Roll` / `Pending::Choice` (obowiązkowy krok, który klika gracz);
- **(c)** ręczne: silnik nie wie i nie pilnuje.

Gałąź, która w FlyCasual pyta gracza albo robi coś za niego (podfaza decyzji, `AskToUseAbility`, okno "czy na pewno?"), nigdy nie dostaje (a).

**Oznaczenia odstępstw**: `XWA:` = zasada z `docs\rules-notes.md` (Rules Reference v1.4.6) różni się od FlyCasual i obowiązuje nasza wersja; `USER:` = decyzja użytkownika z `PLAN.md`. **[SPRAWDZIĆ XWA]** = FlyCasual implementuje zasady AMG 2.5 z 2023-04, a `rules-notes.md` tego miejsca nie pokrywa; przed portem trzeba sprawdzić w RR v1.4.6 i komunikatach XWA (użytkownik: "te zasady będzie trzeba na pewno sprawdzić"). Bez sprawdzenia portujemy wersję FlyCasual i oznaczamy test komentarzem `// SPRAWDZIĆ XWA`.

**Decyzje użytkownika obowiązujące w tym dokumencie** (stan 2026-11-29, po korekcie kierownika):
- U1 hybryda: gracz sam klika, silnik pilnuje legalności i liczy skutki kliknięć; żadnych pytań "czy użyć X?", żadnych propozycji ani podświetlania "możliwe teraz".
- U2 **pierwszy gracz jak w zasadach**: rzut kośćmi po ustawieniu tarcz, co rundę (`rules-notes.md` p. 2). Korekta użytkownika unieważnia wcześniejsze "pierwszy gracz z decyzji graczy" (pytanie 20, 25 i punkt 1 kroku 10c.1b w `PLAN.md` są nieaktualne; poprawia je kierownik).
- U3 kolejka: podświetlone wszystkie statki bieżącej inicjatywy, ruszane w dowolnej kolejności, potem następna inicjatywa (odpowiedź na pytanie 20, druga część; korekta jej nie odwołała, patrz pytanie P2).
- U4 w grze brak przeciągania statków; `SetPose` tylko w rozstawieniu.
- U5 `Undo` zawsze, bez barier.
- U6 atak krok po kroku klikany przez gracza; obrażenia po `Apply damage` klikniętym przez obrońcę (potwierdzone, pytanie 23).
- U7 zniszczony statek znika po zakończeniu bieżącej inicjatywy (ogień jednoczesny; potwierdzone, pytanie 26).
- U8 tylko XWA (zestaw zasad 2.5 FlyCasual jako punkt wyjścia, gałęzie 1. edycji i HotAC pomijane).

**Werdykt** w kolumnie "Krok": numer kroku z `PLAN.md`, w którym gałąź wchodzi; "później" = po pierwszym wydaniu albo z kartą; "nie" = nie portujemy.

## 1. Gdzie zasady są podpięte

`Rules\Rules.cs:40-71` tylko tworzy po jednym obiekcie każdej zasady. Część zasad podpina się sama w konstruktorze (zdarzenia globalne `Phases.Events.*` albo `GenericShip.*Global`), resztę podpina `Roster\ShipFactory.cs:34-66` przy tworzeniu każdego statku (i `:77-81` dla zdalnych). Treść ruchu i ataku siedzi w `GS\` i `SP\`, więc każda sekcja niżej podaje też te miejsca.

| Zdarzenie FlyCasual | Kto się podpina | Nasza akcja (moment w reducerze) |
|---|---|---|
| `OnMovementExecuted` (`GS\GenericShipMovement.cs:175-183`, po animacji ruchu, także częściowego) | Stress, Purple, Strain, Deplete (`ShipFactory.cs:41-54`), Ionization | `ExecuteManeuver` / `ExecuteManeuverAs`: krok "Check Difficulty" po obliczeniu pozy |
| `OnMovementFinish` (`GS\GenericShipMovement.cs:200-229`) | Collision (`RL\CollisionRules.cs:25`) | ten sam wpis, po kroku trudności |
| `OnPositionFinish` (`GS\GenericShipMovement.cs:250-256`) | OffTheBoard (`ShipFactory.cs:40`), ObstaclesHit, ObstacleLanded, MineHit | ten sam wpis, na końcu; także po `ExecuteActionMove` |
| `OnTryAddAction` | Stress, Actions (`ShipFactory.cs:36-37`) | walidacja akcji statku (etap 12a) |
| `OnActionIsPerformed_System`, `OnActionIsPerformed` | Actions (`ShipFactory.cs:47-48`) | skutek akcji statku (etap 12a) |
| `OnTryPerformAttack` | WeaponsDisabled, Collision, przeszkody, peleryna | walidacja ataku (`Engage`, etap 11/12b) |
| `AfterGotNumberOf{Attack,Defence}Dice` | DistanceBonus, Strain, Deplete, Obstruction (`ShipFactory.cs:34-35,49-50`) | liczba kości w kroku ataku (etap 11) |
| `OnTry*DiceModification*` | DiceModification (`ShipFactory.cs:63-66`) | walidacja modyfikacji kości (etap 12b) |
| `OnAttackFinishAs{Attacker,Defender}` | Deplete, Strain (`ShipFactory.cs:51-52`) | zamknięcie ataku (etap 12b) |
| `OnRoundEnd` (globalne i statku) | EndPhaseCleanup, WinConditions, Force, Charge (`ShipFactory.cs:44-45`) | `NextPhase` z `Engagement` do `End` |
| `OnShipIsRemoved_System` | Destruction (`ShipFactory.cs:46`) | zdjęcie statku (etap 12b) |
| `OnTokenIsAssignedGlobal` / `Removed` | Jam, TractorBeam, IonToken | `AddToken` / skutek akcji nakładającej żeton |
| `OnNoManeuverWasRevealedGlobal` | Ionization | aktywacja statku bez tarczy (zjonizowanego) |
| `OnGameStart`, `OnInitiativeSelection` | Initiative, Docking | rozstawienie (etap 13) |

## 2. Przebieg aktywacji jednego statku (wspólny dla wielu zasad)

Kolejność w FlyCasual, z której wynika, w jakiej kolejności nasz reducer stosuje automaty w jednym wpisie `ExecuteManeuver`:

1. Wybór statku: `SP\ActivationSubPhase.cs:191-199` ustawia `IsManeuverPerformed = true` i wysyła `ActivateAndMove`.
2. `OnMovementActivationStart` (`Movement\ShipMovementScript.cs:187`): tu FlyCasual pyta o zrzut bomby (`Combat\Bombs.cs:273-293`). USER U1: nie pytamy.
3. `OnManeuverIsReadyToBeRevealed`, odsłonięcie, `OnManeuverIsRevealed` (`GS\GenericShipMovement.cs:131-158`). Statek bez tarczy (zjonizowany): `OnNoManeuverWasRevealedGlobal` (`:159-161`). Manewr może zostać pominięty (`IsManeuverSkipped`, `:147-155`), wtedy od razu krok akcji.
4. `MovementExecutionSubPhase` (`SP\MovementExecutionSubPhase.cs:39-56`): podmiana czerwonego przy stresie i fioletowego bez Mocy na biały prosty 2 (gałęzie STR-6, STR-7), potem `BeforeMovementIsExecuted`.
5. Ruch (także częściowy przy najechaniu; `Movement\MovementTypes\GenericMovement.cs:121-125` zapisuje najechane statki), potem `OnMovementExecuted` (`GenericMovement.cs:208`) = krok "Check Difficulty": stres, Moc, strain, deplete, zdjęcie jonów.
6. `OnMovementFinish`: skutki najechania na statek (COL-*).
7. `OnPositionIsReadyToFinish`, `OnPositionFinish`: wylot za matę, przeszkody, miny (OFF-*, OBH-*, OBL-*, MIN-*).
8. Krok akcji `SP\ActionSubphase.cs:23-47` (pomijany wg ACT-6), potem `OnMovementActivationFinish`.

W ICE-Wing po podmianie manewru silnik wyznacza faktyczną pozycję statku i rozlicza ewentualny wylot. Na macie rozpatruje trudność także przy ruchu częściowym, następnie najechanie na statki i skutki przeszkód. Wymagane rzuty właściciela mają osobne wpisy w logu. Zob. [rules-notes.md, punkty 7 i 11](rules-notes.md).

## 3. Fazy (`Phases\Phases.cs`, `Phases\MainPhases\*.cs`, `Phases\SubPhases\`)

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| PH-1 | Koniec rozstawienia -> faza planowania, pierwsza runda | `MainPhases\SetupPhase.cs:27-40`, `SP\RoundStartSubPhase.cs:27-31` | (b) | Gracz klika `NextPhase` z `Setup`; silnik nie zmienia fazy sam | 10c.1 (jest) |
| PH-2 | Początek rundy: licznik rundy +1, zdarzenie `OnRoundStart` | `SP\RoundStartSubPhase.cs:18-31`, `PhaseEvents.cs:42-47` | (a) | Skutek `NextPhase` z `End`; zaczepienie `on_phase_start(Planning)` | 10c.1b |
| PH-3 | Początek planowania: `OnPlanningSubPhaseStart` | `SP\PlanningStartSubPhase.cs:18-23`, `PhaseEvents.cs:82-87` | - | Tylko moment dla kart (M2) | 10c.1b (zaczepienie) |
| PH-4 | Tarczę dostaje każdy statek **poza zjonizowanym** i zdalnym | `SP\PlanningSubPhase.cs:140-147, 164` | (b) | `NextPhase` z `Planning` wymaga tarcz tylko od statków niezjonizowanych. **Uwaga dla 10c.1b**: 10c.1 wymaga tarczy od każdego statku (`DialsMissing`); do poprawy, gdy wejdzie jonizacja (etap 12a), test `fc_phase_ionized_ship_needs_no_dial` | 12a (10c.1b: zaczepienie) |
| PH-5 | Koniec planowania: ekran "Systems" tylko, gdy jakiś statek ma zdolność systemową; inaczej od razu dalej | `MainPhases\PlanningPhase.cs:24-41` | (b) | Faza `System` istnieje zawsze, gracz klika `NextPhase`; nie pomijamy jej sami (pominięcie byłoby informacją "nic nie masz") | 10c.1 (jest) |
| PH-6 | Pierwszy gracz: losowanie 50/50 co rundę, na koniec planowania (po tarczach) | `MainPhases\PlanningPhase.cs:43-48` | (b) | **XWA**: każdy gracz rzuca 3 kośćmi ataku, porównanie wyników, remis = rzut od nowa; co rundę po tarczach; do rzutu wolno zmieniać tarcze (`rules-notes.md` p. 2). Nasza wersja: uczciwy rzut z `fair.rs` (`RollSpec::FirstPlayer` z 10c.1), wymagany przed `NextPhase` z `Planning` (`FirstPlayerMissing`); gracz klika rzut, silnik tylko wymaga, żeby był. Moment rzutu w FlyCasual (po tarczach, przed Systems) zgodny z XWA; różni się sposób (moneta zamiast kości), patrz P1 | 10c.1b |
| PH-7 | Faza Systems: kolejno statki ze zdolnością systemową, inicjatywa rosnąco, przy remisie najpierw pierwszy gracz | `SP\SystemsSubPhase.cs:64-115, 127-140` | (c) | USER U1 i zakaz podpowiadania (`PLAN.md` 10c: "faza System nie ma listy statków"): gracz sam klika zdolności i odsłonięcia; silnik nie prowadzi kolejki Systems | nie |
| PH-8 | Początek aktywacji: `OnActivationPhaseStart` | `SP\ActivationStartSubPhase.cs`, `PhaseEvents.cs:89-98` | - | Moment M4 | 10c.1b (zaczepienie) |
| PH-9 | Aktywacja: inicjatywa rosnąco; przy remisie najpierw wszystkie statki pierwszego gracza, potem drugiego; własne statki tej samej inicjatywy w dowolnej kolejności | `SP\ActivationSubPhase.cs:64-116, 140-165, 183-189` | (b) | **USER U3**: `current` mają wszystkie niezrobione statki bieżącej inicjatywy **obu graczy**; `NotYourTurn` tylko dla statku innej inicjatywy. Odstępstwo także od RR (`rules-notes.md` p. 2) | 10c.1b |
| PH-10 | Aktywacja statku: znacznik "wykonał manewr" ustawiany przy wyborze, przed ruchem | `SP\ActivationSubPhase.cs:191-199`, `SP\MovementExecutionSubPhase.cs:30` | (a) | U nas `activated = true` jako skutek pierwszego manewru (albo `Pass`) statku w `Activation` | 10c.1 (jest) |
| PH-11 | Koniec aktywacji: `OnActivationPhaseEnd` (tu wybuchają bomby czasowe) | `SP\ActivationSubPhase.cs:118-138`, `PhaseEvents.cs:111-117`, `Content\Core\Upgrade\Bomb\GenericTimedBomb.cs:26-55` | (b) | `NextPhase` z `Activation` wymaga wszystkich aktywacji; detonacje: DEV-2 | 10c.1 (jest), 14 |
| PH-12 | Początek walki: `OnCombatPhaseStart`, zerowanie ostatniej inicjatywy | `MainPhases\CombatPhase.cs:13-41`, `PhaseEvents.cs:120-126` | - | Moment M12 | 10c.1b (zaczepienie) |
| PH-13 | Walka: inicjatywa malejąco; przy remisie najpierw statki pierwszego gracza | `SP\CombatSubPhase.cs:43-112, 151-170, 287-292` | (b) | **USER U3** jak PH-9 | 10c.1b |
| PH-14 | Zmiana inicjatywy w walce: zdarzenie `OnEngagementInitiativeChanged`; wtedy schodzą statki zniszczone w tej inicjatywie | `SP\CombatSubPhase.cs:114-127`, `PhaseEvents.cs:181-193` | (a) | Skutek akcji, która kończy ostatni atak/`Pass` bieżącej inicjatywy; zgodne z U7 (DES-2) | 12b |
| PH-15 | Pominięcie ataku: pojedynczy statek albo wszystkie statki inicjatywy; gdy są cele, okno "Are you sure?" | `SP\CombatSubPhase.cs:294-375` | (b) | `Pass { ship }` na każdy statek (10c.1). **USER U1**: bez okna potwierdzenia (informowałoby, że jest cel) | 10c.1 (jest) |
| PH-16 | Koniec walki: `OnCombatPhaseEnd` | `SP\CombatSubPhase.cs:129-149`, `PhaseEvents.cs:128-134` | - | Moment M20 | 10c.1b (zaczepienie) |
| PH-17 | Faza końcowa, kolejność w FlyCasual: `OnEndPhaseStart` (karty) -> `OnRoundEnd`: najpierw od razu sprawdzenie zwycięstwa i odnawianie Mocy/ładunków, potem (jako trigger) sprzątanie żetonów i znaczników | `SP\EndStartSubPhase.cs:17-29`, `PhaseEvents.cs:136-154`, `RL\WinConditionsRule.cs:18`, `RL\EndPhaseCleanupRule.cs:22,33-42`, `GS\GenericShipCombat.cs:199-202` | (a) | **XWA**: (1) zdolności "na początku fazy końcowej", (2) "podczas", (3) zdjęcie okrągłych żetonów (zielone, potem pomarańczowe), (4) odnawianie; warunek zwycięstwa po fazie końcowej (`rules-notes.md` p. 1, 6). Nasza kolejność w jednym wpisie `NextPhase` do `End`: sprzątanie -> odnawianie (10c.2 p. 3). Wynik liczb ten sam, różni się kolejność zdarzeń w dzienniku | 10c.2 |
| PH-18 | Koniec rundy -> planowanie następnej | `MainPhases\EndPhase.cs:22-35` | (b) | `NextPhase` z `End` | 10c.1 (jest) |
| PH-19 | Zakończenie gry w End | `SP\EndStartSubPhase.cs:27` | (a) | Stan końcowy po rozliczeniu WIN-1. | 15 |
| PH-20 | Rozstawienie statków rosnąco według inicjatywy, przy remisie zaczyna pierwszy gracz | `SP\SetupSubPhase.cs:97-137, 155-175` | (b) | Przy misji z przeszkodami `SetPose` sprawdza właściciela, kolejność, strefę R1 i kolizje. Swobodne ustawianie zostaje w `Manual` i na pustej macie. | 13 |

## 4. Zasady z `Rules\RulesList\` (29 plików)

### 4.1 `InitiativeRule.cs` (132)

Podpięcie: `OnGameStart` i `OnInitiativeSelection` (`:18-22`). Nasza akcja: rozstawienie (etap 13). Pierwszy gracz w rundzie: PH-6.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| INI-1 | Start gry: decyzję o inicjatywie dostaje gracz z tańszą eskadrą; remis punktów -> losowo | `RL\InitiativeRule.cs:24-56` | - | **XWA**: kolejność w setupie ustala rzut (`rules-notes.md` p. 2), nie koszt eskadry (to zasada AMG 2.0) | nie |
| INI-2 | Ten gracz wybiera "Me/Opponent" | `RL\InitiativeRule.cs:96-129` | - | Okno decyzji; **XWA**: zwycięzca rzutu nie wybiera | nie |
| INI-3 | `OnInitiativeSelection` ustawia wymaganego gracza i otwiera decyzję | `RL\InitiativeRule.cs:71-89` | - | Nie znaleziono wywołania poza ścieżką startu gry (sprawdzone tylko grep po `CallInitialiveSelection`; niepewne) | nie |

### 4.2 `StressRule.cs` (113)

Podpięcie: `OnMovementExecuted` (`ShipFactory.cs:41`), `OnTryAddAction` (`:36`). Nasza akcja: `ExecuteManeuver`, `ExecuteManeuverAs`; walidacja akcji statku.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| STR-1 | Statek poza matą po ruchu -> żadnego skutku trudności | `RL\StressRule.cs:15` | (a) | Statek i tak jest niszczony (OFF-1) | 10c.2 |
| STR-2 | Wykonany manewr czerwony (także częściowo) -> +1 stres | `RL\StressRule.cs:34-46` | (a) | Bez decyzji; `rules-notes.md` p. 3, 7 zgodne | 10c.2 |
| STR-3 | Wykonany manewr niebieski -> -1 stres (jeśli jest) | `RL\StressRule.cs:47-59` | (a) | Zgodne z p. 4; strain i deplete: STN-3, DEP-3 | 10c.2 |
| STR-4 | Biały albo fioletowy -> bez zmiany stresu | `RL\StressRule.cs:60-62` | (a) | Zgodne z p. 5 | 10c.2 |
| STR-5 | Statek ze stresem: akcja dozwolona tylko, gdy karta pozwala albo akcja nie jest "prawdziwa" | `RL\StressRule.cs:66-72` | (b) | Odrzucenie akcji statku ze stresem; wyjątki z kart (c) do czasu opisu kart | 12a |
| STR-6 | Czerwony manewr przy stresie, bez karty pozwalającej -> wykonuje biały prosty 2 | `SP\MovementExecutionSubPhase.cs:41-47` | (a) | Zasada nie daje wyboru (`rules-notes.md` p. 3); bez nowego stresu, `Moved` niesie informację o zamianie (10c.2 p. 2). **XWA**: zdolności zmieniające manewr działają przed podmianą; u nas gracz klika `ExecuteManeuverAs` przed wykonaniem | 10c.2 |
| STR-7 | Fioletowy manewr przy Mocy = 0 -> biały prosty 2 | `SP\MovementExecutionSubPhase.cs:49-53` | (a) | Zgodne z p. 5; bez wydania Mocy | 10c.2 |
| STR-8 | Wyjątek kart: `CanPerformRedManeuverWhileStressed` | `SP\MovementExecutionSubPhase.cs:43` | (c) | Do czasu opisania karty gracz używa `ExecuteManeuverAs` | później |

Pominięte (HotAC): `:26-29, 37-45, 48-58, 74-110`.

### 4.3 `PurpleManeuversRule.cs` (30)

Podpięcie: `OnMovementExecuted` (`ShipFactory.cs:42`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| PUR-1 | Wykonany fioletowy manewr (statek na macie) -> -1 Moc | `RL\PurpleManeuversRule.cs:9-29`, `GS\ShipStateInfo\ShipStateInfo.cs:158-162` | (a) | Zgodne z `rules-notes.md` p. 5; brak Mocy obsługuje STR-7 przed ruchem | 10c.2 |
| PUR-2 | Statek poza matą -> bez kosztu | `RL\PurpleManeuversRule.cs:11` | (a) | Jak STR-1 | 10c.2 |

### 4.4 `StrainRule.cs` (77)

Podpięcie: `AfterGotNumberOfDefenceDice`, `OnAttackFinishAsDefender`, `OnMovementExecuted` (`ShipFactory.cs:49, 51, 53`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| STN-1 | Obrońca ma strain -> -1 kość obrony; żeton oznaczony jako użyty | `RL\StrainRule.cs:14-22` | (a) | Liczba kości liczona przez silnik. **[SPRAWDZIĆ XWA]** treść strain w RR 1.4.6 | 11 |
| STN-2 | Koniec ataku, obrońca ma strain -> zdejmij 1 strain, ale tylko jeśli żeton został użyty w tym ataku | `RL\StrainRule.cs:24-53` | (a) | Przypadek brzegowy z kodu: strain nałożony po rzucie obrony (np. zdolność w trakcie ataku) zostaje | 12b |
| STN-3 | Niebieski manewr i strain -> -1 strain | `RL\StrainRule.cs:55-74` | (a) | Zgodne z p. 4 | 10c.2 |

### 4.5 `DepleteRule.cs` (60)

Podpięcie: `AfterGotNumberOfAttackDice`, `OnAttackFinishAsAttacker`, `OnMovementExecuted` (`ShipFactory.cs:50, 52, 54`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DEP-1 | Atakujący ma deplete -> -1 kość ataku | `RL\DepleteRule.cs:13-20` | (a) | **[SPRAWDZIĆ XWA]** | 11 |
| DEP-2 | Koniec ataku, atakujący ma deplete -> zdejmij 1 deplete (bez warunku "użyty", inaczej niż STN-2) | `RL\DepleteRule.cs:22-36` | (a) | Asymetria względem strain przenoszona wiernie; **[SPRAWDZIĆ XWA]** | 12b |
| DEP-3 | Niebieski manewr i deplete -> -1 deplete | `RL\DepleteRule.cs:38-52` | (a) | Zgodne z p. 4 | 10c.2 |

### 4.6 `EndPhaseCleanupRule.cs` (110)

Podpięcie: `OnRoundStart`, `OnRoundEnd` (`:19-23`). Nasza akcja: `NextPhase` do `End` (sprzątanie) i z `End` do `Planning` (znaczniki rundy).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| END-1 | Początek rundy -> zeruj "nie może zaatakować drugi raz" | `RL\EndPhaseCleanupRule.cs:25-31` | (a) | Znacznik pomocniczy dodatkowych ataków; u nas razem z `engaged` | 12b |
| END-2 | Koniec rundy, każdy statek (także w rezerwie) -> zeruj znaczniki rundy: atak wykonany/pominięty, manewr wykonany/pominięty, pominięcie akcji, bomba zrzucona, zdolność systemowa, odsłonięty manewr, łuki użyte do ataku | `RL\EndPhaseCleanupRule.cs:48-66, 76-103` | (a) | U nas `activated`, `engaged` (10c.1) i znaczniki dochodzące w etapach 12-14 | 10c.1 (jest), 12-14 |
| END-3 | Koniec rundy -> usuń przypisane tarcze | `RL\EndPhaseCleanupRule.cs:51, 105-108` | (a) | 10c.1: przy `End -> Planning` (`DialRemoved`) | 10c.1 (jest) |
| END-4 | Koniec rundy -> wyczyść listę akcji wykonanych w rundzie | `RL\EndPhaseCleanupRule.cs:52`, `GS\GenericShipActions.cs:370-373` | (a) | Reset ACT-1 | 12a |
| END-5 | Koniec rundy -> usuń żetony tymczasowe (`Temporary`), chyba że karta zatrzyma | `RL\EndPhaseCleanupRule.cs:54-55, 68`, `GS\GenericShipActions.cs:664-670` | (a) | Lista klas w sekcji 5; weto kart (c). **XWA**: kolejność zielone, potem pomarańczowe; u nas jeden wpis, kolejność ma znaczenie tylko dla dziennika. Konflikt co do promienia ściągającego: P3 | 10c.2 |
| END-6 | Statki w rezerwie też sprzątane | `RL\EndPhaseCleanupRule.cs:58-66` | - | Rezerwa (dokowanie) poza zakresem | później |

### 4.7 `ChargeRule.cs` (36)

Podpięcie: `OnRoundEnd` statku (`ShipFactory.cs:45`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| CHG-1 | Ładunki karty statku: +`RegensCharges` (pilot + statek), nie ponad maksimum | `RL\ChargeRule.cs:13-18`, `GS\GenericShipCore.cs:162, 391-396` | (a) | Zgodne z `rules-notes.md` p. 6 | 10c.2 |
| CHG-2 | Ujemne odnawianie -> traci ładunki, nie poniżej 0 | `GS\GenericShipCore.cs:397-400`, `Content\Core\Upgrade\UpgradeCardState.cs:99-102` | (a) | Zgodne z p. 6 | 10c.2 |
| CHG-3 | Ulepszenia z `RegensChargesCount != 0` -> odnów o tę liczbę; karta "nie może być odnowiona" pomijana | `RL\ChargeRule.cs:21-24`, `UpgradeCardState.cs:91-105` | (a) | U nas `recovers` z danych na każdej karcie | 10c.2 |
| CHG-4 | Broń specjalna z odnawianiem -> +1 | `RL\ChargeRule.cs:26-33` | (a) | Możliwe podwójne liczenie z CHG-3 (`UpgradeCardInfo.cs:102` też ustawia licznik); u nas jedno źródło: `recovers`. Niepewne, nie przenosimy tej gałęzi osobno | 10c.2 |
| CHG-5 | Karta wstrzymuje odnawianie (`BeforeChargeRecovers`) | `RL\ChargeRule.cs:14` | (c) | Do czasu opisania karty | później |

### 4.8 `ForceRule.cs` (28)

Podpięcie: `OnRoundEnd` statku, `OnGenerateDiceModifications` (`ShipFactory.cs:43-44`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| FRC-1 | Moc < maksimum i Moc odnawialna i brak weta -> +`RegensForce` karty pilota, nie ponad maksimum | `RL\ForceRule.cs:9-21`, `GS\ShipStateInfo\ShipStateInfo.cs:152-156`, `GS\GenericShipExtra.cs:169-176` | (a) | **XWA**: odnawianie Mocy = największe z kart dających Moc, nie suma (`rules-notes.md` p. 6); FlyCasual bierze wartość z karty pilota. U nas `force_recover` = maksimum (10c.2 p. 4) | 10c.2 |
| FRC-2 | Karta wyłącza odnawianie albo wstrzymuje je | `RL\ForceRule.cs:12-15` | (c) | Do czasu opisania karty | później |
| FRC-3 | Każdy statek ma modyfikację kości "wydaj Moc" | `RL\ForceRule.cs:23-26` | (b)+(a) | Sekcja 6.2, MOD-5 | 12b |

### 4.9 `ActionsRule.cs` (135)

Podpięcie: `OnTryAddAction`, `OnActionIsPerformed_System`, `OnActionIsPerformed` (`ShipFactory.cs:37, 47-48`). Nasza akcja: akcja statku z menu (etap 12a; nazwa akcji logu do ustalenia w 12a), `ExecuteActionMove`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| ACT-1 | Ta sama akcja (po nazwie) drugi raz w rundzie -> niedozwolona; akcja zapisana jako wykonana już przy starcie, także gdy się nie uda | `RL\ActionsRule.cs:18`, `GS\GenericShipActions.cs:365-400`, `Actions\Actions.cs:581-589` | (b) | Odrzucenie z powodem; reset END-4 | 12a |
| ACT-2 | Fioletowa akcja wymaga Mocy > 0 | `RL\ActionsRule.cs:20` | (b) | | 12a |
| ACT-3 | Akcja czerwona (po modyfikatorach koloru z kart) -> +1 stres po wykonaniu | `RL\ActionsRule.cs:23-42, 56-59` | (a) | Gałąź SI (czerwone jako białe) pominięta | 12a |
| ACT-4 | Akcja fioletowa -> -1 Moc po wykonaniu | `RL\ActionsRule.cs:44-53, 61-64` | (a) | | 12a |
| ACT-5 | Akcja z łączoną akcją -> po niej program proponuje akcję łączoną | `RL\ActionsRule.cs:66-109` | (b) | **USER U1**: nic nie proponujemy; gracz sam klika akcję łączoną, silnik ją przepuszcza jako część tej samej aktywacji (z kolorem łączenia, zwykle czerwonym, więc też ACT-3 i STR-5) | 12a |
| ACT-6 | Pominięcie kroku akcji po najechaniu na statek lub lądowaniu na przeszkodzie | `RL\ActionsRule.cs:111-122` | (b) | `activation::check_overlap` odróżnia zwykły krok akcji od uprawnienia z `GrantAction`. Dodatkowe ograniczenia po najechaniu opisują COL-1..COL-4. | 12a, 13 |
| ACT-7 | Nieudana akcja czerwona -> stres i tak | `GS\GenericShipActions.cs:765-790` | (a) | Akcja liczy się jako wykonana (ACT-1) | 12a |
| ACT-8 | Nieudana akcja fioletowa -> FlyCasual w ścieżce porażki nie zdejmuje Mocy (nie znaleziono) | `GS\GenericShipActions.cs:765-790` | (a) | **XWA**: koszt Mocy fioletowej akcji płacony także przy nieudanej (`rules-notes.md` p. 5); nasza wersja: -1 Moc przy próbie | 12a |
| ACT-9 | Karta zmienia kolor akcji (`OnCheckActionComplexity`, `OnCheckActionColor`) | `RL\ActionsRule.cs:29-30` | (c) | Do czasu opisania karty | później |

### 4.10 `TargetLocksRule.cs` (48)

Podpięcie: wołana z akcji namierzenia (`Actions\Actions.cs:139`, `Actions\ActionsList\TargetLockAction.cs:285, 313`) i z niszczenia (`RL\DestructionRule.cs:14`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| TL-1 | Zwykła akcja namierzenia w R0–3, z wyjątkami z kart | `RL\TargetLocksRule.cs:36-47`, `GS\GenericShipCore.cs:109-110, 358-359` | (b) | Cel może być statkiem albo rozstawioną przeszkodą. Mierzymy do obrysu celu. Gaz w R0 statku blokuje zdobywanie namierzeń oraz namierzanie tego statku. | 12a, 13 |
| TL-2 | Nowe namierzenie zdejmuje dotychczasowe namierzenia statku (z wyjątkami kart) | `Actions\Actions.cs:135-220` | (a) | Zastąpienie działa także między namierzeniem statku i przeszkody. `Undo` przywraca poprzedni cel. | 12a, 13 |
| TL-3 | Namierzenie poza zasięgiem -> akcja nieudana (z "drugą szansą") | `Actions\ActionsList\TargetLockAction.cs:225-230` | (b) | U nas zwykłe odrzucenie; akcja nie jest zużyta | 12a |
| TL-4 | Statek zdejmowany -> usuń jego namierzenia i namierzenia na nim | `RL\TargetLocksRule.cs:14-34` | (a) | Część DES-4 | 12b |

### 4.11 `JamRule.cs` (182)

Podpięcie: `OnTokenIsAssignedGlobal` (`:25-32`), wołana z akcji zagłuszenia (`Actions\ActionsList\JamAction.cs:100`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| JAM-1 | Zagłuszenie dozwolone: cel wrogi i (zasięg 1 albo zasięg 2 w łuku bullseye) | `RL\JamRule.cs:34-60` | (b) | Komentarz w kodzie: zmiana zasad z listopada 2020. **[SPRAWDZIĆ XWA]** | 12a |
| JAM-2 | Statek dostaje żeton jam, a ma zielony żeton albo swoje namierzenie -> zagłuszający wybiera, który żeton zdjąć; schodzi on i jam | `RL\JamRule.cs:79-87, 97-117, 124-178` | (b) | Zobowiązanie `Pending::Choice`, właściciel = gracz zagłuszającego statku (w 2. edycji decyduje zagłuszający, `:111, :132`). **[SPRAWDZIĆ XWA]**, kto wybiera | 12a |
| JAM-3 | Statek z jam dostaje żeton, który da się zagłuszyć -> to samo zobowiązanie od razu | `RL\JamRule.cs:88-94` | (b) | Jak JAM-2 | 12a |
| JAM-4 | Zagłuszalne: zielone żetony i własne namierzenia (niebieskie); promień ściągający nie | `ED\SecondEdition.cs:259-262`, `RL\JamRule.cs:62-77` | (a) | Tabela klas żetonów | 12a |
| JAM-5 | Brak żetonu do zdjęcia -> jam zostaje do fazy końcowej | `Tokens\JamToken.cs:14`, END-5 | (a) | | 10c.2 (klasa), 12a |

### 4.12 `WeaponsDisabledRule.cs` (34)

Podpięcie: `OnTryPerformAttackGlobal` (`:15-22`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DIS-1 | Statek z żetonem rozbrojenia -> nie może atakować (karta może znieść) | `RL\WeaponsDisabledRule.cs:24-31`, `GS\GenericShipCombat.cs:861-868` | (b) | `Engage` odrzucony; `Pass` dozwolony | 12a |
| DIS-2 | Żeton rozbrojenia znika w fazie końcowej | `Tokens\WeaponsDisabledToken.cs:15` | (a) | END-5 | 10c.2 |

### 4.13 `IonizationRule.cs` (90)

Podpięcie: `OnNoManeuverWasRevealedGlobal` (`:14-21`); stan jonizacji też w `Tokens\IonToken.cs:23-44`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| ION-1 | Zjonizowany = liczba żetonów jonowych >= próg: mały 1, średni 2, duży 3 | `RL\IonizationRule.cs:83-87`, `ED\SecondEdition.cs:69-81` | (a) | Liczone przez silnik. **[SPRAWDZIĆ XWA]** progi | 12a |
| ION-2 | Zjonizowany w planowaniu nie dostaje tarczy | `SP\PlanningSubPhase.cs:140-147, 164` | (b) | PH-4 | 12a |
| ION-3 | Aktywacja bez tarczy -> manewr jonowy: prosty 1, niebieski (po modyfikatorach trudności), bez odsłonięcia | `RL\IonizationRule.cs:23-51`, `ED\SecondEdition.cs:37`, `GS\GenericShipMovement.cs:159-161` | (b)+(a) | Gracz klika `ExecuteManeuver`; silnik dla zjonizowanego przepuszcza tylko manewr jonowy. Niebieski, więc STR-3 zdejmuje stres | 12a |
| ION-4 | Po manewrze jonowym (statek na macie) -> zdejmij wszystkie żetony jonowe | `RL\IonizationRule.cs:53-81` | (a) | | 12a |
| ION-5 | Zjonizowany w kroku akcji tej aktywacji może wykonać tylko skupienie | `ED\SecondEdition.cs:199-228` | (b) | Karta może pozwolić na więcej (c) | 12a |

### 4.14 `BullseyeArcRule.cs` (37)

Podpięcie: brak w zasadach; używa jej tylko karta (`Content\SecondEdition\Extended\Ships\Scum\M12LKimogilaFighter.cs:102-119`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| BULL-1 | Obrońca w łuku bullseye atakującego z tą zdolnością -> nie może wydać skupienia ani uniku | `RL\BullseyeArcRule.cs:16-32` | (c) | Zdolność statku, nie zasada ogólna; wchodzi z opisem karty | później |

### 4.15 `DistanceBonusRule.cs` (56)

Podpięcie: `AfterGotNumberOf{Attack,Defence}Dice` (`ShipFactory.cs:34-35, 77`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| RNG-1 | Broń główna, działo albo wieżyczka (bez "no range bonus"), zasięg 1 -> +1 kość ataku | `RL\DistanceBonusRule.cs:15-33`, `ED\SecondEdition.cs:153-163`, `ED\RuleSet\RuleSet25.cs:9-12` | (a) | **[SPRAWDZIĆ XWA]** | 11 |
| RNG-2 | Te same rodzaje broni, zasięg 3 -> +1 kość obrony | `RL\DistanceBonusRule.cs:35-53` | (a) | **[SPRAWDZIĆ XWA]** | 11 |
| RNG-3 | Karty dają albo odbierają premię | `RL\DistanceBonusRule.cs:9-12, 30-31, 50-51` | (c) | | później |

### 4.16 `TargetIsLegalForShotRule.cs` (23)

Podpięcie: wołana z `Combat\Combat.cs:204` i `Players\GenericPlayer.cs:139`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| LEG-1 | Atak legalny = statek może atakować (rozbrojenie, peleryna, lądowanie na przeszkodzie, karty) i broń ma strzał i filtr dodatkowego ataku przepuszcza | `RL\TargetIsLegalForShotRule.cs:7-21` | (b) | `Engage` odrzucony z powodem; listy celów nie pokazujemy (plan, wiersz "Legalność celu") | 11 |
| LEG-2 | Broń główna: cel w łuku i w zasięgu min-3; min = 0 w zestawie 2.5 | `GS\ShipWeapon.cs:34-65`, `ED\RuleSet\RuleSet25.cs:7` | (b) | **[SPRAWDZIĆ XWA]** zasięg minimalny | 11 |
| LEG-3 | Broń specjalna: karta odkryta, ma ładunki (jeśli ich używa), łuk i zasięg, wymagany żeton (namierzenie na cel albo inny) | `Content\Core\Upgrade\SpecialWeapon\GenericSpecialWeapon.cs:64-120` | (b) | | 11 |
| LEG-4 | Cel musi być wrogi | `SP\CombatSubPhase.cs:242-263` | (b) | Już w 10c.1 (`Engage`) | 10c.1 (jest) |
| LEG-5 | Atak na statek, z którym się styka: w 2.5 dozwolony | `ED\SecondEdition.cs:36`, `RL\CollisionRules.cs:133-146` | (b) | Bez blokady | 11 |
| LEG-6 | Kilka broni z możliwym strzałem -> okno wyboru broni; jedna -> wybrana sama | `Combat\Combat.cs:149-189` | (b) | Broń wskazuje gracz w akcji ataku (pole akcji); silnik niczego nie wybiera, gdy broni jest kilka | 11 |

### 4.17 `ObstaclesObstructionRule.cs` (49), klasa `AsteroidObstructionRule`

Podpięcie: `AfterGotNumberOfDefenceDiceGlobal` (`:17-24`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| OBS-1 | Strzał przesłonięty jedną lub wieloma przeszkodami daje +1 kość obrony | `RL\ObstaclesObstructionRule.cs:33-45` | (a) | Decyduje najkrótsza linia w łuku. Przy remisie atakujący może wybrać linię wolną lub przesłoniętą. Premia jest jedna. | 11, 13 |
| OBS-2 | Przesłonięcie przez statki -> tylko hak dla kart | `RL\ObstaclesObstructionRule.cs:28-31` | (c) | Statki i urządzenia same z siebie nie dają dodatkowej kości obrony. Znaczniki celów misji nie przesłaniają ataku. | później |
| OBS-3 | W FlyCasual przesłonięcie gazem pozwala obrońcy zmienić pustą ściankę na unik | `Obstacles\GasCloud.cs:82-148` | – | RR OBSTRUCTED przyznaje wyłącznie zwykłą premię OBS-1. Pominięto także MOD-6. | nie |

### 4.18 `DiceModificationRule.cs` (27)

Podpięcie: `OnTry*DiceModification*` (`ShipFactory.cs:63-66`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DMR-1 | Atak bronią główną w zasięgu 0 -> atakujący nie modyfikuje kości (własnych, przeciwnika ani wyniku porównania), poza efektami "nie-modyfikacjami" | `RL\DiceModificationRule.cs:8-24`, `ED\RuleSet\RuleSet25.cs:14-17` | (b) | Odrzucenie modyfikacji. **[SPRAWDZIĆ XWA]** | 12b |

### 4.19 `DestructionRule.cs` (19) i niszczenie w `GS\GenericShipCombat.cs`

Podpięcie: `OnShipIsRemoved_System` (`ShipFactory.cs:46, 79`). Nasza akcja: `Apply damage` (etap 12b) i każdy skutek zadający obrażenia (rzut przeszkody, mina).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DES-1 | Kadłub = 0 i brak zapobiegnięcia -> statek zniszczony | `GS\GenericShipCombat.cs:662-692` | (a) | Zapobieganie z kart (c) | 12b |
| DES-2 | Zniszczenie w fazie walki -> zdjęcie odłożone do zmiany inicjatywy (ogień jednoczesny) | `GS\GenericShipCombat.cs:702-718, 732-743` | (a) | Zgodne z U7 i `rules-notes.md` p. 2; zniszczony statek tej samej inicjatywy nadal atakuje | 12b |
| DES-3 | Zniszczenie poza walką -> zdjęcie od razu | `GS\GenericShipCombat.cs:711` | (a) | | 12b |
| DES-4 | Zdjęcie: usuń namierzenia, wyczyść najechania, wyłącz zdolności, usuń z listy | `RL\DestructionRule.cs:12-18`, `GS\GenericShipCombat.cs:745-758` | (a) | | 12b |
| DES-5 | Zniszczenie wymuszone (wylot za matę) -> zdjęcie od razu, także w walce | `GS\GenericShipCombat.cs:720-730` | (a) | | 13 |

### 4.20 `WinConditionsRule.cs` (65)

Podpięcie: `OnRoundEnd` (`:16-19`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| WIN-1 | Koniec fazy End według XWA 50P | `RL\WinConditionsRule.cs:21-51` | (a) | Zastąpiono w `rules/mission.rs` zgodnie z `rules-notes.md` p. 14. Rozliczenie po `NextPhase` obejmuje eliminację, próg punktów i limit rund. | 15 |

### 4.21 `CollisionRules.cs` (194)

Podpięcie: `OnMovementFinishGlobal`, `OnTryPerformAttackGlobal` (`:20-28`); zapis najechań w `Movement\MovementTypes\GenericMovement.cs:121-125`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| COL-1 | Najechanie na własny statek pomija krok akcji i wymaga rzutu jedną kością ataku | `RL\CollisionRules.cs:30-46, 64-78` | (a)+(b) | `Pending::Roll` z powodem `FriendlyOverlap`. Jeden rzut niezależnie od liczby własnych statków. | 13 |
| COL-2 | Trafienie albo krytyk daje 1 zwykłe obrażenie | `RL\CollisionRules.cs:154-192` | (a) | `RollReveal` rozlicza wynik rzutu za najechanie zgodnie z RR OVERLAP. | 13 |
| COL-3 | Najechanie wyłącznie na wrogie statki pomija zwykły krok akcji | `RL\CollisionRules.cs:47-61, 80-102` | (a)+(c) | Statek bez stresu może wykonać jedną czerwoną akcję skupienia lub kalkulacji z paska. Gracz sam ją wskazuje. Dotyczy również SLAM do publikacji nowego XWA RRG. | 13 |
| COL-4 | Najechanie na własny i wrogi statek jednocześnie | `RL\CollisionRules.cs:32, 47` | (a)+(b) | Liczą się statki pod pełną pozycją końcową. Jeśli choć jeden jest własny, działa tylko COL-1. | 13 |
| COL-5 | Rejestr najechań | `RL\CollisionRules.cs:104-131`, `GenericMovement.cs:121`, `Actions\ActionsList\BoostAction.cs:445`, `SP\Temporary\BarrelRollSubPhases.cs:661` | (a) | `Moved.bumped` zawiera identyfikatory statków. Momenty `Overlapped` i `Bumped` opisują obie strony każdej pary. | 13 |
| COL-6 | Manewr prędkości 0 nie jest "nieudany" mimo styku | `GS\GenericShipMovement.cs:231-234` | (a) | | 13 |
| COL-7 | Atak na stykający się statek: w 2.5 dozwolony | `RL\CollisionRules.cs:133-146` | (b) | LEG-5 | 11 |

### 4.22 `OffTheBoardRule.cs` (54)

Podpięcie: `OnPositionFinish` (`ShipFactory.cs:40, 78`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| OFF-1 | Po manewrze część podstawki poza matą powoduje ucieczkę | `RL\OffTheBoardRule.cs:19-51` | (a) | Zdjęcie od razu (DES-5). Dopalacz, beczka, odsłonięcie z maskowania i SLAM poza matę kończą się niepowodzeniem. | 13 |
| OFF-2 | Karta zapobiega -> statek zostaje, pomija krok akcji | `RL\OffTheBoardRule.cs:25-41` | (c) | | później |
| OFF-3 | Poza matą -> bez skutków trudności i jonów | `RL\StressRule.cs:15`, `RL\PurpleManeuversRule.cs:11`, `RL\IonizationRule.cs:55` | (a) | Po ucieczce odpadają również skutki przeszkód. | 13 |

### 4.23 `ObstaclesHitRule.cs` (46) i `Obstacles\*.cs`

FlyCasual uruchamia `OnPositionFinishGlobal` (`:16-23`). W ICE-Wing `rules/obstacle_effects.rs` umieszcza w kolejce po jednym obowiązkowym przebiegu za każdą przeszkodę, poczynając od najbliższej pozycji startowej. Po nich rozlicza się obowiązkowe karty po manewrze.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| OBH-1 | Asteroida zadaje 1 zwykłe obrażenie przed rzutem | `Obstacles\Asteroid.cs:19-77` | (a)+(b) | Trafienie i krytyk zadają po 1 dodatkowym zwykłym obrażeniu. Jeżeli pierwsze obrażenie niszczy statek, pomijamy rzut. | 13 |
| OBH-2 | Szczątki dają 1 stres przed rzutem | `Obstacles\Debris.cs:17-73` | (a)+(b) | Zgodnie z RR trafienie zadaje obrażenie zwykłe, a krytyk zadaje **krytyczne**. | 13 |
| OBH-3 | Chmura gazu zrywa namierzenia i daje 1 strain przed rzutem | `Obstacles\GasCloud.cs:18-75` | (a)+(b) | `LockOp::BreakAll` zrywa własne namierzenia, w tym przeszkód, i wszystkie namierzenia na ten statek. Trafienie daje 1 jon, krytyk daje 3 jony. | 13 |
| OBH-4 | Karta pozwala ignorować przeszkody przy ruchu | `RL\ObstaclesHitRule.cs:31`, `Asteroid.cs:21` | (a)+(b) | `IgnoreObstaclesMoving` dla Notched Stabilizers i Dasha Rendara. Q7 Astromech jedynie zezwala na ruch, po którym rozliczamy skutki. | 13 |

### 4.24 `ObstacleLandedRule.cs` (38), klasa `AsteroidLandedRule`

Podpięcie: `OnPositionFinishGlobal` (`:16-23`); skutek w `Obstacles\GenericObstacle.cs:35-47, 98-106`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| OBL-1 | Statek w R0 asteroidy, szczątków lub gazu nie może atakować | `GenericObstacle.cs:37-40, 98-106` | (b) | Odmowa `OnObstacle` przy deklaracji ataku. Zakaz dotyczy atakującego, w tym statku ignorującego przeszkody tylko podczas ruchu. | 13 |
| OBL-2 | Lądowanie na przeszkodzie pomija krok akcji | `GenericObstacle.cs:42-46` | (a) | `activation::moved` zamyka zwykły krok akcji. Przelot z wolnym lądowaniem zachowuje go. | 13 |

### 4.25 `MineHitRule.cs` (48)

Podpięcie: `OnPositionFinishGlobal` (`:17-24`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| MIN-1 | Ruch przez minę albo na minie -> detonacja tej miny dla statku | `RL\MineHitRule.cs:26-46` | (a) | Program urządzenia w `Squad.extras`. Rzuca właściciel statku dotkniętego detonacją. | 14 |
| DEV-1 | Bomby i miny: zrzut proponowany na początku aktywacji / w Systems | `Combat\Bombs.cs:253-293` | (b) | **USER U1**: nie pytamy; gracz klika zrzut, silnik sprawdza legalność (raz na rundę: `IsBombAlreadyDropped`) | 14 |
| DEV-2 | Bomba czasowa -> detonacja na końcu fazy aktywacji | `Content\Core\Upgrade\Bomb\GenericTimedBomb.cs:26-55` | (a) | Skutek `NextPhase` z `Activation` | 14 |

### 4.26 `FuseRule.cs` (22)

Podpięcie: `Combat\Bombs.cs:222-231`.

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| FUSE-1 | Urządzenie z zapalnikiem miałoby wybuchnąć -> zdejmuje 1 zapalnik zamiast wybuchu | `RL\FuseRule.cs:12-20` | (a) | | 14 |

### 4.27 `RemotesRule.cs` (17)

Podpięcie: `BeforeTokenIsAssigned` zdalnego (`ShipFactory.cs:81`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| REM-1 | Zdalny dostaje tylko namierzenia (inne żetony odrzucone) | `RL\RemotesRule.cs:8-15` | (b) | `AddToken` na zdalnym odrzucony | 14 |

### 4.28 `TractorBeamRule.cs` (378)

Podpięcie: `OnTokenIsAssignedGlobal`, `OnTokenIsRemovedGlobal` (`:16-24`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| TRB-1 | Żeton promienia dokładnie osiąga próg (mały 1, średni 2, duży 3) -> zwrotność -1 (kolejne żetony już nie) | `RL\TractorBeamRule.cs:26-31, 44-56` | (a) | | 14 |
| TRB-2 | Osiągnięcie progu -> gracz, który nałożył żeton, przesuwa statek: boost prosty 1 albo beczka szablonem prostym 1 (bokiem dla nie-małych) w lewo/prawo; może pominąć; nie wolno wejść na przeszkodę (2.5) | `RL\TractorBeamRule.cs:32-35, 58-77, 111-271`, `ED\RuleSet\RuleSet25.cs:6` | (b) | Ruch cudzym statkiem klika gracz nakładający; silnik pilnuje, kto i jakim szablonem. Bez okna wyboru (plan) | 14 |
| TRB-3 | Nakładający nie jest właścicielem -> właściciel może obrócić statek o 90 stopni i dostaje stres | `RL\TractorBeamRule.cs:273-306, 328-348` | (c) | Opcjonalne; **[SPRAWDZIĆ XWA]**, nie znamy takiej zasady w RR | 14 |
| TRB-4 | Po ruchu z promienia -> skutki przeszkód jak po ruchu | `RL\TractorBeamRule.cs:350-355` | (a) | OBH-*, OBL-* | 14 |
| TRB-5 | Zdjęcie żetonu schodzące poniżej progu -> zwrotność +1 | `RL\TractorBeamRule.cs:79-99` | (a) | | 14 |
| TRB-6 | Żeton promienia jest tymczasowy (znika w fazie końcowej) | `Tokens\TractorBeamToken.cs:17-19` | (a) | **Konflikt**: `rules-notes.md` p. 1 i `PLAN.md` 10c.2 p. 3 mówią, że promień zostaje. Pierwszeństwo ma `rules-notes.md`, ale to zdanie wygląda na pomyłkę; P3 | 10c.2 |

### 4.29 `DockingRule.cs` (451)

Podpięcie: `OnGameStart` (`:30-34`), odłączanie w Systems (`:95-116`), wymuszone przy zniszczeniu nosiciela z zakrytą kartą uszkodzenia (`:243-278`).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DOCK-1 | Dokowanie i rezerwa | `RL\DockingRule.cs:25-330` | (c) | Załogę Boba Fett rozstawia `rules/deployment.rs`. Pozostałe wejścia z rezerwy i dokowanie są otwarte. | 14 |

## 5. Żetony (`Tokens\*.cs`, 22 pliki)

Kolumna "Tymczasowy" = `Temporary` w FlyCasual = znika w fazie końcowej (END-5). Kolor i kształt z konstruktorów. Nasze `Token` z `crates\icewing-core\src\state.rs`.

| Plik | Nasz odpowiednik | Kolor, kształt | Tymczasowy | Uwagi (gałęzie) |
|---|---|---|---|---|
| `FocusToken.cs` | `Focus` | zielony, okrągły | tak | MOD-1 |
| `EvadeToken.cs` | `Evade` | zielony, okrągły | tak | MOD-2 |
| `CalculateToken.cs` | `Calculate` | zielony, okrągły | tak | MOD-3 |
| `ReinforceForeToken.cs`, `ReinforceAftToken.cs`, `GenericReinforceToken.cs` | `ReinforceFore`, `ReinforceAft` | zielony, okrągły | tak | TOK-1 |
| `JamToken.cs` | `Jam` | pomarańczowy, okrągły | tak (2. ed.) | JAM-* |
| `WeaponsDisabledToken.cs` | `Disarm` | pomarańczowy, okrągły | tak | DIS-* |
| `TractorBeamToken.cs` | `Tractor` | pomarańczowy, okrągły | tak | TRB-6, P3 |
| `StressToken.cs` | `Stress` | czerwony, kwadratowy | nie | STR-* |
| `StrainToken.cs` | `Strain` | czerwony, kwadratowy | nie | STN-* |
| `DepleteToken.cs` | `Deplete` | czerwony, kwadratowy | nie | DEP-* |
| `IonToken.cs` | `Ion` | czerwony, kwadratowy | nie | ION-*; stan jonizacji przelicza się przy nałożeniu i zdjęciu (`IonToken.cs:23-44`) |
| `BlueTargetLockToken.cs`, `RedTargetLockToken.cs`, `GenericTargetLockToken.cs` | `Lock { target }` (niebieski u namierzającego; czerwony na celu, także na przeszkodzie) | niebieski / czerwony, kwadratowe | nie | TL-*; namierzenie przeszkody: `RedTargetLockToken.cs:26-36` |
| `CloakToken.cs` | `Cloak` | niebieski, kwadratowy | nie | TOK-2 |
| `ForceToken.cs` | licznik Mocy | - | nie | U nas `Counter`, nie żeton |
| `ChargeToken.cs` | licznik ładunków | - | nie | jw. |
| `EnergyToken.cs` | - | - | nie | Energia statków huge; poza zakresem |
| `CritToken.cs` | - | - | nie | Znaczniki odkrytych kart uszkodzeń (13 rodzajów, w tym 1. edycji); u nas karta uszkodzenia jest w stanie statku |
| `GenericToken.cs` | - | - | domyślnie tak | Domyślnie `Temporary = true` (`:29`); lista typów do ręcznego dodawania `:82-98` |

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| TOK-1 | Wzmocnienie w 2.5: efekt "+unik po rzucie" wyłączony; po porównaniu, gdy atak ma więcej niż 1 trafienie, a atakujący jest w połowie objętej żetonem (pełny przód albo pełny tył, nie oba) -> anuluj 1 trafienie (najpierw zwykłe) | `Tokens\GenericReinforceToken.cs:18-58`, `ED\SecondEdition.cs:230-248` | (a) | Bez decyzji; liczy silnik w kroku porównania. **[SPRAWDZIĆ XWA]** | 12b |
| TOK-2 | Peleryna: +2 zwrotności, statek nie atakuje, w Systems pytanie o odsłonięcie | `Tokens\CloakToken.cs:25-85` | (a)+(b) | (a) zwrotność; (b) `Engage` odrzucony; **USER U1**: odsłonięcie klika gracz, nikt nie pyta | 14 |
| TOK-3 | Tabela klas: które żetony znikają w fazie końcowej | tabela wyżej | (a) | Wejście do `rules\tokens.rs` | 10c.2 |

## 6. Atak (`Combat\Combat.cs`, `Combat\DiceModifications\`)

### 6.1 Przebieg ataku (kolejność kroków)

Każdy krok klika gracz (U6); silnik pilnuje kolejności i liczy to, co oznaczono (a). Zdarzenia w nawiasach to momenty (sekcja 8).

1. **Aktywacja w walce**: wybór statku bieżącej inicjatywy (`SP\CombatSubPhase.cs:172-235`; `OnSelectTargetForAttackStart_System`, `OnCombatActivation`). (b): PH-13, U3.
2. **Deklaracja celu i broni** (`Combat\Combat.cs:115-189`): przy kilku broniach wybór broni. (b): gracz podaje cel i broń w akcji ataku (LEG-6).
3. **Legalność** (`Combat\Combat.cs:193-224`): zdolności mogą zabronić celu, potem LEG-1..LEG-3; nielegalny atak wraca do wyboru. (b): odrzucenie akcji.
4. **Start legalnego ataku** (`Combat\Combat.cs:226-245`): łuk oznaczony jako użyty w tej rundzie, ustalenie atakującego i obrońcy, informacja o strzale, licznik kart uszkodzeń. (a).
5. **Koszt ataku** (`Combat\Combat.cs:249-253`): broń płaci koszt (np. ładunek, namierzenie), potem ewentualny koszt dodatkowego ataku. (b)+(a): koszt broni wymagany i zdejmowany przy deklaracji. **[SPRAWDZIĆ XWA]** moment płacenia.
6. **`OnAttackStart`, `OnShotStart`** (`Combat\Combat.cs:257-292`). Momenty M13.
7. **Liczba kości ataku** (`Phases\SubPhases\Temporary\DiceRollCombatSubPhase.cs:147-155`, `GS\GenericShipCombat.cs:436-452`): wartość broni, + RNG-1, - DEP-1, modyfikatory kart, ograniczenie, nie mniej niż 0. (a).
8. **Rzut ataku** (`DiceRollCombatSubPhase.cs:34-62`; `OnDiceAboutToBeRolled`, `OnImmediatelyAfterRolling`): u nas uczciwy rzut (`RollCommit/Contribute/Reveal`), klika atakujący. (b).
9. **Modyfikacje kości ataku** (`DiceModificationsManager.cs:20-23`), trzy kroki po kolei: (a) atakujący, efekty "po rzucie" (`AfterRolled`); (b) obrońca modyfikuje kości ataku (`Opposite`); (c) atakujący, zwykłe modyfikacje (`Normal`). Krok bez dostępnych modyfikacji FlyCasual pomija sam; krok zwykły (`Normal`) zawsze czeka na "OK" (`Steps\DiceModificationStep.cs:29-32, 67-84`). (b): każdą modyfikację i "koniec kroku" klika właściciel kroku; silnik nie pomija kroku sam (pominięcie zdradzałoby brak opcji), gracz klika koniec. **[SPRAWDZIĆ XWA]** kolejność: RR 2.5 każe obrońcy modyfikować kości ataku przed atakującym; FlyCasual wstawia przed nim krok "po rzucie" atakującego.
10. **Koniec rzutu ataku** (`Steps\FinishDiceRollStep.cs:17-29`) -> **obrona** (`Combat\Combat.cs:296-311`; `OnDefenseStart`).
11. **Liczba kości obrony** (`GS\GenericShipCombat.cs:454-474`): zwrotność, + RNG-2, + OBS-1, - STN-1, modyfikatory kart, ograniczenie, nie mniej niż 0. (a).
12. **Rzut obrony**: klika obrońca. (b). Efekt wzmocnienia "po rzucie" wyłączony w 2.5 (TOK-1).
13. **Modyfikacje kości obrony** (`DiceModificationsManager.cs:26-28`): obrońca "po rzucie", atakujący modyfikuje kości obrony, obrońca zwykłe. (b) jak krok 9.
14. **Modyfikacje przy porównaniu** (`DiceModificationsManager.cs:29-30`): najpierw atakujący, potem obrońca. (b).
15. **Porównanie** (`Steps\CompareAndDealDamageDiceStep.cs:12-25`, `Combat\Combat.cs:313-342`): każdy unik anuluje jedno trafienie, najpierw zwykłe, potem krytyczne (chyba że karta każe odwrotnie, `Board\Dice\DiceRoll.cs:379-420`); zdarzenie "anulowano co najmniej jeden krytyk"; wzmocnienie TOK-1; usunięcie pustych; `OnAfterNeutralizeResults`. (a), wynik pokazany graczom.
16. **Trafienie?** (`Combat\Combat.cs:344-372`): zostały trafienia albo karta mówi "zawsze trafia" -> `OnShotHit` i obrażenia; inaczej strzał chybiony. (a).
17. **Obrażenia** (`Combat\Combat.cs:374-383`, sekcja 7): **USER U6**: dopiero po `Apply damage` klikniętym przez obrońcę. (b) klik + (a) skutek.
18. **Atak podwójny** (`Combat\Combat.cs:397-421`): broń z "twin attack" i obrońca żyje -> drugi strzał od kroku 6. (b) gracz klika drugi strzał.
19. **Wynik ataku** (`Combat\Combat.cs:423-439`): `OnAttackHit` albo `OnAttackMissed`.
20. **Koniec ataku** (`Combat\Combat.cs:441-454`; `OnAttackFinish`): STN-2, DEP-2. (a).
21. **Dezaktywacja i dodatkowe ataki** (`Combat\Combat.cs:456-483, 507-542`; `OnCombatDeactivation`, `OnCombatCheckExtraAttack`): dodatkowy atak z karty. (c) do czasu opisania kart; silnik nie blokuje drugiego `Engage` z karty (blokady tylko przebiegu podstawowego).

Pominięcie rzutów (`Combat.SkipAttackDiceRollsAndHit`, `DiceModificationsManager.cs:126-137`) służy kartom; (c).

### 6.2 Modyfikacje kości z żetonów i zasad

Wspólne zasady: modyfikacja jest dostępna w swoim kroku; w jednym kroku każda tylko raz, chyba że ma "wiele razy" (`CanBeUsedFewTimes`) (`Steps\DiceModificationStep.cs:40-41`); każda kość przerzucana najwyżej raz (`Board\Dice\DiceRoll.cs:541-545`); DMR-1 w zasięgu 0. Klasa każdej: (b) gracz klika, silnik sprawdza krok i opłacenie, potem (a) zmiana ścianek.

| ID | Modyfikacja | Warunek -> skutek | FlyCasual | Krok |
|---|---|---|---|---|
| MOD-1 | Skupienie (żeton) | są ścianki skupienia -> wszystkie skupienia na trafienia/uniki, -1 żeton | `Actions\ActionsList\FocusAction.cs:20-29` | 12b |
| MOD-2 | Unik (żeton), tylko obrona, wiele razy | pusta -> unik, a gdy brak pustych, skupienie -> unik; -1 żeton | `Actions\ActionsList\EvadeAction.cs:15-40`, `ED\SecondEdition.cs:104-118` | 12b |
| MOD-3 | Kalkulacja (żeton), wiele razy | jedno skupienie -> trafienie/unik, -1 żeton | `Actions\ActionsList\CalculateAction.cs:17-23, 63-66` | 12b |
| MOD-4 | Namierzenie, tylko atak | atakujący ma namierzenie na obrońcę i kości ataku nie są puste -> przerzut dowolnej liczby kości ataku, wydaje namierzenie | `Actions\ActionsList\TargetLockAction.cs:40-81`, `Combat\DiceModifications\DiceRerollManager.cs:16-60` | 12b |
| MOD-5 | Moc, wiele razy | Moc > 0 i jest skupienie -> jedno skupienie na trafienie/unik, -1 Moc | `Actions\ActionsList\ForceAction.cs:14-20, 70-74`, `RL\ForceRule.cs:23-26` | 12b |
| MOD-6 | Chmura gazu | Pominięto zgodnie z OBS-3 i RR OBSTRUCTED | `Obstacles\GasCloud.cs:101-148` | nie |

Kod "priorytetów" modyfikacji (`GetDiceModificationPriority`) służy SI i nie jest przenoszony. **[SPRAWDZIĆ XWA]**: MOD-2 (czy unik zmienia też skupienie) i MOD-4.

## 7. Obrażenia i karty uszkodzeń (`GS\Damage\Damage.cs`, `GS\GenericShipCombat.cs`, `Content\SecondEdition\DamageDeck\`)

Nasza akcja: `Apply damage` obrońcy (U6) albo skutek rzutu zobowiązania (przeszkoda, najechanie).

| ID | Warunek -> skutek | FlyCasual | Klasa | Uzasadnienie, nasza wersja | Krok |
|---|---|---|---|---|---|
| DMG-1 | Obrażenia rozdzielane po jednym; najpierw zwykłe, krytyczne dopiero, gdy zwykłych nie ma | `GS\Damage\Damage.cs:159-215`, `GS\GenericShipCombat.cs:513-536` | (a) | | 12b |
| DMG-2 | Są tarcze -> każde obrażenie (zwykłe i krytyczne) zdejmuje 1 tarczę | `GS\GenericShipCombat.cs:538-543, 636-647` | (a) | | 12b |
| DMG-3 | Brak tarcz: zwykłe -> karta zakryta, krytyczne -> karta odkryta (karty mogą zmienić) | `GS\GenericShipCombat.cs:546-556, 630-634` | (a) | Losowanie leniwe z `PLAN.md` (talia uszkodzeń) | 12b |
| DMG-4 | Karta odkryta: skutek tekstu karty | `GS\GenericShipCombat.cs:569-613`, `Content\SecondEdition\DamageDeck\*.cs` | (a) losowanie, (c) treść | Plan: treść ręcznie, poza prostymi (żeton, licznik) | 12b |
| DMG-5 | Po każdej karcie -> sprawdzenie zniszczenia | `GS\GenericShipCombat.cs:615-623`, DES-1 | (a) | Kadłub liczony z sumy wartości kart (`Damage.cs:36-39`, np. Direct Hit = 2) | 12b |
| DMG-6 | Talia 2. edycji: 14 rodzajów, 33 karty (Direct Hit x5, Fuel Leak x4, reszta x2) | `ED\SecondEdition.cs:45-67` | (a) | **[SPRAWDZIĆ XWA]** skład talii | 12b |
| DMG-7 | Odkrycie losowej zakrytej karty | `GS\Damage\Damage.cs:85-117` | (a) | Losowanie uczciwym protokołem (`ExposeDamage*`) | 12b |
| DMG-8 | Zapobieganie obrażeniom przez karty (`OnTryDamagePrevention`) | `GS\Damage\Damage.cs:167` | (c) | | później |

## 8. Momenty (`Moment`) dla kart

Wyprowadzone z `Tools\Triggers.cs:8-118` (`TriggerTypes`, 106 wartości poza `None`). `GS\GenericShipEvents.cs` zawiera tylko typy delegatów; same zdarzenia (226) leżą w częściowych plikach `GS\GenericShip*.cs`. Zdarzenia typu "zapytanie" z `ref` (np. `AfterGotNumberOfAttackDice`, `OnTryPerformAttack`, `OnTryAddAction`, `AfterGetManeuverColor*`, `OnCheckActionComplexity`) nie są momentami: u nas to modyfikatory w funkcjach liczących i w `validate`. Nasz moment to chwila w przebiegu, w której gracz może kliknąć zdolność; program o nim nie przypomina (U1).

| # | `Moment` | Zdarzenia FlyCasual |
|---|---|---|
| M1 | `GameSetup` | `OnGameStart`, `OnSetupStart`, `OnSetupEnd`, `OnShipIsPlaced`, `OnInitiativeSelection` |
| M2 | `RoundStart` (początek rundy i planowania) | `OnRoundStart`, `OnPlanningSubPhaseStart` |
| M3 | `SystemPhase` | `OnSystemsPhaseStart`, `OnSystemsAbilityActivation`, `OnDecloak` |
| M4 | `ActivationStart` (fazy i statku) | `OnActivationPhaseStart`, `OnMovementActivationStart` |
| M5 | `DialRevealed` | `OnManeuverIsReadyToBeRevealed`, `OnManeuverIsRevealed`, `OnManeuverIsSkipped` |
| M6 | `BeforeManeuver` | `OnManeuver`, `BeforeMovementIsExecuted`, `OnMovementStart` |
| M7 | `CheckDifficulty` (po ruchu) | `OnMovementExecuted` |
| M8 | `AfterManeuver` (styk, mata, przeszkody) | `OnMovementFinish`, `OnPositionIsReadyToFinish`, `OnPositionFinish` |
| M9 | `ActionStep` | `OnActionSubPhaseStart`, `OnActionDecisionSubPhaseEnd`, `OnMovementActivationFinish` |
| M10 | `ActionPerformed` | `BeforeActionIsPerformed`, `OnActionIsPerformed`, `OnActionIsPerformed_System`, `OnActionIsReadyToBeFailed`, `OnActionIsReallyFailed`, `OnFreeActionPlanned`, `OnFreeAction`, `OnCoordinateTargetIsSelected`, `OnCoordinateMultiTargetsAreSelected`, `OnJamTargetIsSelected`, `OnTargetLockIsAcquired`, `OnSlam` |
| M11 | `TokenOrCardChanged` | `OnBeforeTokenIsAssigned`, `OnTokenIsAssigned`, `OnTokenIsSpent`, `OnTokenIsRemoved`, `OnForceTokensAreSpent`, `OnDiscard`, `OnAfterDiscard`, `OnFlipFaceUp`, `OnAfterFlipFaceUp` |
| M12 | `EngagementStart` (koniec aktywacji, początek walki) | `OnActivationPhaseEnd`, `OnCombatPhaseStart` |
| M13 | `AttackDeclared` | `OnSelectTargetForAttackStart_System`, `OnCombatActivation`, `OnAttackStart`, `OnShotStart` |
| M14 | `DiceModification` (rzut i modyfikacje, ataku i obrony) | `OnDiceAboutToBeRolled`, `OnImmediatelyAfterRolling`, `OnImmediatelyAfterReRolling`, `OnRerollIsConfirmed`, `OnDieResultIsSpent`, `OnDefenseStart`, `OnAfterModifyDefenseDiceStep` |
| M15 | `NeutralizeResults` | `OnAtLeastOneCritWasCancelledByDefender`, `OnAfterNeutralizeResults` |
| M16 | `DamageDealt` | `OnShotHit`, `OnTryDamagePrevention`, `OnDamageIsDealt`, `OnShieldIsLost`, `OnDamageCardSeverityIsChecked`, `OnDamageCardIsDealt`, `OnFaceupCritCardReadyToBeDealt`, `OnFaceupCritCardReadyToBeDealtUI`, `OnFaceupCritCardIsDealt`, `OnDamageWasSuccessfullyDealt`, `OnDamageInstanceResolved`, `OnSelectDamageCardToExpose`, `OnFaceupDamageCardIsRepaired`, `OnMajorExplosionCrit` |
| M17 | `AttackEnd` | `OnAttackHit`, `OnAttackMissed`, `OnAttackFinish`, `OnCombatCheckExtraAttack`, `OnCombatDeactivation` |
| M18 | `ShipDestroyed` | `OnShipIsDestroyed`, `OnShipIsReadyToBeRemoved`, `OnShipIsRemoved`, `OnEngagementInitiativeChanged` |
| M19 | `Device` | `OnBombWillBeDropped`, `OnBombWasDropped`, `OnBombWasLaunched`, `OnCheckDropOfSecondDevice`, `OnBombIsDetonated`, `OnBombIsRemoved`, `OnCheckPermissionToDetonate`, `OnCheckSufferBombDetonation`, `OnAfterSufferBombEffect` |
| M20 | `EndPhase` (koniec walki i faza końcowa) | `OnCombatPhaseEnd`, `OnEndPhaseStart`, `OnRoundEnd` |

Bez momentu (mechanika FlyCasual, nie chwila w grze): `OnAbilityDirect`, `OnAbilityTargetIsSelected`. Kolejność triggerów "najpierw gracz z inicjatywą" (`Tools\Triggers.cs:238-245, 382-388`) dotyczy tylko kolejki FlyCasual; u nas automaty mają kolejność stałą (rosnąco po identyfikatorze statku, plan), a zdolności opcjonalne klika gracz.

## 9. Pominięte

- HotAC/SI: `RL\StressRule.cs:26-29, 37-45, 48-58, 74-110` (akcja "Remove Stress", stres zamieniany na pominięcie akcji); `RL\ActionsRule.cs:32-33` (SI wykonuje czerwone akcje jako białe); `RL\TractorBeamRule.cs:308-326` (wybór obrotu przez SI); wszystkie `GetActionPriority` i `GetDiceModificationPriority`; `Ai\`, `Players\*AiPlayer.cs`.
- Pierwsza edycja: `RL\JamRule.cs:111, 132` (gałąź "właściciel decyduje"), `Tokens\JamToken.cs:13-14` (jam nie znika), `RL\TractorBeamRule.cs:55, 98`, `Obstacles\Debris.cs:51` (trafienie bez skutku), `Obstacles\GasCloud.cs:24-27`, `Obstacles\GenericObstacle.cs:37` (tylko asteroida blokuje atak), `RL\DockingRule.cs:61-77, 100, 118-121`, efekt "+unik" wzmocnienia (`ED\SecondEdition.cs:230-233` zwraca `false`), znaczniki krytyków 1. edycji w `Tokens\CritToken.cs`.
- Tryby testowe i debug: `DebugManager.*` w `Combat.cs`, `HumanPlayer.cs:199-203`, `WinConditionsRule.cs:29-47`.
- Nie przenosimy architektury: `Triggers`, podfaz-ekranów, `Selection.*`, `Combat.*` jako singletonów, `GameCommands`, `System.Random` / `UnityEngine.Random` (`PlanningPhase.cs:45`, `InitiativeRule.cs:53`, `Damage.cs:91`).

## 10. Tabela odstępstw

| Gałąź | Rodzaj | FlyCasual | Nasza wersja | Test |
|---|---|---|---|---|
| PH-6 | XWA | Pierwszy gracz losowany 50/50 co rundę | Uczciwy rzut po tarczach, co rundę, wymagany przed wyjściem z planowania (`rules-notes.md` p. 2; korekta użytkownika U2). Sposób rzutu: P1 | `xwa_first_player_rolled_each_round` |
| PH-9, PH-13 | USER (U3) | Przy remisie inicjatywy najpierw wszystkie statki pierwszego gracza | Wszystkie statki bieżącej inicjatywy obu graczy naraz, w dowolnej kolejności (odstępstwo też od RR) | `user_queue_has_no_player_order` |
| PH-7 | USER (U1) | Faza Systems prowadzi kolejno statki ze zdolnością | Brak kolejki Systems; zdolności klika gracz | `user_system_phase_has_no_queue` |
| PH-15 | USER (U1) | Okno "Are you sure?" przy pominięciu ataku, gdy są cele | `Pass` bez potwierdzenia | - (brak okna w rdzeniu) |
| PH-17, END-5 | XWA | Kolejność: zwycięstwo -> odnawianie -> sprzątanie | Sprzątanie -> odnawianie; zwycięstwo po fazie końcowej | `xwa_end_phase_cleanup_before_recover` |
| PH-20, INI-1, INI-2 | XWA | Tańsza eskadra wybiera kolejność | Rzut ustala pierwszego gracza przy rozstawianiu celów, przeszkód i statków | `xwa_deploy_initiative_tie_zone_overlap_and_undo_after_other_player` |
| STR-1, PUR-2, OFF-1 | XWA | Po wylocie bez stresu i kosztu Mocy | Wylot po manewrze usuwa statek. SLAM poza matę jest nieudaną akcją. | `xwa_slam_beyond_edge_fails_but_maneuver_flees_and_undo_restores_locks` |
| STR-6 | XWA (uzupełnienie) | Podmiana bez okna na zdolności zmieniające manewr | Gracz może przed wykonaniem kliknąć `ExecuteManeuverAs` (zdolność); podmiana dopiero, gdy manewr nadal czerwony | `xwa_red_while_stressed_becomes_white_2_straight` |
| FRC-1 | XWA | Odnawianie Mocy z karty pilota | Maksimum `recovers` z kart dających Moc | `xwa_force_recover_does_not_stack` |
| ACT-5, DEV-1, TOK-2, JAM-2 | USER (U1) | Okna "wykonaj akcję łączoną", "zrzucić bombę?", "odsłonić?", wybór żetonu przy jam | Nic nie proponujemy; akcję łączoną, zrzut i odsłonięcie klika gracz; wybór żetonu przy jam to zobowiązanie `Pending::Choice` (obowiązkowe, bez "pomiń") | `user_no_linked_action_prompt` i podobne |
| ACT-8 | XWA | Nieudana akcja fioletowa bez kosztu (nie znaleziono) | Koszt Mocy płacony przy próbie | `xwa_failed_purple_action_costs_force` |
| COL-3 | XWA | Czerwone skupienie albo kalkulacja | Zgodne z RR OVERLAP, nadal także po SLAM | `xwa_enemy_overlap_after_slam_allows_one_red_bar_action_until_new_rrg` |
| OBH-2 | XWA | Brak rozróżnienia rodzaju obrażenia za szczątki | Krytyk daje obrażenie krytyczne | `xwa_debris_applies_stress_after_blue_then_preserves_critical_damage` |
| OBH-3 | XWA | Gaz usuwa własne namierzenia | Zrywa także namierzenia innych na statek | `xwa_gas_breaks_both_directions_restores_on_undo_and_gives_ions` |
| OBS-3, MOD-6 | XWA | Gaz zmienia pustą ściankę na unik | Obowiązuje zwykła premia za przesłonięcie | `xwa_obstruction_adds_only_one_die_and_the_board_survives_round_transition` |
| DES-2 | USER (U7) = FlyCasual (od 12b.2) | Zdjęcie po zmianie inicjatywy | Od 12b.2 ogień jednoczesny wg R10: w walce zniszczony statek schodzi, gdy żaden statek najniższej inicjatywy spośród tych z `engaged` nie czeka i nie trwa atak (do 12b.2 schodził od razu, PLAN.md 10c.2 p. 6) | `fc_destruction_simultaneous_fire`, `fc_destruction_pass_closes_initiative_step` |
| 6.1 krok 17 | USER (U6) | Obrażenia od razu po porównaniu | Po `Apply damage` obrońcy | `user_damage_after_apply_click` |
| 6.1 kroki 9, 13 | USER (U1, 12b-1) | Krok modyfikacji bez opcji pomijany sam | Gracz zawsze klika koniec kroku (pominięcie zdradzałoby brak opcji); okna wg RR, patrz 16.3 | `user_modify_windows_rr_order_without_auto_skip` |
| TRB-6 | zgodne (P3 rozstrzygnięte, `rules-notes.md` p. 15) | Promień znika w fazie końcowej | Znika (pomarańczowy, okrągły) | `xwa_end_phase_cleanup_before_recover` |
| SetPose | USER (U4) | (w FlyCasual nie ma ręcznego przesuwania) | `SetPose` tylko w `Setup` | `user_no_drag_outside_setup` |

## 11. Pytania z analizy portu i późniejsze rozstrzygnięcia

- **P1. Sposób rzutu o pierwszego gracza.** RR: każdy gracz 3 kości ataku, porównanie kolejnych rodzajów wyników, remis = powtórka. Rozkład jest symetryczny, więc wynik 50/50 z `RollSpec::FirstPlayer` (10c.1) daje ten sam rozkład. Czy wystarcza jeden uczciwy rzut "kto pierwszy", czy rzut ma wyglądać jak w zasadach (dwa rzuty po 3 kości z porównaniem)? Domyślnie: obecny `RollSpec::FirstPlayer`. Do tego: punkt 1 kroku 10c.1b i pytanie 25 w `PLAN.md` trzeba przepisać po korekcie U2 (rzut co rundę, wartość czyszczona na nową rundę, `validate` nie odrzuca `RollSpec::FirstPlayer`).
- **P2. Kolejka U3 po przywróceniu pierwszego gracza.** Skoro pierwszy gracz znów jest z rzutu, czy kolejka nadal ma pomijać porządek graczy w inicjatywie (U3), czy wracamy do RR (pierwszy gracz przed drugim przy remisie)? Domyślnie: zostaje U3, bo korekta jej nie odwołała; pierwszy gracz decyduje wtedy tylko o kolejności rozstrzygania jednoczesnych zdolności.
- **P3. Promień ściągający w fazie końcowej.** FlyCasual: żeton pomarańczowy, okrągły, znika (`Tokens\TractorBeamToken.cs:17-19`). `rules-notes.md` p. 1 i `PLAN.md` 10c.2 p. 3: zostaje. Trzeba sprawdzić w RR v1.4.6 (hasło TRACTOR) przed 10c.2.
- **P4. Akcja po najechaniu na wroga.** Rozstrzygnięte w punkcie 7 [rules-notes.md](rules-notes.md) i w COL-3.
- **P5. Akcje z kart.** Po lądowaniu na przeszkodzie silnik pomija zwykły krok akcji. Może przyjąć akcję przyznaną przez `GrantAction` na warunkach karty. Najechanie na inny statek ma własne ograniczenia (COL-1..COL-4).
- **P6. Obrażenia poza walką.** Przy przeszkodach i najechaniu na statek właściciel wykonuje wymagane rzuty. Wynik rozlicza się od razu po ujawnieniu, bez przycisku `Apply damage` z walki. Przy minach obowiązuje ta sama zasada rozliczania rzutu właściciela statku.
- **P7. Miejsca [SPRAWDZIĆ XWA].** Wyniki weryfikacji z RR i komunikatami XWA są w punkcie 15 [rules-notes.md](rules-notes.md). Rozstawienie i przeszkody opisuje dodatkowo punkt 11, a punktację i misje punkt 14.
- **P8. CHG-4.** Możliwe podwójne odnawianie broni specjalnej w FlyCasual (`RL\ChargeRule.cs:21-33` i `UpgradeCardInfo.cs:102`). U nas jedno źródło `recovers`; sprawdzić na danych przy 10c.2, czy żadna broń nie dostaje +2.

## 12. Pierwotny podział przypadków na kroki

Poniższe liczby odtwarzają plan portu przed weryfikacją. W etapie 13 doszły PH-20 i OBH-4, a wypadły OBS-3 i MOD-6. Aktualne wykonanie podaje sekcja 20.

| Krok | Gałęzie |
|---|---|
| 10c.1 (już zrobione, kontrola w 10c.1b) | PH-1, PH-5, PH-10, PH-11, PH-15, PH-18, END-2 (część), END-3, LEG-4 = 9 |
| 10c.1b | PH-2, PH-3, PH-6, PH-8, PH-9, PH-12, PH-13, PH-16 (zaczepienia, kolejka, rzut o pierwszego gracza) = 8 |
| 10c.2 | STR-1..STR-4, STR-6, STR-7, PUR-1, PUR-2, STN-3, DEP-3, END-5, CHG-1..CHG-4, FRC-1, PH-17, JAM-5 (klasa), DIS-2, TRB-6, TOK-3 = 21 |
| 11 | STN-1, DEP-1, RNG-1, RNG-2, LEG-1..LEG-3, LEG-5, LEG-6, OBS-1, COL-7 = 11 |
| 12a | STR-5, ACT-1..ACT-8, END-4, TL-1..TL-3, JAM-1..JAM-4, DIS-1, ION-1..ION-5, PH-4 = 24 |
| 12b | STN-2, DEP-2, END-1, FRC-3, DMR-1, DES-1..DES-4, TL-4, PH-14, TOK-1, MOD-1..MOD-5, DMG-1..DMG-7 = 24, do tego 21 kroków przebiegu z 6.1 (test kolejności kroków) |
| 13 | COL-1..COL-6, OFF-1, OFF-3, DES-5, OBH-1..OBH-3, OBL-1, OBL-2, OBS-3, MOD-6 = 16 |
| 14 | MIN-1, DEV-1, DEV-2, FUSE-1, REM-1, TRB-1..TRB-5, TOK-2 = 11 |
| 15 | WIN-1, PH-19 = 2 |
| później / nie | PH-7, PH-20, INI-1..INI-3, STR-8, END-6, CHG-5, FRC-2, ACT-9, BULL-1, RNG-3, OBS-2, OFF-2, OBH-4, DMG-8, DOCK-1 = 17 |

Razem: 143 gałęzie z ID (126 do portu w krokach 10c.1-15, 17 "później / nie") oraz 21 kroków przebiegu ataku. Rozkład klas: (a) 68, (b) 34, (c) 15, mieszane 18 (w tym 6 modyfikacji kości (b)+(a)), bez klasy 8 (same momenty albo gałęzie nieportowane).

## 13. Wykonanie 10c.1b (2026-11-29)

Kod: `crates\icewing-core\src\rules.rs` (fasada) i `rules\{phases, initiative, destruction, pending, maneuver, end_phase, tokens}.rs`. Testy w `rules_tests.rs`:

| Gałąź | Test |
|---|---|
| PH-1, PH-2, PH-5, PH-18 | `fc_phase_order_and_round_counter` |
| PH-3, PH-8, PH-11, PH-12, PH-16 (zaczepienia `on_phase_start`/`on_phase_end`, bez skutków) | `fc_phase_moments_have_no_side_effects_yet` |
| PH-6 (XWA, rzut co rundę) | `xwa_first_player_rolled_each_round`, `xwa_setup_roll_does_not_decide_round_one` (rzut z rozstawienia nie przechodzi na rundę 1) |
| PH-7 (USER U1) | `user_system_phase_has_no_queue` |
| PH-9, PH-13 (USER U3) | `user_queue_has_no_player_order`, `user_queue_has_no_player_order_in_engagement` |
| PH-10 | `fc_phase_activation_marks_ship_activated` |
| PH-15 (USER U1) | `fc_phase_pass_needs_no_confirmation` |
| END-2, END-3 | `fc_end_phase_resets_round_markers_and_dials` |
| LEG-4 | `fc_engage_target_must_be_enemy` |
| DES-2, PH-14 (moment zdjęcia; od 10c.2 do etapu 12b: od razu, decyzja użytkownika) | `user_destroyed_ship_removed_immediately_until_12b`, `rules_destroyed_ship_is_removed_with_dial_and_locks` |
| SetPose (USER U4) | `user_no_drag_outside_setup` |
| Zobowiązania | `pending_blocks_next_phase`, `pending_blocks_next_initiative_only`, `pending_undo_op_restores_list`, `rules_replay_with_pending_snapshot_and_save` |

Zobowiązanie (`GameState::pending`) blokuje `NextPhase` w każdej fazie i krok kolejki (odsłonięcie, aktywacja, atak, pas) statku o innej inicjatywie niż statek zobowiązania; statki tej samej inicjatywy działają dalej (U3).

## 14. Wykonanie 10c.2 (2026-12-02)

Kod: `crates\icewing-core\src\rules\{maneuver, end_phase, tokens}.rs`, `reducer.rs` (`ExecuteManeuverAs`, `UseAbility`), budowa kart w `crates\icewing-data\src\squad.rs` (`charge_recover`, `force_recover` = maksimum z kart dających Moc). Testy w `rules_tests.rs` (i `icewing-data`):

| Gałąź | Test |
|---|---|
| STR-2, STR-4 | `fc_red_maneuver_gives_stress_and_undo_restores` |
| STR-3, STN-3, DEP-3 | `fc_blue_maneuver_removes_one_stress_strain_and_deplete` |
| STR-6 (XWA) | `xwa_red_while_stressed_becomes_white_2_straight` |
| STR-7, PUR-1 (XWA: bez `NoForce`) | `xwa_purple_without_force_is_white_2_straight` |
| STR-1, PUR-2 (od etapu 13 z OFF-1) | `xwa_slam_beyond_edge_fails_but_maneuver_flees_and_undo_restores_locks` |
| ruch częściowy (`rules-notes.md` p. 7) | `xwa_partial_maneuver_still_checks_difficulty` |
| `ExecuteManeuverAs` (kolor z akcji, te same blokady) | `fc_maneuver_as_uses_given_color_and_same_blocks` |
| CHG-1, CHG-3, CHG-4, FRC-1 | `fc_end_phase_recovers_charges_and_force` |
| CHG-3 (karta dwustronna: wartości aktywnej strony, `charges_b`/`charge_recover_b`; 10c.4) | `xwa_flipped_card_uses_side_b_charges_and_recover` |
| CHG-2 | `fc_negative_recover_loses_charges_not_below_zero` |
| FRC-1 (XWA: maksimum, nie suma) | `xwa_force_recover_does_not_stack` (`icewing-data`) |
| PH-17, END-5, JAM-5, DIS-2, TRB-6 | `xwa_end_phase_cleanup_before_recover` |
| TOK-3 | `fc_token_classes` |
| `UseAbility` | `ability_pays_costs_first_and_undoes_in_one_step` |
| replay, zapis 8 | `rules_replay_round_with_automata_and_save_format_8`, `rules_full_tables_end_phase_fits_undo_limit` |
| zdjęcie zobowiązań zniszczonego statku | `destroyed_ship_takes_its_pending_with_it` |

## 15. Wykonanie 12a (2026-12-02)

Kod: `crates\icewing-core\src\rules\{actions, tokens}.rs` (nowy `actions.rs`, skutki żetonów i jonizacja w `tokens.rs`), akcje `PerformAction { ship, action: ShipAction, difficulty }` i `ResolveJam { ship, token }`, `Ship::actions` i `Ship::ion_maneuver`, zobowiązanie `PendingKind::Choice { choice: ChoiceKind::Jam }` (`SAVE_FORMAT` 10, `PROTO_VERSION` 9). Testy w `rules_tests\actions_tests.rs`. Interfejs: `crates\icewing-app\src\tokens_ui.rs`.

Decyzje kroku:
- **P5**. Stres, jonizacja i limit raz na rundę dotyczą również akcji z kart. Etap 13 dodał kontrolę pominięcia kroku akcji po najechaniu i lądowaniu na przeszkodzie (ACT-6).
- Kolor akcji niesie akcja (interfejs bierze go z paska akcji w danych, jak `ExecuteManeuverAs`), bo karta statku w stanie nie ma paska akcji; zmiany koloru przez karty (ACT-9) wybiera gracz.
- Ruchy z akcji (beczka, boost, SLAM, obrót łuku) zostają w `ExecuteActionMove` bez ekonomii akcji (stres za czerwoną beczkę gracz dokłada ręcznie); do decyzji przy etapie 14.
- **ION-2/ION-3 (XWA, rules-notes p. 15 ma pierwszeństwo)**: zjonizowany statek ma tarczę i ją odsłania; `can_advance` nie dostaje wyjątku (PLAN.md 12a i PH-4 mówią inaczej, to wersja FlyCasual sprzed sprawdzenia RR). Manewr jonowy: kierunek z wykonywanego manewru tarczy, prędkość 1, niebieski; zamiana jak "stress maneuver" (`Replaced::Ion`).
- **ION-4**: jony znikają w tym samym wpisie co manewr jonowy (FlyCasual); ograniczenie ION-5 trzyma `Ship::ion_maneuver` do końca fazy aktywacji (RR: do końca aktywacji statku).
- **JAM-3 (XWA)**: zdobyty zielony żeton albo namierzenie zagłuszonego statku znika od razu razem z 1 zagłuszeniem (automat; FlyCasual otwiera wybór).
- Zasięg akcji (TL-1, JAM-1, koordynacja) i pas bullseye zagłuszenia na zasięgu 2 liczy `rules::measure` z `rules\targeting.rs` (etap 11; zasięg baza-baza, bez przesłonięcia).
- DIS-1: `Engage` rozbrojonego odrzuca `declare` z etapu 11 przez jedną funkcję `rules::disarmed` (rozbrojenie albo peleryna; błąd `Disarmed` albo `Cloaked`). `RuleError::Cloaked` jest wspólny: atak z peleryną i druga akcja peleryny.
- `data\tokens.json` nie powstał: tabela żetonów jest w rdzeniu (`rules\tokens.rs`), bo liczy się w niej sprzątanie i zagłuszenie; paczka bez zmian. Żetony modu (`src\Token`) pokrywa `Token`, poza Saxton's Cloak (karta).

| Gałąź | Test |
|---|---|
| ACT-1, END-4 | `fc_act_once_per_round_and_reset_at_round_end` |
| STR-5 | `fc_act_stress_blocks_actions` |
| ACT-3, ACT-7 | `fc_act_red_action_gives_stress` |
| ACT-2, ACT-4, ACT-8 (XWA) | `xwa_purple_action_costs_force_on_attempt` |
| TL-1, TL-2, TL-3 | `fc_lock_pairs_with_target_and_replaces_previous` |
| JAM-1, JAM-2, JAM-4 | `fc_jam_range_and_choice_of_jammer` |
| JAM-3 (XWA), JAM-5 | `fc_jam_without_tokens_stays_and_xwa_gained_token_is_lost` |
| ION-1 | `fc_ion_threshold_by_base_size` |
| ION (XWA: namierzenia), ION-5 | `xwa_ion_breaks_locks_and_allows_only_focus` |
| ION-2, PH-4 (XWA) | `xwa_ionized_ship_still_needs_dial` |
| ION-3 (XWA), ION-4, ION-5 | `fc_ion_maneuver_shape`, `xwa_ion_maneuver_from_dial_then_ions_removed` |
| END-5, TOK-3 z akcjami, RR RELOAD | `fc_cleanup_keeps_square_tokens_from_actions` |
| RR CLOAK, RR COORDINATE | `xwa_cloaked_ship_cannot_cloak_and_coordinate_range` |
| `Undo` każdej nowej akcji | `undo_reverts_every_new_action` |
| zapis 10 | `rules_12a_save_round_trip` |
| JAM-1 bullseye na zasięgu 2 | `fc_jam_range_two_needs_bullseye` |

## 16. Plan 12b (2026-12-02, krok 12b.0)

Fakty i tabele dla kroków 12b.1-12b.5 (`PLAN.md`, "Etap 12b"). Pliki FlyCasual: `scratch\ref\flycasual\Assets\Scripts\Model\Content\SecondEdition\DamageDeck\<plik>.cs`; "tekst XWA" = `pack\data\damage_deck.json`. Klasa (a)/(b)/(c) i krok jak w tabeli R8 w `PLAN.md`. Kości ataku i obrony: 8 ścianek, rozkład w `rules-notes.md` p. 8 (sprawdzony; kod `DieColor::faces` zgodny).

### 16.1 Karty uszkodzeń (14 wierszy; kolejność `DamageKind` jak w `damage_deck.json`)

| `DamageKind` | Tytuł (json) | Kopii | Plik:linie FlyCasual | Tekst XWA (skrót) | Klasa, krok | Różnice FlyCasual / XWA |
|---|---|---|---|---|---|---|
| `PanickedPilot` | Panicked Pilot | 2 | `PanickedPilot.cs:19-33` | 2 żetony stresu, potem naprawa | (a), 12b.1 | zgodne (2 stresy, karta zdjęta; u nas zakrywana, tożsamość zostaje: R8) |
| `BlindedPilot` | Blinded Pilot | 2 | `BlindedPilot.cs:20-38` | w ataku modyfikacje kości tylko przez wydanie Mocy; akcja: napraw | (b), 12b.5 | FC blokuje każdą modyfikację poza `ForceAction` tylko w kroku ataku i tylko dla atakującego (`:31-34`), przepuszcza "nie-prawdziwe" (`IsNotRealDiceModification`). Zgodne w skutku; przerzut z namierzenia też blokowany |
| `WoundedPilot` | Wounded Pilot | 2 | `WoundedPilot.cs:20-61`, rzut `:69-100` | po akcji rzut 1 kością ataku; trafienie lub krytyk = 1 stres; akcja: napraw | obowiązek na przebiegu, P.13.5 | zgodne (`:91-92` Success i Crit) |
| `StunnedPilot` | Stunned Pilot | 2 | `StunnedPilot.cs:19-51` | Po manewrze przez przeszkodę lub na nią każda odkryta kopia zadaje 1 trafienie. | Etap 13, obowiązkowy program `Event(ObstacleHit, This)` | Zgodne z tekstem XWA i FC (`:28`). Test `xwa_crit_stunned_pilot_after_obstacle_only_if_faceup`. |
| `ConsoleFire` | Console Fire | 2 | `ConsoleFire.cs:16-57` (wariant SE), rzut `:117-164` | przed walką rzut 1 kością ataku; trafienie = 1 trafienie; akcja: napraw | obowiązek na przebiegu, P.13.5 | tylko `Success`, nie `Crit` (`:134`), zgodne z tekstem XWA ("On a [Hit] result"); FC odpala przy aktywacji statku w walce |
| `DamagedEngine` | Damaged Engine | 2 | `DamagedEngine.cs:19-46` | skręty o stopień trudniejsze | (a), 12b.5 | `IncreaseComplexity` (`GenericMovement.cs:383-395`): łatwy -> normalny, normalny -> złożony; czerwony i fioletowy bez zmian |
| `WeaponsFailure` | Weapons Failure | 2 | `WeaponsFailure.cs:19-44` | w ataku -1 kość ataku; akcja: napraw | (a), 12b.5 | zgodne (`:39-44`) |
| `HullBreach` | Hull Breach | 2 | `HullBreach.cs:19-35` | zwykłe trafienia zadawane statkowi liczone jako krytyczne; akcja: napraw | (a), 12b.5 | zgodne (`:28-35`, tylko gdy nie krytyczne) |
| `StructuralDamage` | Structural Damage | 2 | `StructuralDamage.cs:19-35` | w obronie -1 kość obrony | (a), 12b.5 | zgodne (`:28-35`); brak akcji naprawy w obu |
| `DamagedSensorArray` | Damaged Sensor Array | 2 | `DamagedSensorArray.cs:20-46` | brak akcji poza skupieniem i akcjami z kart uszkodzeń; akcja: napraw | (b), 12b.5 | zgodne (`:40-46` przepuszcza `IsCritCancelAction` i `FocusAction`) |
| `LooseStabilizer` | Loose Stabilizer | 2 | `LooseStabilizer.cs:19-74` | po manewrze innym niż prosty: 1 trafienie i naprawa; akcja: napraw | (a), 12b.5 (zakrycie); trafienie ręcznie | FC robi i trafienie, i naprawę (`:50-74`); u nas zakrycie automatem, trafienie klika właściciel (`Damage`, R8) |
| `DisabledPowerRegulator` | Disabled Power Regulator | 2 | `DisabledPowerRegulator.cs:19-65` | przed walką 1 jon; po manewrze jonowym naprawa | obowiązek bez wyboru + (a) naprawa, P.13.5 | zgodne (`:28-34`) |
| `FuelLeak` | Fuel Leak | 4 | `FuelLeak.cs:21-63` | po zadanym krytyku: 1 trafienie i naprawa; akcja: napraw | (a), 12b.5 | FC pomija krytyk, który sam rozdał kartę (`IgnoredSelf`, `:12`, `:33-36`); u nas karta działa dopiero od następnego krytyka (karta odkryta w chwili jego rozpatrywania) i zakrywa się przed dołożeniem trafienia (brak pętli) |
| `DirectHit` | Direct Hit! | 5 | `DirectHit.cs:21-48` | 1 trafienie, potem naprawa | (a), 12b.1 | zgodne (`:39`); FC usuwa kartę, u nas zakrywa z zachowaniem tożsamości (R8) |

Werdykt (krok P.13.5, 2026-12-03), 14 z 14: automat (a) - Panicked Pilot, Direct Hit!, Hull Breach, Fuel Leak, Weapons Failure, Structural Damage, Damaged Engine, Loose Stabilizer (zakrycie; trafienie klika właściciel), Disabled Power Regulator (naprawa po manewrze jonowym, `damage::after_maneuver`); legalność (b) - Blinded Pilot, Damaged Sensor Array; obowiązek na przebiegu silnika zdolności (program karty `CardSlot::Damage(i)` z `damage::program`, rzut z karty i obrażenia klika właściciel, okno otwiera się samo) - Console Fire (`Window(BeforeEngage)`, [Hit] = `Damage` 1), Wounded Pilot (`Event(ActionPerformed, This)`, [Hit]/[Crit] = 1 stres), Disabled Power Regulator (`Window(BeforeEngage)`, 1 jon w tym samym wpisie cofania); od etapu 13 działa również Stunned Pilot (przelot lub lądowanie na przeszkodzie, jedno zwykłe obrażenie za każdą odkrytą kopię po manewrze). "Action: Repair this card" wszystkich kart to `RepairDamage`. Obowiązek "before you engage" startuje, gdy statek jest na kolejce walki i jeszcze nie zaatakował ani nie spasował (sprawdzane po każdej akcji, więc karta odkryta przed jego atakiem też działa), i do rozpatrzenia blokuje jego `Engage`/`Pass` (`RuleError::Pending`). Testy: `xwa_crit_console_fire`, `xwa_crit_console_fire_crit_and_facedown_do_nothing`, `xwa_crit_wounded_pilot`, `xwa_crit_disabled_power_regulator_ion_before_engage`, `xwa_crit_disabled_power_regulator_repaired_after_ion_maneuver`.

Skład talii 33 kart: 11 x 2 + Fuel Leak 4 + Direct Hit 5 (`ED\SecondEdition.cs:45-67`; `damage_deck.json` zgodne). FC liczy kadłub z sumy wartości kart (`GS\Damage\Damage.cs:36-39`); u nas licznik `Counter::Hull` (R7), a dodatkowe trafienie Direct Hit to osobny element kolejki `suffer`.

### 16.2 Gałęzie 12b -> test -> krok

Nazwy testów z `PLAN.md` 12b.1-12b.5; "PROPOZYCJA" = brak nazwy w planie (dopisuje kierownik albo wykonawca kroku).

| Gałąź | Test | Krok |
|---|---|---|
| STN-2 | `xwa_strain_removed_at_defense_roll` | 12b.2 |
| DEP-2 | `xwa_deplete_removed_at_attack_roll` | 12b.2 |
| END-1 | istniejący `fc_end_phase_resets_round_markers_and_dials` + `fc_attack_engaged_reset_at_round_start` | 12b.2 |
| FRC-3, MOD-5 | `fc_mod_force_one_eye` | 12b.3 |
| DMR-1 | `xwa_range_zero_primary_attacker_cannot_modify` | 12b.3 |
| DES-1 | `fc_damage_hull_zero_destroys` | 12b.1 |
| DES-2, PH-14 | `fc_destruction_simultaneous_fire`, `fc_destruction_pass_closes_initiative_step` | 12b.2 |
| DES-3 | `fc_destroyed_outside_engagement_removed_at_once` | 12b.2 |
| DES-4, TL-4 | istniejący `rules_destroyed_ship_is_removed_with_dial_and_locks` zostaje zielony; replay w `fc_destruction_simultaneous_fire` | 12b.2 |
| TOK-1 | `fc_reinforce_cancels_one_when_more_than_one` | 12b.2 |
| MOD-1 | `fc_mod_focus_all_eyes` | 12b.3 |
| MOD-2 | `xwa_mod_evade_blank_then_focus`, `xwa_mod_evade_chosen_die` | 12b.3 |
| MOD-3 | `fc_mod_calculate_one_eye` | 12b.3 |
| MOD-4 | `xwa_mod_lock_rerolls_blanks_too`, `fc_mod_each_die_rerolled_once` | 12b.3 |
| DMG-1 | `fc_damage_hits_before_crits` | 12b.1 |
| DMG-2 | `fc_damage_shields_first` | 12b.1 |
| DMG-3 | `fc_damage_card_facedown_for_hit_faceup_for_crit` | 12b.1 |
| DMG-4 | `fc_direct_hit_deals_extra_card`, `fc_panicked_pilot_two_stress`; potem `xwa_crit_<karta>` po jednym na wiersz R8 | 12b.1, 12b.5 |
| DMG-5 | `fc_damage_hull_zero_destroys` | 12b.1 |
| DMG-6 | `fc_damage_deck_composition` + test zgodności w `icewing-data` | 12b.1 |
| DMG-7 | PROPOZYCJA `fc_expose_damage_picks_random_facedown_card` | 12b.1 |
| 6.1 (21 kroków) | `fc_attack_steps_in_order`, `fc_attack_blocks_other_engage_pass_nextphase` | 12b.2 |

Testy `user_*` kroku: `user_damage_only_after_apply_click`, `user_damage_must_match_outcome`, `user_miss_closes_attack_with_zero_damage`, `user_modify_windows_rr_order_without_auto_skip` (zamiast `user_one_dice_step_per_roll` z R6, decyzja 12b-1), `user_undo_each_attack_step`, `user_undo_refused_after_attack_moved_on`. Krok 12b.2 dopisał też `xwa_cloak_adds_two_defense_dice`, `xwa_tractored_minus_one_defense_die`, `fc_zero_dice_skips_roll`, `attack_replay_save_and_validate`, `attack_orphan_is_dropped` (`rules_tests\combat_tests.rs`).

Krok 12b.3 (modyfikacje z żetonów i Mocy, przerzut z namierzenia; `rules\combat.rs`): testy z tabeli powyżej oraz po jednym na każdy powód `ModDenied` (`mod_denied_wrong_step`, `_no_token`, `_no_force`, `_no_matching_die`, `_already_rerolled`, `_no_dice`, `_not_a_modifier`; `RangeZero` w `xwa_range_zero_primary_attacker_cannot_modify`), `mod_bad_reroll_indices_are_formal_errors`, `xwa_mod_not_blocked_by_ion`, `mod_undo_restores_faces_tokens_and_rerolls`, `mod_pending_reroll_holds_the_window`, `mod_full_attack_replay_and_save`; losowo `state_tests::undo_random_attacks_with_modifications`. `user_one_dice_step_per_roll` (R6) nie powstaje: zastąpiony przez 12b-1. Ustalenia: żeton zmienia tylko własne kości strony okna (`WrongStep` w oknie przeciwnika); unik bez zaznaczenia najpierw pusta, potem skupienie, z zaznaczeniem pierwsza zaznaczona pusta albo skupienie (MOD-2 wg XWA); kalkulacja i Moc z zaznaczeniem biorą pierwszą zaznaczoną kość ze skupieniem; skupienie zawsze wszystkie; namierzenie przerzuca dowolne kości (MOD-4 bez warunku "niepuste"), domyślny wybór `rules::reroll_dice` (USER 12b-2); koszt i maska przerzutu przy `RollCommit`; przerzut w toku wstrzymuje okno (`EndDiceStep`, `ModifyDice`, "Apply damage" -> `RollPending`); DMR-1 tylko dla kości ataku atakującego przy broni głównej w zasięgu 0 (ochrona obrońcy w zasięgu 0 dotyczy wrogich efektów kart, 12b.9).

Krok 12b.5 (skutki krytów z tabeli R8, decyzje 12b-6 i 12b-7; `rules\damage.rs`, `targeting.rs`, `maneuver.rs`, `actions.rs`, `combat.rs`; testy `rules_tests\combat_tests\crit_tests.rs`): `xwa_crit_hull_breach`, `xwa_crit_hull_breach_turns_direct_hit_extra_into_crit`, `xwa_crit_fuel_leak`, `xwa_crit_fuel_leak_with_hull_breach_has_no_loop`, `xwa_crit_weapons_failure`, `xwa_crit_structural_damage`, `xwa_crit_damaged_engine`, `xwa_crit_damaged_sensor_array`, `xwa_crit_blinded_pilot`, `xwa_crit_loose_stabilizer`, `user_sicko_red_while_stressed`, `user_no_damage_weapon_hits_for_zero`. Ustalenia: skutki działają tylko dla kart odkrytych (`rules::crit_active`); Hull Breach zamienia każde zwykłe obrażenie (także w tarczę i dołożone przez Direct Hit!/Fuel Leak) na krytyczne; Fuel Leak działa po obrażeniu krytycznym (tarcza albo karta), jeśli był odkryty przed nim, zakrywa się (zdarzenie `DamageRepaired`) i dokłada trafienie na początek kolejki; dwa odkryte Fuel Leak = dwa trafienia; Damaged Engine tylko w `dial_difficulty` (skręt bez odmian; `ExecuteManeuverAs` z kolorem podanym przez klienta go omija); Loose Stabilizer zakrywa się po wykonanym manewrze innym niż prosta do przodu bez odmian z prędkością > 0 (po zamianie na biały prosty 2 nie; Koiogran, łuk, skręt, stop tak; ruch z akcji to nie manewr); Damaged Sensor Array: `RuleError::SensorsDamaged` dla `PerformAction` innej niż skupienie; Blinded Pilot: `ModDenied::BlindedPilot` dla żetonów i przerzutu z namierzenia na własnych kościach ataku atakującego, Moc działa; Sicko: `ExecuteManeuverAs::keep_red` (pole `red_while_stressed` wpisu `abilities.json`); broń `OnHit::NoDamage` (Magpulse Warheads, XX-23 S-Thread Tracers) daje wynik 0/0. Test `fc_damage_deck_composition` liczy teraz kryty do wyczerpania puli (Hull Breach zamienia dodatkowe trafienia na kryty).

### 16.3 Odstępstwa dopisane do tabeli z sekcji 10

Uzupełniają sekcję 10 (jej wiersz DES-2 "do 12b USER" wygasa w 12b.2: zastępuje go `fc_destruction_simultaneous_fire`).

| Gałąź | Rodzaj | FlyCasual | Nasza wersja | Test |
|---|---|---|---|---|
| 6.1 kroki 9, 13; RR 2b/3b | USER 12b-1 (2026-12-02, zastępuje R6 planu; wykonane w 12b.2) | Okno "po rzucie" atakującego (`AfterRolled`), okno strony przeciwnej, okno własne; krok bez opcji pomijany sam | Okna wg RR bez okna "po rzucie": kości ataku - obrońca, potem atakujący; kości obrony - atakujący, potem obrońca (`AttackStep`). Każde okno kończy jego gracz (`EndDiceStep`; ostatnie okno obrońcy kończy "Apply damage"), także bez możliwości zmiany; bez automatycznego pomijania i bez `legal_modifications`. Krok rzutu przy 0 kości pomija silnik. Zastępuje wiersz "6.1 kroki 9, 13" z sekcji 10 | `user_modify_windows_rr_order_without_auto_skip`, `fc_attack_steps_in_order` |
| DMG-3, DMG-4, DMG-6, DMG-7 (R8, leniwa talia) | USER/TECH (2026-12-02) | Prawdziwa talia: tasowanie, dobieranie wierzchniej karty, tasowanie po wyczerpaniu | Tożsamość karty losowana dopiero przy odkryciu, z puli = 33 minus znane karty na statkach stojących na stole; karty zakryte bez tożsamości nie zmniejszają puli; pula wyczerpana = zakryta bez tożsamości. Rozkład poprawny, bez stanu talii; zdjęcie statku zwraca jego karty | `fc_damage_deck_composition`, `fc_damage_card_facedown_for_hit_faceup_for_crit` |
| DMG-1..DMG-5 (R6 planu, U6) | USER | Obrażenia od razu po porównaniu | Obrażenia w ataku i poza nim tylko przez `RollCommit(Damage)` po `Apply damage` właściciela (podtrzymuje wiersz "6.1 krok 17") | `user_damage_only_after_apply_click` |

### 16.4 Fakty dopisane w `rules-notes.md`

- p. 8: ścianki kości (atak 3 trafienia, 1 krytyk, 2 skupienia, 2 puste; obrona 3 uniki, 2 skupienia, 3 puste); poprawiony błąd "2 krytyki, 1 pusta".
- p. 10: cytaty RR CLOAK (zwrotność +2, rozbrojony) i TRACTOR (-1 kość obrony, progi 1/2/3 wg rozmiaru).

## 17. Wykonanie 12b (2026-12-02, kroki 12b.1-12b.6, gałąź `12b-core`)

Kod: `crates\icewing-core\src\rules\{combat, damage, destruction, maneuver, actions, targeting}.rs`, akcje `EndDiceStep`, `ModifyDice`, `RepairDamage`, `ExecuteManeuverAs.keep_red`, `Engage` z bronią z karty, rzuty `RollSpec::Attack/Defense/ModReroll/Damage/ExposeDamage`, stan `GameState::attack` (`AttackStep`, `Attack::{rerolled, mods, result}`), `SAVE_FORMAT` 11, `PROTO_VERSION` 10, ALPN `icewing/10`. Gałąź nie wychodzi poza `12b-core` przed 12b.8 (scalenie z `main` z nowym interfejsem to osobny krok).

Gałęzie zrobione (testy w `rules_tests\combat_tests.rs` i `rules_tests\combat_tests\crit_tests.rs`, tabele gałęzi w sekcji 16.2):
- 12b.1: kolejność obrażeń (DMG-1, DMG-2), karta zakryta za trafienie i odkryta za krytyk (DMG-3), Direct Hit, Panicked Pilot (DMG-4), zniszczenie przy kadłubie 0 (DMG-5, DES-1), talia (DMG-6), `ExposeDamage` (DMG-7), `RepairDamage`.
- 12b.2: 21 kroków ataku 6.1 jako sześć okien wg RR (decyzja użytkownika 12b-1: każdy klika "Done", bez automatycznego pomijania), liczba kości w chwili rzutu (R4), ogień jednoczesny i zdjęcie zniszczonych na końcu kroku inicjatywy (DES-2, DES-3, DES-4, R10), END-1, cofanie kroków ataku (R11).
- 12b.3: modyfikacje żetonami i Mocą (MOD-1, MOD-2, MOD-3, MOD-5), przerzut z namierzenia (MOD-4, także puste kości, XWA), każda kość raz, DMR-1.
- 12b.4: koszty i ograniczenia broni z kart (ładunki, żeton wymagania, łuk, zasięg), `on_hit` (jon, wiązka, zagłuszenie), ograniczenia wieżyczki.
- 12b.5: skutki krytów poziomu 2 (Fuel Leak, Hull Breach, Weapons Failure, Structural Damage, Damaged Engine, Damaged Sensor Array, Blinded Pilot, Loose Stabilizer), Sicko (`keep_red`, `red_while_stressed` w `abilities.json`), `OnHit::NoDamage`.
- 12b.6: CLI i sieć (poniżej).

Odstępstwa od FlyCasual dopisane w trakcie (poza sekcją 16.3): rzut ataku albo obrony zapisuje się w `Attack` już przy `RollCommit` (poprawki po recenzji: pod rzutem w toku nie da się cofnąć `Engage` ani kroku ataku); w oknie ujawnienia rzutu `Damage`/`ExposeDamage` reducer przyjmuje tylko `RollReveal`, `RollContribute` i `Chat`; `RepairDamage` na zniszczonym statku w ogniu jednoczesnym to `RuleError::ShipDestroyed`; ręczne `SetDieFace` i przerzut z tacy na kościach ataku podbijają `Attack::mods`.

Krok 12b.6 (sieć, CLI, skrypty):
- `icewing-cli`: kroki skryptu `AttackRoll`, `DefenseRoll` (liczby z `rules::attack_dice` i `defense_dice` w chwili wykonania), `EndDice`, `Modify`, `Reroll` (`RollSpec::ModReroll`), `SetFace`, `SetAllFaces` (ręczne ścianki rzutu okna, żeby wynik próby nie zależał od losu), `ApplyDamage` (liczby z `rules::outcome`), `Damage`, `Expose`, `WaitPhase`, `WaitActivated`, `WaitAttack`, `WaitNoAttack`.
- Testy `icewing-net`: `session_full_attack_with_modification_and_damage_over_iroh` (atak z przerzutem z namierzenia, skupieniem, obroną, obrażeniami i zniszczeniem przez prawdziwe iroh: równe `seq`, `state_hash`, log i zapis) oraz `session_resumes_from_save_in_the_middle_of_an_attack` (host wznawia z autozapisu w oknie atakującego, świeży gość dostaje migawkę, atak kończy się równym stanem).
- Próba dwóch procesów: `docs\scripts\e12b-cli-host.ron` i `e12b-cli-guest.ron` (rzut ataku z 4 kośćmi, przerzut, skupienie, rzut obrony, 1 trafienie + 2 krytyki, kadłub gościa 2 -> zniszczenie w tym samym wpisie co obrażenia; `icewing-cli replay` daje ten sam `seq` i hash).

## 18. Silnik zdolności kart: momenty i przebiegi (krok P.13.1, 2026-12-03, gałąź `abil-core`)

Kod: `crates\icewing-core\src\rules\ability\{mod, moments, eval, run, steps_basic}.rs`, akcje `UseCardAbility`, `AbilityInput`, stan `GameState::abilities` (`AbilityRuntime`), `Ship::card_state`, `ActionKind::Card`, `UndoOp::Abilities`, `Event::TokenSpent`, `SAVE_FORMAT` 12, `PROTO_VERSION` 11, ALPN `icewing/11`. Projekt: PLAN.md P-D14 pkt 4-6, 9.

Odpowiedniki FlyCasual i różnice:
- Wyzwalacze (`TemplateAbilities\Triggers\*.cs`, `Tools\Triggers.cs`): u nas zdarzenie akcji zostaje **momentem** w stanie (`Moment`: zdarzenie, podmiot, drugi statek, żeton, manewr, akcja). Momenty zapisuje reducer ze zdarzeń akcji (`Event::DialRevealed`, `Moved` z manewrem, `ActionPerformed`, `TokenAdded`, `TokenSpent`, `TokenRemoved` bez wydania, `AttackFinished` jako `AttackEnd` i `Defended`, `DamageSuffered`), więc nowe miejsca rdzenia dające zdarzenie dają też moment. Zablokowany manewr momentu nie daje.
- Zamykanie: moment żyje do następnego kroku przebiegu gry (`DialReveal`, `ExecuteManeuver(As)`, `PerformAction`, `ExecuteActionMove`, `Engage`, `Pass`, `NextPhase`, `SetPhase`, zdolność "Action:"). Kroki wewnątrz ataku momentów nie zamykają. FlyCasual pyta od razu ("AskToUseAbility"); u nas gracz klika kartę, kiedy chce, dopóki moment jest otwarty; spóźnienie = odmowa `NotNow`, `Undo` przywraca moment.
- Okna i fazy liczone ze stanu: `BeforeActivate` (aktywacja, statek na kolejce, nieaktywowany, tarcza zakryta), `BeforeEngage` (walka, statek na kolejce, bez ataku w toku), `Phase(p, Start)` = faza świeżo zmieniona (`AbilityRuntime::phase_start`, zeruje go pierwszy krok gry), `During` = cała faza, `End` = faza, z której `NextPhase` by przeszło.
- Obowiązki (`Mode::Must`): silnik zakłada przebieg sam w chwili zdarzenia, kolejność stała (gracz pierwszy, statki rosnąco, pilot, ulepszenia po indeksie; RR pozwala wybrać kolejność własnych, my nie, pytanie P-10). Obowiązki z jednej chwili idą do kolejki (`AbilityRuntime::queue`) i startują po kolei, gdy stos jest pusty; limit sprawdzany jeszcze raz przy starcie; nadmiar = `Event::AbilityOverflow`. Przejście fazy (`NextPhase`, poprawki recenzji): obowiązki końca fazy opuszczanej i "Setup:" -> (gdy żaden nie czeka) skutki przejścia -> obowiązki początku nowej (`During` jak początek); w fazie końcowej sprzątanie żetonów i odnawianie czekają, aż obowiązki "at the start/during the End Phase" się rozpatrzą (RR END PHASE, rules-notes p. 1). Obowiązek bez legalnego celu przepada ("if able"); `Choose` bez opłacalnej opcji i `ChooseShips` z mniejszym zbiorem niż minimum nie czekają ("zrób ile się da").
- Przebieg czekający na gracza blokuje `NextPhase` i krok kolejki statku innej inicjatywy jak zobowiązanie (`RuleError::Pending`, `rules\pending.rs`); `Undo` nigdy nie jest blokowane.
- Zdolność "Action:" to akcja statku (ACT-1..ACT-8 jak `PerformAction`): `ActionKind::Card { card, ability }`, stres blokuje, jonizacja i Damaged Sensor Array dopuszczają tylko skupienie, czerwona daje stres, fioletowa zdejmuje Moc.
- Cofanie: jedna migawka `UndoOp::Abilities { before, after }` na wpis; wpis jest nieaktualny, gdy stan silnika zmienił się później (jak `Attack`). Partia bez programów kart nie zapisuje momentów (zachowanie jak przed P.13.1).
- Krok P.13.2: namierzenia z kart (TL-2 i blokada jonizacji jak przy akcji), akcje z kart przez uprawnienie przebiegu (`Wait::Action`: kolor narzucony, stres tylko z `even_stressed`; akcja z uprawnienia nie zamyka momentów), obrażenia i odkrycia z kart wyłącznie rzutem właściciela statku (w ataku dopiero po ataku), rzut z karty `RollSpec::Ability` (uczciwy, bez ponownego rzutu po wkładzie), karty stanu (`Ship::conditions`, program z `Squad.extras` przypisującego; założenie: przebiegi karty stanu prowadzi właściciel statku), żetony na kartach, `Timed` (zapis i wygaśnięcie), `Later` (chwila fazy), `ReplaceEvent` dla `TokenGained` (bez przywracania namierzeń zerwanych przez jonizację). Poprawki recenzji P.13.2: zdjęcie albo wydanie żetonu zamyka moment jego zdobycia, a `ReplaceEvent`/`CardToken(Place, Ev)` bez żetonu = odmowa przy kliku; uprawnienie na dowolną akcję zużywa też ruch z akcji (`ExecuteActionMove`, kolor narzucony pobierany przy ruchu); karty stanu mają stały identyfikator (`CardSlot::Condition(id)`); po ujawnieniu rzutu z karty wpis jest nieaktualny dla `Undo` (`UndoOp::Sealed`); gdy przebieg czeka na obrażenia statku, inny rzut obrażeń tego statku jest odrzucany (poza obrażeniami bieżącego ataku); obowiązki końca fazy ruszają raz na przejście, `SetPhase` z rozstawienia uruchamia "Setup:".
- Założenia do sprawdzenia z RR: "manewr zaawansowany" = każdy poza prostą, łukiem i skrętem do przodu z prędkością > 0; "ten sam kierunek" (`SameBearing`) porównuje kształt i odmianę manewru bez strony i prędkości; brak odsłoniętego manewru = warunek fałszywy, prędkość 0.

## 19. Kości i atak w zdolnościach kart (krok P.13.3, dawne 12b.9, 2026-12-03, gałąź `abil-core`)

Kod: `crates\icewing-core\src\rules\ability\steps_dice.rs`, `rules\combat.rs` (sekcja "Krok P.13.3"), okna i momenty w `rules\ability\moments.rs`, fakty ataku w `rules\ability\eval.rs`; stan: `Attack::{flags, dice_mod, bonus, arc, spent, modified}`, `AttackResult::hit`, `Ship::attacks_round` (`AttackRecord`), `ModSource::Card`, `ModDenied::Locked`, `Wait::Reroll`, `Wait::Attack`, `UndoOp::AttackHistory`. Testy `abil_dice_*` (`rules_tests\ability_dice_tests.rs`, `state_tests.rs`), przypadki w `cases\samples.ron`. FlyCasual: `GenericAbility.AddDiceModification`, `Combat\DiceModifications\*`, `Board\Dice\DiceRoll.cs`, `Combat.StartSelectAttackTarget` (ataki dodatkowe), karty `ProtonTorpedoes.cs`, `HeavyLaserCannon.cs`, `VeteranTurretGunner.cs`.

- Okna (decyzja 12b-1, bez okien dodatkowych): `BeforeAttackRoll` (krok rzutu ataku, rzut jeszcze niewysłany) i `BeforeDefenseRoll` (krok rzutu obrony) - dla kart obu graczy; `ModifyAttackDice`/`ModifyDefenseDice` - tylko w oknie gracza (zdolność na kościach przeciwnika działa w oknie strony, która wg RR modyfikuje te kości: "while you defend, change 1 attacker's [Hit]" klika obrońca w swoim oknie przy kościach ataku); `AtInitiative(n)` - od ataku wszystkich statków o wyższej inicjatywie do pierwszego ataku statku o niższej (także bez statku o inicjatywie `n`). Rzut kośćmi w toku zamyka okna do ujawnienia. `PerMoment` w oknie ataku = raz na atak. `Must` z oknem ataku rusza przy wejściu ataku w krok, który je otwiera ("After the Modify Attack Dice step" = `BeforeDefenseRoll`). **Otwarte:** `AfterNeutralize` ("after the Neutralize Results step", 9 kart) wymaga kroku ataku po oknie obrońcy - poza zakresem (`NotImplemented`).
- Kości, na których działa karta: kości ataku w oknach kości ataku i przed rzutem obrony, kości obrony w oknach kości obrony (`combat::dice_target`). `DiceChange` (pierwsze pasujące kości, na ściankę istniejącą na kości), `DiceAdd`, `DiceCancel` i koszt `DieResult` (usunięcie kości od ostatniej pasującej; maska przerzutów przesuwa się), `DiceReroll` = czekanie na `RollSpec::ModReroll { source: ModSource::Card { .. } }` gracza karty (najwyżej `max` kości o wynikach z karty, każda kość raz, koszt karty pobrany przy rozpoczęciu przebiegu; `Done` = bez przerzutu). Po ujawnieniu przerzutu wpis jest zamknięty (`UndoOp::Sealed`), więc znany wynik nie daje nowego rzutu.
- RR (rules-notes p. 8-9): modyfikacja = dodanie, zmiana, przerzut, wydanie; anulowanie nie jest modyfikacją. Blokady (`combat::may_modify`, odmowa kliku `CannotModify` z powodem): flagi `NoAttackMods`/`NoDefenseMods` (także dla żetonów i Mocy, `ModDenied::Locked`), atak bronią główną z zasięgu 0 (atakujący nie modyfikuje kości ataku, nie dodaje kości ataku), obrońca w zasięgu 0 (wrogie efekty nie zmieniają, nie anulują i nie zmniejszają jego kości obrony), Blinded Pilot (atakujący na kościach ataku tylko Mocą). Strona efektu = statek karty (atakujący/obrońca albo statek tego samego gracza).
- `AttackHit`/`AttackMissed` zapisuje się przy "Apply damage" obrońcy (zamrożenie wyniku), przed obrażeniami; `AttackResult::hit` liczony po neutralizacji i wzmocnieniu, przed skutkiem broni (poprawka uwagi recenzji 12b.4-12b.6). `AttackFlag(CancelAllResults)` po zamrożeniu zeruje wynik w ataku, a ujawnienie rzutu obrażeń ataku bierze liczby z `Attack::result`. `OnHit::NoDamage` z importu zostaje (karty bez programu); z programem daje ten sam wynik.
- Obrażenia z kart w trakcie ataku: skutek odroczony do końca ataku (`Delayed` z chwilą "po ataku"), więc wybór i obrażenia nie wstrzymują okien. Przebieg czekający na gracza (np. `ChooseBy` obrońcy w oknie atakującego) wstrzymuje kroki ataku (`RuleError::Pending`).
- Atak dodatkowy (`BonusAttack`): uprawnienie `Wait::Attack` dla właściciela statku; `Engage` z uprawnieniem nie zależy od kolejki ani fazy, nie ustawia `engaged`, nie zamyka momentów i musi pasować do karty (broń, cel, łuk, `fresh`: cel / łuk / broń nieużyte w rundzie wg `Ship::attacks_round`; inaczej odmowa `BadTarget`/`BadInput`); po końcu ataku przebieg idzie dalej. RR: jeden atak dodatkowy na statek na rundę (drugi krok `BonusAttack` w rundzie jest pomijany). Obowiązki i kliki startują nad przebiegiem czekającym na atak dodatkowy (RR aftermath: skutki "po ataku" przed atakami dodatkowymi). `fresh: Arc` porównuje rodzaj łuku (założenie: statek z dwoma łukami tego samego rodzaju traktowany jak z jednym).
- Założenie (rules-notes p. 9): "wydanie wyniku" usuwa kość. `Ship::bonus_attacked` z planu = `attacks_round` z `bonus: true`.

## 20. Rozstawienie, ruch i ataki przez przeszkody (etap 13, 26 grudnia 2026)

Reguły rozstawienia wynikają z [XWA 50P List Building Appendix](https://www.xwing.life/rules/50p-listbuilding-appendix.pdf), [XWA Scenarios, s. 2–7](https://www.xwing.life/content/scenarios.pdf) i [Rulebook 1.1.1, s. 4](https://cdn.svc.asmodee.net/production-amgcom/uploads/2023/11/SWZ_Rulebook_Web111.pdf#page=4). Punkt 11 [rules-notes.md](rules-notes.md) rozdziela rozstawienie Standard i tryb ćwiczeń. Obrysy 30 żetonów w `geometry/obstacle.rs` są wspólne dla obu graczy i przy odtwarzaniu logu.

| Zakres | Kod w `icewing-core/src` | Kontrola |
|---|---|---|
| PH-20, sześć żetonów po celach misji, wspólna pula, strefy, zmiana pozycji i cofanie | `rules/obstacle.rs`, `rules/deployment.rs` | `rules_tests/obstacle_tests.rs` |
| COL-1..COL-6, OFF-1, OFF-3, DES-5, manewr częściowy i SLAM | `geometry/collision.rs`, `geometry/shape.rs`, `rules/activation.rs`, `reducer.rs` | `rules_tests/activation_tests.rs`, `rules_tests/overlap_undo_tests.rs` |
| OBH-1..OBH-4, OBL-2, ACT-6, Stunned Pilot | `rules/obstacle_effects.rs`, `rules/damage.rs`, `rules/ability/moments.rs` | `rules_tests/obstacle_effect_tests.rs` |
| TL-1, TL-2, OBL-1, OBS-1, wybór między równie krótkimi liniami | `rules/obstacle.rs`, `rules/targeting.rs`, `rules/actions.rs` | `rules_tests/obstacle_tests.rs` |

Wynik ruchu zawiera zdarzenie `Moved`. Dla nieudanego ruchu lista `touched` jest pusta. Przy ruchu częściowym silnik przycina szablon do położenia końcowej podstawki. Kontakt szablonu z przeszkodą w R0 na starcie nie ponawia skutku. Ponowne lądowanie go wywołuje. Jeśli jednocześnie trzeba rzucić za najechanie na własny statek, najpierw rozlicza się ten rzut. Dalsze skutki używają `CardSlot::Obstacle` i istniejącego mechanizmu obowiązkowych rzutów zdolności.

Po manewrze moment `ObstacleHit` powstaje raz niezależnie od liczby przeszkód. Momenty `Overlapped` i `Bumped` zapisują obie strony najechania. Karty opcjonalne uruchamia gracz. W `icewing-pack/overrides/abilities/cases` są m.in. przypadki Notched Stabilizers, Dasha Rendara, Q7 Astromech i Screecha oraz strzałów przez przeszkodę z Trick Shot, Shattering Shot, Outrider i Hanem Solo (Scum).

Zakres obejmuje asteroidy, szczątki i gaz. Bomby i miny obsługuje `rules/devices.rs`. Przeszkody tworzone w trakcie gry i wyjątki środowiskowe wymagają odrębnych reguł.
