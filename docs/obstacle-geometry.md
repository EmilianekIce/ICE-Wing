# Geometria przeszkód

Obie strony gry, CLI i odtwarzanie zapisów korzystają z tej samej [tabeli w rdzeniu](../crates/icewing-core/src/geometry/obstacle_data.rs). Działa również bez paczki. Tabela zawiera 30 żetonów, w tym 15 asteroid, 9 chmur szczątków i 6 chmur gazu. Pozycja odnosi się do początku układu modelu. Rysowanie obrysu, kolizje i pomiary korzystają z tych samych współrzędnych.

## Odtworzenie tabeli

Polecenie `icewing-pack build-data` zapisuje z tabeli rdzenia plik `data/obstacles.json`. Plik jest objęty skrótem danych. Gra sprawdza jego zgodność z bieżącym programem, a starsze paczki bez tego pliku nadal działają.

Generator tabeli czyta lokalną kopię modu TTS X-Wing 2.0 z rewizji `8a0fccbc6a804ae700951b9fcce958cf5926e290`. Nie uruchamia skryptów Lua. Użyto Pythona 3.14 i Shapely 2.2.0 z GEOS 3.14.1. Do kompilacji gry te narzędzia są zbędne.

W katalogu głównym repozytorium polecenia sprawdzają zgodność tabeli i zapisują opcjonalny eksport do katalogu roboczego.

```powershell
python crates/icewing-pack/tools/obstacles.py --check
python crates/icewing-pack/tools/obstacles.py --check --json scratch/obstacles.json
cargo test -p icewing-core geometry::obstacle
```

Inny katalog modu można wskazać przez `--source`. Pominięcie `--check` przebudowuje plik Rust. Każda zmiana obrysów wymaga sprawdzenia zgodności protokołu, zapisów i obu programów. Eksport `obstacles.json` zawiera wpisy według XWS. Pole `outline_mm` to obrys w milimetrach bez powtórzenia początkowego punktu. Każda lista w `parts` zawiera indeksy wierzchołków jednej części wypukłej, liczone od zera. Eksport z Pythona służy do porównania wartości po wczytaniu JSON. Kanoniczne formatowanie i skrót paczki zapewnia `build-data`.

1. Tabela `obstacleNames` w `TTS_xwing/src/Game/Component/Spawner/DataPad.lua` wiąże klucze XWS z nazwami w `older_versions/Beta.json`. Zapis stołu wskazuje kolider i poziomą skalę żetonu. Dla chmur gazu występują kopie w dwóch skalach. Przyjęto większą, wspólną dla wszystkich sześciu chmur, równą 0,975.
2. Przelicznik z `TTS_xwing/src/Dim.lua` to 0,03637 jednostki stołu na milimetr. Po uwzględnieniu skali obiektu generator zaokrągla wynik do mikrometra na jednostkę modelu. Współrzędne X i −Z modelu odpowiadają X i Y maty.
3. Rzut ścian `assets/models/obstacles/*-col.obj` na matę daje obrys. Generator domyka szczeliny między siatkami buforem o promieniu 0,015 mm, upraszcza obrys z tolerancją 0,05 mm i zaokrągla punkty do mikrometrów. Odrzuca różnicę symetryczną większą niż 0,5% pierwotnego pola. Triangulacja i łączenie sąsiednich trójkątów zachowują wklęsłości.

## Pomiar kontrolny

Duża asteroida z pierwszego zestawu podstawowego ma klucz `coreasteroid5` i model `Core1`. Przy kącie 0° wymiary prostokąta otaczającego wynoszą 60,966 × 75,379 mm. Największa odległość między punktami obrysu wynosi 76,425 mm. To wartości wyliczone z kolidera. Zgodność z fizycznym żetonem pozostaje do sprawdzenia.

Wystarczy zmierzyć największą rozpiętość tego żetonu suwmiarką przy kilku zbliżonych kątach i zapisać maksymalny wynik. Kontrolę można wykonać bez ustawiania fizycznego żetonu dokładnie jak w modelu. Jeśli wynik odbiega od 76,4 mm, sprawdź wersję żetonu, skalę jego obiektu i proporcje modelu przed zmianą przelicznika dla innych przeszkód.
