# Protokół sieci ICE-Wing (`icewing/45`)

Wersja 45 dodała Blitzwing. Osobny tryb korzysta z istniejącego pola `Hello.campaign` z wartością `Some(Blitzwing)`. Obaj gracze muszą mieć wersję z osobnym trybem. Po wymianie dwóch eskadr XWA po 25 punktów i wybraniu przeszkód host wysyła `SetScenario` automatycznie. Wczytywanie starszych partii z ręcznym wyborem pozostaje możliwe. Wariant nie należy do losowania misji. Zegar 15 minut rusza w pierwszym Planning. Host wysyła też numer rundy i czas rozpoczęcia Planning w milisekundach zegara partii. Pauza zatrzymuje oba liczniki. Upływ 60 sekund sygnalizujemy graczom, bez zmiany tarcz lub potwierdzeń.

Wersja 44 dodaje akcję `Concede`. Po potwierdzeniu poddania sekwencer kończy grę zwycięstwem przeciwnika. Po tym wpisie dozwolony jest tylko czat.

Obie strony używają protokołu 45 i formatu zapisu 28. Program otwiera też zapis 27, zapis 26 z protokołów 29 i 30 oraz zapis 25 z protokołu 28. Wersja 27 wymaga zapisu 24. Wersja 26 wymaga zapisu 23. Wersja 25 wymaga zapisu 22. Wersja 24 wymaga zapisu 21. Wersja 23 wymaga zapisu 20. Wersja 22 wymaga zapisu 19. Wersja 21 wymaga zapisu 18. Wersja 20 z przeszkodami używała zapisu 17, a wersja 19 z misjami zapisu 16. Do odtworzenia starszej partii zachowaj odpowiadający jej program.

## AI Made od protokołu 40

Od protokołu 41 host wystawia Rebelię, a gość Imperium. Weryfikacja sprawdza każdą kartę według misji i strony gracza. Zmiana protokołu oddziela klientów, którzy oczekują innych eskadr podczas ujawniania. W historii z 0.8.18 dozwolona jest także kompletna para identycznych eskadr z dawnego zestawu danej bitwy. Po wznowieniu rozstawiania statki zachowują pierwotne pozycje.

Wariant `Scenario::Trilogy(Battle)` na końcu listy scenariuszy rozróżnia 21 misji również w `Hello`, uzgodnieniu meczu i zapisie 27. Przy powtarzających się pilotach o miejscu w szyku decyduje kolejność na liście. Gracze korzystają ze wspólnych zasad kontroli stref. Położenie stref wyznaczają bitwa i runda. Punktacja używa istniejących wpisów `ObjectivesScored` i cofania `UndoOp::Objectives`. Do zakończenia partii wystarcza eliminacja, w pozostałych przypadkach wynik rozstrzyga się po ósmej rundzie.

## Campaign od protokołu 38

Yavin, Coruscant i Endor obsługują Solo na dwóch lokalnych sesjach oraz 1v1 przez kod lub dobieranie graczy. Pula pięciu losowanych scenariuszy XWA pozostaje oddzielna. Host atakuje, gość broni. W `Hello` gracze uzgadniają wariant przed rozpoczęciem sesji. Zwykłe dołączanie kodem pozwala przyjąć wybór hosta. Wejście z wybranej bitwy wymaga zgodności. W matchmakingu zgodny musi być również brak wyboru w zwykłej grze.

Gracze wymieniają standardowe eskadry dla swoich stron. Po ujawnieniu obu i uzgodnieniu wsparcia kart host ustawia wybraną misję i zaczyna rzut o pierwszeństwo. Każdy klient rozstawia swoje statki i potwierdza przejście do Planning. Wznowienie korzysta z tego samego logu i sprawdza jego zgodność z misją i składami. Prefiks `host-online-<bitwa>-` identyfikuje misję również w zapisie przerwanym przed `SetScenario`. Gość wraca przez zaproszenie z tego samego profilu.

Yavin używa `ProtonShot`, Coruscant i Endor używają `MissionStrike`. Historia potwierdzonych rzutów i stan statków wyznaczają nosiciela oraz stan generatorów. Zapis 27 zachowuje dotychczasowe pola. Do odczytu zapisu i powtórki potrzebny jest klient z obsługą danej misji.

## Dorzut kości z karty w protokole 37

W trakcie modyfikacji bieżącej puli jej właściciel może użyć pominiętej zdolności z okna przed rzutem, jeśli zwiększa ona liczbę kości tej puli. Gracz wskazuje kartę. Zwykłe `UseCardAbility` sprawdza właściciela, warunki, koszt i limit. Do `AttackStep` dopisano `ExtraAttack(n)` i `ExtraDefense(n)`. Używają dotychczasowych trzech akcji rzutu z `RollSpec::Attack` albo `RollSpec::Defense` dla samych nowych kości. Silnik odrzuca złą liczbę kości i rzut drugiego gracza.

`RollReveal` dopisuje nowe wyniki pod identyfikatorem pierwotnego rzutu, zachowuje maskę przerzutów i ponownie otwiera okna modyfikacji od przeciwnika rzucającego. `DiceAdded` podaje oba identyfikatory i jedynie nowe ścianki. Skutki już rozliczonego rzutu pozostają w mocy, w tym wynik zgadywania C-3PO. Gdy silnik pominął rzut zerem kości, dorzut tworzy pierwszą pulę. Wtedy zdarzeniem jest zwykłe `DiceRolled`. Dla warunku o modyfikacji czerwonych kości silnik pobiera fakty z przejścia do obrony, więc późniejsze zmiany zielonych kości nie aktywują Kallusa. Jak inne ujawnione rzuty dorzut pozostaje w historii Live. Zapisy mają dalej format 27. Do odtworzenia partii z dorzutem potrzebna jest ta wersja reguł.

Do trzech zdolności wybranych przez gracza czeka lokalnie u tego gracza. Gra sprawdza je niezależnie po zmianach stołu. Do hosta trafia zwykła intencja użycia karty dopiero wtedy, kiedy wolno ją zagrać. Zgłoszenie znika po przyjęciu akcji. Kolejka nie jest częścią zapisu, migawki ani sygnałów P2P.

## Wspólna edycja stołu w protokole 36

Po ujawnieniu obu eskadr i zakończeniu bieżących rzutów jedna ze stron może otworzyć Manual. `Frame::Manual` przenosi żądanie z identyfikatorem szkicu i wersją listy. Host porządkuje wiadomości. Obaj klienci obliczają skutki tych samych typowanych operacji. Pozycję statku podczas swobodnego przeciągania gra przesyła osobno. Położenie końcowe manewru z szablonu pojawia się dopiero po zatwierdzeniu. Pole `cycle` w `PhaseReady` pozwala odrzucić zgody na zmianę fazy sprzed rozpoczęcia edycji.

Wspólna lista, przekazywanie edycji, cofanie wpisów i głosowanie nie zwiększają `seq`. Czat zachowuje swoją ścieżkę w logu. W czasie przeglądu każda strona osobno akceptuje ten sam zestaw zmian. Powrót do edycji kasuje głosy. Dopiero po obu zgodach host zapisuje jeden `ManualBatch`. Obie strony mogą poprosić o `ManualRevert` ostatniego zestawu, także po czacie. Cofnięcie wymaga ponownego przeglądu i dwóch zgód. Zwykłe `Undo` nie może przekroczyć wspólnego wpisu.

Rozłączenie unieważnia szkic. Własne potwierdzenie przeglądu jest przechowywane lokalnie w pliku `*.icemanual` obok zapisu. Brak rozpoznanego potwierdzenia nowego wpisu przy synchronizacji powoduje pokazanie oferty historii z listą zmian, także dla `LogTail`. Samo odtworzenie zapisu sprawdza skutki i skróty. Nie potwierdza kliknięć graczy. Format zapisu pozostaje 27. Starsze programy nie znają nowych wariantów akcji i cofania.

## Reguły kart i akcje łączone w protokole 35

Od wersji 0.8.6 akcja łączona może pozostawić zwykły krok akcji po zdolności karty. Obie strony muszą rozliczać identycznie także koszty, modyfikacje kości i nowy moment `Ev::LinkedAction`. Inny protokół uniemożliwia połączenie ze starszym silnikiem. Format pliku pozostaje ten sam. Jeżeli po zmianie reguł odtworzenie da inny skrót, do dokończenia partii użyj poprzedniej wersji i odpowiadających jej danych.

## Obserwacja na żywo (`icewing-observer/3`)

Wersja 3 rozpoznaje bitwy AI Made. Wersja 2 dodała do publicznego widoku znaczniki celów Campaign. Format linku pozostaje bez zmian. Każdy z dwóch graczy może na żądanie utworzyć osobny, tymczasowy endpoint iroh. Obsługuje wyłącznie ALPN obserwatora i domyślne przekaźniki. We fragmencie URL `#watch=v1…` jest 33-bajtowy adres zakodowany małymi literami Base32 bez dopełnienia. Zawiera publiczny identyfikator tego endpointu oraz indeks przekaźnika. Nie zawiera adresów IP ani ticketu gry. Każdy posiadacz linku może go przekazać dalej. Zatrzymanie udostępniania, tryb offline, zmiana partii lub wyjście zamyka endpoint i połączenia. Ponowne uruchomienie tworzy nowy adres.

Do każdego odbiorcy nadawca otwiera jednokierunkowy strumień QUIC. Długość ramki w bajtach to `u32` big-endian, od 1 do 8 MiB. Za nią idzie wiadomość postcard z [modułu linku](../crates/icewing-app/src/observer/link.rs). Pierwsza zawiera aktualną [projekcję publiczną](../crates/icewing-app/src/observer/public.rs) bez wcześniejszych zdarzeń i animacji. Następne przesyłają publiczne zmiany wraz z efektami albo sam zegar i matę. W razie przepełnienia kolejki odbiorca wraca do bieżącego obrazu. Liczba widzów nie ma limitu w aplikacji, a przepustowość nadawcy i przekaźnika ogranicza faktyczną liczbę połączeń.

Widz nie ma sesji gracza, wejścia do sekwencera, zapisu ani osi czasu. Link nie obsługuje zapytań o historię. Obserwacja nie zmienia protokołu gry, logu ani formatu zapisu 27. [Instrukcja udostępniania](watch.md).

## Wybór ustawienia po Tallon Roll w protokole 34

Po odsłonięciu manewru gracz wybiera ustawienie z przodu, pośrodku lub z tyłu. Klient 0.8.1 sprawdzał ścisłą zgodność z wpisem tarczy i nie obsługuje tego wyboru. Obaj gracze muszą używać nowej wersji. Format zapisu pozostaje 27. Do odtworzenia partii z nowym wyborem potrzebna jest wersja obsługująca protokół 34.

## Podgląd łuku i koordynacja w protokole 33

W trakcie wyboru celu gracz udostępnia łuk i zasięg broni. Służy do tego `Signal::AttackArc { seq, preview }`. Dla `ArcPreview::Attack { ship, weapon }` brak broni oznacza domyślną broń główną. Przy rozstawianiu `ArcPreview::Setup { ship, arc }` udostępnia ręcznie wybrany łuk z Measure. Pełny okrąg pozostaje lokalny. Miarkę nadal można pokazać przyciskiem **Show opponent**.

- Nadawca wysyła zmianę od razu, podtrzymuje widoczny łuk raz na sekundę i zamyka go przez `preview: None`. Bez odświeżenia łuk znika po trzech sekundach.
- Odbiorca sprawdza numer wpisu i liczy geometrię z własnego stanu gry. Przy ataku sprawdza właściciela, a w zwykłej partii także okno ataku. Gracz zachowuje własny widok w trakcie lokalnego pomiaru. Lista celów i wskazanie kursora zostają u atakującego. Sygnały nie zmieniają logu, numeru wpisu, hasha ani zapisu.

Na końcu `ShipAction` doszedł wariant `CoordinateNoTarget`. Przy braku celu próba zużywa akcję i rozlicza jej koszt, w tym stres za czerwoną akcję. Powstaje zdarzenie `ActionFailed`, bez otwierania akcji łączonej. Jeżeli jest cel, silnik zwraca `CoordinateTargetRequired` bez zmiany stanu. Wtedy gracz wybiera odbiorcę zwykłą akcją `Coordinate`. Format zapisu pozostaje 27. Odtworzenie logu zawierającego nowy wariant wymaga programu obsługującego protokół 33.

## Ruch za traktor w protokole 32

Na końcu `CardSlot` jest `Tractor`. Źródłem wyboru jest reguła gry, a identyfikator wskazuje przesuwany statek. Przy pierwszym osiągnięciu progu 1/2/3 w rundzie gracz, którego efekt przydzielił żeton, odpowiada przez `AbilityInput::Option`. Indeks 0 pozostawia statek, 1 oznacza boost 1 prosto, 2–7 to lewa i prawa beczka kolejno z wyrównaniem do przodu, do środka i do tyłu. Przy Pinpoint Tractor Array wybór następuje po obrocie wieżyczki. Po udanym przesunięciu przez przeciwnika właściciel statku wybiera brak obrotu (0), lewo (1) lub prawo (2). Obrót o 90° daje stres.

Oba wybory są częścią wspólnego stanu, cofania i powtórek. Format zapisu pozostaje 27. Starsze klienty nie znają nowego źródła wyboru. W przypadku starych logów z traktorem bez wpisów decyzji użyj wersji, w której powstały.

## Klient przeglądarkowy

Kod zaproszenia i wersja protokołu pozostają wspólne z programem natywnym. Klient WASM używa przekaźnika iroh przez WebSocket. Może być hostem albo gościem. Dołączenie do gry wymaga kodu z adresem przekaźnika. Tryb lokalny bez przekaźników i wiązanie gniazda UDP są niedostępne w przeglądarce. Host czeka do 35 sekund na gotowość przekaźnika. Połączenie przebiega między klientami, bez pośrednictwa strony z plikami gry.

Karty pochodzą z migawki strony. Gracze powinni mieć zgodne dane efektywne. Klucz gracza, zapis i lokalne sekrety są przechowywane w pamięci witryny. Do wznowienia użyj tej samej przeglądarki, profilu i adresu strony z tym samym portem. Obserwator dostaje przez `MessageChannel` wyłącznie publiczny widok partii. Odtworzenie własnego zapisu czyta go lokalnie. Więcej w [opisie wersji WWW](web.md).

## Prywatny import eskadr i wybór misji

W nowej partii każda lista najpierw przechodzi lokalną kontrolę danych i reguł. Do chwili wspólnego odkrycia pozostaje w pamięci sesji. Gracz widzi swoją listę w oknie oczekiwania. Nie ma jeszcze statków ani przeszkód w stanie gry, zapisie, powtórce czy transmisji obserwatora. Rozłączenie zachowuje lokalną listę. Po zamknięciu programu przed odkryciem trzeba ją wczytać ponownie.

1. Host przesyła `SquadReady` z wynikiem `BLAKE3("icewing/squad/1" || game_id || postcard(Squad) || nonce32)`. Losowy nonce ujawni dopiero razem z listą. Po synchronizacji wysyła ponownie to samo zobowiązanie.
2. Gość wysyła `SubmitSquad` dopiero wtedy, gdy zatwierdzi własną listę i zna zobowiązanie gospodarza. Odpowiedź jest przypisana do konkretnego zobowiązania. Zwykła ramka `Propose` z pierwszą eskadrą zostanie odrzucona.
3. Host sprawdza obie akcje na kopii stanu. Po odmowie `SquadRejected` gracz może ponowić import. Po sukcesie host przekazuje nonce i oba wpisy w jednej ramce `Squads`. Gość porównuje zobowiązanie, własną listę, karty i oba hashe. Każda strona publikuje całą parę jednocześnie. W logu są dwa kolejne `SpawnSquad`, najpierw hosta, potem gościa. Numery statków są niezależne od kolejności importu.
4. Od tej chwili do rozpoczęcia rzutu o pierwszego gracza host może wybrać misję ręcznie (`SetScenario`) lub ją wylosować. Cofnięcie nie może wycofać odkrytej eskadry. Skryptowe pozycje testowe mogą używać ręcznych ustawień.

### Losowanie misji

Od protokołu 31 losowanie korzysta z `RollSpec::Mission`. Host rozpoczyna je przez `RollCommit`, gość dokłada swój wkład, a host ujawnia wynik przez `RollReveal`. Obaj gracze i odtworzenie logu obliczają indeks w tej samej kolejności misji XWA (`XWA_MISSIONS`). Na początku losowanie obejmuje pięć misji. Jeśli misja jest już wybrana, każde kolejne losowanie pomija bieżący scenariusz.

Po ujawnieniu obie strony dostają `MissionDrawn` z numerem losowania i scenariuszem. `RollOutcome::Mission` zachowuje wynik. Tylko ostatni wynik może być aktywny. Ręczna zmiana misji kończy serię losowań, a jej cofnięcie przywraca oznaczenie i numer losowania. W starszych zapisach wybór zapisany przez `SetScenario` nie zawiera informacji o losowaniu.

## Wspólna mata

Po synchronizacji i każdej zmianie maty host wysyła `HostMat` z nazwą wybranej grafiki, również przy ponownym połączeniu. Dla opcji domyślnej host podaje nazwę konkretnej maty, a dla generowanego tła z gwiazdami wysyła `stars`. Nazwa ma od 1 do 96 bajtów i zawiera tylko litery ASCII, cyfry, `-` lub `_`. Gość wyszukuje ją we własnym katalogu mat. W razie braku pliku korzysta z domyślnej maty. Klient bez grafiki (CLI) może pominąć wysyłanie ramki.

Gość zachowuje ostatnią matę w trakcie rozłączenia. Wyjście z sesji przywraca jego własny wybór. Jakość tekstury pozostaje lokalna. Ramka nie zmienia profilu gościa, numeru wpisu, hasha ani zapisu partii.

## Zgoda na zmianę fazy i zegar

W partii z regułami obaj gracze wysyłają `PhaseReady` ze wspólnym numerem ostatniej akcji innej niż czat. Host sekwencjonuje wpis `NextPhase` po drugiej zgodzie. W Planning przy ustawionych tarczach i braku rozstrzygnięcia najpierw uruchamia rzut `FirstPlayer`. Zgody obejmują trzy wpisy rzutu i jedno przejście do System. Rzut rozstawienia pozostaje ręczny. Zmiana pozycji, cofnięcie, ponowna synchronizacja lub zerwanie połączenia kasują zgody. Powtórzenie przycisku i czat nie zastępują drugiej zgody. Zgody są przejściowe, poza stanem gry i logiem. Skrypty techniczne bez reguł zachowują pojedynczy krok.

Przerwana próba nawiązania połączenia przychodzącego przed `Hello` zostaje w logu diagnostycznym hosta. Podczas oczekiwania host otrzyma komunikat o niezgodnym protokole lub odmowie innemu gościowi. Błędy innych prób podczas trwającej sesji nie generują toastów. Utrata aktywnego połączenia nadal wywołuje `Disconnected` i zatrzymuje zegar.

Poza Blitzwing zegar startuje po wejściu w System w pierwszej rundzie i działa również podczas planowania w następnych rundach. Obaj gracze mogą nacisnąć zegar, żeby wstrzymać lub wznowić odliczanie. Gość wysyła `PauseClock` z żądanym stanem pauzy. Host synchronizuje czas i stan pauzy przez `MatchClock` po zmianie, po ponownym połączeniu oraz co 15 sekund podczas odliczania. Rozłączenie zatrzymuje odliczanie niezależnie od ręcznej pauzy. Powrót do gry nie kasuje ręcznej pauzy.

Po upływie czasu gracze kończą bieżącą rundę. Przy potwierdzeniu fazy End sekwencer rozlicza wynik przez FinishTimedRound. Zegar nie zmienia fazy, numeru wpisu, hasha ani potwierdzeń graczy. Czas i ręczna pauza należą do metadanych zapisu.

## Tarcze i wyposażenie

Wersja 26 rozróżnia pokazanie tarczy i odsłonięcie do aktywacji. Gdy stan oczekuje potwierdzenia podglądu, właściciel używa tej samej pary manewru i nonce co w zwykłym odsłonięciu. Pokazanie nie generuje zdarzenia aktywacji. Po trafnej deklaracji Cassiana właściciel może zachować swoją tarczę lub przesłać nowe zobowiązanie. Po cofnięciu zmiany musi mieć lokalny sekret również do poprzedniego zobowiązania.

W eskadrze z Razor Crest obie strony dostają ten sam katalog dostępnych kart. Wybór i losowy nonce zostają w lokalnym pliku sekretów. Log rozstawienia zawiera wyłącznie zobowiązanie do wybranej karty. Przy odsłonięciu obie strony weryfikują zgodność klucza i nonce oraz przynależność do katalogu. Zapis publiczny nie wystarczy do wznowienia gry właściciela bez jego pliku sekretów.

Zapis 23 obejmuje też bieżące wypożyczenia wyposażenia, odroczone skutki przeszkód i wybory wyników rzutów. Przy wymianie na kartach zostają ich ładunki, strony, żetony i wykorzystane limity. Identyfikatory sąsiednich kart nie zmieniają się. Koniec partii przywraca wyposażenie pierwotnych statków.

## Rezerwa i dokowanie

Wersja 25 rozdziela statki na stole od statków w rezerwie. Oba zbiory korzystają ze wspólnej numeracji obiektów. Identyfikator nie zmienia się po powrocie. Polecenie `Dock` przenosi statek do nosiciela, a `Deploy` zawiera identyfikator promu, wybór prowadnic i manewr. `ShareShields` zapisuje, ile tarcz kapsuły gracz zamierza wydać przed tarczami nosiciela. `PlaceReserve` ustala położenie wracającego statku. W przypadku wypuszczenia awaryjnego właściciel wybiera manewr albo `Abandon`. Po deklaracji manewru następuje osobny rzut obrażeń krytycznych przez zwykły protokół zatwierdzenia i ujawnienia.

Zapis 22 przechowuje m.in. oryginalną kartę nosiciela, pasażera, powiązania GA-97, rundę i krawędzie powrotu, nierozliczone wybory oraz dodatkowe dane programów kart. Odtworzenie nie wymaga odczytu nowych opisów kart z paczki. Test `device_resume` obejmuje restart obu procesów przed decyzją o awaryjnym wypuszczeniu i ponownie przed rzutem.

## Obiekty zdalne i decyzje z kart

Wersja 24 dodaje `RelocateTeam`. Pole `device` wskazuje oddział, a `template` zawiera wybrany manewr albo `None` przy pozostaniu w miejscu. Na początku aktywacji właściciele rozpatrują swoje oddziały w kolejności graczy. `Engage` i `Pass` przyjmują również identyfikator oddziału. Koszt ataku schodzi z żetonu. `ModifyDice` z `ModSource::Commando` wskazuje jedną kość skupienia. Zapis 21 przechowuje m.in. stan ładunków i zaangażowania oddziału, wykorzystanie modyfikacji w bieżącym ataku, dodatkowe warunki wyboru celu oraz stan wyborów właściciela przeciwnej eskadry. Przy wznowieniu gra korzysta z programów dołączonych do zapisu.

Wersja 23 wprowadza `PlaceBuoy` (statek, środek, kąt) i `RelocateProbe` (identyfikator sondy, numer prowadnicy 0–4, strona łuku albo prosta). Wybór prowadnic roju przechodzi przez `AbilityInput::Option`. Każdy obiekt zdalny ma własny identyfikator z puli obiektów stołu. Atak używa tego samego protokołu i tych samych okien modyfikacji co atak na statek. Zapis 20 przechowuje uszkodzenia żetonu, użyte zdolności rozstawienia, odroczone usunięcia przy inicjatywie 0, momenty z liczbą skutków oraz oczekujący wybór naprawy. Wiele zakrytych kart do naprawy wymaga wspólnego losowania indeksu.

## Przyznana akcja z karty

Właściciel statku może odpowiedzieć na `Wait::Action` przez `UseCardAbility` z nagłówkiem `Action`, o ile pasuje filtr. Przy wyborze celów uprawnienie czeka pod ramką `Wait::Targets`. Rozpoczęcie akcji zużywa uprawnienie i rozlicza kolor. Rezygnacja podczas wskazywania celu pozostawia uprawnienie. Przyznana akcja zachowuje zwykły krok po manewrze.

## Urządzenia i rezerwa przy rozstawieniu

W protokole 22 `DeviceChoice.prompt` rozróżnia wskazanie statku pod miną, przeszkody, kolejnego urządzenia i potwierdzenie drugiego zrzutu. `ResolveDevice.target` zawiera odpowiednio identyfikator statku, przeszkody, urządzenia albo statku dokonującego zrzutu. Odpowiedź innego gracza lub identyfikator spoza bieżącego zbioru są odrzucane. Zapis 19 zachowuje także zmiany prowadnic i szablonów, docelowy szablon drugiego zrzutu oraz bombę czekającą na wystawienie Blaze. Przeszkody z kart mają identyfikatory urządzeń. Układ sześciu przeszkód z rozstawienia pozostaje oddzielny.

Wersja 22 przekazuje również nazwę zdolności statku w eskadrze. Stan ataku zapisuje pierwotną liczbę kości każdej strony, a momenty zdolności zachowują informację o zniszczeniu po zdjęciu statku.

- Przy imporcie eskadry programy urządzeń trafiają do `Squad.extras`. Zrzut z karty używa `UseCardAbility`. Przy wyborze wyposażonej bomby odpowiedź to `AbilityInput::Card`. Host i gość obliczają pozycje i obrysy z tych samych wymiarów.
- `GameState.devices` zawiera aktywne żetony z właścicielem i pozycją, bezpieczniki, użycia w fazie systemowej, kolejkę detonacji i oczekujący wybór. Numer urządzenia pochodzi ze wspólnego licznika obiektów. Po cofnięciu numer nie wraca do puli.
- `ResolveDevice { target }` wysyła właściciel miny pod kilkoma statkami albo ładunku sejsmicznego. `CardSlot::Device` wskazuje źródło obowiązku na trafionym statku. Właściciel statku wykonuje rzuty `Ability`, `Damage` lub `ExposeDamage` ze standardowym wkładem drugiego gracza. Zakryta karta z Concussion Bomb otrzymuje tożsamość przy odkryciu.
- Jeśli detonacja wymaga rzutu albo decyzji, `NextPhase` pozostawia graczy w aktywacji. Kolejne przejście po wykonaniu obowiązków nie uruchamia tych samych bomb po raz drugi. `UndoOp::Devices` odtwarza stan urządzeń, a `UndoOp::ObstacleRemoved` przywraca przeszkodę przed namierzeniami.
- Rozstawienie załogi Boba Fett używa dotychczasowej akcji `SetPose`. Kontrolę kolejności, zasięgu od przeciwnika i styku z przeszkodą wykonuje rdzeń.

## Historia wcześniejszych wersji

Wersja 18 wprowadza dwa kroki przed obrażeniami. Obrońca zamyka modyfikację kości przez `EndDiceStep`. Silnik zapisuje pozostałe trafienia i krytyki. Po rozpatrzeniu kart atakujący kończy swój krok przez `EndDiceStep`, a obrońca zatwierdza obrażenia przez `RollCommit(Damage)`. Obaj gracze muszą używać protokołu 18. Zapisy mają format 15. Logi w formacie 14 przechodziły bezpośrednio do obrażeń i wymagają poprzedniej wersji gry.

Wersja 17 dodaje `ShipAction::Reposition` w `PerformAction` oraz rodzaje akcji `BarrelRoll` i `Boost`. Ruch z paska, koszt próby i skutki na kartach trafiają do jednego wpisu cofania. Przyznana przez kartę akcja ruchu używa tego samego rozliczenia również dla `ExecuteActionMove`. Zwykłe przesunięcie z menu ręcznego pozostaje bez kosztu. Starsze logi, w których ruch zużył uprawnienie, mogą dawać inny hash po odtworzeniu. Do ich odtwarzania zachowaj poprzedni build.

Do odczytu zapisów z wersji 13 użyj starszego buildu. Rozwojowe wersje 11 protokołu i 12 zapisu miały różne warianty `Wait` i `CardSlot`. Obaj gracze muszą mieć zgodny build. Kod: `crates/icewing-net` (`transport.rs` - iroh i ramki,
`session.rs` - gra), `crates/icewing-cli`.

## Uzgodnienie wsparcia kart

Po ujawnieniu obu eskadr klienci wymieniają propozycje ramką `Support`. Do wyboru są `None`, `May` z posortowaną listą zdolności z obu eskadr oraz `Queue` ze wspólnym limitem 1–99 na gracza. W każdym trybie obaj gracze uzgadniają też flagę `skip_empty`. Automatyczne `EndDiceStep` dotyczy tylko pustego okna modyfikacji cudzych kości. Pozycję May identyfikuje statek, karta, indeks zdolności i strona karty. Nie ujawniamy kart tajnych. Kopiowanie ustawia własną propozycję i wymaga oddzielnego potwierdzenia.

Host porządkuje zmiany. Zgody dotyczą tej samej wersji projektu, partii i obu instancji klientów. Po dwóch zgodach gość potwierdza jeszcze aktualność pary wersji, a host odblokowuje rozgrywkę. W czasie negocjacji gracz nie może wykonać ruchu, rozpocząć edycji ręcznej ani zmienić fazy. Po wznowieniu z nowego klienta wymagane są ponowne zgody. Ustalenie nie trafia do zapisu. Kolejka jest prywatna, a do logu wchodzi dopiero zwykłe, zatwierdzone `UseCardAbility`.

## Transport

- Biblioteka: `iroh 1.5.0` (QUIC w implementacji `noq 1.5`, TLS przez `rustls` + `ring`).
- ALPN: `icewing/45`. Niezgodna zmiana formatu ramek = nowy ALPN (etap 1 miał `icewing/1`,
  etap 6 `icewing/2`, krok 8b.4 `icewing/3`, 10b.2 `icewing/4`, 10c.1 `icewing/5`, 10c.1b `icewing/6`: zobowiązania w stanie, 10c.2 `icewing/7`: automaty manewrów, `UseAbility`, odnawianie, 10c.4 `icewing/8`: ładunki strony B kart dwustronnych, etap 11 `icewing/9`: broń w `Engage`, `RotateTurret`, wieżyczka w stanie, broń specjalna w kartach, razem z krokiem 12a: akcje statku `PerformAction`, zagłuszenie `ResolveJam`, 12b `icewing/10`: atak w stanie, nowe akcje i rzuty, patrz "Atak i rzuty 12b", P.13.1 `icewing/11`: silnik zdolności kart, patrz "Zdolności kart P.13.1"). Program z innym ALPN nie przejdzie TLS (iroh
  odrzuca połączenie przed `Hello`); kod zamknięcia 2 dostaje peer z tym samym ALPN i innym
  `Hello.proto`.
- Jedno połączenie QUIC host <-> gość i w nim **jeden dwukierunkowy strumień**. Otwiera go
  gość (`Connection::open_bi`) i od razu wysyła `Hello`; host przyjmuje go `accept_bi`
  (strumień QUIC jest widoczny dla drugiej strony dopiero po pierwszych bajtach).
- Kolejność ramek w strumieniu jest zachowana; zgubione pakiety QUIC wysyła ponownie.

## Ramki

Każda ramka: `u32` big-endian z długością ładunku, potem ładunek `postcard` (serde) typu `Frame`.
Maksymalny ładunek: 16 MiB (`MAX_FRAME_LEN`); większy prefiks = błąd i zamknięcie połączenia.
Czysty koniec strumienia na granicy ramki = peer zakończył wysyłanie.

```rust
enum Frame {                                   // indeks wariantu = varint postcard; nowe tylko na końcu
    Hello(Hello),                              // 0  pierwsza ramka w każdą stronę
    Ping(u64),                                 // 1  puls; transport sam odsyła Pong(ta sama wartość)
    Pong(u64),                                 // 2
    Text(String),                              // 3  próba sieci (gra używa akcji Chat)
    Propose { pid: u64, action: Action },      // 4  gość -> host
    Commit { entry: LogEntry, ack: Option<u64> },            // 5  host -> gość
    Reject { pid: u64, error: ActionError },                 // 6  host -> gość
    LogTail { from_seq: u64, entries: Vec<LogEntry>, last_pid: u64 },  // 7  host -> gość
    Snapshot { save: Vec<u8>, last_pid: u64 },               // 8  host -> gość, save = SaveFile::to_bytes()
    SyncRequest { game_id: GameId, seq: u64, state_hash: [u8; 32] },   // 9  gość -> host
    Signal(Signal),                                          // 10 w obie strony, poza logiem (protokół 4)
    PhaseReady { seq: u64, cycle: [u8; 16] },                // 11 obie strony
    PhaseRejected(ActionError),                              // 12 host -> gość
    MatchClock { elapsed_ms: u32, planning_start: Option<(u16, u32)>, paused: bool },           // 13 host -> gość
    SquadReady { commitment: Digest },                      // 14 host -> gość
    SubmitSquad { commitment: Digest, squad: Box<Squad> },  // 15 gość -> host
    Squads { nonce: Secret32, entries: Box<[LogEntry; 2]> }, // 16 host -> gość
    SquadRejected(ActionError),                            // 17 host -> gość
    PauseClock { paused: bool },                           // 18 gość -> host
    HostMat(String),                                       // 19 host -> gość
    Manual(Box<ManualMessage>),                            // 20 obie strony
    Support(Box<SupportMessage>),                          // 21 obie strony
}
struct Hello {
    proto: u32,            // PROTO_VERSION = 45 (45: Blitzwing, 44: poddanie partii, 43: kursor, rozstawienie, ponowne uzgodnienie kart i koniec po czasie, 42: pomijanie pustych okien modyfikacji, 41: Rebelia kontra Imperium, 40: misje trylogii, 39: uzgodnienie wsparcia kart, 38: wybór kampanii, 37: dorzut kości z karty, 36: wspólny szkic Manual, 35: reguły kart i akcje łączone, 34: ustawienie po Tallon Roll, 33: podgląd łuku i koordynacja bez celu, 32: ruch za traktor, 31: strona przeszkody, 30: mata hosta, 29: prywatny import i pauza, 28: zgody, zegar, wybór kości, 27: obrót celów, 26: akcje kart i tarcze, 25: rezerwa, dokowanie i okna kart, 24: komandosi i decyzje z kart, 23: zdalne, naprawy i liczba skutków zdarzenia, 22: kolejność urządzeń i pola kart, 21: urządzenia, 20: przeszkody i rozstawienie, 19: misje XWA 50P, aktywacja i karty przed neutralizacją, 18: neutralizacja, 17: akcje warunkowe, 16: inicjatywa i tarcza, 15: reguły walki, 14: pasek akcji i OnBarOf, 13: reguły P.13.4, 12: integracja P.13, SAVE_FORMAT 13; 11: silnik zdolności kart P.13.1, SAVE_FORMAT 12; 10: atak, rzuty ataku i obrażeń, krok 12b, SAVE_FORMAT 11; 3: krok 8b.4; 4: ramka Signal, Action::Undo bez pól; 5: zasady 10c.1, SAVE_FORMAT 6; 6: zobowiązania 10c.1b; 7: automaty 10c.2, SAVE_FORMAT 8; 8: strona B kart 10c.4, SAVE_FORMAT 9; 9: łuki i broń, etap 11, oraz akcje statku 12a, SAVE_FORMAT 10)
    app_version: String,
    data_hash: [u8; 32],   // skrót danych efektywnych kart; zera = bez paczki (statki testowe)
    base_hash: [u8; 32],   // skrót warstwy bazowej paczki (bez YASB); zera = brak
    yasb_sha: [u8; 20],    // commit YASB danych efektywnych (SHA-1); zera = brak
    game_id: GameId,       // [u8; 16]
    seq: u64,              // GameState::seq nadawcy
    state_hash: [u8; 32],  // state_hash nadawcy
    instance: u64,         // losowy numer instancji sesji (nowy przy każdym starcie programu)
    name: String,
    campaign: Option<Scenario>,
    accept_host_campaign: bool,
}
```

`Action`, `ActionError`, `LogEntry`, `GameId` to typy z `icewing-core` (ich kodowanie jest
częścią protokołu; zasady zmian: `icewing-core/src/state.rs`, `SAVE_FORMAT`).

Przykład na drucie: `Ping(1)` = `00 00 00 02 01 01`; `Text("hi")` = `00 00 00 04 03 02 68 69`;
`Propose{pid: 1, Chat{"a"}}` = `00 00 00 05 04 01 00 01 61`;
`Signal(Spot{x: 1, y: -1})` = `00 00 00 04 0a 00 02 01` (`i32` jako zigzag varint);
`Signal(Card{ship: 3, card: Upgrade(2)})` = `00 00 00 05 0a 03 03 01 02`. Tablice bajtów w
`Hello` idą wprost, bez długości (32, 32, 20, 16 i 32 B). Test
`frame::tests::wire_format_is_stable` sprawdza te przykłady, indeksy wszystkich wariantów
`Frame` (0-9 bez zmian od protokołu 2, 10 od protokołu 4) i układ `Hello` (bez zmian od
protokołu 3).

### Wskazania (`Signal`, protokół 4)

Znacznik, strzałka i podświetlenie pokazywane przeciwnikowi są ulotne i **nie są akcjami**:
idą ramką `Signal` tym samym strumieniem (`SendOn{conn}`), poza sekwencerem i logiem. Nie
zmieniają `GameState`, `seq`, `state_hash`, zapisu ani kolejki propozycji; nie są ponawiane
po rozłączeniu ani buforowane.

```rust
// icewing-core/src/signal.rs (serde, bez float; nowe warianty tylko na końcu)
enum CardSlot { Pilot, Upgrade(u8) }            // Upgrade: indeks jak w Action::FlipCard
enum Signal {
    Spot { x: i32, y: i32 },                    // 0  punkt na stole, mikrometry
    Ship { ship: ObjectId },                    // 1  podświetlenie statku
    Arrow { from: ObjectId, to: ObjectId },     // 2  strzałka od statku do statku
    Card { ship: ObjectId, card: CardSlot },    // 3  karta w nakładce
    Segment { ax: i32, ay: i32, bx: i32, by: i32 },  // 4  odcinek na stole (miarki)
    AttackArc { seq: u64, preview: Option<ArcPreview> }, // 5  podgląd łuku
}
```

- Nadawca (`Session::signal`): wysyła tylko w `LinkState::Live`, najwyżej 10 na sekundę
  (`SIGNAL_SEND_PER_SEC`, okno przesuwne 1 s); inaczej porzuca po cichu. Bez zdarzenia: echo
  lokalne rysuje aplikacja.
- Odbiorca: tylko w `Live` (gość w resync, w decyzji o migawce i przy innej wersji danych
  pomija), najwyżej 20 na sekundę (`SIGNAL_RECV_PER_SEC`; liczą się przyjęte), współrzędne
  przycięte do `+-POSE_LIMIT` (`Signal::clamped`). Identyfikatorów statków sesja nie sprawdza
  (nieznane pomija aplikacja). Wynik: `SessionEvent::Signal { from, signal }`, gdzie `from`
  to zawsze druga strona połączenia (u hosta `Guest`, u gościa `Host`), nie pole z ramki.

## Powitanie i odmowy

Gość wysyła `Hello`, host czyta je i zawsze odpowiada swoim `Hello`. Transport sprawdza tylko
`proto`; wersję danych (`data_hash`) i pola gry (`game_id`, `seq`, `state_hash`, `instance`)
porównuje sesja. Różny `data_hash` nie zamyka połączenia (od protokołu 3, opis niżej).

| Kod zamknięcia QUIC | Znaczenie | Gość |
|---|---|---|
| 0 | normalne (koniec, rozłączenie, `SetOnline(false)`, zerwanie) | łączy się ponownie |
| 1 | zastąpione nowym połączeniem tego samego gościa | łączy się ponownie |
| 2 | niezgodna wersja protokołu | `Fatal`, koniec |
| 3 | host ma już innego gościa w tej grze | `Fatal`, koniec |
| 4 | zarezerwowany (do protokołu 2: inna paczka danych); nikt go nie wysyła | `Fatal`, koniec |

Host zapamiętuje `EndpointId` pierwszego gościa, który przeszedł `Hello`, i do końca działania
procesu przyjmuje tylko jego (kolejne połączenia tego samego gościa zastępują stare, kod 1;
inny `EndpointId` dostaje kod 3). Gość, który ma wrócić po restarcie programu, potrzebuje
więc stałego klucza endpointu (`NetConfig::secret_key`, w CLI `--key <plik>`); bez niego klucz
jest losowany przy starcie.

## Puls i zerwanie

- Każda strona wysyła `Ping(µs od startu)` co 1 s; odpowiedź `Pong` daje `NetEvent::Rtt`.
  `Ping`/`Pong` nie wychodzą poza transport.
- Po 5 s bez odebrania kolejnych bajtów (`DEAD_AFTER`) transport zamyka połączenie
  i zgłasza `Disconnected`. Dzięki temu migawka może docierać przez wolny przekaźnik
  dłużej niż 5 s. Na odebranie całej ramki przewidziano najwyżej 120 s (`FRAME_TIMEOUT`).
- Zamknięcie przez peera jest wykrywane od razu.
- Gość po utracie połączenia łączy się ponownie z tego samego ticketu, bez końca, z odstępem
  250 ms, 500 ms, 1 s, 2 s, 4 s, potem co 8 s. Po udanym `Hello` odstęp wraca do 250 ms.
- `SetOnline(false)`: gość zamyka połączenie i nie łączy się, host odrzuca połączenia
  (`Incoming::refuse`), do `SetOnline(true)`.

## Sesja gry

Host jest sekwencerem, nie sędzią: nadaje `seq` i odrzuca tylko akcje błędne formalnie
(`ActionError` z reducera). Stan liczą obaj gracze tym samym reducerem.

- **Akcje hosta**: `execute` od razu, wpis do logu, `Commit{entry, ack: None}` do gościa (jeśli
  połączony i zgodny).
- **Akcje gościa**: `Propose{pid, action}`. Gość **nie stosuje** własnej akcji przed `Commit`.
  `pid` rośnie o 1 w obrębie instancji gościa (`Hello.instance`). Host: `pid <= last_pid` =
  powtórka, pomijana; inaczej `last_pid = pid`, `execute`, `Commit{entry, ack: Some(pid)}`
  albo `Reject{pid, error}`. Nowa instancja gościa = `last_pid` od 0.
- **Kolejka gościa**: propozycje czekają do `Commit` (z `ack >= pid`) albo `Reject`. Bez
  połączenia lub w trakcie resync nie są wysyłane; po każdym resync gość usuwa z kolejki
  `pid <= last_pid` z odpowiedzi hosta i wysyła ponownie całą resztę.
- **Kontrola `hash_after`**: gość stosuje `Commit` przez `apply_entry` (numer, akcja, skrót).
  Każda niezgodność = `Desync` i `SyncRequest`.

### Wersja danych kart

W grze obowiązuje wersja danych hosta: host ustala `data_hash` (i `base_hash`, `yasb_sha`)
przy starcie sesji i nie zmienia go do końca. Danych kart sesja nie przesyła: gość zdobywa
wersję hosta sam (magazyn lokalny albo pobranie z YASB po `yasb_sha`; robi to aplikacja,
krok 8b.5) i łączy się ponownie.

1. Gość z innym `data_hash` dostaje `Hello` hosta, przechodzi w `LinkState::AwaitingData` i
   emituje `SessionEvent::DataNeeded { data_hash, base_hash, yasb_sha }` (wersja hosta; raz na
   wersję, ponowne połączenia przez zerwanie sieci go nie powtarzają). Połączenie zostaje
   otwarte (puls), ale żadna strona nie wysyła ramek gry; gość nie wysyła propozycji, a jego
   kolejka czeka.
2. Host z gościem o innym `data_hash` nie wysyła odpowiedzi na resync ani `Commit`, pomija
   `Propose` i jest w `LinkState::AwaitingData`. Własne akcje wykonuje dalej (trafiają do logu,
   gość dostanie je po resync).
3. Aplikacja zdobyła wersję: `Session::set_data(data_hash, base_hash, yasb_sha)`. Sesja
   podmienia `Hello` (`SetHello`); transport gościa, widząc zmianę `data_hash`, zamyka bieżące
   połączenie (kod 0) i łączy się od nowa. To ten sam `EndpointId`, więc host przyjmuje je jako
   tego samego gościa, a zgodny `data_hash` daje zwykły resync (zwykle `Snapshot`). Jeśli
   `SetHello` przyjdzie w trakcie łączenia, transport po wymianie `Hello` widzi, że wysłał
   stary `data_hash`, zamyka to połączenie i od razu łączy się z nowym.
4. Wersji nie da się zdobyć: `Session::data_unavailable(powód)`. Sesja rozłącza się
   (`SetOnline(false)`), zostaje w `AwaitingData` i emituje
   `SessionEvent::DataUnavailable { data_hash, reason }` (komunikat dla gracza). Powrót:
   `set_data(...)` albo `set_online(true)` (kolejne `DataNeeded`).

Host bez paczki ma `data_hash` z zer; gość z paczką dostaje wtedy `DataNeeded` z zerami i może
przejść na grę bez danych kart (`set_data` z zerami). Zapis gry pamięta `data_hash`
(`SaveFile::data_hash`, niżej).

### Resync

Po połączeniu (dane z `Hello` gościa) i po `SyncRequest` host odpowiada **dokładnie jedną**
ramką i od tej chwili wysyła kolejne `Commit` tym samym strumieniem:

| Warunek (gość: `game_id`, `seq`, `state_hash`) | Odpowiedź |
|---|---|
| ta sama partia i `state_hash` równy skrótowi hosta po wpisie `seq` | `LogTail` od `seq + 1` (pusty = zgodne) |
| inna partia, inny skrót, gość z przodu albo `seq` sprzed migawki hosta | `Snapshot` |

Gość od połączenia do odpowiedzi pomija `Commit` (te wpisy są w odpowiedzi). `LogTail` może
zaczynać się wcześniej niż stan gościa (nieaktualne `Hello`): wpisy `<= seq` gość pomija po
sprawdzeniu skrótu. Luka (`from_seq > seq + 1`) albo błąd wpisu = kolejny `SyncRequest`.

`Snapshot` niesie `SaveFile` hosta (migawka + log od migawki). Gość: dekoduje, sprawdza
`GameState::validate()` migawki, odtwarza log z kontrolą `hash_after`, sprawdza `validate()`
wyniku. Przy odrzuceniu historii gość emituje lokalne zdarzenie `SessionEvent::HistoryRejected`
i wyłącza automatyczne ponawianie. Migawka zastępuje stan bez pytania, gdy gość
nie ma czego stracić (`seq = 0` albo jego stan jest początkiem historii hosta) albo gdy
`auto_accept_snapshot = true` (testy, CLI). Inaczej `SessionEvent::SnapshotOffered` i decyzja:
`accept_snapshot()` (przyjęcie i `SyncRequest` po wpisy z czasu decyzji) albo
`decline_snapshot()` (tryb bez połączenia). Migawka nie zawiera sekretów: `Secrets` są poza
`GameState`, a w logu są tylko commity i ujawnione ziarna.

### Rzuty i tarcze

- `Session::roll(spec)` losuje `seed_a` (`getrandom`), zapisuje `*.icesecret` **przed**
  wysłaniem i proponuje `RollCommit`. `commit_dial(ship, maneuver)` tak samo z nonce;
  `reveal_dial(ship)` proponuje `DialReveal` z sekretu.
- Automaty (`auto_rolls`, domyślnie włączone), po każdej zmianie stanu u obu stron:
  rzut przeciwnika bez wkładu -> `RollContribute` z ziarnem z `getrandom`; własny rzut z
  wkładem -> `RollReveal` z `Secrets`. Każdy krok najwyżej raz na rzut.
- `Secrets::prune` po każdej zmianie, ale nie wtedy, gdy w kolejce gościa czeka `RollCommit`
  albo `DialCommit` (usunąłby ich sekrety). Lokalne dane tarczy pozostają dostępne,
  dopóki tarcza leży na statku lub może wrócić przez cofnięcie akcji któregoś gracza.

### Atak i rzuty 12b (`icewing/10`, `PROTO_VERSION` 10, `SAVE_FORMAT` 11)

Zmiana tylko w treści akcji i stanu (ramki bez zmian), ale format `Action` i `GameState`
się zmienił, więc ALPN, protokół i zapis poszły w górę razem.

- Stan ma `GameState::attack` (jeden atak naraz od `Engage` z kartą do ujawnienia rzutu
  obrażeń): `AttackStep` RollAttack, DefenderModifiesAttack, AttackerModifiesAttack,
  RollDefense, AttackerModifiesDefense, DefenderModifiesDefense, AttackerBeforeNeutralize, DefenderBeforeNeutralize, AttackerAfterNeutralize, DefenderAfterNeutralize, Damage. Krok wskazuje gracza
  (`rules::step_player`).
- Rzuty ataku to zwykłe uczciwe rzuty (`RollCommit` -> `RollContribute` -> `RollReveal`, bez
  zmian w automatach sesji): `RollSpec::Attack { count }` (atakujący), `Defense { count }`
  (obrońca), `ModReroll { source, dice }` (przerzut z namierzenia w oknie kości ataku),
  `Damage { ship, hits, crits }` ("Apply damage" obrońcy: liczby muszą równać się
  `rules::outcome`; tożsamości kart uszkodzeń losuje strumień rzutu), `ExposeDamage { ship }`.
  Liczba kości jest sprawdzana przy commicie (`rules::attack_dice`, `defense_dice`).
- Akcje: `Engage` z bronią z karty (`weapon`), `EndDiceStep` ("Done" w oknie modyfikacji,
  także rzut zerem kości), `ModifyDice { source: ModSource, dice }` (skupienie, kalkulacja,
  unik, Moc: silnik sam zmienia kości i pobiera koszt), `RepairDamage { ship, card }`,
  `ExecuteManeuverAs.keep_red` (Sicko). Każda zmieniająca stan ma `UndoOp`.
- Wynik rzutu w toku jest ukryty do `RollReveal`; zapis w połowie ataku wznawia się u hosta
  (`--load`) z atakiem, kośćmi i licznikiem modyfikacji (test
  `session_resumes_from_save_in_the_middle_of_an_attack`).
- CLI: kroki skryptu `AttackRoll`, `DefenseRoll`, `EndDice`, `Modify`, `Reroll`, `SetFace`,
  `SetAllFaces`, `ApplyDamage`, `Damage`, `Expose`, `WaitPhase`, `WaitActivated`,
  `WaitAttack`, `WaitNoAttack` (próba: `docs\scripts\e12b-cli-host.ron` i
  `e12b-cli-guest.ron`; test `session_full_attack_with_modification_and_damage_over_iroh`).

### Zdolności kart P.13.1 (`icewing/11`, `PROTO_VERSION` 11, `SAVE_FORMAT` 12)

Ramki bez zmian; zmienił się format `Action`, `Event` (lokalny), `GameState` i `Squad`, więc
ALPN, protokół i zapis idą w górę razem.

- Eskadra niesie programy kart (`ShipCard::program`, `ship_program`, `UpgradeCard::program`,
  `program_b`, `Squad::extras`; krok P.13.0). Zapis gry niesie programy, na których partię
  rozegrano.
- Stan: `GameState::abilities` (`rules::ability::AbilityRuntime`: stos przebiegów, otwarte
  momenty, zapisy limitów, "początek fazy"), `Ship::card_state` (żetony na kartach, P.13.2),
  `ActionKind::Card { card, ability }` (zdolność "Action:" jako akcja statku),
  `UndoOp::Abilities { before, after }` (migawka silnika; wpis jest aktualny tylko przy
  niezmienionym stanie silnika).
- Akcje: `UseCardAbility { ship, card, ability }` (klik karty, właściciel statku) i
  `AbilityInput { input }` (odpowiedź gracza, na którego czeka wierzchni przebieg: `Ships`,
  `Option`, `Number`, `Card`, `Token`, `Yes`, `No`, `Done`). Odmowa: `ActionError::AbilityDenied
  { reason: AbilityDeny }`. Przebieg czekający na gracza blokuje `NextPhase` i krok kolejki
  statku innej inicjatywy jak zobowiązanie (`RuleError::Pending`).
- Momenty zapisuje reducer ze zdarzeń akcji (w tym nowego `Event::TokenSpent`); zamyka je
  następny krok gry (`DialReveal`, manewr, akcja, `Engage`, `Pass`, `NextPhase`, `SetPhase`).
  Obowiązki `Must` bez wyboru wykonują się w tym samym wpisie co akcja, która je wywołała.
- Krok P.13.2: `RollSpec::Ability {
  color, count }` (rzut z karty, tylko właściciel karty, na którego czeka przebieg), obrażenia z
  karty = zwykły `RollSpec::Damage` właściciela statku z liczbami z przebiegu, `Ship::conditions`,
  `PlayerState::extras`, `CardSlot::ShipAbility`/`Condition(i)`, `UndoOp::Conditions`/`CardTokens`.
  CLI: `AbilityRoll(color, count)`, `WaitAbility(Some(Guest))` (próba `docs\scripts\p132-cli-host.ron`
  i `p132-cli-guest.ron`).
- CLI: kroki skryptu `UseCard(ship, card, ability)` i `AbilityInput(..)` (próba:
  `docs\scripts\p131-cli-host.ron` i `p131-cli-guest.ron`).
- Krok P.13.3: `ModSource::Card { card,
  ability }` (przerzut z karty: `RollSpec::ModReroll` gracza, na którego czeka przebieg; CLI
  `Reroll(source: Card(card: Pilot, ability: 0), dice: [1])`), `ModDenied::Locked` w ramce `Reject`,
  `Engage` z uprawnienia ataku dodatkowego (bez `engaged`), nowe pola `Attack`, `AttackResult::hit`,
  `Ship::attacks_round`, `UndoOp::AttackHistory`. Próba: `docs\scripts\p133-cli-host.ron` i
  `p133-cli-guest.ron` (modyfikacja i przerzut z karty, atak dodatkowy).

### Wspólny stan w wersji 31

`PlaceObstacle` oznacza awers, a `PlaceObstacleFlipped` rewers. Obie akcje przesyłają identyfikator i pozę. Rewers zmienia znak lokalnej współrzędnej X przed obrotem żetonu. Obie strony sesji i odtworzenie stosują ten sam obrys do kolizji i pomiarów.

`Token.placed_by` przechowuje gracza i stronę żetonu. Warianty `Placement::Host` i `Placement::Guest` mają takie samo kodowanie jak poprzednie wartości `PlayerId`. Dzięki temu awers zachowuje wcześniejsze hashe stanu. Rewers używa `HostFlipped` lub `GuestFlipped`. Historia relokacji pamięta wcześniejszą stronę. Nowe warianty `Action::PlaceObstacleFlipped` i `UndoOp::ObstacleFlipped` są na końcu swoich wyliczeń.

### Wspólny stan w wersji 27

Akcja `PlaceSatellite` i stan misji zapisują także kąt znacznika w milistopniach. Zmiana obejmuje format akcji, migawki, cofania, zapisu i hasha. Obaj gracze i odtwarzanie zapisu używają tego kąta do obrotu wspólnego obrysu celu z 20 wierzchołkami. Akcja `DropCache` zachowuje ustalony przy rozstawieniu kąt zasobnika.

Zwykła sesja stosuje `rules::validate_live` przed reducerem, także dla intencji drugiej strony, odtwarzania i synchronizacji. Ustawianie pozycji testowej wymaga lokalnej konfiguracji `SessionConfig::scripted`. Skrypt może włączyć reguły partii przez `LiveRules(true)`. Flaga diagnostyczna nie jest poleceniem sieciowym.

Wydanie 0.2.0 rozdziela nazwy autozapisów gościa według formatu. To samo dotyczy powiązanych plików sekretów i nicków. Starsze wpisy z formatu 23 pozostają pod poprzednimi nazwami.

Nicki z Hello pozostają poza stanem deterministycznym. Aplikacja zapisuje je lokalnie obok zapisu partii w pliku .iceplayers. W wersji 0.2.0 [ICE-Wing Observer](watch.md) otrzymywał jawne klatki przez lokalny jednokierunkowy potok. Tryb lokalny pozostał dostępny przez `--observer`. [Obserwacja przez link](#obserwacja-na-żywo-icewing-observer1) korzysta z osobnego połączenia iroh. Żaden widz nie otrzymuje biletu gracza ani surowego dziennika. Powtórka z pliku odtwarza dziennik lokalnie i wyświetla ten sam publiczny widok.

### Wspólny stan w wersji 20

- `SelectObstacles` przesyła trzy klucze XWS autora lub pustą listę przed rozpoczęciem rozstawiania. Identyfikatory 10001–10003 należą do zestawu hosta, 10004–10006 do zestawu gościa. Numery te są zarezerwowane również przy tworzeniu statków. `PlaceObstacle` przesyła identyfikator i pozę. `GameState.obstacles` zachowuje kolejność i gracza, który faktycznie wyłożył żeton. Katalog obrysów jest wspólny dla klientów i odtwarzania bez paczki.
- Podczas rozstawiania w misji z przeszkodami `SetPose` dla statku z eskadry zapisuje kolejność w `GameState.deployed`. Po zmianie fazy lista jest częścią zapisu także dla wyeliminowanych statków. Cofanie uwzględnia późniejsze ruchy drugiego gracza.
- Obowiązkowe skutki ruchu korzystają z kolejki zdolności i `CardSlot::Obstacle`. Namierzenie może mieć za cel rozstawioną przeszkodę. `EngageObstructed` określa preferencję atakującego przy kilku najkrótszych liniach o tej samej długości. `Engage` preferuje czystą linię. O wyniku w obu przypadkach rozstrzyga geometria.
- Lokalny sprawdzian `./docs/scripts/test-session.ps1 -Scenario obstacles` porównuje hashe obu stron i obu zapisów po przelocie przez gaz.

### Wspólny stan w wersji 19

- Obaj gracze kończą osobne okna przed i po neutralizacji przez `EndDiceStep`. Karty działające podczas neutralizacji mogą wprowadzić `DefenderNeutralizing`. Wybór kości i zapłata za modyfikację z Ancient Knowledge należą do jednego wpisu `ModifyDice`.
- `GameState.activation` pamięta wykonany manewr i krok akcji. `ShipAction::Slam` zawiera manewr z tarczy. Nakładanie się z własnym statkiem wymaga `RollSpec::FriendlyOverlap`. Rzut właściciela korzysta ze zwykłego uzgodnienia obu graczy. Ucieczka ma własne zdarzenie `ShipFled`.
- `GameState.mission` przechowuje skład do punktacji, przyznane połowy, cele na każdą rundę i zakończenie gry. `SetScenario` należy do hosta w Setup. `PlaceSatellite` przekazuje współrzędne znacznika w mikrometrach we wszystkich misjach. Pierwszeństwo przy rozstawianiu ustala wspólny rzut.
- `Scramble`, `Transmit` i `Tow` zawierają numer celu od zera. `Jettison` zrzuca ładunek, a `DropCache` wskazuje miejsce wybrane przez przeciwnika. Po zdobyciu czterech punktów w Ancient Knowledge właściciel wybiera statek przez `ForgetKnowledge`. Bez rozstrzygnięcia tych wyborów gra czeka.
- W trybie ręcznym `SetObjectives` ustawia własne punkty w danej fazie End. W pozostałych trybach liczy je reducer. Gdy spełniony jest warunek zwycięstwa, ostatnie `NextPhase` kończy grę i pozostawia stan w End. Autor może cofnąć zakończenie. Wcześniejsze wersje protokołu i zapisu są niezgodne.

### Zapis

Po każdym zastosowanym wpisie (u gościa po całym `LogTail` raz) sesja zapisuje `*.icesave`
(`SaveFile`: migawka + log od migawki) przez plik `.tmp` i zmianę nazwy.

```rust
struct SaveFile {            // postcard, SAVE_FORMAT = 27
    format: u16,             // wczytywane formaty 25, 26 i 27
    data_hash: [u8; 32],
    snapshot: GameState,
    log_since_snapshot: Vec<LogEntry>,
    elapsed_ms: u32,
    clock_paused: bool,
    legacy_setup_until: u64,
    squad_nonce: Option<Secret32>,
}
SaveFile::peek_data_hash(&bytes) -> Result<[u8; 32], SaveError>   // bez dekodowania stanu
```

Wczytując format 25, program zachowuje stare reguły wyboru misji, cofania list i kolejności aktywacji do ostatniego przeniesionego wpisu (`legacy_setup_until`). Ta sama granica obowiązuje przy odtworzeniu dawnego zamykania okna koordynacji po akcji odbiorcy. Dziennik, obserwator i CLI stosują ją tak samo jak wznowiona gra. Po rozpoczęciu nowej partii pole ma wartość 0. Poza Blitzwing zegar zapisany przed pierwszą fazą System wraca do pełnych 75 minut, z wyjątkiem ręcznego cofnięcia.

Układ pól formatu 26 pozostaje taki sam w formacie 27. Odczyt zachowuje `legacy_setup_until`, zegar i `squad_nonce`. Aplikacja przed konwersją zapisu hosta kopiuje go z plikami towarzyszącymi do katalogu `backup-v25` lub `backup-v26`. Gdy gość nie ma jeszcze zapisu `guest-v27-...`, aplikacja kopiuje pod nową nazwę zapis, sekrety i nazwy graczy z `guest-v26-...`, a w razie jego braku z `guest-v25-...`.

Jeżeli synchronizacja obejmuje pominięte odkrycie eskadr, host wysyła pełny `Snapshot` wraz z ujawnionym `squad_nonce`. Przed przyjęciem migawki gość sprawdza otrzymane listy względem swojej propozycji i zobowiązania hosta sprzed zerwania połączenia.

Sesja wpisuje bieżący `data_hash` przy każdym zapisie (także w `Snapshot` dla gościa).
Aplikacja czyta go przed startem sesji (`peek_data_hash`), żeby wybrać wersję danych. `*.icesecret` jest
zapisywany przy każdej zmianie sekretów. Ścieżki: `SessionConfig::{save_path, secrets_path}`.
Wznowienie: `SessionConfig::load` (host: gość dostanie `Snapshot` albo `LogTail`; gość:
po restarcie z własnym zapisem i stałym kluczem dostaje `LogTail`). Sekrety z pliku są brane,
gdy `game_id` się zgadza (gość bez zapisu czeka z tym do migawki).

## API `icewing-net`

Runtime tokio (2 wątki robocze) we własnym wątku. Bevy i CLI używają `Session`:

```rust
let mut cfg = SessionConfig::new(Role::Host | Role::Join(ticket), "nazwa");
// cfg: relay, bind, secret_key, data_hash, base_hash, yasb_sha, load, save_path,
//      secrets_path, auto_accept_snapshot (domyślnie false), auto_rolls (domyślnie true)
let mut s = Session::start(cfg)?;
s.propose(action);  s.roll(spec);  s.commit_dial(ship, m);  s.reveal_dial(ship) -> bool;
s.signal(Signal);                        // wskazanie poza logiem (tylko Live, limit 10/s)
s.poll() -> Vec<SessionEvent>            // co klatkę; poll_timeout(d) dla CLI i testów
s.state() -> &GameState;  s.me();  s.log();  s.save_file();  s.secrets();
s.link_state() -> LinkState { Offline, Syncing, Live, AwaitingDecision, AwaitingData, Stopped };
s.is_live();  s.pending_proposals();  s.ticket();  s.peer();  s.rtt();
s.accept_snapshot();  s.decline_snapshot();  s.set_online(bool);
s.data_version() -> DataVersion { data_hash, base_hash, yasb_sha };  s.needed_data();
s.set_data(data_hash, base_hash, yasb_sha);  s.data_unavailable(reason);   // gość
// SessionEvent: Listening{ticket}, Connecting, Reconnecting, Connected{peer}, Disconnected,
//   Synced{seq, how: UpToDate | LogTail{entries} | Snapshot}, Applied{entry, events},
//   Rejected{action, error}, SnapshotOffered{game_id, seq}, Desync{error},
//   DataNeeded{data_hash, base_hash, yasb_sha}, DataUnavailable{data_hash, reason},
//   Signal{from, signal} (tylko od peera), Error, Fatal, Stopped
```

Niższa warstwa (próby sieci, test `loopback`):

```rust
NetHandle::start(NetConfig { role, relay, bind, secret_key, hello: Hello }) -> io::Result<NetHandle>
handle.send(NetCommand::Send(Frame) | SendOn{conn, frame} | SetHello(Hello) | SetOnline(bool)
            | Disconnect | Shutdown)   // SetHello gościa ze zmianą data_hash = nowe połączenie
handle.try_recv() / handle.recv_timeout(d) -> Option<NetEvent>
// NetEvent: Listening{ticket}, Connecting{attempt}, Connected{conn, peer}, Disconnected{reason},
//           Reconnecting{attempt, delay}, Frame(Frame), Rtt(Duration), Error, Fatal, Stopped
```

`SendOn{conn}` wysyła tylko, jeśli `conn` (z `Connected`) jest nadal bieżącym połączeniem;
sesja używa wyłącznie tej formy, więc ramka nigdy nie trafi do nowego połączenia przed
odpowiedzią na resync. `drop` zamyka połączenie, endpoint (najwyżej 3 s) i czeka na wątek.

## Dobieranie przeciwnika

Osobny protokół `icewing-match/4` działa przed utworzeniem sesji. Zwykłe zaproszenia kodem omijają go całkowicie. Wyszukiwanie używa jednorazowego endpointu iroh z transportem wyłącznie przez przekaźnik. [Warstwa ogłoszeń](../crates/icewing-net/src/matchmaking/nostr.rs) wystawia i nasłuchuje zdarzeń Nostr rodzaju 24571 w dwóch publicznych przekaźnikach. Każdy dostaje odrębny tymczasowy klucz. Treść zawiera identyfikator endpointu wyszukiwania. Znacznik `m` określa tryb, a `t` obejmuje wersję kolejki, protokół gry i skrót bazowej paczki. Ogłoszenia odnawiane są co 15 s. Po akceptacji gość przeglądarkowy podaje hostowi prywatnie skrót danych efektywnych. Host może na czas gry przełączyć się na pasującą migawkę z własnej paczki. Odbiorca sprawdza podpis, temat i wiek do 60 s. Zamknięcie wyszukiwania wyłącza połączenia, a nieaktualny wpis sam nie tworzy stołu.

[Uzgodnienie pary](../crates/icewing-net/src/matchmaking/pairing.rs) odbywa się strumieniem iroh. Po obu stronach `Hello` sprawdza protokół, dane, tryb, zgodność bitwy i filtry przeciwnika. Domyślne **All players** dopuszcza wszystkie urządzenia. **Exclude phones** odrzuca przeciwnika na telefonie. Oba filtry muszą być spełnione przed wyświetleniem stołu, zgłoszeniem do hosta lub propozycją w Quick match. Zmiana filtra podczas wyszukiwania zamyka dotychczasowe kontakty i rozpoczyna nowe wyszukiwanie w tym samym trybie.

Status telefonu, filtr i bitwa są deklaracjami klienta. Ogłoszenie Nostr ich nie zawiera. W prywatnym strumieniu kandydaci wymieniają je wraz z nazwą gracza nawet wtedy, gdy później filtr odrzuci parę. W ramce `Hello` po dotychczasowym pakiecie postcard występuje druga wartość `Preferences { is_phone, opponents, campaign }`. Brak drugiej wartości oznacza komputer z domyślnym filtrem i bez wybranej bitwy. Niepełne lub nieznane rozszerzenie kończy kontakt. Filtr nie weryfikuje sprzętu i nie ma wpływu na zaproszenia prywatne.

Przy jednoczesnych próbach połączenia strumień wybiera strona z mniejszym identyfikatorem. W Quick jest też hostem. W Browse gracz wybiera stół przez `Request`. Obaj muszą zarezerwować miejsce i wyrazić zgodę w ciągu 30 s. Gość przekazuje swój identyfikator sesji. Host rezerwuje dla niego połączenie przed pierwszym `Hello` gry i przekazuje wyłącznie identyfikator hosta i adres standardowego przekaźnika. Dopiero po potwierdzeniu odbioru obie strony przechodzą do uzgodnionej gry lub bitwy. Powrót po zamknięciu programu odbywa się przez Continue i kod.

## Ticket

Tekst do wklejenia: `icewing1` + base32 (RFC 4648, bez `=`, małe litery) z
`postcard(TicketWire { addr: iroh::EndpointAddr })`. `EndpointAddr` = `EndpointId` (klucz
publiczny ed25519, 32 B) + zbiór `TransportAddr` (`Relay(RelayUrl)` lub `Ip(SocketAddr)`).
Przy wczytywaniu białe znaki i wielkość liter są pomijane (można wkleić z łamaniem linii).
Cyfra w prefiksie to wersja formatu ticketu. Długość: ok. 76 znaków bez relay, ok. 150 z relay.
Klucz hosta jest losowany przy starcie (chyba że `secret_key`), więc ticket jest ważny do końca
działania hosta.

## Relay i usługi zewnętrzne

| Opcja CLI | `RelayChoice` | Preset iroh | Co wychodzi do sieci |
|---|---|---|---|
| (brak) | `Default` | `presets::N0` | relaye n0 (`*.relay.n0.iroh.link`), publikacja i wyszukiwanie adresu w DNS n0 (pkarr) |
| `--relay <url>` (wiele razy) | `Custom(urls)` | `presets::Minimal` + `RelayMode::custom` | tylko podane relaye; bez DNS n0 |
| `--no-relay` | `Disabled` | `presets::Minimal` + `RelayMode::Disabled` | nic; tylko adresy IP z ticketu |

- Host z relay czeka na połączenie z relay (`Endpoint::online`, najwyżej 10 s) i dopiero wtedy
  wystawia ticket, żeby zawierał `RelayUrl`. Bez relay czeka na pierwszy adres IP (najwyżej 5 s).
- `--bind <ip:port>` ogranicza gniazdo UDP do jednego adresu; domyślnie `0.0.0.0` i `[::]`.

## Użyte API iroh 1.5.0 (sprawdzone w źródłach z rejestru cargo)

- `iroh::Endpoint::builder(preset)` -> `Builder`; presety `N0`, `Minimal`; `Builder::relay_mode`,
  `alpns`, `clear_ip_transports`, `bind_addr`, `secret_key(SecretKey)`, `bind().await`.
- `iroh::SecretKey::from_bytes(&[u8; 32])`; `EndpointId = PublicKey` (`Copy`, `fmt_short()`).
- `Endpoint::addr`, `online`, `id`, `connect(addr, alpn)`, `accept() -> Option<Incoming>`,
  `Incoming: IntoFuture<Output = Result<Connection, _>>`, `Incoming::refuse()`, `close()`.
- `Connection`: `open_bi`, `accept_bi`, `close(VarInt, &[u8])`, `closed()`, `remote_id()`,
  `close_reason() -> Option<ConnectionError>`; kod odmowy peera w
  `ConnectionError::ApplicationClosed(ApplicationClose { error_code: VarInt, .. })`
  (`u64::from(VarInt)`).
- `SendStream`/`RecvStream`: `tokio::io::AsyncWrite`/`AsyncRead`; `SendStream::finish()`.

## Aplikacja (`icewing`, etap 7)

- Folder danych: `%APPDATA%\ICE-Wing\` (zmiana: `--data-dir`). Stałe klucze endpointu
  `host.key` i `guest.key` (osobne, żeby host i gość na jednym komputerze miały różne
  `EndpointId`); bez stałego `guest.key` host nie przyjąłby gościa po restarcie.
- Autozapisy: `saves\host-<game_id 8 B hex>.icesave` (lista "Load" na ekranie startowym) i
  `saves\guest-v27-<EndpointId hosta>.icesave`: dołączenie z ticketu tego samego hosta wczytuje
  zapis gościa, więc po restarcie host odpowiada `LogTail`, a nie `Snapshot`. Obok `*.icesecret`.
- Wersja danych w `Hello` (`data_hash`, `base_hash`, `yasb_sha`) pochodzi z wersji aktywnej
  magazynu (`icewing-update`; paczka z `manifest.json` jest wersją `bundled`); bez paczki
  (albo z `--no-pack`) zera. Magazyn leży w `<folder danych>\data` (`--data-dir`, `ICEWING_DATA_DIR`),
  YASB sprawdza się w tle (`--offline` wyłącza sprawdzanie i pobieranie, nie grę przez sieć).
  Gość z innym `data_hash` niż host bierze wersję z magazynu albo z YASB po `yasb_sha` hosta
  (szczegóły: "Wersja danych kart" wyżej); gdy się nie da, dostaje komunikat w dzienniku i
  panelu ("Cannot play: the host's card data ... is not available") i nie gra; host widzi
  w dzienniku, że gość ma inne dane.
- Migawka, która zastąpiłaby stan gościa, czeka na decyzję w oknie (`auto_accept_snapshot = false`).
- Opcje: `--pack`, `--no-pack`, `--data-dir`, `--offline`, `--host`, `--join <ticket>`, `--load <plik>`,
  `--no-relay`, `--bind`, `--ticket-file`, `--name`; do prób bez oczu `--script`, `--screenshot`, `--exit-after`. Przy wyjściu program wypisuje `seq=<n> hash=<hex>`.
- Ręczna próba z drugą osobą: `docs/playtest.md`; skrypty prób: `docs/scripts/e7*.ron`.

## icewing-cli

```
icewing-cli host [--script a.ron] [opcje]       # wypisuje ticket; --ticket-file zapisuje go do pliku
icewing-cli join <ticket> [--script b.ron] [opcje]
icewing-cli replay <plik.icesave>               # wpisy po kolei z kontrolą hash_after, na końcu seq= hash=
icewing-cli hash <plik.icesave>                 # sam state_hash (hex) stanu po logu
icewing-cli data status|check|list|pin <hash|none>|export-bundle <hash> <plik>   # magazyn wersji danych kart
```

`data` przyjmuje `--pack`, `--data-dir` (folder magazynu, domyślnie `ICEWING_DATA_DIR` albo
`%APPDATA%\ICE-Wing\data`) i `--offline`. `data status` wypisuje
`active=<data_hash> base=<base_hash> yasb=<sha40> xwa=<wersja> origin=bundled|github|host`;
`data check` pyta GitHuba o `master` YASB (najwyżej co 10 min) i kończy linią `check: UpToDate|NewVersion|...`.

Opcje sesji: `--save <plik>`, `--secrets <plik>` (domyślnie obok `--save`), `--load <plik>`,
`--key <plik>`, `--pack <folder>`, `--data-dir <folder>`, `--no-pack`, `--offline`,
`--data-hash <hex>`, `--base-hash <hex>`, `--yasb-sha <hex40>`, `--relay`,
`--no-relay`, `--bind`, `--name`, `--linger-ms <n>` (po skrypcie, domyślnie 1500),
`--timeout <s>`, `--quiet`. CLI przyjmuje migawki hosta automatycznie. Na końcu skryptu:
`seq=<n> hash=<hex>` (stan przy wyjściu). `replay` wypisuje też `data_hash` zapisu.

Dane kart (krok 8b.5): `host` i `join` biorą wersję z magazynu jak aplikacja
(`--pack`, `--data-dir` = folder magazynu, `--no-pack` = zera, `--offline`); host z `--load`
gra na wersji z zapisu, jeśli jest w magazynie. Na starcie linia
`[dane] data_hash=... base=... yasb=... origin=...`; `--data-hash`, `--base-hash`,
`--yasb-sha` tylko nadpisują pola `Hello` (testy). Gość z inną wersją niż host wypisuje
`[dane] host gra na innych danych kart: ...`, potem kolejno: host bez danych (zera) -> gra bez
danych; wersja w magazynie -> `[dane] Using host's card data <hash> (z magazynu)`; ta sama baza,
niezerowy `yasb_sha` i bez `--offline` -> pobranie z YASB po SHA w wątku tła (10 s,
`[dane] Using host's card data <hash> (YASB, origin=host, <ms> ms)`); inaczej `data_unavailable`
i koniec kodem 1 z powodem (inna paczka bazowa, `--offline`, brak warstwy YASB). Host wypisuje
`[dane] gość ma inne dane kart` i czeka (skrypt hosta czeka przed każdym krokiem na zgodnego
gościa). Danych kart sesja nie przesyła.

Skrypt RON to lista kroków. Przed każdym krokiem CLI czeka, aż sesja jest `Live`, kolejka
propozycji pusta i żaden własny rzut nie jest w toku (rzut kończy się przed następnym krokiem,
odsłonięcie tarczy może iść zaraz po zakryciu):

```ron
[
    Act(SpawnTestShip(owner: Host, size: Small, pose: (x: 0, y: -300000, heading: 0), name: "Alfa")),
    WaitShips(2),                 // czekaj na co najmniej 2 statki (np. statek gościa)
    Act(SetCounter(ship: 1, counter: Hull, value: 3)),   // dowolna akcja z icewing_core::action::Action
    Dial(ship: 1, code: "s2"),    // kod manewru modu: s2, bl1, tr3, k4 ...
    Reveal(ship: 1),
    Move(ship: 1, code: "s2"),    // manewr albo ruch z akcji (r1l2, s1b ...)
    Roll(color: Red, count: 3),
    Index(n: 33),
    Chat("host gotowy"),
    WaitSeq(20),                  // czekaj na seq >= 20 (koniec obu skryptów)
    Sleep(200),
    Signal(Arrow(from: 1, to: 2)),   // wskazanie (icewing_core::signal::Signal), poza logiem
]
```

Ten przykład zostaje w fazie `Setup`, która jest wolna od blokad przebiegu rundy. Po
`Act(NextPhase)` obowiązują zasady z `icewing_core::rules` (krok 10c.1): fazę zmienia tylko
`NextPhase`, ruchy i odsłonięcia idą wg kolejki inicjatywy, `SetPose` jest odrzucane. Własna
akcja odrzucona przez zasady (`Reject` z `ActionError::Rule`) kończy skrypt błędem z treścią
reguły (kod 1), zamiast czekać do limitu czasu. Pełna runda dwóch eskadr:
`docs/scripts/e10c-cli-host.ron` i `docs/scripts/e10c-cli-guest.ron` (z `--no-pack`:
eskadry są wpisane wprost w `Act(SpawnSquad(...))`, więc wystarcza `--no-pack`).
Runda z automatami kroku 10c.2 (czerwony manewr, `UseAbility` z cofnięciem, fioletowy manewr,
zdjęcie żetonów i odnawianie w fazie końcowej): `docs/scripts/e10c2-cli-host.ron` i
`docs/scripts/e10c2-cli-guest.ron`, oba procesy kończą z `seq=23` i tym samym hashem
(sprawdzone 2026-12-02).

Ręczna próba w dwóch terminalach na jednym komputerze, bez internetu (sprawdzone 2026-11-29;
skrypty jak wyżej: host 8 kroków + gość 8 kroków = 20 wpisów, oba procesy kończą
z tym samym `seq=20 hash=...`, a `icewing-cli hash` obu plików daje ten sam wynik):

```
cargo build -p icewing-cli
target\debug\icewing-cli host --script a.ron --save host.icesave --ticket-file ticket.txt --no-relay --bind 127.0.0.1:0
target\debug\icewing-cli join <ticket z ticket.txt> --script b.ron --save guest.icesave --no-relay --bind 127.0.0.1:0
target\debug\icewing-cli hash host.icesave
target\debug\icewing-cli hash guest.icesave
```

Odebrane wskazanie CLI wypisuje linią `[signal] <nadawca>: <Signal>` (np.
`[signal] Host: Arrow { from: 1, to: 2 }`); nie wpływa na `seq=... hash=...`.

Przez internet: bez `--no-relay` i `--bind`. Bez `--script` tryb ręczny: linia tekstu = czat,
`/hash` wypisuje `seq` i hash, `/off` i `/on` rozłączają i łączą, `/quit` kończy.
Logi iroh: `set RUST_LOG=iroh=debug`.

## Znane ograniczenia

- `last_pid` hosta jest tylko w pamięci. Jeśli host padnie po zastosowaniu propozycji gościa,
  a przed jej `Commit` u gościa, gość po restarcie hosta wyśle ją ponownie i trafi do logu drugi
  raz (rzadkie; dotyczy tylko akcji w locie w chwili awarii hosta).
- `Reject` wysłany, gdy gość był rozłączony, przepada: propozycja znika z kolejki po
  `last_pid` z odpowiedzi na resync, bez zdarzenia `Rejected`.
- Rzucający zna wynik po `RollContribute` i może się rozłączyć przed `RollReveal`; rzut zostaje
  w toku (opis w `icewing-core/src/fair.rs`).
- Blokada gościa obowiązuje do końca procesu hosta; host wznowiony z zapisu przyjmie
  pierwszego gościa, który się połączy. Gość z inną wersją danych też zajmuje to miejsce,
  nawet jeśli nigdy jej nie zdobędzie.
