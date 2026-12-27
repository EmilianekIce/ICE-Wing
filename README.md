# ICE-Wing

Aplikacja open source do gry w X-Wing 2.5 online, peer-to-peer (host i gość, bez serwera gry). Napisana w Rust (Bevy, egui, iroh).

Aplikacja obsługuje połączenie dwóch graczy, import eskadr XWS, tarcze, manewry, akcje i odtwarzanie partii. Panel walki obsługuje rzuty, modyfikacje kości i obrażenia. Gracze sami inicjują zdolności opcjonalne. Silnik rozlicza obowiązkowe skutki i sprawdza wybory.

Ta wersja używa protokołu `icewing/26` i formatu zapisu 23. Starsze zapisy wymagają wcześniejszej wersji programu. Obaj gracze powinni mieć to samo wydanie gry i zgodne dane kart.

## Pobierz i zagraj

[**Windows x64**](https://github.com/EmilianekIce/ICE-Wing/releases/latest/download/ICE-Wing-windows-x86_64.exe) · [**Linux x86-64**](https://github.com/EmilianekIce/ICE-Wing/releases/latest/download/ICE-Wing-linux-x86_64) · [Wszystkie wydania](https://github.com/EmilianekIce/ICE-Wing/releases)

Pobierz jeden plik do folderu, w którym możesz zapisywać pliki. Gra ma w środku dane, grafiki i modele. Nie wymaga instalacji ani konta GitHub. To wersja testowa. Numer wydania programu jest niezależny od numeru protokołu.

W Windows otwórz `ICE-Wing-windows-x86_64.exe`. W Linuksie potrzebujesz pulpitu, sterownika Vulkan oraz bibliotek okien, ALSA i udev. W folderze pobierania wykonaj

```sh
chmod +x ICE-Wing-linux-x86_64
./ICE-Wing-linux-x86_64
```

Każdemu graczowi wystarcza plik dla własnego systemu. Jedna osoba wybiera **Host a game** i przekazuje kod zaproszenia drugiej. Druga wkleja go w **Join a game**. Zachowaj domyślne ustawienia połączenia, zwłaszcza gdy sieć blokuje bezpośredni ruch UDP.

Pierwsze uruchomienie tworzy lokalną kopię zasobów w `bundles` w profilu gracza. Zostaw około 550 MB wolnego miejsca poza samym programem. Profil znajduje się domyślnie w `%APPDATA%\ICE-Wing` lub `~/.icewing`. Opcja `--data-dir` pozwala go zmienić. Przeniesienie samego programu nie przenosi ustawień, kluczy ani zapisów. Budowanie plików opisano w [instrukcji portable](docs/portable.md).

## Aktualizacje

Przy zwykłym uruchomieniu wersja portable sprawdza w tle najnowsze wydanie na GitHubie. Jeśli jest nowsze, pobiera cały plik dla Twojego systemu i sprawdza podpis Ed25519 oraz rozmiar i sumę SHA-256. Po komunikacie **Restart to use** zamknij grę i uruchom ją ponownie. Bieżąca partia pozostaje na poprzedniej wersji. Obok programu zostaje kopia w folderze z końcówką `.previous-<wersja>`. Przyda się do starych zapisów.

W **Settings → Updates and card data** wyłącz **Automatically update ICE-Wing at startup**, aby zrezygnować z kolejnych aktualizacji programu. Karty YASB mają osobną opcję. Uruchomienie z `--offline` wyłącza obie aktualizacje. Samo `--check-update` sprawdza wersję bez instalowania. Starsze pliki testowe, w tym 26, wymagają jednorazowego pobrania nowego wydania.

**Prywatność.** Sprawdzanie aktualizacji łączy się z GitHubem bez przesyłania profilu gracza, kluczy i zapisów. Kod zaproszenia może zawierać adresy sieciowe. Przekaż go prywatnie tylko przeciwnikowi. Nie udostępniaj folderu profilu ani plików `.key` i `.icesecret`. Połączenie gry jest niezależne od aktualizacji.

## Trening z Razor Crest

Po kompilacji ze źródeł użyj `./docs/scripts/local-match.ps1 -RazorCrest -Pack pack`. W oknie gospodarza w fazie System kliknij tytuł Razor Crest na karcie statku i wybierz **Reveal and equip**. Obok tytułu pojawi się Contraband Cybernetics z jednym ładunkiem. Użyj Ctrl+Z, aby przećwiczyć cofanie. Oba okna korzystają z tej samej partii na jednym komputerze.

## Trening z Ghostem i AP-5

Po zbudowaniu aplikacji i danych uruchom `./docs/scripts/local-match.ps1 -Docking -Pack pack`. Otworzą się dwa okna. W oknie Rebelii w fazie System wybierz `Reserve`, potem `Rear guides` i prostą 1. AP-5 opuszcza nosiciela, może wykonać jedną akcję i pomija aktywację w tej rundzie. Cofnij ruch przez Ctrl+Z, aby sprawdzić inne ustawienie. Trening z opcją `-Capture` sprawdza stan początkowy bez pokazywania okien.

## Misje XWA 50P

Zaimportuj obie eskadry XWS. Ostrzeżenia dotyczące formatu Standard pozwalają nadal rozegrać partię treningową. W `Setup` host otwiera `Mission` i wybiera tryb. Wariant ręczny pozwala każdemu wpisać własne punkty za cele w fazie `End`. Pozostałe tryby naliczają je od drugiej rundy.

| Misja | Co zrobić przy stole |
|---|---|
| Chance Engagement | Podejdź do środkowego satelity na zasięg 0–2. |
| Assault at the Satellite Array | Rozstawcie cztery dodatkowe satelity. Przy kontroli w zasięgu 0–1 średni i duży statek liczą się podwójnie. |
| Scramble the Transmissions | Użyj akcji `Scramble`, by przejąć satelitę aż do kolejnej zmiany właściciela. |
| Salvage Mission | Wybierz `Tow`, żeby holować skrzynię. Po zrzucie jej miejsce wskazuje przeciwnik. |
| Ancient Knowledge | Akcja `Transmit` zużywa ładunek. Wiedzę można wydać podczas walki. Zdobywca czterech punktów za cele wskazuje statek, który traci wiedzę. |

W misjach z kilkoma celami rzućcie o kolejność w `Setup` i rozstawiajcie znaczniki na zmianę. Numer 0 oznacza środek. Panel wyniku rozdziela punkty za statki, połowy, deficyt i cele. Zakończenie fazy `End` sprawdza eliminację, próg 50 punktów i limit 12 rund. [Szczegóły zasad XWA](docs/rules-notes.md).

## Rozstawienie z przeszkodami

1. Po imporcie każdy gracz otwiera `Obstacles`, wybiera trzy różne żetony i klika `Confirm selection`. Jeśli XWS zawiera poprawny zestaw, wystarczy go zatwierdzić. Do treningu na pustej macie obaj gracze pomijają ten krok.
2. Wykonajcie rzut o pierwszego gracza na górnym pasku. Rozstawcie cele misji. Zaczynając od pierwszego gracza, na zmianę wybierajcie po jednym z sześciu żetonów ze wspólnej puli. Obracaj żeton przez `Q` i `E` co 15° lub z `Shift` co 1°. Kliknij matę, żeby go położyć. Własne położone żetony możesz przeciągać w `Setup`. `Esc` anuluje wybór.
3. Cały [obrys przeszkody](docs/obstacle-geometry.md) musi leżeć dalej niż 200 mm od krawędzi i dalej niż 100 mm od innych przeszkód. Omiń cele misji. W misji z przeszkodami rozstawcie statki w zasięgu 1 własnej krawędzi od najniższej inicjatywy. Przy remisie zaczyna pierwszy gracz. W `Manual` pozycje statków można ustawić swobodnie.

Na Windows po `cargo build -p icewing-app` można otworzyć dwa lokalne okna z gotowymi eskadrami przez `./docs/scripts/local-match.ps1 -Obstacles`. Wariant `-Devices` otwiera aktywację z trzema bombowcami i myśliwcem, bombą protonową z bezpiecznikiem, miną zbliżeniową i bombą jonową. Potrzebuje paczki z programami urządzeń. Bez tych flag trening startuje z pustą przestrzenią między eskadrami.

## Bomby, miny i przeszkody z kart

Trening wyboru wybuchów uruchomisz przez `./docs/scripts/local-match.ps1 -Detonations` z aktualną paczką. Po aktywacji czterech statków na stole są dwa Thermal Detonators, Blazer Bomb i chmura Electro-Chaff. Każdy z graczy rozlicza rzuty swoich statków w swoim oknie.

W fazie `System` kliknij kartę urządzenia. Jeśli zmieniasz szablon, najpierw kliknij odpowiednią zdolność lub ulepszenie, np. `Nimble Bomber` na karcie pilota. Powtórzenie tego samego wyboru go anuluje. Do wystrzelenia bomby prostą 5 służy `Trajectory Simulator`. Przy kilku bombach wskaż kartę, z której wydajesz ładunek. Po wystawieniu urządzenia statek nie może już wyjść z maskowania w tej samej fazie. [Wymiary i pomiar od krawędzi żetonów](docs/device-geometry.md).

Dla dwóch Thermal Detonators ustawiasz szablony osobno. Po pierwszym zrzucie możesz użyć `Delayed Fuses`. Następnie wybierz `Place second Thermal Detonator`. Po drugim zrzucie masz kolejną okazję do użycia karty.

Na końcu aktywacji kliknij `Next phase`. Przy równoczesnych detonacjach każdy gracz wybiera kolejność własnych urządzeń, zaczynając od pierwszego gracza. Kliknij numer w panelu `Resolve next device`. Przed kolejnym wyborem rozlicz karty związane z poprzednim wybuchem. Mina reaguje na przelot lub nałożenie. Przy zrzucie Cluster Mines pod kilka statków najpierw wskaż ofiary poszczególnych min. Przy ładunku sejsmicznym wskaż przeszkodę. Po wykonaniu rzutów i decyzji ponownie wybierz `Next phase`, jeśli gra nadal jest w aktywacji.

Blazer Bomb pozostawia Blaze po rozliczeniu wybuchu. Electro-Chaff Missiles wystrzeliwuje chmurę. Obie przeszkody zaczynają z jednym bezpiecznikiem. Akcje na kartach Rigged Cargo Chute i Spare Parts Canisters wystawiają pozostałe dwa rodzaje przeszkód.

## Obiekty zdalne

Trening komandosów uruchamia `./docs/scripts/local-match.ps1 -Commandos -Pack pack`. W oknie Rebelii wybierz `Remotes` i prostą 2. Pomiń ruch obu statków. W fazie walki po pominięciu obu ataków statków otwórz `Remotes`, wybierz `Attack` i kliknij myśliwiec. Każde okno modyfikacji zamknij przez `Done` po stronie gracza wykonującego dany krok.

Trening w dwóch oknach uruchamia `./docs/scripts/local-match.ps1 -Remotes -Pack pack`. W fazie System po stronie Separatystów otwórz `Remotes` i wybierz kierunek prowadnicy sondy oraz szablon. Kąty są liczone od osi +Y maty zgodnie z ruchem wskazówek zegara. Możesz też pozostawić sondę na miejscu. Przy namierzaniu i zagłuszaniu silnik uwzględnia zasięg od własnej sondy. Po przelocie przeciwnika przez rój właściciel roju wskazuje przednie lub tylne prowadnice statku.

W zwykłej partii kliknij Discord Missiles na początku walki lub DRK-1 Probe Droids w End i wybierz szablon. Osobny trening rozstawienia uruchamia `./docs/scripts/local-match.ps1 -Buoys -Pack pack`. Z Sensor Buoy Suite przed wystawieniem statków wybierz w `Remotes` swój statek i kliknij matę osobno dla każdej boi. Obracaj przez Q i E, z Shift po 1°. Cały żeton musi być dalej niż 200 mm od każdej krawędzi. Przed walką tego statku kliknij kartę, aby namierzyć statek przy boi.

To wersja testowa. Część zdolności, pozostałe obiekty zdalne, rezerwa i dokowanie nadal wymagają pracy. Przed partią użyj tej samej wersji programu i danych po obu stronach.

## Walka

Gdy kilka równie krótkich linii strzału daje różne wyniki zasłonięcia, zwykłe kliknięcie celu wybiera czystą linię. Kliknięcie z `Shift` wybiera linię przez przeszkodę. Liczba przeszkód na tej linii nie mnoży premii do obrony.

Po deklaracji ataku oba ekrany pokazują zasięg i tacki. Kliknij `Roll` w swojej kolejce. W oknie modyfikacji kliknij żeton lub Moc, a do przerzutu możesz najpierw zaznaczyć kości. Przycisk `Done` kończy bieżące okno. Przed neutralizacją i po niej najpierw kończy swój krok atakujący, potem obrońca. Obrońca w ostatnim oknie wybiera `Apply damage`. Po ataku wraca konsola statku.

Odkryte uszkodzenia znajdziesz nad kartą pilota. Własną odkrytą kartę z akcją naprawy można zakryć przez `Repair`. Gdy zdolność pozwala naprawić jedną z kilku odkrytych kart, wskaż ją w oknie wyboru. Przy kilku zakrytych uszkodzeniach gracz uruchamia losowanie. Obrażenia spoza walki wprowadzisz w `More → Manual tools`. W trybie zaawansowanym prawy klik na własnej kości otwiera wybór ścianki.

## Start

Użyj wersji Rust z [rust-toolchain.toml](rust-toolchain.toml). W katalogu projektu uruchom `cargo run -p icewing-app -- --offline`. Z lokalną paczką `pack/` gra wczyta karty i grafikę. Do próby bez paczki dodaj `--no-pack`. Opcja `--offline` wyłącza aktualizacje programu i kart. Połączenie gry P2P działa osobno.

- [Próba z drugim graczem](docs/playtest.md) opisuje łączenie i wznawianie gry.
- [Źródła danych](docs/sources.md) i [format paczki](docs/pack-format.md) opisują przygotowanie kart i zasobów.
- [Przygotowanie wydań](docs/portable.md) opisuje budowanie, pakowanie i podpisywanie programu.

## Sprawdzenie projektu

Po zbudowaniu aplikacji możesz rozegrać partię w dwóch oknach na jednym komputerze. W PowerShell uruchom `./docs/scripts/local-match.ps1 -Pack pack` z lokalną paczką testową albo wskaż własny katalog paczki XWA 50P 2.2 z nowymi programami kart. Każda próba tworzy osobny katalog w `scratch/training`. Oba okna są sterowane ręcznie. Opcja `-Capture` uruchamia próbę automatyczną i porównuje stan obu stron po rozstawieniu.

Uruchom `cargo test --workspace`. Na Windows po `cargo build -p icewing-cli` uruchom w PowerShell `./docs/scripts/test-session.ps1`. Skrypt rozgrywa rundę na dwóch lokalnych procesach i porównuje wynik obu graczy z odtworzeniem obu zapisów. Każda próba ma osobny katalog w `scratch/`.

## Licencja i materiały innych twórców

Kod ICE-Wing udostępniamy na licencji [GPL-3.0-only](LICENSE). Projekt ma charakter fanowski. Nie jest powiązany z Lucasfilm, Disney, Fantasy Flight Games ani Atomic Mass Games.

W wydaniach portable wykorzystaliśmy m.in. grafiki kart z Project Goldenrod oraz modele, maty i żetony z modu X-Wing do Tabletop Simulator. Prawa do materiałów innych twórców pozostają przy ich właścicielach. Ich źródła i ograniczenia licencyjne opisują [wykaz materiałów](docs/third-party-assets.md), [NOTICE](NOTICE) oraz [teksty licencji](LICENSES/).
