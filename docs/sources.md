# Źródła danych paczki (zwiad 2026-11-28)

Sprawdzone przez curl, ls-remote i raw.githubusercontent. API GitHuba miało rate limit, więc daty pochodzą z commits.atom.

## xwingtmg/xwing-data2 (MIT, LICENSE 2018 Guido Kessels)
- Gałąź `master` (brak `main`). Ostatni commit 2025-01-21, `manifest.json` version 3.9.1. Zip ok. 0,9 MB.
- Pliki: `data/manifest.json`, `data/pilots/<frakcja>/<statek>.json`, `data/upgrades/<slot>.json`, damage-decks, factions, stats, actions, quick-builds.
- Statek: name, xws, size, `dial` (kody np. "1BB", "3TW", "4KR": prędkość, kierunek, kolor), dialCodes, stats, actions, shipAbility, `pilots[]`.
- Pilot: name, caption, initiative, limited, cost, loadout, xws, ability, slots, image/artwork (URL-e infinitearenas.com), standard/extended/epic, standardLoadout (quick-build, xws z sufiksem produktu).
- Ulepszenie: name, xws, limited, `sides[]` (title, type, ability, slots, image), cost {value}, restrictions.
- Punkty są w skali AMG 2.5.
- Stan paczki od 2026-11-29: tylko zestaw XWA; AMG i Legacy (X2PO) poza paczką, przywraca je `build-data --amg` i `--legacy` (`docs\pack-format.md`).

## eirikmun/xwing-points (BRAK LICENCJI)
- Gałąź `main`, sprawdzony commit `ba827ad02242a4c74f2b4d9405e2467b76ab9373`.
- `points-version.json` zawiera zestawy AMG, XWA i X2PO. Każdy ma `<ZESTAW>/points-revisions.json` (current_revision, revision_history), a ten wskazuje na `<ZESTAW>/<rev>/revision.json`.
- Rewizje na 2026-12-26 to AMG sep2024, XWA 50P22 (2026-12-20) i X2PO sep2026.
- Koszty i ograniczenia zweryfikowano z [tabelą punktów XWA](https://www.xwing.life/points)
  [50P 2.2](https://oab7cmlczg0okrdz.public.blob.vercel-storage.com/points/XWA-50P22.pdf).
  Uzupełnienia kart pochodzą z [arkuszy Special Operatives](https://www.xwing.life/content/pnp-special-ops-low-ink.pdf).
  Arkusze low ink służą do kontroli danych poza paczką. [Osobna procedura](#grafiki-special-operatives)
  importuje obrazy z lokalnych arkuszy kolorowych do indeksu mediów.
- [Karty BTA-NR2-W Resistance Y-Wing](https://www.xwing.life/content/resistance-ywing-loadout.pdf)
  z 26.10.2025, strony 2–3, potwierdzają przedni atak 2, zwrotność 1, kadłub 4 i osłony 5
  u wszystkich dziesięciu pilotów. Konfiguracja jest już wliczona w statek, który ma zdolność
  Devastating Barrage. Klucz YASB `btanr2wywing` odpowiada `btanr2ywing-wartime`.
  Podstawową broń uzupełnia nakładka. Test `wartime_y_wings_match_the_printed_cards` sprawdza
  każdy egzemplarz po imporcie z danych efektywnych.
- Pliki: po jednym na frakcję (rebelalliance, galacticempire, ...), w X2PO dodatkowo upgrades.
- Rekord: `{ "<nazwa statku>": { "<xws pilota>": {name, subtitle, limited, cost, slots, keywords, standard/wildspace/epic: "Yes"/"No", loadout (AMG)} } }`. Kluczami statków są nazwy, a nie xws.
- XWA ma xws z xwing-data2, X2PO z SogeMoge/xwing-data2-legacy (inne id).

## Grafiki Special Operatives

Po zbudowaniu mediów można uzupełnić lokalną paczkę z [arkuszy XWA Special Ops Cards, Standard](https://www.xwing.life/content) z 20 grudnia 2026.
[Importer](scripts/special_ops/import_cards.py) wymaga Pythona i PyMuPDF 1.24 lub nowszego. Czyta wyłącznie lokalny PDF.
Wersja kolorowa ma 13 stron i SHA-256 `14d1b6d3ee13c57c6fd1c775cf75dbef69db90bd87a54c6ffe7f374bf3febcca`.
Inny układ arkuszy wymaga ponownego sprawdzenia kluczy i współrzędnych.

```powershell
python docs/scripts/special_ops/import_cards.py --pack scratch/tractor/pack --pdf scratch/ops/shuttles/standard.pdf
```

Wynik to 23 karty pilotów i 19 stron 18 ulepszeń w `media/cards` oraz wpisy w `media/index.json`.
Obie strony Power Diverted mają klucze z nakładki YASB, `powerdiverted-specialoperatives` i `powerdiverted-specialoperatives-sideb`.
Maneuver-Assist i Target-Assist ze strony 10 są przedrukami już obecnych kart. Zachowujemy dotychczasowe obrazy.
Skrypt nie zmienia reguł ani wersji danych. Do wyboru tych pilotów potrzebna jest też nakładka z Special Operatives.
Pełne `build-media` przebudowuje indeks kart, więc import wykonujemy po nim. Przy `--skip cards`
[lista wyjątków](../crates/icewing-pack/overrides/card-crops.json) zachowuje pełne kadry ulepszeń.

Do sprawdzenia w trybie Original cards służą [Torra Doza](scripts/ops-racer-card.ron) i [druga strona Power Diverted](scripts/ops-config-card.ron).
Przy uruchamianiu skryptów wskaż osobny `--data-dir` i tę samą paczkę co przy imporcie.
Pliki graficzne i arkusze pozostają poza repozytorium. [Pochodzenie materiałów](third-party-assets.md#special-operatives-card-images).

## eirikmun/x-wing2.0-project-goldenrod (brak LICENSE; package.json: MIT; "open for the whole community")
- Gałęzie: main (2025-04-07), 2.5 (2026-04-27), 2.0 (2026-05-01). Zip 2.5 ok. 981 MB, main ok. 511 MB, więc pobieramy pliki pojedynczo z raw.
- Mod: `raw.githubusercontent.com/eirikmun/x-wing2.0-project-goldenrod/2.5/src/images/En/pilots/<xws>.png` (DataPad.lua 1106-1109). Legacy 2.0 bierze z SogeMoge.
- `src/images/En/{pilots,upgrades,Condition,remotes}` oraz `En/manifest.json` (xws -> ścieżka). Strona B ma sufiks `-sideb`.
- PNG: pilot 503x700 (ok. 145 kB), ulepszenie ok. 523x374.
- Brak modeli 3D. Modele są w modzie (`assets\ships-v2`).

## raithos/xwing: YASB 2.5 (MIT, LICENSE (c) 2012 Geordan Rosario) (dodane 2026-11-29, rola zmieniona w 8b.2)
- Główne źródło kart (decyzja użytkownika 2026-11-29): teksty, statystyki, akcje, sloty, tarcze, stany i punkty XWA.
  Nie wchodzi do warstwy bazowej `pack\data\`; paczka ma migawkę `pack\yasb\<sha40>\`, a dane efektywne liczy
  `icewing_data::overlay::apply` (opis: `docs\pack-format.md`, "Warstwa YASB").
- Gałąź `master`, aktywna. `fetch` bierze bieżący commit `master` (z `https://github.com/raithos/xwing.git/info/refs?service=git-upload-pack`,
  zapasowo z API `commits/master` z `Accept: application/vnd.github.sha`; limit API bez tokena 60/h na IP) albo
  commit z `--yasb-rev <sha40>`. Sprawdzono 2026-12-26 na [`59e296d4`](https://github.com/raithos/xwing/commit/59e296d4ebb67c1b3cd5425c896dbac9e23f0f7b) (2026-12-22T17:44:12Z).
  W manifeście paczki: `yasb.sha` i `revision` źródła `yasb`.
- `fetch` pobiera pojedynczo z `raw.githubusercontent.com/raithos/xwing/<sha>/` (adres niezmienny dla SHA, limit 4 MiB na
  plik): `coffeescripts/content/cards-common.coffee` (635 258 B), `coffeescripts/content/cards-en.coffee` (404 243 B) i
  `LICENSE` (1 082 B) do `scratch\sources\yasb\<sha40>\`; znacznik `.icewing-source.json` (url, commit, data commita
  z API, czas pobrania) w tym folderze i w `scratch\sources\yasb\` (ostatnio pobrany commit = domyślne źródło `build-data`).
- MIT wymaga zachowania noty: `LICENSE` jedzie do paczki razem z plikami (`pack\yasb\<sha40>\LICENSE`).
- Format: CoffeeScript, nie JSON. `cards-common.coffee`: `exportObj.basicCardData = ->` z `ships` (mapa po nazwie), `pilotsById`,
  `upgradesById`, `conditionsById`, `chassisById`, `damageById`. `cards-en.coffee`: `pilot_translations`, `upgrade_translations`,
  `condition_translations`, `chassis_translations` (klucz = pełna nazwa z nawiasem, np. "Aftab Ackbar (Wartime)"; `text` w potrójnych cudzysłowach
  z HTML i znacznikami `%FORCE%`, `%LINEBREAK%`). Wersja punktów `XWA Version: 50P-2.2` jest w tekście strony "about".
  Rekordy zawierają funkcje CoffeeScript (`modifier_func`, `validation_func`); parser ich nie wykonuje.
- Tarcze: macierz `maneuvers[prędkość][kolumna]`, kolumny 0-9 jak w PLAN.md 8b.1, 10-12 wsteczne (łuk w lewo, prosto,
  łuk w prawo), wartość 4 = fioletowy. Potwierdzone 2026-11-29 na 83 statkach wspólnych z bazą, 0 różnic (w tym
  `quadrijettransferspacetug`, `resistancetransport`, `sheathipedeclassshuttle` z manewrami wstecz i `eta2actis`
  z fioletowym tallonem). Statki huge mają manewry prędkości 0 innego rodzaju; ich tarcza zostaje bazowa.
- Pułapki: puste teksty (`asajjventress-epicsl`, generyczne `-wartime`), część kart epickich bez wpisu w `cards-en`, karty
  `-wat1` modu w YASB nie istnieją. Klucze BoE/BoY w YASB to `<nazwa>-<slot>` (bez `xwsaddon`), a mod ma `-battleoverendor`/`-rsl`.
  Ten sam klucz kilka razy w YASB (2026-11-29: `chewbacca-crew` x3, `r2d2-crew` x2, `tantiveiv-title` x2): warianty
  wydań ("(BoY)", "(AaD)", "(Epic)") liczą klucz jak zwykła karta. Nakładka rozróżnia warianty Chewbacci
  po nazwie wydania, pozostałe kolizje raportuje.
  Warianty wydań ("(AaD)", "(EoD)", "(Epic)"...) to osobne karty YASB bez odpowiednika w bazie (nowe rekordy bez obrazu).
- Teksty kart to treść AMG/FFG (jak w pozostałych źródłach); licencja MIT dotyczy kodu i układu danych YASB.

## geordanr/xwing-miniatures-font: czcionka symboli X-Wing (MIT; dodane 2026-12-02, UI.1)
- Repo `https://github.com/geordanr/xwing-miniatures-font`, plik `dist/xwing-miniatures.ttf` (93 348 B, w tabeli
  nazw "x-wing-symbols", Version 10.1). LICENSE repo: MIT, (c) 2014-2017 Geordan Rosario, Josh Derksen i Hinny;
  tabela nazw samego pliku podaje SIL OFL (`http://scripts.sil.org/OFL`). Glify: Hinny, armoredgear7, ScottKarch,
  FedoraMark, lyerelian (README).
- Mod ma ten sam plik bajt w bajt (`assets/Fonts/XWing Dingbats/xwing-miniatures.ttf`, sprawdzone `cmp` 2026-12-02),
  więc `icewing-pack build-media` bierze go z `ref\` albo z adresu modu (część `fonts`) do `media\fonts\`.
  Samą czcionkę odświeża `build-media --skip ships,cards,files` (przy okazji przelicza `card_crops`).
- Mapowanie nazw na znaki: `dist/xwing-miniatures.css` (`i.xwing-miniatures-font-<nazwa>:before { content }`);
  w aplikacji tabela `Sym::glyph` w `crates\icewing-app\src\ui2\icons.rs`.
- Symbole (akcje, manewry, żetony, statystyki) są własnością Fantasy Flight Games / Atomic Mass Games / Lucasfilm,
  dlatego czcionka trafia tylko do paczki, nie do repo; bez paczki interfejs pisze tekst zastępczy.
- Sylwetki statków (UI.7c): `xwing-miniatures-ships.ttf` z tego samego repo; mod ma ją w
  `assets/Fonts/XWing Dingbats/` (81 znaków: spacja i 80 sylwetek). Mapowanie `xws` -> znak z `dist/xwing-miniatures.css`
  (klasy `i.xwing-miniatures-ship-<xws>`, 80 reguł, pobrane 2026-12-02) przepisane do tabeli `SHIP_GLYPHS` w
  `crates\icewing-app\src\bases.rs`; zestaw znaków tabeli równy tablicy znaków czcionki z modu (sprawdzone fontTools).
  Czcionka tylko w paczce (część `fonts`), jak symbole.

## Mod TTS JohnnyCheese/TTS_X-Wing2.0: maty i nadruki podstawek (dodane 2026-12-02, UI.7c)
- Maty: `assets/textures/Mats/*` (standard-01..22, kamino, epic-01..05, epic-mat-texture; wideo standard-04/05
  pomijane). Mod ładuje je przez adresy raw.githubusercontent (`TTS_xwing/src/Game/Table/Red-Blue.lua` i inne maty:
  `imageSet` standard-01..19; `Epic-Playmat.lua`: epickie). W paczce od etapu 10 (część `files`, `media\mats\`).
  Grafiki to fanowskie i oficjalne grafiki mat (prawa autorów grafik, FFG/AMG/Lucasfilm), tylko w paczce, nie w repo.
- Rozdzielczość mat (sprawdzone 2026-12-02): pliki w repo modu to oryginały. Commit modu 7b584a6 (2026-04-26, "Host
  playmat assets in repo") zastąpił adresy i.imgur.com i steamusercontent tymi plikami; rozmiary w bajtach wszystkich
  19 starych obrazów imgur i 6 ze Steam są równe plikom w repo, wyższych wersji tam nie ma. Mod ma kilka mat powyżej
  2048 px (standard-02/03 2583, standard-08 5400, standard-18 7276, epic-01 3840x1920, epic-05 6912x3641), które do
  2026-12-02 paczka zmniejszała do 2048; od teraz limit mat to 4096 na krótszym boku (docs\pack-format.md). Innych
  źródeł wyższej rozdzielczości nie dokładamy: oficjalne grafiki mat FFG/AMG nie mają licencji na rozpowszechnianie.
- Nadruki podstawek: `assets/ships-v2/bases/<rozmiar>/<arcs.fixed.type[1]>/<frakcja>.png` na siatce
  `bases/<rozmiar>/base.obj` (`Spawner.lua`, funkcja stawiająca statek; nazwy frakcji z `factionnames`), nazwa,
  inicjatywa i ikona statku w nakładce `TTS_xwing/src/Ship/CompositeBase.xml`. Do paczki część `bases` (bez `huge`
  i bez obrazków `init/`; inicjatywę aplikacja pisze sama). Grafika z modu (repo modu: GPL-3.0 w `TTS_xwing/LICENSE`; prawa do znaków FFG/AMG/Lucasfilm), tylko w paczce.

## Ryzyka
- data2 stoi od 2025-01, a punkty XWA są z 2026-12, więc nowe xws mogą nie mieć danych bazowych. Raport budowy wskazuje braki. Karty mogą być w modzie (PilotDb.lua) lub w YASB.
- Pokrycie obrazów w goldenrod nie jest sprawdzone.
