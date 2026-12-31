# Fakty z zasad X-Wing (XWA) dla automatów - krok 10c.0

Pierwsze sprawdzenie 29 listopada 2026. Aktualizacja 26 grudnia 2026 obejmuje komunikat o RRG, XWA 50P 2.2, pięć misji Standard oraz rozstawienie i skutki przeszkód.

## Źródło

- Strona X-Wing Alliance (XWA, społeczność): https://www.xwing.life/rules . Zakładka "Rules" oferuje: Rulebook v1.1.1, **Rules Reference v1.4.6**, Errata v1.8.2.
- Użyty dokument: `https://www.xwing.life/rules/rules-reference-v1.4.6.pdf` (okładka: "version 1.4.6 Effective 09/15/2023", Atomic Mass Games, ten sam plik co `SWZ_RulesReference_v1.4.6-1.pdf` na stronie AMG: https://www.atomicmassgames.com/xwing-docs/). Skrót poniżej: **RR** (hasła glosariusza podaję wielkimi literami jak w dokumencie).
- Pomocniczo: Rulebook v1.1.1 (`https://www.xwing.life/rules/rulebook-v1.1.1.pdf`), sekcja "Setup" i podsumowanie rundy. Errata v1.8.2 dotyczy tylko kart (sprawdzone: nic o rundzie, stresie, pierwszym graczu).
- Ponowne sprawdzenie 2026-11-29 (krok 10c.F0): strona xwing.life/rules i strona AMG (atomicmassgames.com/xwing-docs) oferują nadal tylko RR v1.4.6 (wrzesień 2023), Errata v1.8.2 (sierpień 2023) i Rulebook (v1.1.1, listopad 2023); nowszych wersji nie ma. Errata v1.8.2 to wyłącznie poprawki kart (sprawdzone grepem: nic o żetonach, przeszkodach, walce). Używane skróty: **RR** = Rules Reference v1.4.6, **RB** = Rulebook v1.1.1.
- [Komunikat XWA z 20 grudnia 2026](https://oab7cmlczg0okrdz.public.blob.vercel-storage.com/news/RRG%20and%20rules%20changes%20preview%20-Dec.20th.2026.pdf) rozdziela dwa terminy. Ograniczenia pilota i słowa kluczowego w eskadrze obowiązują od razu. Dopiero publikacja pierwszego XWA RRG wyłączy po SLAM czerwoną akcję za najechanie na wroga. Na 26 grudnia [strona z zasadami](https://www.xwing.life/rules) nadal odsyła do RR 1.4.6. Test `xwa_enemy_overlap_after_slam_allows_one_red_bar_action_until_new_rrg` opisuje obowiązujące zachowanie.
- Klon modu (`ref\TTS_X-Wing2.0`) nie był potrzebny do tych faktów.

## Wynik zgodności z założeniami planu (skrót)

| Założenie | Wynik |
|---|---|
| Z7 pierwszy gracz co rundę po tarczach | ZGODNE (wynik rzutu, nie wybór) |
| Z7 remis inicjatywy: pierwszy gracz przed drugim, w aktywacji i w walce | ZGODNE (także w fazie System) |
| Z8 aktywacja rosnąco, walka malejąco | ZGODNE |
| Z9 czerwony daje 1 stres po wykonaniu | ZGODNE (naliczany w kroku Check Difficulty, także przy ruchu częściowym) |
| Z9 "czerwony przy stresie nie jest blokowany" (10c.1, uwaga przy tabeli) | **ROZBIEŻNE**: ze stresem czerwony nie wykonuje się, tylko biały prosty [2] |
| Z9 niebieski zdejmuje 1 stres | ZGODNE (plus żetony strain i deplete) |
| Z9 fioletowy wymaga i zabiera 1 Moc | ZGODNE; brak Mocy: wykonuje się biały prosty [2] zamiast fioletowego |
| Z10 odnawianie w fazie końcowej o `recovers`, nie ponad start | ZGODNE, z trzema uzupełnieniami: Moc się nie sumuje, są karty z ujemnym odnawianiem, żetony okrągłe znikają przed odnawianiem |

## 1. Kolejność faz rundy i faza końcowa

- ROUND: runda ma pięć faz po kolei: 1. Planning, 2. System, 3. Activation, 4. Engagement, 5. End. Cytat: "A single round consists of five phases resolved in the following order".
- Faza końcowa (END PHASE), kolejność kroków: (1) zdolności "na początku fazy końcowej", (2) zdolności "podczas fazy końcowej", (3) usunięcie wszystkich okrągłych żetonów ze wszystkich statków (najpierw zielone, potem pomarańczowe), (4) karty z symbolem odnawiania odzyskują ładunki, karty z ujemnym symbolem je tracą. Cytat kroku 4: "Each card with a recurring charge icon recovers that many charges."
- Po fazie końcowej sprawdza się warunki zwycięstwa, jeśli gra trwa, zaczyna się kolejna Planning Phase.
- Zgodność: zgodne z założeniami. Uzupełnienie dla 10c.1: żetony okrągłe (zielone: focus, evade, calculate, reinforce; pomarańczowe: jam, disarm, **tractor**) są zdejmowane w fazie końcowej PRZED odnawianiem. Stres, strain, deplete, ion, namierzenie (czerwone, rombowe), peleryna (niebieska, rombowa) i ładunki nie są okrągłe i nie znikają. **POPRAWKA (P3, 2026-11-29):** wcześniejsza wersja tego punktu mówiła, że tractor nie znika; to pomyłka. RR, TOKENS: "Green and orange tokens are removed during the End Phase" (oba okrągłe), a RR, TRACTOR: "A tractor token is a orange token". Żeton promienia ściągającego znika w fazie końcowej (jak w FlyCasual, TRB-6). Dodatkowo RR, DISARMED: "circular, orange token and is removed during the End Phase". Statek w rezerwie też zdejmuje okrągłe żetony i odnawia (RR "Reserve").
- Źródło: RR, hasła ROUND i END PHASE; RR, Charge ("Recurring Charges").

## 2. Pierwszy gracz i remisy inicjatywy

- Kto i kiedy: PLANNING PHASE. Po przypisaniu tarcz wszystkim statkom gracze rzucają trzema kośćmi ataku. Cytat: "Each player rolls three attack dice. The player with the most [wynik] results is the first player." Remis: kolejno porównuje się dwa następne rodzaje wyników; nadal remis: rzut od nowa. "This roll cannot be modified by game effects." **POPRAWKA (2026-11-29, odczyt ikon z renderu RR p. 16 i RB):** kolejność porównania to najpierw KRYTYKI (a), potem SKUPIENIA (b), potem TRAFIENIA (c); wcześniejsze "trafienia, krytyki, focus" było błędne. Tak samo w setupie (RR SETUP, krok 2). W ICE-Wing rzut idzie przez losowanie `fair.rs`, więc kolejność porównania ma znaczenie tylko dla dokładnego odwzorowania zasady.
- Znacznik pierwszego gracza (PLAYER ORDER): "The First Player marker is passed to the First Player every round". Rzut jest więc co rundę i zwycięzca nie wybiera niczego (nie ma "wyboru, kto zaczyna"). Faza planowania kończy się dopiero po rzucie: "The phase ends after players roll to determine player order." Do rzutu można jeszcze zmieniać tarcze.
- Pierwszy rzut istnieje też w setupie (Determine Player Order, RR "SETUP"/Rulebook): wynik ustala kolejność rozstawiania, potem znacznik wędruje co rundę.
- Remisy inicjatywy (ten sam poziom inicjatywy u obu graczy), w trzech fazach:
  - System: "player order is used to determine the sequence. The first player resolves any abilities of their ships" najpierw (RR SYSTEM PHASE).
  - Aktywacja: "The first player activates all of their ships with that initiative value in any order" i dopiero potem drugi gracz (RR ACTIVATION PHASE).
  - Walka: "The first player engages all of their ships of a given initiative before the second player" (RR ENGAGEMENT PHASE).
  Własne statki o tej samej inicjatywie gracz porządkuje dowolnie, ale kończy jeden statek przed następnym.
- Kierunek: System i Aktywacja rosnąco ("starting with the ship with the lowest initiative"), Walka malejąco ("starting with the ship with the highest initiative").
- Walka: zniszczone statki są usuwane dopiero po tym, jak wszystkie statki o tej samej inicjatywie zaatakowały (ogień jednoczesny; RR ENGAGEMENT PHASE i "Simultaneous Fire"). Uwaga dla 10c.1: remis inicjatywy NIE oznacza, że statek drugiego gracza o tej samej inicjatywie jest wyeliminowany przez pierwszego przed jego atakiem.
- Zgodność Z7 i Z8: ZGODNE. Zmiany niepotrzebne.
- Źródło: RR, hasła PLANNING PHASE, PLAYER ORDER, ACTIVATION PHASE, ENGAGEMENT PHASE, SYSTEM PHASE; Rulebook, Setup (krok 2 "Determine Player Order").

## 3. Manewr czerwony: stres i czy wolno go wykonać ze stresem

- Naliczanie: ruch statku, a potem krok Check Difficulty. Cytat: "if the maneuver is red, the ship gains one stress token" (RR MANEUVER, krok 2 "Check Difficulty"; powtórzone w DIFFICULTY).
- Zakaz: "A stressed ship cannot execute red maneuvers or perform actions." (RR STRESS i DIFFICULTY). Co się dzieje zamiast tego: statek ze stresem, który ma wykonać czerwony manewr, wykonuje "stress maneuver", czyli biały prosty [2] ("white [2 straight]"). Cytat: "the ship executes a stress maneuver instead" (RR ACTIONS/STRESS) oraz w MANEUVER: "performs a white [2 ] maneuver instead". Ruch jest biały, więc nie daje drugiego stresu.
- Moment decyzji: po odsłonięciu czerwonego manewru zdolności zmieniające manewr nadal mogą działać; dopiero jeśli po nich manewr wciąż jest czerwony, statek wykonuje biały prosty [2] (RR STRESS).
- Zmiany trudności: "If an effect increases the difficulty of a maneuver, blue increases to white, and white increases to red." (RR DIFFICULTY); czerwony nie rośnie, niebieski nie maleje; fioletowy nie zmienia się nigdy.
- Forma ruchu bez tarczy: gdy gracz zapomni ustawić tarczę, statek dostaje stres, po czym wykonuje biały prosty [2] (RR PLANNING PHASE, ostatni punkt).
- Zgodność: Z9 "czerwony manewr daje 1 stres po wykonaniu" ZGODNE. Zdanie w 10c.1 ("Czerwony manewr przy stresie nie jest blokowany") jest **sprzeczne z zasadą**: powinno być "ze stresem czerwony manewr jest zastępowany białym prostym [2], bez nowego stresu". Do zmiany w `rules.rs` (tabela 10c.1, wiersz czerwony): rozważyć, czy automat ma tylko pilnować (ostrzeżenie/blokada "red maneuver while stressed") czy sam podstawiać manewr. Ponieważ karty łamią tę regułę, a zakaz podpowiadania dotyczy tylko pytań, najbezpieczniej: akcja ruchu czerwonego ze stresem jest blokowana z komunikatem "stressed: red maneuver replaced by white 2 straight", a gracz wybiera ruch (decyzja do podjęcia w 10c.1).
- Źródło: RR, hasła MANEUVER, DIFFICULTY, STRESS, PLANNING PHASE.

## 4. Manewr niebieski: zdjęcie stresu

- Cytat: "if the maneuver is blue, the ship removes one stress token and one strain token and one deplete token." (RR MANEUVER, Check Difficulty; strona STRESS: "removes one stress token while it executes a blue maneuver").
- Zdejmuje się 1 stres (jeśli jest) i po 1 żetonie strain i deplete. Żeton stresu nie jest okrągły i nie znika sam w fazie końcowej; stres zdejmuje tylko niebieski manewr albo zdolność.
- Zgodność Z9 (niebieski zdejmuje 1 stres): ZGODNE. Uzupełnienie: strain i deplete też schodzą (jeśli 10c.1 ma te żetony w modelu, dopisać; jeśli nie, pominąć). Pytanie otwarte 17 w PLAN.md ("niebieski zdejmuje stres") rozstrzygnięte: tak.
- Źródło: RR, MANEUVER, DIFFICULTY, STRESS.

## 5. Manewr fioletowy: koszt Mocy i brak Mocy

- Koszt: "If it is purple, the ship must spend 1 [Moc] as a cost to execute the maneuver." (RR DIFFICULTY i MANEUVER, krok Check Difficulty; ikona Mocy w PDF zgubiona, hasło mówi o "Force charge"). Wydaje się 1 aktywny ładunek Mocy karty statku (nawet gdy statek jest ze stresem? zasady o tym nie mówią; fioletowy to nie czerwony).
- Brak Mocy: cytat "If a ship with no active [Moc] attempts to perform a purple maneuver, it executes a stress maneuver instead." (RR ACTIONS/STRESS). Skutek jak przy czerwonym ze stresem: biały prosty [2], bez wydania Mocy.
- Fioletowy nie daje ani nie zdejmuje stresu. Jego trudność nie może zostać zwiększona ani zmniejszona, a niefioletowa nie może stać się fioletowa; zdolność może "traktować" manewr jako fioletowy (RR DIFFICULTY).
- Fioletowa AKCJA to osobna sprawa: koszt 1 Mocy "to attempt to perform", płacony także przy nieudanej akcji (RR ACTIONS; FAQ w RR).
- Zgodność Z9 (fioletowy wymaga i zabiera 1 Moc): ZGODNE. Uzupełnienie: brak Mocy to nie "blokada ruchu", tylko zastąpienie biały prosty [2] (patrz p.3).
- Źródło: RR, DIFFICULTY, MANEUVER, ACTIONS.

## 6. Odnawianie ładunków i Mocy

- Moment: wyłącznie w fazie końcowej, krok 4 (po usunięciu okrągłych żetonów). Cytat (CHARGES, Recurring Charges): "each card with a recurring charge symbol recovers one charge per recurring charge symbol."
- O ile: o liczbę symboli odnawiania na karcie ("per recurring charge symbol"), nie ponad limit: "A card cannot recover a charge if all of its charges are on their active side." Start gry: każda karta ma wszystkie ładunki aktywne.
- Ładunki bez symbolu odnawiania (nieodnawialne) nie odnawiają się same, tylko zdolnościami.
- Moc (Force Charge): statek ma pojemność Mocy z karty statku plus karty ulepszeń. Symbole odnawiania Mocy NIE sumują się: "the recurring charge symbols do not stack"; statek odnawia tyle Mocy, ile ma NAJWIĘKSZA liczba symboli odnawiania wśród kart dających pojemność. Ładunki Mocy leżą na karcie statku, nie na ulepszeniu. W danych (`recovers`) trzeba więc liczyć odnawianie Mocy na statek (maksimum z kart), a nie na kartę.
- Ujemne odnawianie: TAK, są karty z "negative recurring charge symbol": w fazie końcowej karta TRACI tyle ładunków ("loses one charge per negative recurring charge symbol"). Dla `recovers` w danych: wartość może być ujemna; spadek nie schodzi poniżej 0.
- Tarcze (Shield): odnawiają się w fazie końcowej tylko u statków huge ("only huge ships have recurring shield symbols"); zwykłe statki nie. Statek w rezerwie też odnawia ładunki.
- Zgodność Z10: ZGODNE (faza końcowa, o `recovers`, bez przekroczenia startu). Zmiany: (a) Moc liczona jako maksimum po kartach statku, nie suma; (b) obsłużyć ujemne `recovers`; (c) okrągłe żetony schodzą przed odnawianiem (kolejność nie ma znaczenia dla wyniku, ale ma dla log/UI).
- Źródło: RR, CHARGES (Recurring Charges, Negative Recurring Charges, Force Charge, Shield), END PHASE.

## 7. Stres i Moc a ruch częściowy (najechanie na statek)

- **Tallon Roll**. Gracz wybiera ustawienie przy wykonaniu manewru, także gdy wynika on z zamiany przez kartę. Jeśli dowolna z trzech pozycji pozwala wykonać pełny manewr, trzeba wybrać wolną pozycję. Dopiero gdy wszystkie trzy nachodzą na inne statki, wykonuje się częściowy zwykły skręt bez końcowego obrotu. Kolor pozostaje kolorem wykonywanego manewru. [RR 1.4.6, BEARING i FAQ na s. 36](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf#page=36).
- Zasada: statek, który najechał na inny statek, wykonuje manewr częściowo (cofa się wzdłuż szablonu). Cytat: "Even if a ship partially executes a maneuver, it is still treated as having executed" manewr o podanej prędkości, kierunku i trudności (RR OVERLAP).
- Kolejność: stres/koszt naliczany jest w kroku Check Difficulty, który następuje PO ruchu, także częściowym ("Then, after the Check Difficulty step, it suffers an effect based on what ship it overlapped"). Czerwony częściowo wykonany daje 1 stres, niebieski zdejmuje 1, fioletowy kosztuje 1 Moc.
- Dodatkowo po najechaniu: statek pomija krok Perform Action; najechanie na swój/sojuszniczy statek: rzut kością, przy trafieniu/krytyku 1 obrażenie; najechanie na wrogi: bez stresu może od razu wykonać jedną z dwóch akcji z paska akcji jako czerwoną: **skupienie (focus) albo kalkulacja (calculate)**. **POPRAWKA (P4, 2026-11-29):** wcześniejsze "focus lub lock" było błędne; ikona z renderu RR p. 16 to oko i koło kalkulacji (to samo co w haśle CALCULATE), a nie celownik namierzenia. Cytat: "may immediately perform a [focus] or [calculate] action from its action bar, treating the action as red". Akcja jest opcjonalna ("may"), przysługuje tylko bez stresu, tylko jedna ("cannot perform any additional actions"); statek pomija też zwykły krok akcji. FlyCasual (COL-3) zgodny. To osobny skutek, poza zakresem automatów 10c.1.
- Zgodność Z9 ("także przy ruchu częściowym"): ZGODNE. Zasada ma też to samo dla najechania na przeszkodę i ruchu przez statek (brak skutku).
- Liczą się statki nachodzące na pełną pozycję końcową. Jeśli wśród nich jest własny, gracz rzuca jedną czerwoną kością. Zarówno trafienie, jak i krytyk dają jedno zwykłe obrażenie. Pozostałe statki napotkane przy cofaniu zmieniają pozycję, nie rodzaj skutku. Wylot po manewrze rozliczamy według FLEE, próbę SLAM poza matą według FAIL.
- Źródło: RR, OVERLAP, MANEUVER (Check Difficulty).

Decyzja graczy z 28 grudnia 2026. Przy otwartym kroku akcji gracz wykonuje akcję lub wybiera **Skip action**. Do tego czasu kolejny statek nie zaczyna aktywacji, również przy remisie inicjatywy. Dotyczy to także rezygnacji z czerwonej akcji po najechaniu na wroga. Osobna akcja przyznana przez kartę ma własne okno. Gdy zasady pomijają cały krok akcji, gracz rozpatruje tylko obowiązkowe skutki.

Wersja 0.3.0 wyznacza miejsce zatrzymania w ostatnim promilu ruchu częściowego z dokładnością do siatki pozycji i kątów. W pomiarze statek–statek styk obejmuje prowadnice i tolerancję kwantyzacji 2 µm. Lista statków pod pełną pozycją manewru służy do skutków najechania. Po wycofaniu fizyczny styk może dotyczyć innego statku. Przy zwykłych pomiarach zasięgu oraz przy liczeniu celów misji nadal używamy samej płytki.

## 8. Walka: kroki ataku (RR, hasło ATTACK, s. 5)

- Statek angażuje się raz w fazie walki i wykonuje najwyżej jeden atak standardowy ("Each ship may perform one standard attack"). Kroki po kolei:
  1. **Declare Target**: (a) pomiar zasięgu do wrogów i łuków, (b) wybór broni (główna albo specjalna), (c) wskazanie obrońcy (musi spełniać wymagania broni), (d) **zapłata kosztów ataku** (np. ładunek, namierzenie) jeszcze przed rzutem. Brak celu albo brak kosztu: wybór innej broni albo rezygnacja z ataku. Broń główna: zasięg ataku 0-3, bez kosztu. Zasięg ataku liczony od najbliższego punktu atakującego do najbliższego punktu obrońcy leżącego w łuku ataku.
  2. **Attack Dice**: (a) liczba kości = wartość ataku, potem modyfikatory (premia zasięgu, efekty), potem limity; zawsze min. 0, maks. 6; rzut; (b) modyfikacje kości ataku (kolejność w p. 9).
  3. **Defense Dice**: (a) liczba kości = zwrotność, potem modyfikatory (premia zasięgu, przesłonięcie przeszkodą, efekty), min. 0, maks. 6; rzut; (b) modyfikacje kości obrony.
  4. **Neutralize Results**: najpierw pary unik + trafienie, potem pary unik + krytyk (anulowane). Trafienie, jeśli zostaje co najmniej jedno trafienie albo krytyk; inaczej pudło i krok 5 jest pomijany.
  5. **Deal Damage**: najpierw 1 obrażenie zwykłe za każde nieanulowane trafienie, potem 1 obrażenie krytyczne za każdy nieanulowany krytyk.
  6. **Aftermath**: zdolności "po ataku" w kolejności: (a) obrońca (bez bonusowych ataków), (b) atakujący (bez bonusowych), (c) obrońca z bonusowym atakiem, (d) atakujący z bonusowym atakiem. Bonusowy atak: najwyżej jeden na rundę na statek.
- Cytat dla kroku 4: "pairs of attack and defense dice neutralize each other" (RR ATTACK). Liczby kości nie można dobrowolnie zmniejszyć ("cannot choose to roll fewer dice").
- Kości (sprawdzone 2026-12-02, krok 12b.0; w tekście RR/RB brak opisu ścianek): kość ataku ma 8 ścianek: **3 trafienia, 1 krytyk, 2 skupienia, 2 puste**; kość obrony 8 ścianek: 3 uniki, 2 skupienia, 3 puste. **POPRAWKA:** wcześniejszy opis z dwoma krytykami i jedną pustą (z pamięci) był błędny. Źródła: FlyCasual `Assets\Scripts\Model\Board\Dice\DiceRoll.cs:13-45` (`PossibleSides`: atak Crit, 3x Success, 2x Focus, 2x Blank; obrona 3x Success, 2x Focus, 3x Blank) oraz tekstury z modu `pack\media\dice\RedDice.jpg` (3 pełne wybuchy, 1 wybuch obrysowany, 2 oka, 2 ścianki bez symbolu) i `GreenDice.jpg` (3 uniki, 2 oka, 3 ścianki bez symbolu; sprawdzone wzrokowo). Zgodne z `DieColor::faces` w `state.rs`. W ICE-Wing rzut ma pochodzić z `fair.rs`.
- Zasięg 0 (RR ATTACK, RANGE): statek dotykający innego jest w zasięgu 0; atak na niego ma zasięg ataku 0 niezależnie od łuku. Atak bronią główną w zasięgu 0: **nie można dodawać kości ataku**, a kości atakującego nie można modyfikować (może je modyfikować obrońca). Broniąc się w zasięgu 0: wrogowie nie mogą zmniejszyć liczby twoich kości obrony, anulować ani modyfikować twoich wyników (RR ATTACK: "enemy ships cannot reduce the number of defense dice you roll, cancel your results, or modify your results"). Atakowanie stykającego się statku jest dozwolone.
- Premia zasięgu (RR RANGE BONUS): zasięg ataku 1 daje atakującemu +1 kość ataku; zasięg ataku 3 daje obrońcy +1 kość obrony. Dotyczy wszystkich ataków, "unless stated otherwise"; broń z małą ikoną ordnance (pociski, torpedy) nie korzysta z premii. Zasięg 2: brak premii.
- Zniszczenie w walce: statek zniszczony zdejmuje się dopiero po zaangażowaniu wszystkich statków o inicjatywie atakującego (RR SIMULTANEOUS FIRE; patrz p. 2).
- Zgodność z FlyCasual (rozdz. 6.1 `flycasual-port.md`): koszt przy deklaracji (krok 5 FlyCasual): ZGODNE. Kolejność modyfikacji kości: ROZBIEŻNE, patrz p. 9. Krok "Modyfikacje przy porównaniu" (krok 14 FlyCasual): RR nie ma takiego kroku (po modyfikacji obrony następuje od razu Neutralize Results); zostawić tylko jako okno dla zdolności kart.

## 9. Modyfikacje kości (RR, DICE MODIFICATION, FOCUS, EVADE, CALCULATE, LOCK, CHARGES)

- **Kolejność okien (RR ATTACK 2b i 3b)**: modyfikacja kości ATAKU: najpierw broniący się, potem atakujący ("The defending player resolves their abilities first, then the attacking player"). Modyfikacja kości OBRONY: najpierw atakujący, potem broniący się. Nie ma osobnego okna "po rzucie" atakującego przed obrońcą. FlyCasual wstawia je (`AfterRolled`): **do zmiany na wersję RR** (obrońca pierwszy przy kościach ataku). Okno kości obrony FlyCasual (obrońca "po rzucie", atakujący, obrońca) upraszczamy do: atakujący, potem obrońca.
- Rodzaje: dodanie kości (kość dodana jest zwykłą kością), zmiana wyniku, przerzut, wydanie wyniku (usunięcie kości). Każda kość przerzucana najwyżej raz w ataku. Anulowanie nie jest modyfikacją.
- **Skupienie** (focus, zielony okrągły): atak: wydaj żeton, zmień WSZYSTKIE skupienia na trafienia; obrona: wszystkie skupienia na uniki. Jeden żeton, całe skupienie.
- **Unik** (evade, zielony okrągły), tylko obrona: wydaj jeden albo więcej żetonów; każdy zmienia jedną kość PUSTĄ **albo SKUPIENIE** na unik (RR EVADE: "change that many of its blank or [focus] results to [evade]"). Gracz wybiera, które kości (nie ma wymogu "najpierw puste"). FlyCasual MOD-2 ("puste, a gdy ich brak, skupienie") to uproszczenie: **zmienić na wolny wybór kości przez gracza**.
- **Kalkulacja** (calculate, zielony okrągły): wydaj jeden albo więcej żetonów; każdy zmienia jedno skupienie na trafienie (atak) albo na unik (obrona). Nie wydaje się żetonu, gdy brak skupień. Zgodne z MOD-3.
- **Proton Torpedoes i Adv. Proton Torpedoes** w danych XWA 50P-2.2 wymagają zamiany jednego trafienia w trafienie krytyczne. Zgodnie z decyzją użytkownika z 27 grudnia 2026 silnik po oknie obrońcy automatycznie zmienia pierwsze trafienie w kolejności kości. Gdy nie ma trafień, ponawia sprawdzenie po modyfikacjach, w tym po przerzucie z namierzenia. Zamiana działa raz na atak i pozostawia otwarte okno atakującego. Proton Cannons zachowują wybór między okiem i trafieniem, gdy dostępne są oba wyniki.
- **Namierzenie** (lock, czerwony rombowy): w kroku modyfikacji kości ataku atakujący może wydać swoje namierzenie na obrońcy, żeby przerzucić jedną albo więcej kości ataku ("to reroll one or more of its attack dice"). RR nie wymaga, by kości były niepuste: puste też można przerzucić. Statek utrzymuje tylko jedno namierzenie; nowe zdejmuje poprzednie. Zasięg namierzenia 0-3. MOD-4 zgodne, z wyjątkiem warunku "kości niepuste" (usunąć).
- **Moc** (Force, ładunek na karcie statku): w ataku i obronie wydaj dowolną liczbę Mocy; każda zmienia jedno skupienie na trafienie (atak) albo na unik (obrona). Zgodne z MOD-5.
- Zasady zmieniające liczbę kości (zasięg, strain, deplete, tractor): liczone w kroku "Roll ... Dice" (p. 8); to nie są modyfikacje kości.
- **DMR-1 (zasięg 0) ROZBIEŻNE**: RR ogranicza modyfikacje atakującego tylko przy ataku bronią główną i chroni obrońcę w zasięgu 0; FlyCasual blokuje atakującemu wszystko (także "wynik porównania"). Zmienić na: (a) atak bronią główną z zasięgu 0: bez dodawania kości, atakujący nie modyfikuje swoich kości (obrońca może); (b) obrońca w zasięgu 0: wrogie efekty nie zmniejszają jego kości, nie anulują i nie modyfikują jego wyników.

## 10. Żetony: kolory, znikanie, skutki (RR, TOKENS, hasła żetonów)

Zasada kolor/kształt (RR TOKENS): zielone i pomarańczowe = okrągłe, zdejmowane w fazie końcowej; niebieskie i czerwone = rombowe, zdejmowane tylko przez swoje warunki. Zdobycie żetonu: z zasobu obok statku; wydanie/zdjęcie: zwrot do zasobu; przeniesienie: z jednego statku na drugi (nie dojdzie do skutku, jeśli któraś strona nie może).

| Żeton | Kolor, kształt | Znika w fazie końcowej | Skutek (RR) |
|---|---|---|---|
| focus | zielony, okrągły | tak | p. 9 |
| evade | zielony, okrągły | tak | p. 9 |
| calculate | zielony, okrągły | tak | p. 9 |
| reinforce (fore/aft) | zielony, okrągły | tak | niżej |
| jam | pomarańczowy, okrągły | tak | niżej |
| tractor | pomarańczowy, okrągły | **tak** | niżej |
| disarm | pomarańczowy, okrągły | tak | brak ataków; statek nadal "angażuje się" |
| stress | czerwony, rombowy | nie | p. 3, 4 |
| strain | czerwony, rombowy | nie | niżej |
| deplete | czerwony, rombowy | nie | niżej |
| ion | czerwony, rombowy | nie | niżej |
| lock | czerwony (na celu), rombowy | nie | p. 9 |
| cloak | niebieski, rombowy | nie | niżej |

- **Strain** (RR STRAIN): "While a strained ship defends, it rolls 1 fewer defense die"; po zastosowaniu tego efektu zdejmuje się 1 strain. Niebieski manewr zdejmuje 1 strain (p. 4). STN-1 ZGODNE; STN-2 (FlyCasual zdejmuje na końcu ataku tylko "użyty" żeton) skutkiem równoważne: w porcie zdjąć przy zastosowaniu efektu, w kroku liczenia kości obrony.
- **Deplete** (RR DEPLETE): "rolls one fewer attack die" przy ataku; po zastosowaniu efektu zdejmuje się 1 deplete; niebieski manewr też zdejmuje 1 deplete. DEP-1 ZGODNE; DEP-2 (zdjęcie na końcu ataku) skutkiem równoważne: zdjąć przy zastosowaniu efektu w kroku liczenia kości ataku.
- **Ion** (RR ION): zjonizowany = liczba żetonów >= próg wg rozmiaru: mały 1, średni 2, duży 3 (ION-1 ZGODNE). Zjonizowany nie może zdobywać ani utrzymywać namierzeń; zjonizowanie zrywa wszystkie jego namierzenia. Aktywacja zjonizowanego: (1) **odsłania tarczę normalnie**, (2) wykonuje "ion maneuver": niebieski, prędkość 1, prosty albo łuk (bank) w kierunku z tarczy; stop z tarczy zamienia się na prosty [1]; bearing, trudność i prędkość nie zmieniają się, chyba że zdolność wprost dotyczy manewru jonowego, (3) w kroku akcji może wykonać tylko skupienie, (4) na końcu aktywacji, jeśli wykonał manewr jonowy, zdejmuje WSZYSTKIE żetony jonowe. Zdolności wyzwalane odsłonięciem tarczy zjonizowanego statku nie działają. Jeśli statek został zjonizowany w fazie planowania, a na początku aktywacji już nie jest zjonizowany, aktywuje się normalnie. **ROZBIEŻNE z FlyCasual (ION-2, ION-3):** FlyCasual nie przydziela zjonizowanemu tarczy i jej nie odsłania (manewr zawsze prosty [1]); w RR zjonizowany ma tarczę, odsłania ją, a manewr jonowy bierze kierunek (lewo/prosto/prawo) z tarczy. ION-4 (zdjęcie jonów po manewrze) i ION-5 (tylko skupienie) ZGODNE.
- **Jam** (RR JAM): akcja zagłuszenia: wrogi statek w zasięgu 1, albo 1-2 w łuku bullseye zagłuszającego (JAM-1 ZGODNE); cel dostaje żeton jam. Gdy statek staje się zagłuszony, **gracz, którego efekt dał żeton** (zagłuszający) wybiera: zdjąć jeden zielony żeton albo zerwać jedno namierzenie celu; jeśli wykona, zdejmuje jam (JAM-2 ZGODNE). Brak zielonych żetonów i namierzeń: jam zostaje do fazy końcowej (JAM-5). Zagłuszony statek, który zdobędzie zielony żeton albo namierzenie, od razu je traci, po czym zdejmuje 1 jam (JAM-3); efekty z "zdobycia" żetonu i tak się wyzwalają. Tractor nie jest zagłuszalny (JAM-4 ZGODNE). Akcja zagłuszenia zawodzi, gdy nie wybrano statku.
- **Tractor** (RR TRACTOR): statek jest "tractored", gdy ma co najmniej tyle żetonów, ile wymaga rozmiar: mały 1, średni 2, duży 3. Przy pierwszym zostaniu tractored w danej rundzie ("The first time a ship becomes tractored each round") gracz, którego efekt nałożył żeton, może wybrać: beczka szablonem [1 prosto] (kierunek i pozycję końcową wybiera nakładający) albo boost szablonem [1 prosto]. Ruch nie może prowadzić przez przeszkodę ani na nią. Po takim ruchu, jeśli ruszył go przeciwnik, **właściciel statku może obrócić go o 90 stopni w lewo lub prawo; jeśli to zrobi, dostaje 1 stres** (TRB-3: reguła istnieje w RR, FlyCasual zgodny). Tractored statek broniąc się rzuca o 1 kość obrony mniej (RR TRACTOR, sprawdzone 2026-12-02: "While a tractored ship defends, it rolls one fewer defense die"; progi: "a small ship requires at least one tractor token, a medium ship requires at least two ... a large ship ... at least three"; statek huge: sześć żetonów, poza zakresem) (TRB-1: FlyCasual obniża zwrotność o 1; skutek równoważny, w porcie lepiej jako -1 kość w kroku liczenia kości obrony). Żeton znika w fazie końcowej (p. 1), więc w następnej rundzie nowe nałożenie znów wyzwala ruch.
- **Reinforce** (RR REINFORCE): akcja daje żeton ze stroną "fore" albo "aft" (wybiera gracz kontrolujący statek). Działa, gdy atakujący jest w pełnym łuku przednim (fore) albo tylnym (aft) obrońcy i nie jest w drugim pełnym łuku. W Neutralize Results, jeśli atak trafia i zostaje więcej niż jeden wynik trafienie/krytyk, do puli dodawany jest 1 unik (anuluje jeden wynik). Żeton nie jest wydawany; kilka żetonów tego samego rodzaju działa osobno (dla dwóch trzeba co najmniej trzech wyników). TOK-1 ZGODNE.
- **Cloak** (RR CLOAK, sprawdzone 2026-12-02: "Its agility value is increased by 2.", "It is disarmed.", "It cannot perform the cloak action or gain a second cloak token."): niebieski; zwrotność +2, statek rozbrojony (nie atakuje), nie wykonuje akcji peleryny ani nie bierze drugiego żetonu; w fazie System może wydać żeton i odsłonić się: mały: beczka lub boost szablonem [2 prosto], średni/duży: [1 prosto]; odsłonięcie można wykonać mimo stresu. TOK-2 ZGODNE.
- **Czerwona i fioletowa akcja** (RR ACTIONS): czerwona: koszt próby to 1 stres; fioletowa: koszt próby to 1 Moc. Statek ze stresem nie wykonuje akcji. Ta sama akcja nie więcej niż raz na rundę, ani akcja, która w tej rundzie się nie udała. **ACT-8:** RR FAQ: "A purple action's [Force] cost ... is still paid even if the action fails" - nasza wersja: Moc płatna przy próbie zawsze (FlyCasual w ścieżce porażki jej nie pobiera).
- Wniosek dla `rules\tokens.rs` (TOK-3): znikają w fazie końcowej: focus, evade, calculate, reinforce, jam, tractor, disarm. Nie znikają: stress, strain, deplete, ion, lock, cloak (plus liczniki Mocy i ładunków).

## 11. Przeszkody (etap 13, 26 grudnia 2026)

### Rozstawienie

1. Każdy gracz wnosi **trzy różne przeszkody** spośród asteroid, chmur szczątków i chmur gazu. Wolno użyć żetonów z pierwszej edycji z wyjątkiem dodatków Epic. Ta sama przeszkoda może powtórzyć się w zestawie drugiego gracza. Zob. [XWA 50P List Building Appendix, Obstacles](https://www.xwing.life/rules/50p-listbuilding-appendix.pdf).
2. We wszystkich pięciu misjach Standard najpierw ustawia się cele. Żadna przeszkoda nie może nachodzić na satelitę, zasobnik ani znacznik danych. Same cele nie przesłaniają ataków. Zob. [XWA Scenarios, s. 2–7](https://www.xwing.life/content/scenarios.pdf) i punkt 14.
3. Zaczyna pierwszy gracz ustalony rzutem na rozstawienie. Na zmianę wybierają dowolny pozostały żeton ze wspólnej puli sześciu. Po obrocie cały obrys musi być **poza R2 od każdej krawędzi** maty oraz **poza R1 od innych przeszkód**. W ICE-Wing na macie 914,4 × 914,4 mm oznacza to odległości ściśle większe od 200 i 100 mm. Zob. [Rulebook 1.1.1, Setup, s. 4](https://cdn.svc.asmodee.net/production-amgcom/uploads/2023/11/SWZ_Rulebook_Web111.pdf#page=4).
4. Potem gracze rozstawiają statki rosnąco według inicjatywy. Remis rozstrzyga kolejność graczy. Cała płytka podstawki musi się zmieścić w R1 własnej krawędzi. Silnik sprawdza też kolizje podstawek z prowadnicami.

W zwykłej sesji ICE-Wing wymaga misji Standard, obu eskadr i obu zestawów przeszkód przed rzutem o pierwszeństwo. Rzut zamyka wybór misji i przeszkód. W skryptach szkoleniowych bez ścisłej walidacji można nadal przygotować ćwiczenie bez przeszkód lub w trybie `Manual`.

Cel środkowy ma stałą orientację. Pozostałe cele można obracać podczas rozstawiania. W każdej misji odległości i nakładanie z przeszkodami uwzględniają obrócony obrys z czterema prowadnicami i dwoma wcięciami. Obrys ma 20 wierzchołków i wymiary 36 × 36 mm według `ObjectiveTokenData.lua` z modu stołu, ze skalą jak w [geometrii oddziałów komandosów](device-geometry.md). W Salvage Mission zrzut zmienia pozycję zasobnika i zachowuje jego kąt. Przy pomiarze R1 do statku liczy się sama płytka bez bolców.

Rdzeń zna 30 obrysów z identyfikatorami XWS. Używa tej samej geometrii do rozstawienia, ruchu, namierzeń i ataków. W ICE-Wing gracz może poprawić pozycję i kąt tylko ostatniego wyłożonego przez siebie żetonu do chwili, gdy przeciwnik wyłoży kolejny lub zacznie się wystawianie boi i statków. Także cofnięcie korekty podlega temu ograniczeniu. Osobne uprawnienie do przełożenia przeszkody z karty Tobiasa Becketta nadal obowiązuje po wystawieniu sił.

### Ruch i skutki (RR OBSTACLES, s. 15)

Po ruchu sprawdzamy nałożenie końcowej podstawki oraz przejście szablonu przez przeszkodę. Przy ruchu częściowym liczy się odcinek między pozycją początkową a faktyczną pozycją końcową. Sam szablon nie ponawia skutku przeszkody w R0 na starcie. Każda przeszkoda działa raz na ruch, od najbliższej położeniu początkowemu. Podczas manewru najpierw rozliczamy trudność (punkt 7).

Doprecyzowanie gracza. Przy starcie na przeszkodzie pełne zejście z niej w następnej rundzie nie wywołuje kolejnej kary. Jeżeli po ruchu podstawka nadal nachodzi na ten sam żeton, ponownie rozliczamy jego skutki. Również przy ruchu częściowym decyduje faktyczne położenie końcowe. Inny żeton rozliczamy osobno, nawet gdy jest tego samego rodzaju.

Decyzja graczy z 28 grudnia 2026. Przy jednoczesnym najechaniu na własny statek i przeszkodę właściciel wybiera, który skutek rozpatrzy najpierw. Po wybraniu przeszkody obowiązują również jej skutki przed rzutem. Drugi obowiązek pozostaje do rozpatrzenia, o ile statek przetrwa. Przykład w [próbie kolizji z asteroidą](scripts/uip-overlap-choice.ron).

| Przeszkoda | Przed rzutem | Trafienie | Krytyk |
|---|---|---|---|
| Asteroida (OBH-1) | 1 zwykłe obrażenie | 1 dodatkowe zwykłe obrażenie | 1 dodatkowe zwykłe obrażenie |
| Chmura szczątków (OBH-2) | 1 stres | 1 zwykłe obrażenie | 1 **krytyczne** obrażenie |
| Chmura gazu (OBH-3) | Zerwanie wszystkich namierzeń statku, także na przeszkody, i wszystkich namierzeń na niego. Następnie 1 strain | 1 jon | 3 jony |

Właściciel rzuca jedną kością ataku za każdą przeszkodę. Skupienie i pusty wynik nie dają dodatkowego skutku. Silnik uruchamia obowiązkowy przebieg karty `CardSlot::Obstacle` i czeka na rzut lub rozliczenie obrażeń. Jeśli pierwsze obrażenie asteroidy niszczy statek, dalsze rzuty za tę przeszkodę odpadają.

- Lądowanie na przeszkodzie pomija zwykły krok akcji (OBL-2). Sam przelot zachowuje krok akcji. Oddzielna akcja przyznana przez kartę podlega własnym ograniczeniom.
- Beczka, dopalacz i odsłonięcie z maskowania przez przeszkodę lub na nią domyślnie kończą się niepowodzeniem bez skutków przeszkody. SLAM wykonuje manewr i rozlicza przeszkody jak manewr. Wylot poza matę opisuje punkt 13.
- Notched Stabilizers ignoruje asteroidy w trakcie ruchu. Dash Rendar (`dashrendar`) ignoruje wówczas wszystkie przeszkody. Q7 Astromech pozwala na beczkę lub dopalacz przez przeszkodę i na nią, z normalnymi skutkami. Kontakt pozostaje w historii ruchu. Po manewrze przez jedną lub więcej przeszkód albo zakończonym na nich każda odkryta kopia Stunned Pilot zadaje jedno zwykłe obrażenie.
- RR obejmuje także przeszkody wystawiane pod statkiem, które od razu wywołują skutek najechania. Wystawianie w trakcie gry i dodatkowe rodzaje z kart lub środowisk, m.in. Blaze, Electro-Chaff Cloud, Loose Cargo i Spare Parts, pozostają poza zakresem standardowego zestawu.

### Rozstawienie z rezerwy i dokowanie

- **Załoga Boba Fett** (`bobafett`, slot Crew, tekst karty z nakładki XWA) zaczyna w rezerwie. Na końcu Setup właściciel wystawia statek w R0 dowolnej przeszkody, poza R3 każdego wroga. Liczy się także sam styk i każdy rodzaj przeszkody, w tym gaz i szczątki. Samo rozstawienie nie wywołuje skutków ruchu. Przy obu takich załogach decyduje kolejność graczy. Silnik stosuje te reguły w misji z przeszkodami. Trening na pustej macie pozostaje swobodny.
- [RR 1.4.6, s. 34, DEPLOYMENT](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf) przewiduje własną strefę startową w R1 krawędzi, jeśli nie istnieje prawidłowe miejsce przy przeszkodzie. Rdzeń sprawdza pokrycie obrysu przez sumę R3 wrogich płytek z zapasem 2,558 mm na bolce oraz wnętrza już wystawionych przyjaznych płytek. Dzieli wielokąty na trójkąty. Jeżeli różne fragmenty są zakryte przez różne statki, dzieli trójkąty ponownie. Każdy ostateczny trójkąt musi w całości należeć do jednego obszaru. To warunek wystarczający. Dodatkowo silnik sprawdza możliwe położenie środka podstawki. Wykorzystuje promień okręgu wpisanego w płytkę oraz maksymalną odległość środka od punktu styku. To pozwala odrzucić m.in. szczelinę węższą od podstawki. Przy niejednoznacznym wyniku lub przekroczeniu budżetu podziałów nadal wymaga kontaktu z przeszkodą.
- **Rezerwa w trakcie gry** według [RR 1.4.6, s. 11–12 i 19, DOCK i RESERVE](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf). Statek w rezerwie pozostaje w grze, bez przydziału manewru, akcji i ataków. Działają tylko wyraźnie dozwolone zdolności. W End usuwa okrągłe żetony i odnawia ładunki. Osobne przypadki powrotu mają m.in. Tel Trevura i warunek It's the Resistance przypisywany przez GA-97.
- Dokowanie przed Place Forces wymaga deklaracji. W System liczy się inicjatywa dokującego lub wypuszczanego statku. Kolejności pilnują gracze zgodnie z U1. Zwykłe dokowanie wymaga R0 nosiciela, może też zastąpić skutki kolizji z nim po częściowym manewrze. Wypuszczenie wykorzystuje przednie albo tylne prowadnice nosiciela i manewr z tarczy promu poza zerem i wstecznym. Potem możliwa jest jedna akcja. Po dokowaniu albo wypuszczeniu w System statek pomija aktywację. Obu czynności nie można połączyć w tej samej fazie. Brak miejsca po cofnięciu po szablonie oznacza pozostanie w rezerwie, a przy awaryjnym wypuszczeniu z niszczonego nosiciela zniszczenie promu. Awaryjne wypuszczenie wymaga obrażenia krytycznego przed manewrem i pomija akcję.
- Ghost dopuszcza tylne prowadnice. Phantom pozwala dokować również w R1. Nashtah Pup wymaga zadokowania przed rozstawieniem i może opuścić Hound’s Tooth tylko awaryjnie. Przejmuje tożsamość, inicjatywę i program pilota oraz stan jego ładunków. Co-Pilot użycza programu własnego pilota. Tail Gun daje nosicielowi tylną broń podstawową o sile przedniej broni promu. Po odłączeniu promu silnik przywraca oryginalną kartę nosiciela.
- GA-97 wymaga wydania od trzech do pięciu ładunków. Statek wchodzi przy krawędzi poza R3 wrogów. Wcześniejsze zniszczenie nosiciela GA-97 powoduje powrót z rozbrojeniem. Moralo Eval może opłacić ucieczkę przed następnym krokiem gry. Wraca przy przekroczonej krawędzi w kolejnym Planning. Tel Trevura wraca przy własnej krawędzi po rozliczeniu pięciu obrażeń. Przy tych dwóch pilotach nie stosuje się ograniczenia odległości od przeciwnika z karty GA-97.
- Han Solo z Resistance może skorzystać z dodatkowej strefy poza R3 już rozstawionych wrogów. Lieutenant Dormitz po wystawieniu pozwala rozstawić przyjazne małe statki w R0–2. Zmiana pozycji wcześniej rozstawionego statku musi zachować legalność późniejszych pozycji.
- Wyjątki i skutki kart obejmują tytuły Ghost, Phantom, Hound’s Tooth i Lando’s Millennium Falcon, pilota Nashtah Pup oraz zdolności Tail Gun, Locked and Loaded, Comms Shuttle, Co-Pilot i Rigged Energy Cells.

### Namierzenia i ataki (RR RANGE, LOCK, OBSTRUCTED)

- Zasięg 0 obejmuje nałożenie i styk. Przy pomiarze odległości liczy się płytka bez prowadnic. Przy nałożeniu uwzględniamy także prowadnice.
- Statek w R0 asteroidy, szczątków lub gazu **nie może atakować** (OBL-1). Może być obrońcą. W R0 chmury gazu dodatkowo nie może zdobywać namierzeń ani być namierzany. Ograniczenia obowiązują też po ruchu z ignorowaniem przeszkód.
- Samą przeszkodę na stole można namierzyć. Zasięg liczy się od krawędzi płytki do obrysu żetonu. Zwykła akcja namierzenia w R0–3 zastępuje wcześniejsze namierzenie statku lub przeszkody.
- Zasięg strzału wyznacza najkrótsza linia w łuku. Przy równych odległościach atakujący wybiera linię. `Engage` preferuje wolną linię, a `EngageObstructed` przesłoniętą spośród równie krótkich. Przesłonięcie przez co najmniej jedną przeszkodę daje łącznie **jedną dodatkową kość obrony** (OBS-1). Same statki i urządzenia nie dają tej premii. Gaz nie pozwala zamienić pustej ścianki na unik (odrzucone OBS-3 i MOD-6).

## 12. Urządzenia (bomby, miny), fuse, zdalne (RR, DEVICE, BOMB, MINE, FUSE MARKER)

Uzupełnienia sprawdzone w [Rules Reference 1.4.6](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf) na s. 6, 15–16, 26–27, 35 i 41–42.

- Pierwszy gracz wybiera kolejność własnych równoczesnych detonacji. Każdy wybuch i jego następstwa rozlicza przed kolejnym. Potem swoje urządzenia rozlicza drugi gracz. Przy wystawieniu zestawu Cluster Mines pod kilkoma statkami właściciel najpierw przypisuje ofiarę każdej minie.
- Decyzja graczy z 31 grudnia. Bomby i miny nie mogą być celem namierzenia. Obiekty zdalne i przeszkody pozostają celami.
- Thermal Detonators wystawia się po jednym, dwoma różnymi szablonami. Po każdym jest osobny moment na karty, np. Delayed Fuses. Trajectory Simulator może zastąpić szablon jednego z dwóch żetonów.
- Blaze po Blazer Bomb ma własny obrys. Przelot albo nałożenie wymaga czerwonej kości. Trafienie lub krytyk daje zwykłe obrażenie, skupienie daje stres. Statek pomija krok akcji po takim ruchu nawet przy wolnej pozycji końcowej.
- Electro-Chaff Cloud jest zarazem urządzeniem i przeszkodą. Zrywa namierzenia w obu kierunkach, przydziela jam, następnie wymaga czerwonej kości. W R0 statek nie może namierzać ani być namierzany. Loose Cargo i Spare Parts przydzielają strain i wymagają czerwonej kości. Dla tych trzech przeszkód trafienie lub krytyk daje stres. Wszystkie cztery obrysy mogą przesłaniać strzał.
- [Geometria urządzeń](device-geometry.md) uwzględnia prowadnice żetonu przy pomiarze zasięgu, nakładaniu i przelocie. Przy częściowym manewrze liczy się tylko odcinek szablonu między pozycją początkową a faktyczną pozycją końcową. Po zużyciu bezpiecznika ruch ze środkowej części miny może ponownie wywołać jej detonację, jeśli szablon przecina żeton lub statek na nim ląduje (RR, s. 11 i 34).
- Urządzenie (device) to obiekt w obszarze gry, nie przeszkoda (chyba że karta mówi inaczej). **Drop** = szablon między tylne prowadnice statku, urządzenie na drugim końcu szablonu; **launch** = szablon między przednie prowadnice. Zwykle wystawia się je w fazie System; każdy statek może wystawić urządzenie tylko raz na fazę System i nie może w tej samej fazie odsłonić się z peleryny (decloak). DEV-1 ZGODNE.
- Bomba: **detonuje na końcu fazy aktywacji** (DEV-2 ZGODNE). Mina: detonuje, gdy statek przez nią przejdzie albo na niej stanie; mina wystawiona pod statkiem detonuje od razu (gdy pod kilkoma, wystawiający wybiera statek). Skutki detonacji pochodzą z programów urządzeń w eskadrze gracza, który je wystawił. Po detonacji urządzenie jest usuwane. Urządzenie nie może leżeć częściowo poza obszarem gry (wtedy wystawienie się cofa, bez kosztów).
- **Fuse** (RR FUSE MARKER): gdy urządzenie z fuse miałoby wybuchnąć, zdejmuje się 1 fuse i nie wybucha; gdy przeszkoda z fuse miałaby zostać usunięta, zdejmuje się 1 fuse zamiast usunięcia. W fazie końcowej Blaze i Electro-Chaff Cloud bez fuse są usuwane, pozostałym zdejmuje się 1 fuse. FUSE-1 ZGODNE.
- **Obiekty zdalne** według RR 1.4.6, REMOTES i tekstów XWA w danych efektywnych. DRK-1, Buzz Droid Swarm i Sensor Buoy mają inicjatywę 0. Można je namierzyć i atakować, z uwzględnieniem zasłonięcia i premii za zasięg. Nie wykonują akcji i spośród żetonów otrzymują tylko namierzenia. Obrażenia są zakryte także przy krytyku. W modelu talii z odroczonym losowaniem tożsamości wystarcza licznik. Przy zniszczeniu w ataku z tej samej inicjatywy obiekt pozostaje do rozliczenia skutków tej inicjatywy. Urządzenie wpływa na obiekt zdalny wyłącznie zgodnie ze swoim opisem.
- DRK-1 ma zwrotność 3 i kadłub 1. Karta ulepszenia w fazie End pozwala wydać ładunek na zrzut lub wystrzelenie szablonem prędkości 3. W fazie System właściciel może raz przemieścić sondę prostą albo łukiem 2. Po nałożeniu wrogi statek rzuca kością ataku. Skupienie zadaje sondzie obrażenie. Dla zwykłych akcji namierzenia i zagłuszania oraz oznaczonych pomiarów z kart (`via_probe`) sprawdzamy też odległość od przyjaznej sondy. Wymogi łuku nadal mierzymy od statku. Wyjście obiektu poza matę po relokacji usuwa go z gry.
- Discord Missiles na początku walki kosztują kalkulację i ładunek. Rój ma zwrotność 1 i kadłub 1. Po przelocie przeciwnika lub nałożeniu właściciel roju wskazuje przód lub tył statku. Przy obu zajętych pozycjach rój i statek dostają po jednym trafieniu. Przy inicjatywie 0 każdy wrogi statek w R0 roju dostaje krytyk. W wersji 24 ta część następuje po statkach o inicjatywie 0. Kolejność mieszanych efektów przy tej inicjatywie wymaga dalszej weryfikacji.
- Sensor Buoy Suite wymaga dwóch boi poza R2 od wszystkich krawędzi przed rozstawieniem sił. Przy dwóch takich kartach zaczyna pierwszy gracz i kończy swoją parę. Każda boja ma zwrotność 3 i kadłub 2. Przed zaangażowaniem statku kliknięcie ulepszenia pozwala namierzyć statek w R0–1 przyjaznej boi z pominięciem ograniczenia zasięgu od nosiciela.
- **Oddziały komandosów** według [RR 1.4.6, s. 28](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf#page=28) i kart obiektów XWA. Zrzut z tyłu w fazie System, wybór prowadnic żetonu. Drop-Seat Bay pozwala zmienić szablon. Po zrzucie lub relokacji każdy przykryty wrogi statek otrzymuje strain. To samo po nałożeniu się wrogiego statku na oddział. Na początku aktywacji prostą 2 lub skręt 1 wykonuje się z przednich prowadnic. Decyzja projektu z 31 grudnia dopuszcza także ruch na początku Engagement, jeśli oddział jeszcze nie poruszył się ani nie wybrał Stay. Limit to jedna decyzja na rundę. Zaangażowanie przy inicjatywie 2. Dowolny wrogi statek w R0 uniemożliwia atak. Koszt jednego z dwóch ładunków, łuk przedni, R1–2, dwie czerwone kości, jedna dobrowolna zamiana skupienia na trafienie. Zwrotność i kadłub po 2. Przyjęto premię R1 zgodnie z opisem ataku głównego i tekstem karty obiektu. Zagnieżdżone statystyki ulepszenia zawierają sprzeczne `ordnance: true`, co wymaga ponownego porównania z kartą fizyczną.
- **Tracking Torpedoes**. Zgodnie z P-12 w PLAN.md Huge i Epic nie wchodzą do wydania Standard. Dane XWA 50P 2.2 wykluczają ulepszenie z formatu Standard. Raport zachowuje jego nieobsługiwany żeton w liczbie wszystkich braków i pokazuje go oddzielnie, dopóki powiązane ulepszenie jest wykluczone.

## 13. Obrażenia, niszczenie i talia (RR, DAMAGE, DAMAGE CARDS, DESTROYING SHIPS)

- Obrażenia zadawane po jednym, najpierw wszystkie zwykłe, potem krytyczne. Za każde: statek traci 1 aktywną tarczę; gdy tarcz brak, dostaje kartę uszkodzenia: za zwykłe zakrytą, za krytyczne odkrytą (jej tekst się rozpatruje). DMG-1..DMG-3 ZGODNE. Karta uszkodzenia zadana efektem karty (nie "obrażenie") omija tarcze.
- Zniszczony: liczba kart uszkodzeń >= wartość kadłuba (kadłub nie maleje; nadmiarowe karty i tak się rozdaje). DMG-5 ZGODNE. Poza fazą walki zniszczony statek znika od razu; w walce po zaangażowaniu wszystkich statków tej inicjatywy (DES-2, DES-3 ZGODNE). Efekty wyzwalane zniszczeniem rozpatrują się od razu, przed zdjęciem.
- Ucieczka (flee): statek z jakąkolwiek częścią podstawy poza obszarem gry po ruchu ucieka i jest usuwany z gry (OFF-1 ZGODNE); sam szablon poza matą się nie liczy. Beczka, boost, decloak i SLAM nie powodują ucieczki: taki ruch kończy się porażką.
- Talia uszkodzeń: karty numerowane 1-14 (14 rodzajów), liczba egzemplarzy podana kropkami na karcie (RR DAMAGE CARDS). Skład z danych paczki (`pack\data\damage_deck.json`): po 2 sztuki dla 12 rodzajów, Fuel Leak x4, Direct Hit! x5 = 33 karty. **DMG-6 ZGODNE** (liczba rodzajów zgodna z numeracją 1-14 z RR; liczby kopii z danych XWA, nie z tekstu RR). Pusta talia: karty ze zniszczonych statków (zakryte) tasuje się w nową talię; jeśli to nie wystarcza, tasuje się zakryte karty żywych statków. Losowe odkrycie/naprawa zakrytej karty: losowanie spośród zakrytych kart statku. Odkrycie karty (expose) nie jest jej "zadaniem".
- Odnawianie tarcz: tylko statki huge (p. 6).

## 14. Punktacja i zwycięstwo w XWA 50P

Źródłami są [dodatek o budowie eskadr](https://www.xwing.life/rules/50p-listbuilding-appendix.pdf), [punkty 2.2](https://www.xwing.life/points) i [XWA Scenarios, s. 2–7](https://www.xwing.life/content/scenarios.pdf). W tych kwestiach mają pierwszeństwo przed wcześniejszym opisem gry na 20 punktów.

- Standard wymaga 46–50 punktów, 3–8 statków i trzech różnych przeszkód gracza. Przy imporcie porównujemy rzeczywisty skład z ograniczeniami i pokazujemy ostrzeżenia, także dla warunków dotyczących konkretnego pilota oraz słowa kluczowego w eskadrze. Ostrzeżenie dopuszcza próbę treningową.
- Pierwsze zejście do połowy sumy kadłuba i osłon po stałych modyfikacjach daje rywalowi połowę kosztu zaokrągloną w dół. Naprawa nie zabiera punktów. Po zniszczeniu lub usunięciu statku rywal ma łącznie pełny koszt. Deficyt uzupełnia sumę do 50 po utracie całej eskadry.
- Cele punktują na początku fazy End od drugiej rundy. Kontrola daje 2 punkty, przewaga 4 zamiast 2. Przy wejściu w kolejną rundę gra najpierw sprawdza eliminację. Jedyny gracz ze statkami wygrywa bez względu na punkty. Przy dwóch ocalałych eskadrach wynik co najmniej 50 z przewagą kończy grę. Gra kończy się także po 12. rundzie. Przy równym wyniku na końcu lub utracie obu eskadr przyjęto remis. To decyzja implementacyjna dla sytuacji bez wskazanego zwycięzcy.
- Znacznik 0 leży na środku. W ustawieniach z pięcioma celami każdy gracz kładzie pierwszy w R2–4 własnej krawędzi, a drugi w R2–4 przeciwnej. W układach z trzema celami obaj kładą po jednym w R2–4 przeciwnej. Rozstawiają na zmianę od pierwszego gracza, w R3 od środka i poza R2 od pozostałych. Mierzymy od obwodu znacznika o średnicy 36 mm przyjętej z geometrii stołu do najbliższego punktu podstawki lub drugiego obwodu.
- W Chance Engagement wystarczy statek w R0–2 środka. W Assault decyduje przewaga przy każdym celu w R0–1, a średnie i duże statki liczą się podwójnie. Scramble zostawia kontrolę do kolejnego przejęcia.
- W Salvage Mission holowany ładunek blokuje beczkę, dopalacz, maskowanie i SLAM. Po krytyku, zniszczeniu, ucieczce albo dobrowolnym zrzucie na koniec aktywacji przeciwnik wybiera pozycję w R1. Przy ucieczce mierzy od pozycji sprzed manewru. Mechanika rezerwy nadal wymaga osobnego wdrożenia.
- W Ancient Knowledge akcja Transmit przenosi wiedzę na statek. Ładunki odnawiają się po punktacji. Zdobywca 4 punktów za cele wskazuje statek tracący wiedzę. W walce można odrzucić wiedzę, aby zmienić jeden własny wynik na trafienie albo unik zgodnie z kolorem kości.
- Wszystkie trzy akcje misji są białe. Od drugiej rundy wykonuje się je w swoim kroku akcji, w R0–1. Próba bez żadnego dostępnego celu zużywa akcję. Nielegalny wybór przy istnieniu innego prawidłowego celu wymaga poprawienia. Po lądowaniu na przeszkodzie gracz pomija ten krok (punkt 11).

## 15. Wynik sprawdzenia miejsc `[SPRAWDZIĆ XWA]` (krok 10c.F0, 2026-11-29)

Źródło: RR v1.4.6 i RB v1.1.1 (najnowsze dostępne, p. "Źródło"). "Zgodne" = FlyCasual robi to samo co RR; "zmienić" = port ma odbiegać od FlyCasual.

| Miejsce | RR mówi | Wynik dla portu |
|---|---|---|
| P3 / TRB-6 promień w fazie końcowej | tractor = pomarańczowy, okrągły; "Green and orange tokens are removed during the End Phase" | **znika** (zgodne z FlyCasual; poprawiono rules-notes p. 1; poprawić `PLAN.md` 10c.2 p. 3) |
| P4 / COL-3 akcja po najechaniu na wroga | skupienie albo kalkulacja z paska, jako czerwona, bez stresu | **zgodne** (poprawiono rules-notes p. 7: nie lock) |
| ACT-8 nieudana fioletowa akcja | FAQ: koszt Mocy płacony także przy porażce | **zmienić**: -1 Moc przy próbie, zawsze; brak Mocy = akcja niedozwolona |
| ACT-4 moment kosztu fioletowej akcji | koszt "to attempt" | zmienić: płatne przy próbie, nie po wykonaniu |
| TRB-3 obrót ze stresem | obrót o 90 stopni przez właściciela po ruchu wykonanym przez przeciwnika, +1 stres | **zgodne** (reguła istnieje w RR) |
| CHG-4 / CHG-1..3 odnawianie | każda karta z symbolem odnawia po 1 ładunku na symbol; Moc: maksimum, nie suma | zgodne; jedno źródło `recovers`, bez podwójnego liczenia |
| INI-1..3 inicjatywa w setupie | rzut 3 kośćmi (krytyk, skupienie, trafienie), nie koszt eskadry | nasza wersja (rzut) zgodna z RR; gałęzie FlyCasual zostają "nie" |
| STN-1/2, DEP-1/2 | strain -1 kość obrony, deplete -1 kość ataku, zdjęcie po zastosowaniu | zgodne w skutku; zdejmować przy zastosowaniu efektu (p. 10) |
| JAM-1/2 | zasięg 1 albo 1-2 w bullseye; wybiera zagłuszający | zgodne |
| ION-1 progi | mały 1, średni 2, duży 3 | zgodne |
| ION-2/3 tarcza zjonizowanego | tarcza jest i jest odsłaniana; manewr jonowy bierze kierunek z tarczy | **zmienić** (p. 10) |
| RNG-1/2 premie zasięgu | +1 kość ataku na zasięgu 1, +1 kość obrony na zasięgu 3; wszystkie ataki oprócz broni z ikoną ordnance | zgodne w praktyce |
| LEG-2 minimalny zasięg broni głównej | 0-3 | zgodne (min 0) |
| DMR-1 zasięg 0 | brak dodawania kości; atakujący nie modyfikuje (broń główna); obrońca chroniony | **zmienić** (p. 9) |
| COL-2 najechanie na własny statek | trafienie albo krytyk daje 1 obrażenie ZWYKŁE | zgodne |
| COL-4 własny i wrogi jednocześnie | rozpatruje się efekt dla własnego/sojuszniczego | zgodne |
| OBH-1 asteroida | 1 obrażenie + rzut: trafienie/krytyk = +1 zwykłe | zgodne |
| OBH-2 szczątki | stres i rzut, trafienie daje obrażenie zwykłe, krytyk daje krytyczne | wdrożono rozróżnienie wyników w etapie 13 |
| OBH-3 chmura gazu | zrywa namierzenia w obu kierunkach, daje strain i po rzucie 1 albo 3 jony | rozszerzono o namierzenia na statek w etapie 13 |
| OBL-1 przeszkoda blokuje atak | asteroida, szczątki i gaz blokują atak w R0 | zgodne dla trzech standardowych |
| OBS-3 chmura gazu „pusta na unik” | przesłonięcie daje +1 kość obrony bez modyfikacji | pominięto OBS-3 i MOD-6 |
| TOK-1 wzmocnienie | unik dodany do puli, gdy zostaje >1 trafienie/krytyk i atakujący w pełnym łuku żetonu | zgodne |
| DMG-6 talia | 14 rodzajów, 33 karty (dane paczki) | zgodne |
| MOD-2 unik | zmienia puste ALBO skupienia, wybór gracza | **zmienić**: wolny wybór |
| MOD-4 namierzenie | przerzut dowolnej liczby kości (także pustych) | zmienić: usunąć warunek "niepuste" |
| 6.1 krok 5 koszt ataku | płatny w Declare Target, przed rzutem | zgodne |
| 6.1 kroki 9 i 13 kolejność modyfikacji | ataku: najpierw obrońca, potem atakujący; obrony: najpierw atakujący, potem obrońca | **zmienić**: usunąć okno "po rzucie" atakującego przed obrońcą |
| 6.1 krok 14 modyfikacje przy porównaniu | brak takiego kroku | zmienić: tylko okno dla zdolności kart |
| WIN-1 koniec gry | XWA 50P, 12 rund, eliminacja i cele | zastąpiono przez p. 14, obie eskadry wyeliminowane oznaczają remis |
| TRB-1/2 tractor | -1 kość obrony; pierwszy raz w rundzie: beczka lub boost [1 prosto], nie przez przeszkodę | zgodne (dopisać "pierwszy raz na rundę") |

## 16. Interakcje sprawdzone w wersji 26

- Pokazanie tarczy na żądanie karty zachowuje stan przed aktywacją. Oba końce sesji znają pokazaną wartość. Po zmianie manewru na tarczy Cassiana nową wartość zna do ujawnienia tylko właściciel.
- Akcja dodatkowa w trakcie wykonywania czerwonego manewru może poprzedzać sprawdzenie trudności. Pattern Analyzer wymaga późniejszego rozpatrzenia stresu. Death Troopers zabrania usunięcia stresu w fazie aktywacji również ze skutku manewru.
- Przy ignorowaniu przeszkody w trakcie ataku zachowaj fakt przecięcia linii strzału dla Trick Shot. Osobno rozstrzygaj dodatkową kość obrony. Przykład znajduje się w scenariuszu Mandalorian Optics.
- Przy rozliczaniu zagłuszenia zielony żeton może zniknąć tuż przed ostatnim żetonem Jam. Zorii Bliss korzysta ze stanu w chwili utraty zielonego żetonu. Zwykłe wydanie żetonu jest innym zdarzeniem.
- Wypożyczenia z kart Terexa, Knacka i Cikatra zmieniają wyposażenie w czasie gry. Po jej zakończeniu karty wracają do pierwotnych statków. Skład zapisany przy imporcie pozostaje podstawą punktacji.

## 17. Koordynacja i kontrola programów kart w wersji 27

- [RR 1.4.6, COORDINATE, FAIL, ACTIONS](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf). Kliknięcie koordynacji na pasku zaczyna próbę. Gdy po pomiarze nie ma legalnego odbiorcy, akcja kończy się niepowodzeniem i zużywa koszt koloru, w tym 1 stres z czerwonej akcji Squad Leader. Nie otwiera akcji łączonej ani okna po udanej koordynacji. Jeżeli jest legalny cel, trzeba go wskazać. Błędne kliknięcie poza zasięgiem można wtedy poprawić. Rezygnacja odbiorcy z jego akcji nie unieważnia koordynacji.
- Squad Leader i Galek ograniczają koordynację do wspólnych akcji. Sam wpis na pasku koordynującego nie daje drugiemu statkowi brakującej akcji. Druga część akcji łączonej nie jest dostępna samodzielnie. AP-5 zmienia warunek stresu. Przy koordynacji grupowej sprawdzamy ograniczenia osobno dla każdego odbiorcy.
- Lieutenant Sai i Ciena Ree rozpatrują skutki tej samej decyzji odbiorcy. Wybranie `Done` zamyka tę decyzję także dla pozostałych kart reagujących na tę koordynację. Właściwa aktywacja odbiorcy nadal daje jego zwykły krok akcji.
- `cargo test -p icewing-pack --test ability_cases -- --nocapture` wykonał 2052 scenariusze dla 1122 kluczy. Sprawdził 1465 odmów zapisanych w scenariuszach oraz 3886 prób błędnego gracza, indeksu zdolności lub odpowiedzi. Porównuje odmowę przed wykonaniem z błędem reduktora i sprawdza niezmienność stanu oraz skrótu. Po każdym scenariuszu odtwarza log. W 862 przypadkach dodatkowo wznawia zapis z pierwszej oczekującej decyzji i odtwarza pozostałe akcje. Osobno sprawdził 10 669 cofnięć.
- `cargo test -p icewing-data --test card_matrix -- --ignored --nocapture` wymaga `ICEWING_EFFECTIVE_DIR` wskazującego katalog po nałożeniu YASB. Dla `d1db4e25` obejmuje 730 pilotów z programami podwozi, 537 ulepszeń i 19 odwrotnych stron. Sześć faz bez otwartego zdarzenia, walki lub decyzji dało 10 002 próby niewłaściwego gracza, 9630 prób poza właściwym oknem lub ręcznego uruchomienia obowiązku i 12 096 prób z błędnym indeksem. Test porównuje także program i wydrukowany pasek z wybraną stroną ulepszenia.

Próby izolują mechanikę, w tym na syntetycznych zestawach kart. Liczby opisują sprawdzone przypadki, bez gwarancji kompletności interakcji wszystkich par kart, zgodności wszystkich tekstów z XWA czy poprawności budowania eskadr turniejowych.
