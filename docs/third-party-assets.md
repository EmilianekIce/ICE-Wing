# Materiały innych twórców w ICE-Wing

ICE-Wing jest nieoficjalnym projektem fanowskim. W paczce dla wersji testowej 26 wykorzystaliśmy grafiki kart, modele statków, maty, żetony i inne materiały z projektów wymienionych poniżej. Wariant portable zawiera paczkę wewnątrz pliku gry. Po uruchomieniu gracz znajdzie jej wykaz w `pack/media/index.json`, a wersje źródeł danych w `pack/manifest.json`.

**Zakres licencji.** [GPL-3.0-only](../LICENSE) obejmuje kod ICE-Wing. Prawa do marki Star Wars, gry X-Wing, ilustracji, tekstów kart, symboli, projektów statków i modeli pozostają przy ich właścicielach, w tym Lucasfilm Ltd., Disney, Fantasy Flight Games, Atomic Mass Games i poszczególnych twórcach. Projekt działa niezależnie od tych podmiotów.

**W dostępnych materiałach nie znaleźliśmy wyraźnej zgody na dalsze rozpowszechnianie wszystkich grafik, tekstów kart i modeli.** Nie znaleźliśmy też licencji dla użytej wersji tabel punktowych. Wykaz źródeł dokumentuje pochodzenie plików. Samo podanie autorów nie daje zgody na rozpowszechnianie ich prac.

## Grafiki i modele

W paczce znajduje się 2626 plików zasobów i jeden indeks. Poniższe liczby dotyczą plików, także wariantów grafik, drugich stron kart i tekstur. Jedna karta lub jeden statek mogą mieć kilka plików.

| Źródło | Wykorzystane materiały | Pliki |
|---|---|---:|
| [Project Goldenrod, eirikmun, gałąź 2.5](https://github.com/eirikmun/x-wing2.0-project-goldenrod/tree/2.5/src/images/En) | 735 obrazów pilotów i 523 obrazy ulepszeń | 1258 |
| [Project Goldenrod, SogeMoge, gałąź 2.0-legacy](https://github.com/SogeMoge/x-wing2.0-project-goldenrod/tree/2.0-legacy/src/images/En) | 89 obrazów pilotów i 11 obrazów ulepszeń | 100 |
| [Mod X-Wing do Tabletop Simulator, JohnnyCheese i współtwórcy](https://github.com/JohnnyCheese/TTS_X-Wing2.0/tree/8a0fccbc6a804ae700951b9fcce958cf5926e290/assets) | Statki i ich tekstury (492), tarcze i manewry (311), przeszkody (167), żetony (140), podstawki (84), kości (31), maty i kafle (29), bomby (12) | 1266 |
| [X-Wing Miniatures Font](https://github.com/geordanr/xwing-miniatures-font) za pośrednictwem modu | Czcionki symboli i sylwetek statków | 2 |

Przypisanie obrazów Goldenrod opiera się na porównaniu nazw plików w obu źródłach z indeksem tej paczki. Manifest podaje gałęzie Goldenrod bez numerów rewizji. Zapisaliśmy 760 obrazów kart jako PNG i 598 jako JPEG. Część obrazów została pomniejszona. Przy konwersji do JPEG przezroczyste narożniki otrzymały ciemne tło. Obrazy Legacy uzupełniają zasoby wizualne, a aktywnym zestawem punktów pozostaje XWA.

Z modu pobraliśmy również dane statków i wyposażenia oraz geometrię ruchu. Narzędzie `icewing-pack` przekształca modele OBJ do GLB, skaluje część tekstur i zapisuje obrazy w PNG lub JPEG. Tablice ruchu pochodzą z `MoveLUT.lua` i zostały pierwotnie wygenerowane za pomocą [xwing_traj](https://github.com/tjakubo2/xwing_traj). [Licencja w katalogu kodu TTS_xwing](https://github.com/JohnnyCheese/TTS_X-Wing2.0/blob/8a0fccbc6a804ae700951b9fcce958cf5926e290/TTS_xwing/LICENSE) zawiera ten sam tekst GPL v3 co [LICENSE](../LICENSE). Nie znaleźliśmy potwierdzenia, że obejmuje wszystkie pliki z odrębnego katalogu `assets`.

## Dane kart i reguły

| Źródło | Wykorzystanie w paczce 26 | Informacje licencyjne |
|---|---|---|
| [xwing-data2 3.9.1](https://github.com/xwingtmg/xwing-data2/tree/0dc446f936e8a3f586195e372e5c31d6a62b78d4) | Dane bazowe statków, pilotów, ulepszeń, stanów, frakcji i talii uszkodzeń | © 2018 Guido Kessels, [MIT](../LICENSES/xwing-data2-MIT.txt). README źródła osobno wskazuje właścicieli praw do tekstów i obrazów gry. |
| [YASB 2.5](https://github.com/raithos/xwing/tree/59e296d4ebb67c1b3cd5425c896dbac9e23f0f7b) | Migawka `cards-common.coffee` i `cards-en.coffee`, aktualizująca dane bazowe | © 2012 Geordan Rosario, [MIT](../LICENSES/YASB-MIT.txt). Oryginalny plik `LICENSE` jest także obok migawki. |
| [The X-Wing Alliance, xwing-points](https://github.com/eirikmun/xwing-points/tree/ba827ad02242a4c74f2b4d9405e2467b76ab9373/XWA/50P22) | Punkty i ograniczenia 50P 2.2 z 20 grudnia 2026 r. | W tej rewizji nie znaleźliśmy licencji na redystrybucję. |
| [FlyCasual](https://github.com/Sandrem/FlyCasual/tree/c5ed93ae) | Logika części reguł przepisana w Rust. [Zakres i różnice](flycasual-port.md) | © 2018 Sandrem, [MIT](../LICENSES/FlyCasual-MIT.txt). |

Opis dotyczy danych dostarczonych w paczce. Po aktualizacji kart gracz może korzystać z nowszej migawki YASB. Szczegóły opisują [źródła danych](sources.md) i [format paczki](pack-format.md).

## Czcionki

- **[Inter 4.1](https://github.com/rsms/inter)**, © 2016 The Inter Project Authors. Program zawiera niezmienione pliki Regular i SemiBold na [SIL Open Font License 1.1](../LICENSES/Inter-OFL.txt).
- **[X-Wing Miniatures Font](https://github.com/geordanr/xwing-miniatures-font)**, © 2014–2017 Geordan Rosario, Josh Derksen i Hinny. Przy glifach pracowali m.in. Hinny, armoredgear7, ScottKarch, FedoraMark i lyerelian. Pliki `xwing-miniatures.ttf` i `xwing-miniatures-ships.ttf` skopiowaliśmy bez zmian z modu. Dokumentacja wskazuje MIT dla repozytorium, a metadane obu plików podają SIL Open Font License. Dołączamy [standardowe teksty obu licencji](../LICENSES/X-Wing-Miniatures-Font.txt). Pozostaje odrębna kwestia praw do przedstawionych symboli i sylwetek.
