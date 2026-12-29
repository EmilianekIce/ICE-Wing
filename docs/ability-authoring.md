# Jak pisać programy kart (silnik zdolności v2)

Instrukcja dla fal danych P.14 (PLAN.md P-D14, P.14.1). Typy: `crates\icewing-core\src\ability.rs`.
Wykonanie: `crates\icewing-core\src\rules\ability\`. Próbki: `crates\icewing-pack\overrides\abilities\samples.ron`.

## Gdzie

- Wpisy: `crates\icewing-pack\overrides\abilities\<grupa>.ron` (stałe pliki grup: `pilots-rebel.ron`, `pilots-empire.ron`, `pilots-scum.ron`, `pilots-resistance.ron`, `pilots-firstorder.ron`, `pilots-republic.ron`, `pilots-separatist.ron`, `ship-abilities.ron`, `upgrades-talent-force.ron`, `upgrades-crew-gunner.ron`, `upgrades-astromech-relay.ron`, `upgrades-weapons.ron`, `upgrades-device.ron`, `upgrades-mod-config-title.ron`, `upgrades-tech-sensor-illicit.ron`, `conditions.ron`, `devices.ron`). Fale dopisują wpisy, nie tworzą ani nie przemianowują plików.
- Przypadki: `crates\icewing-pack\overrides\abilities\cases\<grupa>.ron` (ten sam podział; dopisany plik trzeba dodać do listy `CASES` w `crates\icewing-pack\src\ability_src.rs`).
- Pokrycie i nazwy: `cargo run -p icewing-pack -- check-abilities <kopia paczki> [--list]` (karta jest zautomatyzowana, gdy ma program i przypadek; literówka w `CardName`/`ShipType`/`HasShipAbility`/`HasCondition`/`HasUpgrade`/`Condition` jest błędem; opis: `docs\pack-format.md`). Klucz zdolności statku: `ship_ability_groups` (nazwa `a-z0-9`, przy kilku tekstach pod jedną nazwą sufiks statku).
- Sprawdzenie: `cargo test -p icewing-pack ability_src` (składnia, limity, klucze) i `cargo test -p icewing-pack --test ability_cases` (przypadki na rdzeniu, z `Undo` po każdej akcji i odtworzeniem logu).

## Sprawdzenie na kartach z aplikacji

Po zmianie źródeł RON przebuduj kopię paczki. `ICEWING_TEST_PACK` wskazuje jej katalog
z manifestem, a `ICEWING_EFFECTIVE_DIR` katalog pojedynczej wersji w magazynie po nałożeniu YASB.
Numer wersji w ścieżce powinien odpowiadać `yasb.effective_hash` w manifeście.
Przykładowy przebieg w PowerShell dla lokalnej kopii z migawką XWA 50P-2.2

```powershell
$env:ICEWING_TEST_PACK = (Resolve-Path scratch/card-qa/pack).Path
$store = Join-Path (Get-Location) 'scratch/card-qa/live-store'
cargo run --locked -p icewing-pack -- check-pack $env:ICEWING_TEST_PACK
cargo run --locked -p icewing-pack -- check-abilities $env:ICEWING_TEST_PACK --list
cargo run --locked -p icewing-cli -- data status --pack $env:ICEWING_TEST_PACK --data-dir $store --offline
$manifest = Get-Content (Join-Path $env:ICEWING_TEST_PACK 'manifest.json') -Raw | ConvertFrom-Json
$env:ICEWING_EFFECTIVE_DIR = Join-Path $store "versions/$($manifest.yasb.effective_hash)"
cargo test --locked -p icewing-data -p icewing-ai -- --include-ignored --nocapture
cargo test --locked -p icewing-pack --test ability_cases -- --nocapture
cargo test --locked -p icewing-app --bin icewing -- dock_routes_every --ignored --nocapture
```

- `card_matrix` wykonuje import XWS każdego pilota, rozstawienie eskadry w stanie gry, kontrolę liczników i replay.
  Osobno sprawdza przypisanie programu i paska każdej strony ulepszenia na każdym pilocie.
  Próby odmów dotyczą błędnego gracza, fazy i indeksu przy braku otwartego okna.
  Test aktywacji rozgrywa na pustej macie prostą z tarczy statku. Z kopii stanu po ruchu
  próbuje wystawionych na pasku akcji Focus, Calculate, Evade, Cloak, Reinforce w obu
  kierunkach i Coordinate bez celu. Obejmuje wariant bazowy, wyposażenie stałe oraz
  pojedyncze ulepszenia z cennika, dla których importer zgłasza co najwyżej za mało
  statków i punktów całej eskadry. Nie obejmuje wymagań spełnianych przez inne statki.
- `dock_routes_every_optional_program_to_its_own_slot` sprawdza, czy kliknięcie karty lub pozycja menu
  wysyła właściwy numer statku, karty i zdolności. Wymusza niezerowy indeks ulepszenia i obecność
  Thermal Detonators, żeby sprawdzić również modyfikatory drugiego szablonu.
- Obie macierze zawierają też pary niedozwolone w eskadrze. Wynik dotyczy powiązań w danych i interfejsie.
  Do sprawdzenia skutku potrzebne są scenariusze pozytywne. `live_cards` sprawdza rzeczywiste tarcze
  pilotów z Full Throttle, dodatkową i zwykłą akcję oraz przerzut C-3PO (Republika) w oknie obrońcy.
  Oba testy oprócz wariantu bazowego sprawdzają każdy z dopuszczonych przez importer
  wariantów z jeszcze jedną kartą i obie strony sesji. Bazowy test C-3PO obejmuje także
  techniczne przypisanie załogi do wszystkich pilotów Republiki z miejscem Crew niezależnie od LV.
  `ability_cases` sprawdza dodatkowo zgodność kliknięć i rzutów z kontrolą używaną przez sekwencer.

Próby uruchomionej aplikacji z botem i zwykłymi regułami są w [uip-ric.ron](scripts/uip-ric.ron)
i [uip-c3po.ron](scripts/uip-c3po.ron). Skrypty używają poleceń interfejsu i sprawdzają
żetony po wykonaniu zdolności. Nie naciskają fizycznych przycisków myszy ani ekranu dotykowego.

```powershell
foreach ($test in 'ric', 'c3po') {
    $dir = "scratch/card-qa/ui-$test-$(New-Guid)"
    cargo run --locked -p icewing-app --bin icewing -- --offline --no-relay --bind 127.0.0.1:0 --pack $env:ICEWING_TEST_PACK --data-dir $dir --script "docs/scripts/uip-$test.ron" --size 1366x768 --screenshot "$dir.png" --exit-after 38
    if ($LASTEXITCODE -ne 0) { throw $test }
}
```

## Wpis

```ron
// Garven Dreis (T-65): After you spend a focus token, you may choose 1 friendly ship at range
// 1-3. That ship gains 1 focus token.
"garvendreis-t65xwing": Program((
    abilities: [(
        label: "Give focus",                       // EN, do 32 znaków: menu i dziennik
        when: Event(TokenSpent, This),             // kiedy wolno kliknąć / kiedy silnik wykonuje
        cond: EvToken(Kind(Focus)),                // warunek (domyślnie True)
        targets: [(side: Friendly, other: true, range: Some((1, 3)))],   // 0-2 cele, przed kosztem
        steps: [Gain(Target(0), Focus, N(1))],     // skutki po kolei
    )],
)),
```

- Klucz: `xws` z danych; strona B karty dwustronnej `<xws>-sideb`; zdolność statku pod nazwą zdolności (`imposingbehemoth`). Przedruk o tym samym tekście: `"x-2": Same("x")`. Karta bez zdolności: `None("powód")`.
- Nad wpisem zawsze komentarz z tekstem karty (z `docs\automation\*.csv`). Część, której słownik nie ma: komentarz `NIEZAPISANE: ...` z krokiem, który ją doda.
- Pola zdolności: `label`, `when`, `mode` (`May` domyślnie = tylko po kliknięciu; `Must` = silnik sam), `limit` (`PerMoment` domyślnie, `PerPhase`, `PerRound`, `PerGame`, `Unlimited`), `cond`, `targets`, `cost` (wszystko albo nic), `steps`. Reguły bierne: `passives: [(hook: ..., cond: ..., value: ..)]` (P.13.4).
- Kolejność wykonania: cele (gracz wskazuje) -> koszt -> kroki. "If you do" = koszt albo `May`; "unless" = `ChooseBy(<statek>, [opcja z kosztem, opcja ze skutkiem])`.

## Słownik (skrót; pełny opis w komentarzach `ability.rs`, tabela w PLAN.md P-D14 pkt 3 i 13)

| Typ | Najczęstsze warianty |
|---|---|
| `When` | `Action(White)`, `Setup`, `Phase(System, During)`, `Window(BeforeEngage)`, `Event(ManeuverExecuted, Friendly((range: Some((0, 3)))))` |
| `Ev` | `DialRevealed`, `ManeuverExecuted`, `ActionPerformed`, `TokenGained`, `TokenSpent`, `TokenRemoved`, `AttackEnd`, `Defended`, `DamageSuffered`, ... |
| `ShipRef` | `This`, `Target(n)`, `Each`, `Ev`, `EvOther`, `Attacker`, `Defender`, `Affected` (tylko reguły bierne) |
| `ShipSet` | `(side: Enemy, other: true, range: Some((0, 2)), from: Defender, arc: Some(Bullseye), cond: ..., count: (1, 16))` |
| `Cond` | `HasToken(This, Kind(Stress), Ge, 1)`, `Stressed(This)`, `InArc(of: Each, target: This, arc: Front)`, `Range(a: This, b: Defender, min: 1, max: 3)`, `Side(Defender, Enemy)`, `Maneuver(color: Some(Red), full: true)`, `EvToken(..)`, `NumCmp(.., Gt, ..)`, `Revealed(who: This, ..)`, ... |
| `Num` | `N(1)`, `Count(<zbiór>)`, `Tokens(This, Kind(Jam))`, `Chosen`, `Initiative(Each)`, `RevealedSpeed(This)` |
| `Cost` | `Charge(1)`, `Force(1)`, `Shield(1)`, `Token(Kind(Focus), 1)`, `TokenOf(Target(0), Color(Green), 1)` |
| `Step` | `Gain`, `Remove`, `Transfer`, `Recover`, `Lose`, `Flip(This)`, `If`, `ForEach`, `Choose`, `ChooseBy`, `May`, `ChooseShips`, `ChooseNumber`, `ChooseCard`, ... |

Umowy: "any number" w `DiceReroll` = `max: N(127)`; brak odsłoniętego manewru: `Revealed` i `SameBearing` fałszywe, `RevealedSpeed` = 0 (dopisz `Revealed(who: ..)`, gdy karta mówi "revealed").

## Co silnik już wykonuje

| Krok | Zakres |
|---|---|
| P.13.1 | `When`: `Action`, `Setup`, `Phase`, `Window(BeforeActivate \| BeforeEngage)` (tylko `May`), `Event(DialRevealed \| ManeuverExecuted \| ActionPerformed \| TokenGained \| TokenSpent \| TokenRemoved \| AttackEnd \| Defended \| DamageSuffered)`; kroki żetonów, liczników, `Flip`, sterowania i wyborów; koszty `Charge`, `ChargeOf(This \| Chosen)`, `Force`, `Shield`, `Token`, `TokenOf`; `Cond`/`Num` bez ataku, kości, namierzeń, stanów, `HasAction`, `HasShipAbility` |
| P.13.2 | `Ev`: `Coordinated`, `Jammed`, `LockAcquired`, `DamageCardDealt`, `ShipDestroyed`; kroki `Lock(..)`, `Perform` (koordynacja, zagłuszenie, namierzenie, skupienie, unik, kalkulacja), `GrantAction` (`OnBarOf` zapamiętuje rodzaje akcji z podanego paska), `Damage` (rzut obrażeń właściciela statku; w ataku czeka do końca ataku), `Repair`, `RepairMany`, `Expose`, `Roll` + `Rolled`, `Condition`, `CardToken`, `Timed` (zapis; skutek P.13.4), `Later` (chwila fazy), `ReplaceEvent` (tylko `TokenGained`); koszty `LockOn`, `CardToken`, `ChargeOf(Upgrade{..})`; `Cond`: `Repairable`, `HasLock`, `HasCondition`, `CardTokens`, `Rolled`, `Attack(faceup_dealt: ..)`; programy zdolności statku (`ship_abilities`) i kart stanu (`conditions`, karta z `Squad.extras` gracza, który ją przypisał) |
| P.13.3 | Okna ataku: `Window(BeforeAttackRoll \| BeforeDefenseRoll)` (karty obu graczy, przed wysłaniem rzutu), `Window(ModifyAttackDice \| ModifyDefenseDice)` (tylko gracz, którego jest okno: zdolność "while you defend" na kościach ataku = `ModifyAttackDice` + `cond: Is(Defender, This)`), `Window(AtInitiative(n))`; `Must` z oknem ataku rusza przy wejściu w okno ("after the Modify Attack Dice step" = `BeforeDefenseRoll`); `PerMoment` w oknie ataku = raz na atak. `Ev`: `AttackDeclared`, `AttackHit`, `AttackMissed` (przy "Apply damage", przed obrażeniami; `Ev` = atakujący, `EvOther` = obrońca; "after you become the defender" = `Event(AttackDeclared, Enemy(()))` + `cond: Is(Defender, This)`). Kroki `DiceChange`, `DiceAdd`, `DiceCancel`, `DiceReroll` (gracz wysyła przerzut; `Done` = bez), `AttackDiceMod`, `DefenseDiceMod`, `AttackFlag`, `BonusAttack` (z `arc`, `fresh`); koszt `DieResult` (wydanie = usunięcie kości); `Cond::Attack` (wszystkie pola), `SpentInAttack`, `AttackedThisRound`, `Num::AttackRange`, `ArcSel::AttackArc`. Kości karty: ataku w oknach kości ataku i przed rzutem obrony, obrony w oknach obrony. Obrażenia z kart w trakcie ataku idą po ataku. W `Window(AfterNeutralize)` najpierw działa atakujący, potem obrońca. `RemainingHits` i `RemainingCrits` liczą wyniki pozostałe po unikach, wzmocnieniu i dotychczasowych efektach kart. `DieResult`, `DiceAdd`, `DiceChange` i `DiceCancel` dotyczą tu tylko tych wyników. Oryginalny rzut pozostaje bez zmian. Przykład w `pilots-scum.ron` to Bossk z kosztem `DieResult(Crit, 1)` i dwoma krokami `DiceAdd(Hit)`. |
| P.13.5 | `Window(BeforeActivate \| BeforeEngage)` także jako `Must` (startuje, gdy statek jest na kolejce przed aktywacją albo walką; do rozpatrzenia blokuje jego krok kolejki; cele i koszt muszą być osiągalne, inaczej nie startuje); kod per karta `Special(..)` jako krok i warunek (`rules\cards`: Aurra Sing, Maul, Zam Wesell z tajnymi stanami: wejścia `Commit(digest)` i `Reveal(xws: .., nonce: ..)`); karty uszkodzeń Console Fire, Wounded Pilot, Disabled Power Regulator jako programy (`CardSlot::Damage(i)`, nie piszemy ich w RON) |
| P.13.4 | Dla kart, aur i reguł czasowych działają `Initiative` (wartość pilota), `EngageInitiative` (wartość kroku walki), `ActWhileStressed(rodzaj)` i `ActionColor(rodzaj, kolor)`. Ostatnia pasująca reguła czasowa ma pierwszeństwo przed kartami. Działają też `ActionBarAdd`, `CoordinateRange` i `LockRange` (cel jako `Each`). `HasAction` uwzględnia aktywne strony i dodane akcje. Walidator odrzuca zależności cykliczne opisane poniżej. W walce działają też `MustTargetClosest`, `AttackDice`, `DefenseDice`, `RangeBonus`, `NoDiceMods` i `ExtraEngageStep`. |

Wpis z częścią spoza zakresu wolno zapisać od razu: klik daje `NotImplemented` (karta zostaje ręczna), obowiązek jest pomijany, a przypadek testowy dopisuje krok, który tę część wykonuje.

## Naprawa kart uszkodzeń

`Repair(who: This, what: FaceupShip)` zakrywa odkrytą kartę z cechą Ship. Dostępne są też `Faceup` (każda odkryta), `Facedown` (odrzucenie zakrytej i odzyskanie punktu kadłuba) oraz `Any` (wybór rodzaju). Jeśli zdolność służy wyłącznie naprawie, dodaj `cond: Repairable(This, FaceupShip)` z odpowiednim selektorem. Sprawdza go silnik przed opłatą. Gdy naprawa jest jednym z kilku skutków, brak karty pomija tylko ten krok.

Jedną pasującą kartę silnik naprawia od razu. Przy kilku właściciel uszkodzonego statku wybiera odkrytą kartę przez `AbilityInput(input: Card(Damage(i)))`, gdzie `i` to indeks od zera wśród wszystkich uszkodzeń. Przy `Any` może w ten sposób wybrać także jedyną zakrytą. Jeśli zakrytych jest więcej, gracz losuje jedną przez `Roll(Host, Index(n: 2))` lub odpowiedni rzut gościa, z liczbą zakrytych kart jako `n`. W interfejsie służy do tego jeden przycisk. Zobacz [zasady talii](rules-notes.md) oraz przypadki R5 i Gauntlet.

Krok `RepairMany(who: This, what: FaceupShip, n: Rolled(Hit))` powtarza naprawę dla każdego wyniku. Każdy wybór i każde losowanie korzystają z aktualnej puli. Przykład Kuiila w `upgrades-crew-gunner.ron` rozlicza najpierw trafienia, potem krytyki, puste wyniki i skupienia.

## Karty przy neutralizacji

Po ostatnim `Done` modyfikacji obrony silnik kopiuje liczbę trafień, krytyków i uników. Kości na stole zachowują ścianki i historię przerzutów. Panel pośrodku pokazuje aktualny stan po anulowaniach.

1. W `Window(BeforeNeutralize)` najpierw działa atakujący, potem obrońca. Każdy zamyka swoje okno przez `Done`, także bez kart. `DiceCancel` może anulować `Hit`, `Crit` lub `Evade`. `RemainingHits`, `RemainingCrits` i `RemainingEvades` uwzględniają wcześniejsze anulowania. Sprawdź w warunku, czy jest co anulować, zanim karta pobierze koszt. Przy anulowaniu uniku przez wroga wyklucz zasięg 0. Przykład jest w `upgrades-talent-force.ron` pod `crackshot`.
2. Obrońca może rozpocząć neutralizację kliknięciem karty z `Window(Neutralize)` (`May`, np. Defense-Assist MGK-300). Użycie zamyka dostęp do efektów „before”. Cofnięcie przywraca poprzedni moment. To samo `Done` obrońcy rozlicza uniki i wzmocnienie. `AttackFlag(CritsFirst)` zmienia kolejność anulowania. Przy `AttackFlag(CritsProtected)` uniki nie mogą anulować krytyków, nawet gdy działają obie flagi.
3. W `Window(AfterNeutralize)` działają obie strony w dotychczasowej kolejności. Dopiero tu można sprawdzać `Attack(hit: Some(...))`. Kolejne zmiany dotyczą wyłącznie pozostałych trafień i krytyków. Nie stosuje się ponownie wzmocnienia ani uników.

`SufferToCancel(This)` i `SufferToCancel(Target(0))` przypisują statkowi obrażenie odpowiadające anulowanemu wynikowi. Przy obu rodzajach trafień właściciel wybiera rodzaj obrażeń. Sam rzut następuje po ataku zgodnie z regułą `Damage`. `Event(CriticalDamageSuffered, This)` powstaje dla każdej jednostki obrażeń krytycznych, również przyjętej na tarczę.

Po manewrze przez co najmniej jedną przeszkodę lub zakończonym na niej powstaje jeden moment `Event(ObstacleHit, This)`. Przykładem jest Stunned Pilot. Przy najechaniu na inny statek `Event(Overlapped, This)` dotyczy wykonującego manewr, a `Event(Bumped, This)` dotyczy statku, na który najechano. W obu przypadkach `EvOther` oznacza drugi statek. Każda para ma własny moment z danymi częściowo wykonanego manewru. W przypadku SLAM działają te same zdarzenia. Wymagane skutki każdej przeszkody silnik umieszcza w kolejce przed zdolnościami po manewrze.

W przypadkach RON `BeforeNeutralize([Hit, Crit, Blank], [Evade, Blank])` prowadzi od zadeklarowanego ataku hosta przez rzuty i cztery okna modyfikacji do pierwszego okna przed porównaniem. `Neutralize(...)` zamyka dodatkowo oba okna przed porównaniem. Liczby ścianek muszą pasować do liczby kości rzutu. `Results(hits, crits)` sprawdza skutki ataku, a `Faces(roll, [...])` sprawdza zachowane ścianki.

## Kości, zasoby i stany

- `AttackDice` i `DefenseDice` liczą kości rzucone przez każdą stronę. `DiceCount` oraz `DieCount(Hit)` patrzą na bieżącą pulę i ścianki po zmianach. `DamageCards(This)` i `HullRemaining(This)` służą do porównań z liczbą uszkodzeń i pozostałym kadłubem. Blokada `UnmodifiableDice` jest oceniana przy użyciu, również przed opłaceniem obowiązkowej zmiany wyników we wszystkich gałęziach wyboru.
- `HasShipAbility(Each, "…")` sprawdza nazwę zdolności z danych statku. `HasCard(Upgrade(of: This, slot: Some("Astromech"), charge: BelowMax))` sprawdza przed kosztem, czy późniejsze `ChooseCard` znajdzie kartę. `Lock(BreakAssigned(who: This))` zrywa namierzenia przypisane do statku. `BreakAll` zrywa również jego własne.
- Przy przeniesieniu stanu źródłem programu pozostaje pierwotna eskadra. `AssignCopy` pozwala rozdać kilka kopii stanu. Jawne stany w doku mają osobne identyfikatory. Przykłady z przeniesieniem i wieloma kopiami są w `cases/conditions.ron`.
- Obowiązki zniszczenia są rejestrowane przed usunięciem modelu. Początek fazy End daje czas na użycie kart `May`, np. Stygium Array. Kliknięcie karty z późniejszego kroku lub przejście dalej kończy ten moment i rozlicza usunięcie żetonów oraz odnowienie zasobów.

## Bomby, miny i przeszkody z kart

Każda bomba i mina ma dwa wpisy. Ulepszenie w `upgrades-device.ron` określa moment, koszt i sposób wystawienia. Karta żetonu z `devices.ron` opisuje efekt na jednym statku. Klucze mogą się różnić, np. `protonbombs` na statku i `protonbomb` w `Squad.extras`. Łączy je `DeviceKind::xws()`. Import XWS szuka odwołań także wewnątrz wyborów, warunków i kroków odroczonych. Kilka odwołań do tego samego rodzaju urządzenia daje jeden program żetonu.

```ron
// upgrades-device.ron
"protonbombs": Program((abilities: [(
    label: "Drop Proton Bomb",
    when: Phase(System, During),
    cost: [Charge(1)],
    steps: [Drop(kind: ProtonBomb, speed: 1)],
)])),

// devices.ron
"protonbomb": Program((abilities: [(
    label: "Proton Bomb",
    when: Event(Detonated, This),
    mode: Must,
    steps: [Damage(who: This, crits: N(1))],
)])),
```

- Gracz klika ulepszenie. `Drop` przykłada prostą do tylnych prowadnic, `Launch` do przednich. Liczbę ładunków określa pole `cost`. Dwa żetony z jednego użycia Thermal Detonators zapisujemy jako dwa kroki jednej zdolności z kosztem `Charge(2)`. Dla Cluster Mines jeden krok wystawia komplet trzech min. Przy Electro-Proton Bomb obowiązkowy bezpiecznik dostaje każdy wystawiony żeton tego rodzaju.
- `LaunchBomb(5)` na Trajectory Simulator pobiera ładunek z wybranej bomby. Nie dodawaj kosztu na karcie sensora. Przy kilku bombach gracz wskazuje kartę przez `AbilityInput(input: Card(Upgrade(i)))`. Bez Thermal Detonators kliknięcie sensora uruchamia ten krok bez menu. Dwa dodatkowe warianty `AdjustDevice(change: LaunchFive)` dotyczą wyłącznie pary Thermal Detonators i wymagają co najmniej dwóch ładunków na tej karcie. Wybranie drugiego wariantu zastępuje pierwszy. Powtórzenie tego samego wyboru usuwa zmianę.
- Skilled Bombardier używa `Window(BeforeDrop)`. W fazie System kliknięcie `Device: speed -1`, a potem Trajectory Simulator, wystrzeliwuje bombę prostą 4. Po pełnym manewrze, jeśli ten statek nie wystawił urządzenia w tej rundzie, kliknięcie `Device: speed +1`, a potem Genius, zmienia zwykły zrzut prostą 1 na zrzut prostą 2. Trajectory Simulator działa wyłącznie w fazie System. Ładunek Captain Nyma pozostaje do jego osobnej decyzji przed detonacją.
- `AdjustDevice(change: Bank(Left))` jest osobną opcją `May` w `Phase(System, During)` z `limit: Unlimited`. Powtórzenie kliknięcia usuwa zmianę. Dla drugiego detonatora dodaj `second: true`. Najpierw rozliczamy zmiany szablonu i prowadnic, a na końcu zmianę prędkości. Przy parze Thermal Detonators można wybrać Speed −1 i LaunchFive w dowolnej kolejności dla tego samego żetonu. W obu przypadkach lot do przodu ma długość 4. Powtórzenie tej samej zmiany ją wyłącza (w menu pojawia się Clear), zmiana znaku zastępuje poprzedni wybór. `PaidSide` pobiera ładunek pilota dopiero przy udanym wystawieniu. Obie pozycje i koszty są sprawdzane przed pierwszym zrzutem. Pierwszy i drugi zrzut rozdziela `ResolveDevice(target: ship)`.
- `PlaceObstacle(kind: ElectroChaff, bank: Some(Right))` wystrzeliwuje chmurę. Pominięcie `bank` wybiera prostą 4. Dla `LooseCargo` i `SpareParts` pomiń `bank`. Szczególne przeszkody rozlicza wspólny silnik ruchu, zasłonięcia i skutków nałożenia. Blaze wystawia się automatycznie po ostatnim rzucie za Blazer Bomb.
- Kilka równoczesnych detonacji wymaga wskazania numeru żetonu przez `ResolveDevice(target: id)`. Właściciel może przed tym użyć kart reagujących na wcześniejszy wybuch. `DeviceRange` mierzy odległość do urządzeń, w tym chmury Electro-Chaff.
- `Event(DeviceDropped, This)` obejmuje też wystrzelenie. `FuseDevice` dokłada bezpiecznik do konkretnego urządzenia z tego zdarzenia. W tym samym oknie Cad Bane może przyznać czerwony dopalacz.
- Program żetonu bomby albo miny ma dokładnie jedną zdolność `Must` z `Event(Detonated, This)`, bez warunku, celu i kosztu. Rdzeń ustala zasięg, rozlicza bezpiecznik i wywołuje program osobno dla każdego statku w zasięgu wybuchu lub najeżdżającego na minę. `This` jest poszkodowanym statkiem. Jego właściciel wykonuje wymagany rzut. Wybór przeszkody dla Seismic Charge i wybór jednego z kilku statków pod miną obsługuje `ResolveDevice(target: id)`. Rozliczanie wybuchu dla zdalnych obiektów ma osobne kroki w `rules/devices.rs` (`remote_blast`).
- Zdarzenie `Event(NearbyDetonation, This)` powstaje przy detonacji w R0–1 od statku, także gdy mina działa na inny statek. Warunek `NearbyExplosive(This)` sprawdza obecność bomby lub miny w tym zasięgu. Przykład znajduje się w programie Rattled.
- `EvCount` zawiera liczbę jednostek przyjętych obrażeń albo liczbę zdjętych żetonów w zdarzeniu `TokenCleared`. Sprzątanie na koniec rundy ma osobne zdarzenia dla różnych rodzajów żetonów. Wzór rozliczenia kilku żetonów jednego rodzaju pokazują Overtuned Modulators.
- Przy `Event(Defended, This)` użyj `NumCmp(EvCount, Ge, N(1))`, aby sprawdzić, czy obrońca otrzymał obrażenia podczas tego ataku. Obrażenia na osłonach też się liczą. Utrata osłony jako koszt, zakryta karta rozdana bez obrażeń oraz samo trafienie bez obrażeń nie zwiększają tej liczby.
- `OpponentChoosesShips((side: Enemy, count: (2, 2)))` przekazuje wybór przeciwnikowi. Filtry nadal odnoszą się do właściciela zdolności. Jeżeli statków jest mniej, drugi gracz wskazuje tyle, ile ma. `ForEach(Targets, [Condition(AssignCopy, "mercilesspursuit", Each)])` przydziela osobną kopię każdemu wskazanemu statkowi. Program stanu pochodzi z eskadry właściciela ulepszenia.
- `NoRecurringForce` wyłącza odnawianie Mocy w fazie końcowej. Nadal działają kroki `Recover`. `NoSpend(Focus)` i `NoGreenSpend` blokują wydawanie żetonów przy zmianie kości i płatnościach kart. Żetony wciąż można zdjąć albo przekazać. Reguła bierna nie może sprawdzać kosztu wydania żetonu przez `CanPay`, aby nie powstała rekurencja.
- `FriendlyLocks(Defender)` zlicza przyjazne namierzenia obrońcy. `NoLockReroll` blokuje zwykły przerzut z namierzenia, pozostawiając koszty kart. `ActionFromUpgrade("Talent")` porównuje akcję z paskiem aktywnej strony ulepszenia.
- Obrót w ramach akcji to `PerformAction(ship: 1, action: RotateArc(Rear), difficulty: White)`. `GrantAction` może narzucić kolor i koszt `gain_on_attempt: Some(Tractor)`. Rezygnacja przed wyborem kierunku nie nalicza kosztu. Dopóki obowiązuje uprawnienie do obrotu, wybór kierunku przez ręczne menu wieżyczki także rozlicza tę akcję.
- Zdalny obiekt pochodzi z `ExtraKind::Remote`. Zakres i czas działania karty ulepszenia są oddzielne od efektu nałożenia żetonu. `DeployProbe` przyjmuje szablon prędkości 3 i prowadnice. Wszystkie dziesięć kombinacji mieści się w limicie `MAX_ABILITIES = 10`. `LaunchSwarm(None)` używa prostej 3, a `Some(Left)` i `Some(Right)` łuków 3. W `Event(Overlapped, This)` dla roju `This` oznacza statek, który wykonał ruch. Właściciel roju wskazuje zestaw prowadnic przez `Choose` i `AlignSwarm`. Na sondzie to właściciel statku rzuca, a `DamageRemote` obciąża sondę. Boje rozstawia `PlaceBuoy`. Karta Sensor Buoy Suite sprawdza `NearFriendlyBuoy(Each)` podczas wyboru celu.
- `DropCommando(team: ClanWren, front: false)` zrzuca żeton z tyłu statku. Wartość `front` wskazuje, które prowadnice żetonu przylegają do szablonu. `CommandoBank` pozwala zmienić szablon przed zrzutem. Zdarzenie `Overlapped` stosuje efekt z karty obiektu do każdego przykrytego wroga. Ruch i atak rozlicza rdzeń, z osobnymi ładunkami oddziału.
- W wyborze celu właściwego namierzenia lub zagłuszenia można włączyć `via_probe: true` przy `range`. Wtedy wystarczy zasięg od statku albo od jednej z jego przyjaznych sond. Wymóg łuku nadal dotyczy statku. `ViaProbe(Each, 1, 1)` sprawdza dodatkowy warunek zasięgu od sondy przy zagłuszaniu Echo. Pozostaw zwykły pomiar, gdy karta najpierw wybiera statek do innego efektu lub mierzy od innego wskazanego statku, np. Hondo albo ST-321.
- Ulepszenie reagujące na skutek bomby może użyć `Event(Detonated, Any(()))`. W programie Sabine Wren `This` to nosiciel załogi, `Ev` to statek dotknięty wybuchem, a `FriendlyBomb` sprawdza właściciela bomby. Gdy wybuch dotknął kilku statków, gracz po kliknięciu karty wskazuje jeden z nich. Każda opcja w `Choose` ma własny koszt `CardToken`, dzięki czemu nie da się ponownie wydać tego samego żetonu.
- Concussion Bombs mają osobne zdolności dla pełnej karty i trwającej serii zrzutów. Pierwszą uruchamia gracz. Drugą wykonuje silnik na początku fazy System, gdy na karcie pozostał jeden lub dwa ładunki i zrzut jest legalny. Przy detonacji `DealFacedown(This)` kładzie zakrytą kartę uszkodzenia z pominięciem osłon. Właściciel statku wybiera następnie między odkryciem uszkodzenia i przyjęciem żetonu strain.

Przypadki w `cases/devices.ron` zaczynają się od wystawienia urządzenia przez ulepszenie. `Devices([(ProtonBomb, 1, 0)])` sprawdza kolejno rodzaj, numer statku i liczbę bezpieczników wszystkich żetonów w grze. `DevicePosition(0, 0, -75500)` sprawdza współrzędne pierwszego żetonu w mikrometrach. `Obstacles(5)` liczy przeszkody nadal leżące na stole. Po cofnięciu wystawienia przyznane identyfikatory pozostają zajęte.

## Przypadek

Opcjonalne pole `obstacles` zawiera sześć krotek `("xws", x_mm, y_mm, kąt_w_stopniach)`. Pierwsza trójka należy do hosta, druga do gościa. Test wykonuje rzut o pierwszeństwo i rozstawia żetony na przemian w kolejności z listy przed przejściem do `phase`. Uwzględnij dodatkowy rzut przy numerowaniu dalszych rzutów. Wzorem są przypadki Blackout w `samples.ron`. Po deklaracji ataku użyj `Obstructed(true)` lub `Obstructed(false)`, aby sprawdzić wynik pomiaru.

Warunek `OnObstacle(This)` sprawdza zasięg 0 przeszkody. `ObstacleRange(who: This, min: 0, max: 1)` obejmuje też całe pasmo 1 od krawędzi płytki statku. Opcjonalne `kind: Some(Asteroid)` ogranicza pomiar do asteroid. `HasDie(Focus)` sprawdza aktualny wynik w oknie modyfikacji, podczas gdy `Rolled` odwołuje się do rzutu programu. `Lock(BreakAll(who: This))` usuwa namierzenia wykonane przez statek i namierzenia na niego. Dotyczy też własnych namierzeń przeszkód.

```ron
{
    "pilots.majorvonreg": [(
        name: "vonreg: strain in bullseye",
        ships: [                                   // najpierw host, potem gość; id 1, 2, ...
            (owner: Host, at: (0, 0), pilot: Some("pilots.majorvonreg")),
            (owner: Guest, at: (0, 140)),          // mm; host kursem +Y, gość naprzeciw
            (owner: Guest, at: (100, 140)),
        ],
        phase: Some(System),                       // SetPhase z rozstawienia; brak = rozstawienie
        steps: [
            Do(Host, UseCardAbility(ship: 1, card: Pilot, ability: 0)),
            Deny(Host, AbilityInput(input: Ships([3])), OutOfRange),
            Do(Host, AbilityInput(input: Ships([2]))),
            Do(Host, AbilityInput(input: Option(1))),
        ],
        expect: [Tokens(2, Strain, 1), Waiting(None)],
    )],
}
```

- Statek: `owner`, `at`, `pilot` (klucz programu), `upgrades: [(key: "upgrades.<xws>" albo nazwa bez programu, slot, charges, dual)]`, `initiative` (3), `hull` (3), `shields`, `charges`, `force`, `attacks` (`["Front Arc"]`), `tokens`.
- Kroki: `Do(gracz, akcja)`, `Deny(gracz, akcja, powód AbilityDeny)`, `Fail(gracz, akcja)` (inny błąd), `Roll(gracz, RollSpec)` (uczciwy rzut w trzech krokach: rzut z karty `Ability(color: Red, count: 1)`, obrażenia `Damage(ship: 2, hits: 1, crits: 0)`), `Commit(statek, manewr)` (zakryta tarcza), `Reveal(statek, manewr)` (tarcza zakryta i odsłonięta), `Waiting(gracz)` (kontrola w trakcie).
- Oczekiwania: `Tokens(statek, żeton, liczba)`, `Counter(statek, licznik, wartość)`, `Waiting(Some(Guest))`, `Condition(statek, "xws")`, `CardTokens(statek, karta, żeton, liczba)`, `Phase(faza)`.
- `on` określa statek objęty regułą. `This` oznacza źródło, `Affected` odbiorcę, a `Each` element zbioru. `per` mnoży wartość przez wynik wyrażenia. W ataku dodatnie i ujemne zmiany kości sumują się przed ograniczeniem wyniku do 0–6. `RangeBonus` z wartością 0 wyłącza premię dla odbiorcy, z wartością dodatnią pozwala ją naliczyć na odpowiednim zasięgu. `NoDiceMods` dotyczy strony modyfikującej. `MustTargetClosest` porównuje pasma dostępne dla wybranej broni, uwzględniając wymagania i ograniczenia dodatkowego ataku. Przy remisie wybiera gracz.
- `ActWhileStressed(Boost)` i `ActWhileStressed(BarrelRoll)` dotyczą ruchów wykonywanych jako akcje. `AnyActionWhileStressed` obejmuje też akcje z kart. `ActionColorFrom(Reinforce, White, Red)` zmienia tylko białe wzmocnienie. `ActionColor` działa na dowolny kolor. Oba uwzględniają kolor narzucony przez `GrantAction`.
- `IgnoreObstaclesMoving(Some(Asteroid))` (Notched Stabilizers) pozwala przejść przez asteroidę lub na niej wylądować bez skutków przeszkody i bez utraty kroku akcji. `IgnoreObstaclesMoving(None)` (Dash Rendar) obejmuje wszystkie przeszkody. Oba zachowują kontakt dla zdarzeń po ruchu oraz ograniczenia ataku i namierzania po ruchu. `RepositionAcrossObstacles` (Q7 Astromech) pozwala wykonać beczkę lub dopalacz, a następnie rozlicza zwykłe skutki przeszkody.
- Dla `CoordinateRange` i `LockRange` wybrany statek jest dostępny jako `Each`. Miarka pokazuje przerywany obrys dla warunku `HasAction(Each, Calculate)` niezależnie od obecności celów. `NoLockAtOne` wyklucza dokładnie pasmo 1 również przy `Lock(Acquire(...))`. Zachowuje dotychczasowe namierzenie, jeśli karta nie może zdobyć nowego.
- W przypadku testowym `PerformAction(ship: 1, action: Reposition(Boost(bearing: Straight, direction: None, speed: 1)), difficulty: Red)` sprawdza czerwoną akcję. Nieudana próba blokuje powtórzenie i zużywa koszt, ale nie otwiera momentu `ActionPerformed`. Poza przyznaną akcją ręczne `ExecuteActionMove` służy wyłącznie do przesunięcia.
- `Initiative` ustala wartość od 0 do 7 w kolejce i porównaniach. `EngageInitiative` zmienia wyłącznie krok walki. W `Timed` mnożnik `per: Some(Initiative(This))` pobiera wartość w chwili użycia karty.
- `DialDifficulty` sumuje zmiany o `value` stopni z uszkodzeniem silnika. Przykład R4 to `(hook: DialDifficulty, value: -1, cond: Maneuver(speed: Some((1, 2)), advanced: Some(false)))`. `DialColor(from: Some(Red), to: White)` obniża czerwony o stopień. Bez `from` ustawia kolor bazowy. Filtry obu reguł sprawdzają wydrukowany manewr, a `bearing` w `DialColor` dotyczy manewrów podstawowych. Fiolet pozostaje bez zmian. Zdarzenie odsłonięcia otrzymuje wynik zmian, a wykonanie uwzględnia też przymusowe zamiany.
- Reguły bierne inicjatywy pilota nie mogą odczytywać inicjatywy. One oraz reguły tarczy nie mogą sprawdzać koloru w `Revealed`. Dla wszystkich trzech rodzajów reguł i `ActionBarAdd` wykluczono `HasAction`. Dotyczy to również filtrów celów i mnożników.
- Statek testowy może zawierać `dial` z parami `maneuver` i `difficulty`. Oczekiwania `Dial(1, [Blue, White])` sprawdzają kolory w kolejności wpisów. `Initiative(1, 4)` sprawdza wartość pilota, a `Queue(1, 7)` jego pozycję według inicjatywy.
- Na karcie z `ExtraEngageStep` okno `AtInitiative(n)` wymaga pasującego aktywnego kroku. Po `BonusAttack` kolejne kroki tej samej gałęzi wykonują się tylko po ataku. Rezygnacja pomija je. Przypadek testowy może podać `ship_ability` i `pilot_name` oraz użyć `Dice(czerwone, zielone)` podczas ataku.
- Atak w przypadku (krok P.13.3): `Do(Host, Engage(ship: 1, target: 2, weapon: Card(card: 0)))`, `Roll(Host, Attack(count: 3))`, ścianki ustawiane `Do(Host, SetDieFace(roll: 1, die: 0, face: Focus))` (rzuty numerowane od 1), `Do(Guest, EndDiceStep)`, "Apply damage" `Roll(Guest, Damage(ship: 2, hits: .., crits: ..))`, przerzut z karty `Roll(Host, ModReroll(source: Card(card: Upgrade(0), ability: 0), dice: [1]))`; broń ulepszenia `attack: Some((arc: "Front Arc", value: 4, min_range: 2, max_range: 3, ordnance: true, requires: (lock: true, focus: false, calculate: false), charge_cost: 1))`; oczekiwania `Faces(rzut, [Hit, ..])`, `Attacks(statek, liczba ataków w rundzie)`.
- Pola przypadku: `extras: [(Host, "fearfulprey")]` (karty stanu eskadry; program z `conditions.<xws>`), statek `agility` (2).
- Każdy przypadek: co najmniej jedno użycie i jedna odmowa (moment, cel, gracz).

## Rozstawienie, rezerwa i ruch w wersji 25

- `BeforeForces` wymaga fazy Setup przed wystawieniem pierwszego statku. `AfterForces` wymaga rozstawienia przeszkód i zakończenia wystawiania statków. `Hyperspace Tracking Data` stosuje `ChooseNumber` i `Timed` do zmiany inicjatywy do końca fazy. Obowiązkowy przydział żetonów wywołuje osobny program przy wyjściu z Setup.
- Po kliknięciu karty Tobiasa Becketta właściciel może raz przeciągnąć także przeszkodę rozstawioną przez drugą stronę. Uprawnienie `RelocateObstacle` wygasa przy zatwierdzeniu pozycji. Pierwotne położenie zostaje w stanie, aby można było zweryfikować rozstawienie załogi Boba Fett i cofnąć przemieszczenie.
- Dla `Event(Deployed, This)` pole `EvOther` oznacza nosiciela, a `CarrierLock` sprawdza migawkę jego namierzeń. W momencie `ManeuverExecuted` warunki `Deployed` i `CrossedObstacle` opisują dany manewr. Przykłady to Pursuit Craft i Margsabl Closure. Nie wolno uznać samego przyznania manewru za udane wykonanie.
- `Fleeing` i `WithdrawAtEdge` obsługują Moralo Evala. Właściciel klika kartę przed przejściem do kolejnego kroku zamykającego moment. `WouldBeDestroyed` pozwala rozliczyć kartę Tela przed powstaniem zdarzenia zniszczenia. Zarówno `WithdrawPlayerEdge`, jak i `WithdrawAtEdge` używają tej samej walidacji wejścia na stół. Stan `itstheresistance` ma oddzielne ograniczenia.
- `ShareIgPilot` umieszcza kopie programów pozostałych pilotów z tytułem IG-2000 na karcie odbiorcy już przy wstawianiu eskadry. Źródłem kopii zawsze jest program pilota. Warunek `LinkedIg` wymaga obecności dawcy na stole. Kolejność indeksów pozostaje stała po jego usunięciu.
- `Window(ReplaceAction(Lock))` i `ReplacingAction` ograniczają premię Huntera lub Homing Beacon do konkretnej próby namierzenia. `LocksOnlyBeyondThree` zmienia dozwolony zasięg do końca rundy. `CannotBeLocked` obejmuje także namierzenia przyznawane przez kartę.
- `Reposition(Cloak)` oznacza wyjście z maskowania. Gracz wybiera kierunek i wyrównanie. Sensor Scramblers usuwa też żeton po nieudanej próbie. W fazie System użycie wyjścia z maskowania i użycie urządzenia dzielą limit.
- Testy programów uruchom przez `cargo test -p icewing-pack --test ability_cases`. Dla reguł obejmujących kilka obiektów sprawdź też próby w `icewing-core/src/rules_tests`. W przypadku zmiany stanu zawieszonego pomiędzy decyzją a rzutem sprawdź `cargo test -p icewing-cli --test device_resume`.

### Warianty akcji i testy kart XWA

- `Window(ReplaceAction(Boost))` pozwala kliknąć kartę podczas własnego kroku akcji lub w ramach zgodnego `GrantAction`. Wybór zastępuje zwykłą akcję. Przy rezygnacji pozostaje pierwotne uprawnienie. Filtry `TurnBoost`, `LongReposition(BarrelRoll)` oraz `BoostAlong(Some(Left))` sprawdzają szablon bez podglądu pozycji końcowej.
- Po `GrantAction` warunek `AttemptedAction` uwzględnia również nieudaną próbę, `GrantedAction` wymaga sukcesu, a `GrantedOffBar` dodatkowo sprawdza brak akcji na pasku. Zdarzenie `ActionFailed` obejmuje zablokowany ruch i nieudane akcje scenariusza. `ActedStressed` sprawdza stres sprzed rozliczenia koloru akcji.
- `AdjacentSpeed(This)`, `FasterBasic(This)` i `Navigate(This)` zmieniają odsłoniętą tarczę. `Timed` z `ManeuverSwap` lub `SegnorSwap` zmienia tylko wykonanie manewru. `RevealedDial` sprawdza manewr na odsłoniętej tarczy, a `Heading` kurs po ruchu. `UpgradeFlipped(1, 0, true)` oczekuje strony B pierwszego ulepszenia statku 1.
- Gdy przed neutralizacją `DiceChange`, `DiceCancel`, `DieResult` albo pożyczony żeton dotyczą tylko części pasujących kości, przebieg zatrzymuje się na `Wait::Dice`. W przypadku testowym wpisz np. `Do(Host, AbilityInput(input: Dice([1])))` dla drugiej kości. Indeksy liczymy od zera w aktualnym rzucie. Kości o identycznych ściankach mogą mieć inną historię przerzutu. Jeżeli efekt obejmuje wszystkie pasujące kości, przebieg przechodzi dalej bez dodatkowego wyboru. Po rozpoczęciu rozliczania wyników silnik operuje już na licznikach trafień, krytyków i uników.
- `RerollRequired(min: 1, max: 1)` wymaga przerzutu wskazanej liczby kości po kliknięciu karty. Para `127, 127` oznacza wszystkie kości dopuszczone do przerzutu. `RollBy` pozwala wskazać właściciela rzutu. Pole przypadku `seed_counter` ma domyślną wartość zero i pozwala powtórzyć rzadkie wyniki bez ręcznej zmiany ścianek.
- `TwoLocks` zachowuje drugie namierzenie. Przykład R3 Astromech pokazuje obowiązkowy wybór nadmiarowego namierzenia do zerwania. Wskazanie przeszkody lub urządzenia wymaga pola `objects: true`.

## Tarcze i wyposażenie w wersji 26

- `InspectDial(Target(0))` prosi właściciela o pokazanie tarczy związanej z wcześniejszym zobowiązaniem. W przypadku Cassiana `GuessDial` poprzedza pokazanie, a `ResetOnMatch` udostępnia właścicielowi decyzję o zmianie własnego manewru dopiero po trafnej deklaracji. Przykłady z przeplatanym cofaniem są w `rules_tests/dial_peek.rs`.
- Po `ChooseCard` użyj `AssignUpgrade(Target(0))` do przekazania wybranego talentu lub ulepszenia Illicit. Przy wymianie dwóch ulepszeń `StoreCard` zachowuje pierwszą pozycję przed drugim `ChooseCard`, a `ExchangeIllicits` zamienia obie pozycje wraz z ich stanem. Sprawdź `Equipment`, liczniki pośrednie i zwrot po dwunastej rundzie. Wybór celu musi zawierać warunek strony, odległości i rodzaju wyposażenia z karty.
- Razor Crest dostaje katalog `illicit_options` z danych importu. `StashIllicit` przyjmuje zobowiązanie, a `RevealIllicit` sprawdza jego otwarcie. W scenariuszach RON używaj `Stash(Host,"contrabandcybernetics")` i `Unstash(1)`. W skryptach GUI i CLI służą do tego `AssignSecret("contrabandcybernetics")` i `RevealCondition`.
- `cargo test -p icewing-pack --test ability_cases` sprawdza też, czy wszystkie deklaracje obsługuje interpreter. `check-abilities --list` wypisuje osobno wpisy poza Standard i uzasadnienie każdego `None`. Dla zachowań natywnych sprawdź test reguły lub importu. Samo rozpoznanie programu nie potwierdza wszystkich rozstrzygnięć.
