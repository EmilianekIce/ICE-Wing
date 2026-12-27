# Próba z drugą osobą przez internet (etap 7)

Cel: sprawdzić na dwóch komputerach, że gra łączy się ticketem, oba okna pokazują ten sam stan
i że gra przeżywa zerwanie sieci oraz restart programu gościa. Potrzeba ok. 20 minut.

## Przygotowanie (obie osoby)

1. Ta sama wersja programu: zbudowana z tego samego commitu (`cargo build --release -p icewing-app`,
   plik `target\release\icewing.exe`) albo ten sam plik exe przesłany drugiej osobie.
2. Paczka: **obie osoby mają tę samą paczkę** (ten sam folder `pack\` przesłany drugiej
   osobie, `manifest.json` z tym samym `base_hash`). Dane kart w grze to zawsze wersja hosta:
   gość z inną wersją bierze ją z magazynu albo pobiera z YASB (GitHub) po SHA hosta i dopiero
   potem gra (szczegóły: "Różne wersje danych kart" niżej). Na samą próbę sieci można dalej
   uruchomić obu z `--no-pack` (statki testowe nie potrzebują paczki).
3. Windows może zapytać o dostęp do sieci dla `icewing.exe` - zezwolić (sieci prywatne wystarczą).

Klucze i autozapisy są w `%APPDATA%\ICE-Wing\` (`host.key`, `guest.key`, `saves\`).
Nie kasować ich w trakcie próby: stały `guest.key` pozwala gościowi wrócić do gry po restarcie.

## Przebieg

| Krok | Host (osoba A) | Gość (osoba B) | Co sprawdzić |
|---|---|---|---|
| 1 | `icewing --no-pack`, wpisać nazwę, **New game (host)** | `icewing --no-pack`, wpisać nazwę | U A panel "Host (player 1)", czerwona kropka "offline", po kilku s przycisk **Copy ticket** |
| 2 | **Copy ticket**, wysłać ticket do B (komunikator) | wkleić ticket w pole "Ticket from the host" (Ctrl+V), **Join** | U obu zielona kropka "connected", nazwa przeciwnika, RTT w ms; w dzienniku "Connected to ..." |
| 3 | **Place test ship: Kestrel** | **Place test ship: Wasp** | U obu dwa statki: 1 czerwony przy dolnej krawędzi A, 2 niebieski naprzeciw; przy statkach numer, nazwa i liczniki kadłub/tarcze 4/2 i 3/1 |
| 4 | kliknąć statek 1, wybrać manewr na tarczy (np. `s3`), **Set dial** | to samo dla statku 2 | A widzi u statku 2 "dial set (hidden)" (bez manewru); B tak samo u statku 1 |
| 5 | **Reveal**, potem **Execute** | **Reveal**, **Execute** | Statek przesuwa się płynnie po łuku/prostej u obu; dziennik pokazuje manewr |
| 6 | ustawić manewry tak, żeby statki się zderzyły (np. kilka razy `s4` na siebie) | | Komunikat "Collision! ..." na górze ekranu u obu, ruch częściowy |
| 7 | **Barrel roll** (L/R), **Boost**, **Undo move** | to samo dla swojego statku | Ruchy u obu jednakowe; Undo cofa ostatni ruch |
| 8 | przeciągnąć statek myszą (Q/E obraca w trakcie), puścić | | Statek u B staje w tym samym miejscu |
| 9 | taca kości: 3 czerwone, **Roll** | 2 zielone, **Roll** | Wynik rzutu (te same ścianki) u obu na tacy i w dzienniku |
| 10 | zmienić Hull/Shields przyciskami -/+ | czat: wpisać tekst, Enter | Liczniki i czat widoczne u obu |
| 11 | porównać w panelu **Diagnostics** linię `seq ... hash ...` | to samo | **Ta sama liczba seq i ten sam hash u obu** (najechanie myszą pokazuje pełny hash) |

## Zerwanie sieci i powrót

| Krok | Co zrobić | Oczekiwane |
|---|---|---|
| 12 | B wyłącza Wi-Fi (albo wyciąga kabel) | U A po ok. 5 s: kropka "offline", komunikat "Opponent disconnected", w dzienniku "Disconnected: ..." |
| 13 | A w tym czasie wykonuje 2-3 akcje (ruch, rzut, czat) | U A działają od razu (host nie czeka na gościa) |
| 14 | B włącza Wi-Fi | B łączy się sam (bez klikania) w ciągu kilku-kilkunastu s; w dzienniku B "Synced: N missed entries"; akcje z kroku 13 widoczne u B; hash znów równy |
| 15 | B zamyka okno programu (albo zabija proces w Menedżerze zadań) | U A po chwili "offline" |
| 16 | B uruchamia `icewing --no-pack`, wkleja **ten sam ticket**, **Join** | B wraca do tej samej gry (te same statki, dziennik), hash równy z A |
| 17 | (opcjonalnie) A zamyka program i uruchamia ponownie, **Load a saved game (host)** -> najnowszy `host-...` | A wznawia grę z zapisu; ticket może się różnić (adresy), więc przesłać B aktualny; B dołącza i ma stan A |

## Różne wersje danych kart (paczka i internet u obu)

Każda kopia programu przy starcie sprawdza YASB w tle i może sama przejść na nowszą wersję,
więc dwie osoby z tą samą paczką mogą mieć różne `data_hash`. Wersję w użyciu widać na ekranie
startowym w sekcji **Card data** ("in use: <skrót> YASB <sha> XWA <wersja> <pochodzenie>") i
w trakcie gry w panelu **Diagnostics** (linia `data <16 znaków>`; pełny skrót po najechaniu).

| Krok | Co zrobić | Oczekiwane |
|---|---|---|
| D1 | A i B uruchamiają `icewing --pack <paczka>` (bez `--offline`) | Na ekranie startowym w **Card data** po kilku s wynik sprawdzenia ("up to date" albo "New card data from YASB ...") |
| D2 | B w **Card data -> Versions in the store** przypina inną wersję niż A (**Pin**), np. "from the pack", jeśli A ma "from YASB" | U B "in use" pokazuje przypiętą wersję |
| D3 | A hostuje, B dołącza ticketem | U B w dzienniku "The host uses different card data (...)", w panelu kółko i "Downloading the host's card data from YASB (...)..." (gdy wersji hosta nie ma w magazynie B) albo od razu dalej; potem komunikat **"Using host's card data <skrót>"**, zielona kropka, gra idzie. U A w dzienniku "The opponent has different card data ...; waiting for them to switch to yours." |
| D4 | obaj porównują `data ...` w **Diagnostics** | **Ten sam skrót danych u obu**; hash stanu też równy |
| D5 | B wychodzi (**Leave game**) | U B "in use" wraca do własnej (przypiętej) wersji; wersja hosta zostaje w "Versions" jako "from a host" |
| D6 | B odpina wersję (**Unpin**) | B wraca do najnowszej własnej wersji |

Kiedy gra **nie ruszy** (B zobaczy czerwony komunikat "Cannot play: the host's card data ... is
not available (...)", kropka "offline"):
- B uruchomił program z `--offline`, a wersji hosta nie ma w jego magazynie;
- B nie ma internetu (albo GitHub nie odpowiada w 10 s) i nie ma wersji hosta w magazynie;
- B ma inną paczkę bazową niż A ("the host uses a different pack"): trzeba tę samą paczkę.
Danych kart host nie przesyła przez połączenie (decyzja projektu). Wyjście: **Leave game**,
usunąć przyczynę, dołączyć ponownie tym samym ticketem.

Host wczytujący zapis (**Load a saved game**) gra na wersji danych z zapisu, jeśli ją ma
w magazynie (dziennik: "Using card data ... from the saved game."); jeśli nie ma, gra na
bieżącej i pokazuje "Saved with card data ..., not available; using current."

Pliki: magazyn `%APPDATA%\ICE-Wing\data\` (z `--data-dir X`: `X\data\`), ustawienie
sprawdzania w `%APPDATA%\ICE-Wing\settings.ron`. Stan magazynu z wiersza poleceń:
`icewing-cli data list --pack <paczka> --data-dir %APPDATA%\ICE-Wing\data`.

## Co zgłosić

- Numer kroku, który się nie udał, i co było widać (zrzut ekranu obu okien z panelem Diagnostics).
- Czas od wyłączenia Wi-Fi do "offline" u hosta (krok 12) i od włączenia do "connected" u gościa (krok 14).
- RTT z panelu (pokazuje, czy połączenie idzie bezpośrednio, czy przez relay).
- Plik zapisu: `%APPDATA%\ICE-Wing\saves\` (`host-*.icesave` u A, `guest-*.icesave` u B); można
  je porównać poleceniem `icewing-cli hash <plik>` (ten sam wynik = ten sam stan).

## Bez internetu, na jednym komputerze

```
target\debug\icewing --no-pack --host --no-relay --bind 127.0.0.1:0 --ticket-file scratch\ticket.txt --data-dir scratch\p2
target\debug\icewing --no-pack --join <zawartość scratch\ticket.txt> --no-relay --bind 127.0.0.1:0 --data-dir scratch\p2
```

Automatycznie (sprawdzone 2026-11-29, skrypty w `docs\scripts\`): `e7.ron` (jedna instancja
z gościem-botem, zrzut), `e7-host.ron` + `e7-guest.ron` (dwie instancje, po 10 akcji, obie
kończą `seq=28` z tym samym hashem), `e7-restart-*.ron` (gość zabity przy seq 9, host robi
3 akcje, gość po restarcie dostaje `LogTail` z 3 wpisami, obie strony `seq=13`, ten sam hash).

# Próba pełnej rozgrywki (etapy 10b i 10c, stan z 2026-12-02)

Cel: sprawdzić z drugą osobą wygodę menu statku, czytelność kart, cofanie, wskazywanie i przebieg
rundy z automatami. Zrzuty ekranu tego nie rozstrzygną: oceniają to ludzie. Przygotowanie jak wyżej,
ale **z paczką** (`pack\` ta sama u obu, `icewing --pack <paczka>`), bo ikony manewrów, karty
i dane kart są z paczki. Obie strony muszą mieć ALPN `icewing/26` i format zapisu 23.

## Sterowanie

| Co | Jak |
|---|---|
| Menu statku | klik lewym w statek (własny: tarcza, ruchy, zdolności; cudzy: stan tarczy bez treści, jego tarcza tylko do odczytu); `Esc` zamyka menu albo anuluje `Attack` |
| Tarcza | klik w manewr w siatce (ikony manewrów z paczki, bez paczki kody `s2`, `bl3`) = zakryty wybór; zmiana wyboru = kolejny klik; **Reveal** odsłania, **Execute** wykonuje |
| Ruchy | sekcja **Moves** (beczka, dopalacz...), **All moves**, **Other maneuver**; podgląd pozycji przed ruchem celowo nie istnieje (decyzja użytkownika), pokazuje się tylko wyrównanie beczki |
| Akcje statku (krok 12a) | sekcja **Actions** w menu własnego statku: pasek akcji z kart w kolorach (skupienie, unik, kalkulacja, namierzenie, zagłuszenie, wzmocnienie, peleryna, przeładowanie, koordynacja), cel z listy **Target**; **Other actions** = akcje z kart spoza paska. Program pilnuje: stres blokuje akcje, ta sama akcja raz na rundę, czerwona daje stres, fioletowa zabiera Moc, zjonizowany tylko skupienie, zasięg celu (za daleko = odrzucenie po kliknięciu). Po zagłuszeniu statku z żetonami zagłuszający dostaje okno **Jam: choose a token** |
| Żetony (krok 12a) | sekcja **Tokens** w menu każdego statku: `-` zdejmuje, `+FOC`, `+ION`... dokłada (także na statek przeciwnika, np. jony z broni); żetony widać jako krążki przy bazie i ikony pod kartą pilota w panelu |
| Paski kart | W **Settings → Interface → Cards** wybierz **Names only**, **Names and descriptions** lub **Original cards**. W każdym widoku najedź na kartę, żeby zobaczyć pełny podgląd. Klawisz `C` przełącza panel. Ustawienie **Show cards on ship hover** (`H`) dotyczy tylko najechania na statek. |
| Klawisze (UI.2) | `1`-`8` wybór własnego statku w kolejności inicjatywy (jak klik: menu przy statku), `Tab` / `Shift+Tab` następny / poprzedni własny statek na kolejce (w Planning: bez tarczy), `Enter` = **Next phase** (tylko gdy zasady pozwalają), `J` dziennik, `H` karty po najechaniu, `C` panel kart; nie działają, gdy kursor tekstowy jest w polu (czat, import) |
| Dziennik i czat | domyślnie schowane (ustawienie `show_journal` w `settings.ron`), `J` pokazuje i chowa |
| Planning | po ustawieniu tarczy w menu wybór sam przechodzi na następny własny statek bez tarczy (ustawienie `auto_next_dial`, domyślnie włączone) |
| Cofanie | `Ctrl+Z` albo przycisk **Undo ...** nad dolnym paskiem: cofa ostatnią własną akcję razem z jej automatami (stres, Moc, odnawianie) |
| Wskazywanie | `Alt` + klik w stół = pierścień, `Alt` + klik w statek = obrys, `Alt` + przeciągnięcie ze statku na statek = strzałka, `Alt` + klik w kartę = ramka karty; w menu statku **Point at this ship**. Znaczniki widzi tylko przeciwnik (i nadawca), znikają po 4-5 s i nie ma ich w dzienniku |
| Kamera | prawy przycisk obraca, środkowy przesuwa, kółko przybliża, `T` widok z góry |
| Ustawienie statków | przeciąganie lewym tylko w fazie `Setup` (`Q`/`E` obracają) |

## Przebieg rundy

1. **Setup**: obie strony importują eskadry (**Import squad (XWS)...** albo **Squads**), rozstawiają statki, **Next phase** (dowolna strona) = faza **Planning**, runda 1.
2. **Planning**: każdy wybiera manewry na swoich statkach (kolejka: "needs a dial" / "dial set"). Gdy wszystkie tarcze są zakryte, jedna strona klika **Roll first player** (rzut uczciwy, wynik widzą obie strony), potem **Next phase**. Przy braku tarcz albo pierwszego gracza przycisk pokazuje, czego brakuje ("2 ships without a dial"); to stan, nie podpowiedź.
3. **System**: bez listy statków (program nie podpowiada zdolności), **Next phase**.
4. **Activation**: inicjatywa rosnąco; w kolejce świecą się statki, które są teraz na ruchu ("up now"). **Reveal**, potem **Execute** (albo ruch z sekcji Moves). Czerwony manewr daje stres, niebieski zdejmuje stres, fioletowy zabiera Moc (automaty w tym samym wpisie dziennika, jedno `Undo` cofa całość). Statek bez ruchu: **Pass**. Gdy wszystkie statki są aktywowane, **Next phase**.
5. **Engagement**: inicjatywa malejąco. **Attack**, potem klik w statek przeciwnika (anuluje `Esc`) = deklaracja ataku; albo **Pass**. Od etapu 11 rdzeń sprawdza łuk i zasięg broni (wybór broni w menu, gdy statek ma kilka) i wpisuje do dziennika zasięg oraz liczbę kości ataku i obrony; łuki, pasma zasięgu i miarki są w sekcji **Measure** menu statku. Rzuty kośćmi ręcznie na tacy kości. Po ataku albo pasie wszystkich statków **Next phase**.
6. **End**: program sam odnawia ładunki i Moc oraz czyści znaczniki rundy; **Next phase** = Planning, runda + 1 (tarcze usunięte, pierwszy gracz do ponownego rzutu).
7. **Zdolności kart** (pod kartą własnego statku w panelu): **Spend charge**, **Spend Force**, **Use** i przyciski z `abilities.json` (np. zdolności klikalne i manewry zamienne: po odsłonięciu manewru menu pokazuje listę zamienników z kart, wybór zastępuje manewr). Przycisk tylko ogłasza użycie w dzienniku i zdejmuje ładunek; skutki (żetony, kości) gracz stosuje ręcznie.

Czego program **celowo nie robi** (decyzje użytkownika): nie podpowiada ruchów ani zdolności "możliwych teraz", nie otwiera sam okien po zdarzeniach, nie pyta o użycie zdolności, nie pokazuje podglądu pozycji statku przed manewrem, nie rozstrzyga kości ani obrażeń (etapy 12-14), nie pilnuje kart łamiących kolejność faz (blokady dotyczą tylko przebiegu podstawowego; `Undo` nigdy nie jest blokowane).

## Punkty do sprawdzenia z drugą osobą

| Nr | Co zrobić | Oczekiwane |
|---|---|---|
| P1 | A wybiera manewr na swoim statku, B patrzy na ten statek | B widzi tylko "dial set", nigdzie (menu, dziennik, znacznik) treści manewru, aż A kliknie **Reveal** |
| P2 | A zmienia wybór, **Reveal**, **Execute** | statek jedzie u obu tak samo, dziennik ma zakrycia (bez treści), odsłonięcie i ruch |
| P3 | A `Ctrl+Z` po ruchu, potem jeszcze raz po zakryciu tarczy | statek wraca, menu znów pokazuje **Execute**; potem tarcza wraca do stanu sprzed wyboru; hash (Diagnostics) równy u obu |
| P4 | A po manewrze czerwonym klika `Ctrl+Z` | stres znika razem z ruchem (jedno cofnięcie) |
| P5 | `Alt` + klik w stół, w statek, przeciągnięcie ze statku na statek, `Alt` + klik w kartę | druga strona widzi pierścień, obrys, strzałkę, ramkę karty w kolorze wskazującego; po kilku s znikają; `seq` i hash bez zmian |
| P6 | pełna runda: Planning, rzut o pierwszego gracza, System, Activation, Engagement, End | kolejka podświetla właściwe statki; `Next phase` przy niespełnionym warunku mówi, czego brakuje; po End kolejna runda zaczyna się od Planning |
| P7 | zdolności: **Spend charge**, **Use**, manewr zamienny | wpis w dzienniku z nazwą karty; ładunek spada; `Ctrl+Z` cofa |
| P8 | karty: najechanie na kartę w każdym z trzech trybów, `C`, strona B (**Flip**) | czytelność obrazów i tekstu, paski nie zasłaniają statków stojących blisko siebie; to ocenia człowiek |
| P9 | menu przy 6-8 statkach blisko siebie | czy klik wybiera właściwy statek, czy menu nie zasłania stołu (ocena człowieka) |
| P10 | porównanie `seq` i hash w **Diagnostics** na końcu | równe u obu |

## Skrypty (bez człowieka)

Sprawdzone 2026-12-02, skrypty w `docs\scripts\`:
- `e10b-final.ron`: jedna instancja z botem (eskadry, menu z ikonami, karty, wskazanie) -> `scratch\e10b\final.png`.
- `e10b6-host.ron` + `e10b6-guest.ron`: dwa procesy `icewing --host` / `icewing --join` na jednej maszynie (po ok. 10 akcji, jedno `Undo` po każdej stronie, pełna runda z `NextPhase` po obu stronach), obie strony kończą z tym samym `seq=... hash=...`.
- Uruchomienie (świeże `--data-dir` dla każdej strony, bo gość z zapisem wznawia starą partię):
```
icewing --pack pack --data-dir scratch\e10b\h --offline --host --no-relay --bind 127.0.0.1:0 --ticket-file scratch\e10b\ticket.txt --script docs\scripts\e10b6-host.ron --exit-after 60
icewing --pack pack --data-dir scratch\e10b\g --offline --join <zawartość ticketu> --no-relay --bind 127.0.0.1:0 --script docs\scripts\e10b6-guest.ron --exit-after 60
```

## Misja z przeszkodami

Użyjcie tego samego programu z protokołem `icewing/26` i oddzielnych profili. Na jednym komputerze możecie wcześniej sprawdzić rozstawienie poleceniem `./docs/scripts/local-match.ps1 -Obstacles -Capture`. Udana próba kończy się dwoma identycznymi wierszami stanu po 24 akcjach, z osobnymi zrzutami i zapisami.

1. Na dwóch komputerach wczytajcie listy z `docs/scripts/training-rebels.json` i `training-empire.json`. Wybierzcie misję, zatwierdźcie zestawy w `Obstacles`, rzućcie o kolejność i rozstawcie cele. Spróbujcie położyć przeszkodę za blisko krawędzi i na celu. Obie odmowy mają zostawić stan bez zmian.
2. Wyłóżcie sześć przeszkód, w tym po jednej z zestawu drugiej osoby. Sprawdźcie obrót i przeciąganie. Rozstawcie statki w kolejności inicjatywy. Spróbujcie cofnąć ostatnie rozstawienie najpierw u drugiej osoby, potem u autora.
3. Namierzcie przeszkodę i przelećcie przez gaz. Przerwijcie połączenie przed obowiązkowym rzutem. Po powrocie sprawdźcie utratę namierzeń, znacznik osłabienia i właściwego gracza przy rzucie. W walce sprawdźcie zasłonięcie i oba warianty kliknięcia celu przy równych liniach strzału.
4. Rozegrajcie partię do końca. W Salvage dodatkowo wznówcie grę po restarcie gościa podczas wskazywania miejsca zrzutu. Porównajcie wynik i hash zapisów.

## Zdolności kart w grze

Do próby wybierz paczkę z programami kart. W obu oknach sprawdź ten sam hash danych. Kliknij kartę pilota lub ulepszenia w doku. Przy kilku zdolnościach wybierz nazwę. Moc i żetony statku pozostają w nagłówku. Pod nazwą pilota lub ulepszenia każdy ładunek ma własną ikonę. Przy długiej nazwie sprawdź, czy ikony zaczynają się pod ostatnim wierszem tytułu. Dostępne ładunki są żółte, a wydane czerwone. Po wydaniu ostatniego wszystkie ikony pozostają widoczne. W trybie graficznym ikony są w podpisie pod obrazem. Kliknięcie w rząd ikon na własnej karcie wydaje jeden ładunek. Koszt programu silnik pobiera sam.

1. Wskaż cel na stole. Przy kilku celach panel zachowuje kolejność wskazania. Możesz usunąć statek krzyżykiem przy nazwie lub ponownym kliknięciem na stole. Zakończ przez **Confirm**. Przy pojedynczym celu klik wystarcza. **Cancel** lub **Esc** cofa rozpoczęcie własnej zdolności, jeśli to nadal ostatnia cofana akcja i czeka pierwszy wybór.
2. Przy wyborze wariantu, żetonu lub karty odpowiada gracz, do którego należy decyzja. Jeżeli kilka ulepszeń może pokryć koszt, pod ich nazwami widać aktualne ładunki. Kliknij nazwę wybranej karty. Przy Vaderze z załogi daj celowi skupienie. Po wybraniu celu przeciwnik powinien zobaczyć wybór między usunięciem zielonego żetonu a obrażeniem.
3. W walce kliknij kartę w odpowiednim oknie. Jeśli karta daje przerzut, zaznacz kości w panelu walki i wybierz **Reroll selected dice**. **Done** pozwala pominąć przerzut. Atak dodatkowy rozpocznij w zakładce **Attack**. Po zakończeniu zdolności nadal ręcznie kończysz każde okno modyfikacji.
4. Przy tajnej karcie Zam zachowaj własny plik `*.icesecret` obok zapisu. Nie wysyłaj go przeciwnikowi. Bez niego nie można udowodnić wcześniejszego wyboru.

Skrypty `uip-ability-target-open` i `uip-ability-roll-open` zatrzymują się przed wskazaniem celu lub rzutem. Warianty bez `-open` wykonują również ten krok. `uip-ability-bonus` używa wbudowanej karty testowej z trzema zdolnościami. W `uip-ability-multi` sprawdź, czy po anulowaniu i ponownym wyborze oba statki dostają skupienie, a zapłata pochodzi z Squadron relay. Do próby sieciowej użyj pary `uip-ability-host` i `uip-ability-guest` z oddzielnymi profilami.

## Automatyczna próba interfejsu i zapisów

Z katalogu repozytorium w PowerShell 7 uruchom poniższe polecenia dla paczki 26.

```powershell
$bin = 'scratch/icewing-play-26'
./docs/scripts/test-devices.ps1 -Bin $bin -Pack "$bin/pack" -AllBot
```

Opcja `-AllBot` wybiera skrypty `uip-*.ron` z botem i krokiem `PrintHash`. Każdy dostaje osobny profil. Skrypt sprawdza kod wyjścia, zrzut ekranu i zgodność skrótu stanu z odtworzeniem zapisu przez CLI. Obejrzyj zrzuty, żeby ocenić układ okien i czytelność. Próba zatrzymuje się na pierwszym błędzie.

Do szybkiego powtórzenia obu prób R2-D2 użyj `-Only uip-click-flow,uip-click-r2 -Frames 200` zamiast `-AllBot`. Pierwsza sprawdza odmowę w fazie System i ręczne wydawanie ładunków. Druga sprawdza zdolność po odsłonięciu tarczy i cofnięcie jej skutków. Parametr `-Frames` domyślnie wynosi 1200. Pary skryptów hosta i gościa uruchamia się oddzielnie.

## Próba urządzeń w dwóch procesach

Trening `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -RazorCrest` zaczyna się po siedmiu akcjach. Pod tytułem gospodarza znajduje się zakryta Contraband Cybernetics. Do odsłonięcia kliknij Razor Crest, potem **Reveal and equip**. Sprawdź obecność ulepszenia i jednego ładunku po obu stronach. Cofnij odsłonięcie, zamknij obie aplikacje i wznów z tych samych profili. Gospodarz powinien móc odsłonić tę samą kartę. W próbie automatycznej opcja `-Only 'uip-razor','uip-razor-choice'` skryptu `test-devices.ps1` obejmuje wybór podczas rozstawienia i osobną partię do chwili wyposażenia.

Trening `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Docking` rozpoczyna się po sześciu akcjach. AP-5 jest na pokładzie Ghosta. Przed wypuszczeniem sprawdź, czy Ghost ma dodatkową broń tylną. W oknie Rebelii otwórz `Reserve`. Próba wypuszczenia przodem powinna zakończyć się odmową. Wybierz `Rear guides` i prostą 1. Sprawdź zniknięcie dodatkowej broni, pozwolenie na jedną akcję AP-5 i cofanie. W osobnej partii zniszcz nosiciela. Rozłącz gościa przed decyzją i ponownie po zadeklarowaniu manewru, przed rzutem obrażeń. Po powrocie sprawdź kolejność rozliczeń, brak zwykłej akcji oraz zgodność zapisu obu stron. Skrypty `uip-docking.ron` i `uip-emergency.ron` zatrzymują się na otwartym menu AP-5 i na wyborze awaryjnego wypuszczenia.

Trening `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Commandos` zaczyna się po siedmiu akcjach. Oddział Clan Wren jest już na stole. Wybierz `Remotes` i `Straight 2` w oknie Rebelii. Sprawdź cofnięcie i ponów ruch. Pomiń ruchy oraz ataki obu statków. Przy inicjatywie 2 wybierz w tym samym menu `Attack` i wskaż myśliwiec. Sprawdź zasięg 1, trzy czerwone kości i jeden pozostały ładunek. Przerwij połączenie przed rzutem. Po wznowieniu dokończ atak z ręcznym `Done` w każdym oknie. Gdy wypadnie skupienie, gracz oddziału może wskazać jedną kość i użyć `Commando team`. Drugie użycie w tym samym ataku powinno zostać odrzucone. Wersja `-Capture` sprawdza samo dojście do początku aktywacji i odtworzenie obu zapisów.

Trening `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Remotes` zaczyna się w fazie System drugiej rundy. Przy `-Capture` po 21 akcjach sprawdź obie kopie gry i odtworzenia. W próbie ręcznej wybierz w menu `Remotes` prowadnicę DRK-1 i szablon prędkości 2. Próba ponownego ruchu w tej fazie powinna zostać odrzucona. Przejdź do Activation. Pomiń oba bombowce i wykonaj manewr Major Vonrega. Po nałożeniu na rój jego właściciel wybiera prowadnice. Cofnij wybór, sprawdź drugą stronę, pomiń ataki i rozlicz trafienie krytyczne przy inicjatywie 0 w oknie myśliwca. W osobnej próbie zaatakuj obiekt zdalny i przejdź wszystkie okna modyfikacji, w tym ręczne `Done`.

Wariant `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Buoys` oddaje sterowanie po 14 akcjach. Dla Sensor Buoy Suite wybierz w menu `Remotes` swój statek po ustawieniu przeszkód. Obróć boję klawiszem Q lub E. Kliknięcie tuż przy krawędzi ma pozostawić narzędzie z wybranym obrotem i pokazać powód odmowy. Powtórz próbę bliżej środka. Po pierwszej boi sprawdź odmowę rozstawienia statku, a po drugiej poprawne rozstawienie. Przed zaangażowaniem statku z Sensor Buoy Suite kliknij kartę i wskaż cel w R0–1 swojej boi.

Wariant `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Detonations` otwiera koniec aktywacji po 18 akcjach. Gospodarz wybiera kolejność wybuchu Blazer Bomb i dwóch Thermal Detonators w panelu `Resolve next device`. Wybierz najpierw Blazer Bomb. W oknie gościa wykonaj rzut dla myśliwca. Sprawdź, czy po rozliczeniu pojawia się Blaze z bezpiecznikiem, oba detonatory nadal czekają, a chmura Electro-Chaff pozostaje na stole. Zakończ każdą detonację i przejdź do walki. W trybie `-Capture` sprawdzany jest stan sprzed wyboru oraz odtworzenie obu zapisów.

Automatyczne sprawdzenie urządzeń i akcji przyznawanych przez karty uruchamia `./docs/scripts/test-devices.ps1 -Pack scratch/icewing-play-26/pack`. Wskaż `-Bin scratch/icewing-play-26`, aby użyć wersji treningowej. Opcja `-RemotesOnly` ogranicza próbę do boi, sondy, roju i komandosów. Każda próba ma osobny profil, zrzut ekranu i odtworzenie zapisu przez CLI. Wyniki trafiają do nowego podkatalogu w `scratch/device-check`.

Do ćwiczeń z interfejsem użyj `./docs/scripts/local-match.ps1 -Pack scratch/icewing-play-26/pack -Devices`. Na środku maty zobaczysz minę zbliżeniową, a po bokach dwie bomby. Po aktywacji czterech statków wybierz kolejność w `Resolve next device`. Sprawdź bezpiecznik i żetony jonów. Skrót z `-Capture` tworzy zrzuty bez pokazywania okien. Jeżeli w katalogu programu jest `icewing-cli.exe`, odtwarza też oba zapisy i porównuje ich hash z wynikami obu procesów.

Po przyznaniu dodatkowej akcji przez Ahsokę kliknij kartę Hondo, anuluj pierwszy wybór celu, użyj jej ponownie i sprawdź koordynację oraz zagłuszenie. Ścieżkę odtwarza `uip-ability-ahsoka-hondo.ron`. Dla Vulta Skerrisa próbę powtórzenia tej samej akcji, odmowy i cofania opisuje `uip-ability-granted-card.ron`.

1. Po zbudowaniu CLI uruchom `./docs/scripts/test-session.ps1 -Scenario devices`. Host zrzuca bombę, cofa wpis i ponawia zrzut. Każdy gracz rozlicza obrażenie własnego statku. Po przejściu do walki oba procesy i odczyty obu zapisów powinny mieć taki sam hash.
2. W interfejsie przetestuj zrzut przy krawędzi. Po odmowie sprawdź liczbę ładunków i spróbuj ponownie w prawidłowej pozycji. Sprawdź zmianę bezpiecznika i cofnięcie przejścia fazy.
3. Dla próby wznowienia wystaw minę pod dwoma statkami. Przed wskazaniem statku przerwij połączenie. Po powrocie gracza sprawdź, kto dokonuje wyboru, kto rzuca kośćmi, czy mina znika tylko raz i czy obaj gracze zachowują zgodny stan.

Próby CLI ze wznowieniem po restarcie i ze starszym zapisem gościa uruchamia `cargo test -p icewing-cli --test device_resume`. Obejmują drugi szablon, wybór ofiary miny, kolejność wybuchów i rzuty gościa.

## Próba wydajności na zintegrowanej grafice

Po zakończeniu pozostałych prób uruchom w PowerShell 7 z katalogu projektu

```powershell
./docs/scripts/test-performance.ps1 -Bin scratch/icewing-play-26 -Pack scratch/icewing-play-26/pack -Adapter 'AMD Radeon(TM) Graphics'
```

Dla innego układu podaj jego nazwę z dziennika Bevy. Skrypt sprawdza wybór adaptera i presetu w logu, tworzy oddzielne profile oraz zachowuje zrzuty, skrypty i `samples.csv` w nowym katalogu pod `scratch/performance`. W dwóch ujęciach tej samej sceny z dziewięcioma statkami mierzy Low i Medium w 1920×1080. Po 300 klatkach rozgrzewki zapisuje trzy próby po 300 klatek. Opcje `-View close`, `-Preset medium`, `-Size 1280x720` i `-Samples 1` pozwalają zawęzić próbę. Zapisuj również najdłuższe czasy klatek. Wynik dotyczy ustalonego ujęcia po animacji ruchu.
