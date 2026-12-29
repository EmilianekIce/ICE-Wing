# Format paczki danych (format 1)

Paczka to folder z `manifest.json`, warstwą danych `data\` (warstwa bazowa, bez YASB), migawką YASB `yasb\<sha40>\`
(od kroku 8b.2) i (od etapu 10) warstwą grafiki `media\`. Dane, na których toczy się gra (dane efektywne), liczy
aplikacja: `icewing_data::overlay::apply(baza, migawka)` (PLAN.md "Warstwy danych i YASB").
Typy serde: `crates\icewing-data\src\schema.rs`, wczytywanie: `icewing_data::PackData::load`.
Aplikacja nigdy nie uruchamia Lua: bazy modu czyta jednorazowo `icewing-pack build-data`.

## Budowanie

```
cargo run -p icewing-pack -- fetch                      # zipy xwing-data2 (master) i xwing-points (main) -> scratch\sources\
                                                        #   + YASB spod bieżącego master (albo --yasb-rev <sha40>)
                                                        #     -> scratch\sources\yasb\<sha40>\ (cards-common, cards-en, LICENSE)
cargo run -p icewing-pack -- build-data                 # domyślnie: --xwd2 scratch\sources\xwing-data2
                                                        #   --points scratch\sources\xwing-points --yasb scratch\sources\yasb
                                                        #   --mod ref\TTS_X-Wing2.0 --out pack
                                                        #   [--no-yasb] bez migawki i aliasów; [--legacy] z X2PO i kartami Legacy; [--amg] z AMG i kartami tylko AMG
                                                        #   [--epic] z kartami formatu Epic; [--non-xwa] z kartami spoza XWA
cargo run -p icewing-pack -- check-pack [pack]          # kontrola gotowej paczki (niżej)
cargo run -p icewing-pack -- build-media                # domyślnie: --pack pack --mod ref\TTS_X-Wing2.0
                                                        #   --cache scratch\media-cache --threads 6 [--skip ships,cards,files,fonts]
```

`build-data` kasuje i zapisuje od nowa `pack\data\`, `pack\yasb\` i `pack\build\`, potem `pack\manifest.json` i
`pack\build-report.txt`, na końcu sprawdza wynik tak jak `check-pack`. Kod wyjścia różny od 0, gdy są błędy parsowania (lista w raporcie).
`pack\build\lua\*.json` to zrzuty tabel Lua modu (do diagnozy, poza `data_hash`). `build-data` zachowuje pole
`media` manifestu i nie rusza `media\`.

`--yasb` wskazuje folder z plikami YASB albo `scratch\sources\yasb`, gdzie znacznik `.icewing-source.json` (zapisany
przez `fetch`) podaje ostatnio pobrany commit; znacznik w folderze commita musi mieć pełny SHA. Znacznik ma `url`,
`commit`, `date` (data commita z API GitHuba, gdy się udało) i `fetched` (czas pobrania). Bieżący `master` `fetch`
ustala z `https://github.com/raithos/xwing.git/info/refs?service=git-upload-pack` (poza limitem API), zapasowo
z API (`Accept: application/vnd.github.sha`).

`check-pack <pack>` (kod 0 tylko przy pełnej zgodności): `PackData::load` (format, `data_hash`, walidacja, aliasy);
`to_files(load(pack))` bajt w bajt równe plikom `data\`; `base_hash` równy `data_hash`; gdy manifest ma `yasb`:
pliki `yasb\<sha>\` (z `LICENSE`) są, ich skrót treści równy `yasb.content_hash`, wersja XWA równa `yasb.xwa_version`,
`overlay::apply(baza, migawka)` daje `yasb.effective_hash`, a w `yasb\` nie ma innych wpisów. Bez `yasb` w manifeście
folder `yasb\` nie może istnieć.

`build-media` wymaga zbudowanego `data\`; tylko dopisuje i nadpisuje pliki w `media\` (niczego nie kasuje), zapisuje
`media\index.json`, pole `media` w `manifest.json` (bez zmiany `data_hash`) i `pack\build-media-report.txt`.
Pobrane pliki (karty, braki w `ref\`) leżą w `--cache` (host i ścieżka adresu), więc kolejny przebieg nic nie pobiera
(ok. 10 s). Pliki z poprzednich przebiegów, których nie ma w indeksie, raport wymienia na końcu (do usunięcia ręcznie).

## Źródła (sprawdzone 2026-11-28, Z3 i Z4 z PLAN.md potwierdzone)

| Źródło | Gałąź, wersja | Licencja | Co bierzemy |
|---|---|---|---|
| `xwingtmg/xwing-data2` | `master` (brak `main`), manifest 3.9.1, commit `0dc446f9` | MIT | statki, tarcze, piloci, ulepszenia, teksty, sloty, akcje, stany, talia uszkodzeń, frakcje |
| `TTS_X-Wing2.0` (mod, `ref\`) | `master`, commit z `.git` w manifeście | GPL-3.0 | modele i tekstury, łuki i wieżyczki, menu akcji, zachowania (`execute_options` jako flaga), karty XWA i Legacy spoza xwing-data2 |
| `eirikmun/xwing-points` | `main`, commit `ba827ad0` | brak licencji | punkty i loadout zestawów AMG, XWA (X2PO tylko z `--legacy`), zapas slotów pilotów spoza xwing-data2 |
| `x-wing2.0-project-goldenrod` | `eirikmun/2.5`, `SogeMoge/2.0-legacy` | brak LICENSE, package.json: MIT | tylko adresy obrazów kart (pobiera etap 10) |
| `raithos/xwing` (YASB 2.5) | `master`, commit w `manifest.yasb.sha` (2026-12-26 `59e296d4`) | MIT | warstwa nad bazą obejmująca teksty, statystyki, akcje, sloty, tarcze, stany i punkty XWA |

Układ xwing-data2: `data/manifest.json` wskazuje pliki; `data/pilots/<frakcja>/<statek>.json` (statek z `pilots[]`),
`data/upgrades/<slot>.json` (karty z `sides[]`), `data/conditions/conditions.json` (w manifeście to tekst, nie lista),
`data/damage-decks/core.json`, `data/factions/factions.json`. Kod tarczy: `^[0-5][ABDEFKLNOPRSTY][RWBP]$`.
Statki huge nie mają `dial`. Ten sam statek w kilku frakcjach ma identyczne statystyki, tarczę i akcje (sprawdzone).

xwing-points: `points-version.json` -> `<ZESTAW>/points-revisions.json` (`current_revision`) -> `revision.json` (`files`),
po jednym pliku na frakcję i `upgrades.json`. Kluczem statku w plikach frakcji jest nazwa, nie xws.
Koszt to liczba albo `{value}`; X2PO ma też `{variable, values}` (koszt zależny od cechy statku).

## Warstwa danych `data\`

Wszystkie listy są posortowane po `xws`, mapy po kluczu; JSON z wcięciami, końce linii `\n`.

| Plik | Zawartość |
|---|---|
| `ships.json` | `[Ship]`: `xws, mod_xws?, name, size, factions, stats[{type, arc?, value, recovers?}], hull, shields, agility, energy?, dial[{speed, bearing, difficulty}], actions[{type, difficulty?, linked?}], arcs?, keywords, model?, mod_move_set, sources` |
| `pilots.json` | `[Pilot]`: `xws, name, caption?, ship, faction, initiative, limited, force?, charges?, slots, actions, stats?, dial?, ability?, text?, ship_ability?, keywords, conditions, engagement?, standard_loadout?, standardized_upgrades, formats, rulesets, model?, arcs?, mod, sources` |
| `upgrades.json` | `[Upgrade]`: `xws, name, limited, slot, sides[{title, type, ability?, text?, slots, actions, grants, charges?, force?, attack?, device?, conditions, ship_ability?, restrictions}], restrictions, standard_loadout_only, formats, dual, rulesets, mod, sources` |
| `conditions.json` | `[{xws, name, limited, ability?}]` |
| `damage_deck.json` | `{cards: [{title, amount, type, text}]}` (33 karty) |
| `factions.json` | `[{xws, name}]` |
| `obstacles.json` | Mapa XWS na `{kind, model, mm_per_unit, outline_mm, parts}` dla 30 żetonów. Współrzędne w mm, indeksy części wypukłych od zera. [Geometria przeszkód](obstacle-geometry.md). |
| `rulesets.json` | `{default, rulesets: [{id, label, description, source, points, card_format, card_images}]}` |
| `yasb_aliases.json` | `{ships, pilots, upgrades, conditions, excluded?}`: mapy `klucz YASB -> klucz bazowy` i `excluded: {ships?, pilots?, upgrades?}` (posortowane listy kluczy YASB, które nakładka pomija; tylko paczka z YASB; opis niżej) |
| `abilities.json` | `{pilots, upgrades}`: mapy `klucz bazowy karty -> {abilities?, maneuver_options?}` (plik opcjonalny, krok 10c.4; strona B karty dwustronnej pod kluczem `<xws>-sideb`; opis niżej) |
| `ability_specs.json` | `{pilots, ship_abilities, upgrades, conditions, devices}`: mapy `klucz -> SpecEntry` (programy kart silnika zdolności v2, krok P.13.7; plik opcjonalny; opis niżej) |
| `points\<ID>.json` | `{id, revision, effective_date, format, pilots: {xws: {cost, loadout?, standard_loadout?, legal, restricted?}}, upgrades: {xws: {cost, legal, restricted?}}}`; `cost` ulepszenia to liczba albo `{variable, values}` |

`build-data` zapisuje katalog przeszkód w warstwie bazowej. `PackData::from_files` porównuje go z kanonicznym eksportem geometrii w rdzeniu. Starsze paczki bez pliku nadal się wczytują i zachowują swój hash. Nakładka YASB pozostawia geometrię bez zmian. Program i CLI mogą odtworzyć log także bez grafiki i danych kart.

Ważne pola:
- `bearing`: `stationary, straight, bank-left, bank-right, turn-left, turn-right, koiogran, segnor-left, segnor-right, tallon-left, tallon-right, reverse-straight, reverse-bank-left, reverse-bank-right`; `difficulty`: `blue, white, red, purple`. Prędkość 0 na wprost jest zawsze `stationary`.
- `stats` pilota i `dial` pilota występują tylko wtedy, gdy różnią się od statku.
- `sources`: `xwd2`, `lua`, `points`, `overrides` (tekst z `overrides.json`; skąd pochodzą dane rekordu); w danych
  efektywnych dochodzi `yasb`.
- `aliases` (`Ship`, `Pilot`, `Upgrade`, `Condition`, posortowane, pole opcjonalne): klucze YASB rekordu. W warstwie
  bazowej puste; wypełnia je nakładka. `PackData::pilot/upgrade/ship/condition` szukają też po aliasach i po tabeli
  `yasb_aliases.json`.
- Teksty (`ability`, `text`, `ship_ability.text`): bez HTML, ikony jako `[Nazwa]` jak w xwing-data2 (`[Force]`, `[Critical Hit]`).
  W tekstach z YASB akapity są rozdzielone `\n` (PLAN.md 8b.1); xwing-data2 łączy je zwykle spacją.
- `rulesets`: zestawy, w których mod pozwala wystawić kartę (patrz niżej). Pusta lista: karta jest tylko w xwing-data2.
  Bez `--legacy` wpis `X2PO`, a bez `--amg` wpis `AMG` jest z list usuwany (zestawu nie ma w paczce).
- `mod`: zachowania z baz modu, których nie ma w xwing-data2: `action_menu` (kody `action_set`, np. `F`, `TL`, `BR`, `Piv`),
  `squad_actions`, `add_slots`, `remove_slots`, `stat_mods` (`shd`, `hull`, `energy`, `shield`), `charge`, `arcs`, `remotes`,
  `remote_charge`, `card_back` (klucz `cardBackDB` z `DataPad.lua`), `condition`, `bomb`, `movethrough`, `docking`, `wingleader`,
  `extended_width`, `point_modifier`, `loadout_modifier`, `execute_options` (karta zmienia dostępne manewry funkcją Lua;
  logikę trzeba przepisać ręcznie, funkcja nie jest wykonywana).
- `arcs`: jak w modzie: `fixed{range?, types}`, `turrets[{mount?, name?, range?, types, ion}]`, `weapons[...]`, `cannon_follows?`.
  Typy łuków to nazwy modu (`front`, `back`, `fullfront`, `bullseye`, `leftright`, `singleturret`, `doubleturret`...).

## Zestawy punktów (jak `DataPad.lua`)

- Do wyboru `AMG` ("AMG Points"), `XWA` ("XWA Points"), `X2PO` ("Legacy Points"), w tej kolejności (l. 178-218).
  **Od 2026-11-29 (decyzja użytkownika) Legacy jest w archiwum**: paczka ma tylko `AMG` i `XWA`, a `build-data --legacy`
  przywraca `X2PO` i karty wyłącznie Legacy (kod zostaje). Ostatnia paczka z Legacy: `scratch\archive\pack-data-2026-11-29\`.
  **Tego samego dnia AMG też poszedł do archiwum** ("zależy nam tylko na XWA"): paczka ma tylko `XWA`, a `build-data --amg`
  przywraca `AMG` i karty wyłącznie AMG. Ostatnia paczka z AMG: `scratch\archive\pack-data-2026-11-29-amg\`.
- **Domyślny `XWA`**: mod nie ma globalnego domyślnego zestawu, gracz wybiera go przed wystawieniem listy; jedyne miejsce
  z wyborem automatycznym to Single Spawner, który bez wybranego zestawu ładuje XWA (l. 836-841).
- Katalog kart zestawu: AMG = `PilotDb`/`UpgradeDb`; XWA = AMG + `XwaPilotDb`/`XwaUpgradeDb`; X2PO = AMG + `LegacyPilotDb`/`LegacyUpgradeDb`
  (`table.join_sparse`, druga baza nadpisuje pierwszą, l. 123-126).
- Punkty: mod spłaszcza pliki frakcji do mapy `xws pilota -> rekord` i pomija wpisy, których koszt nie jest liczbą
  (`normalizePointsValue`). Paczka robi to samo, ale zachowuje koszty `{variable, values}` z X2PO (mod ich nie liczy).
- Obrazy kart zależą od zestawu (`card_images`): 2.5 z `eirikmun/.../2.5`, Legacy z `SogeMoge/.../2.0-legacy` (l. 1086-1230).

## Ścieżki grafik (dla etapu 10)

- Model i tekstury statku: `ships.json` `model.mesh`, `model.textures{nazwa: ścieżka}`, `model.states[].mesh`, `model.parts`.
  Ścieżki są względem repo modu (`manifest.json` `media_origins.mod` = `https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/`),
  z odkodowanym `%20`, więc odpowiadają plikom w `ref\TTS_X-Wing2.0\`. Adresy spoza repo zostają pełne.
- Tekstura pilota: `pilots.json` `model.texture` (klucz w `textures` statku); `model.mesh`, gdy pilot ma własny model.
- Karty: `<card_images>pilots/<xws>.png`, `<card_images>upgrades/<xws>.png`, strona B `upgrades/<xws>-sideb.png`, gdy `dual`.
- Układ `media\`: patrz niżej.

## Warstwa grafiki `media\` (etap 10)

Nie wpływa na rozgrywkę i nie wchodzi do `data_hash`; może się różnić między graczami. Aplikacja działa bez niej
(zamienniki) i bez pojedynczych plików. Typy: `MediaIndex`, `ShipMedia`, `MediaInfo` w `schema.rs`.

```
media\index.json                         MediaIndex (ścieżki względem folderu paczki, separator /)
media\ships\<katalog statku>\icon.png      sylwetka z modu do nadruku, część icons
media\bases\<rozmiar>\base.glb            podstawka z nadrukiem według UV modu
media\bases\<rozmiar>\id.glb              listwy w kolorze gracza
media\bases\pegs\<typ>.glb                trzpień small, medium, large albo bwing
media\tokens\objective_new.glb           dwustronny cel misji, część objectives
media\ships\<xws>\model.glb              model statku + pierwszy stan konfiguracji (np. S-foils otwarte), jedna siatka
media\ships\<xws>\state<N>.glb           model statku + stan N (N od 1, indeks jak w ships.json model.states)
media\ships\<xws>\pilot-<obj>.glb        własny model pilota (pilots.json model.mesh) + pierwszy stan statku
media\ships\<xws>\tex\<klucz>.jpg|png     tekstura (klucz jak w ships.json model.textures)
media\ships\<xws>\[<wariant>\]model.glb   dodatkowy model Special Operatives poza indeksem, obok texture.png, icon.png i mounts.json
media\cards\pilots\<xws>.png|jpg          obraz karty pilota
media\cards\upgrades\<xws>[-sideb].png|jpg
media\tokens\ dials\ dice\ mats\ obstacles\ bombs\   pozostałe grafiki (podfoldery jak w modzie)
media\fonts\xwing-miniatures.ttf          czcionka symboli X-Wing (część `fonts`, kopia bez zmian; klucz w `files`; źródło w docs\sources.md)
media\fonts\xwing-miniatures-ships.ttf    sylwetki statków na nadruku podstawki (część `fonts`, kopia bez zmian, UI.7c)
media\bases\<rozmiar>\<łuki>\<frakcja>.png  nadruk podstawki z modu (część `bases`, UI.7c; klucz w `files`:
                                          `assets/ships-v2/bases/...`; rozmiar small|medium|large, łuki
                                          front|frontback|fullfront|bullseye|none, frakcja jak w modzie: rebel, empire...)
```

Maty (UI.7c): wszystkie obrazy z `textures\Mats` modu (klucze `assets/textures/Mats/<plik>` w `files`, część `files`)
są do wyboru w ustawieniach aplikacji (pole `mat` w `settings.ron`). Podczas sesji obaj gracze używają maty hosta.
Przez sieć idzie tylko nazwa bez rozszerzenia. Aplikacja pomija wideo (`standard-04`, `standard-05`). Maty epickie 6x3 aplikacja pokazuje środkowym kwadratem. Na macie nie ma
siatki ani podziałki (decyzja użytkownika 2026-12-02). Limit mat inny niż innych grafik: krótszy bok do 4096 px,
dłuższy do 8192 (mata epicka 2:1 zachowuje środkowy kwadrat do 4096); mniejsze kopiowane bez zmian. Wymiary
zapisanych mat trafiają do `image_sizes` w `index.json`; z nich aplikacja dzieli listę mat na "High resolution"
(bok kwadratu używanego na stole >= 2048 px) i "Standard" oraz dobiera bok tekstury (2048..4096, przy jakości Low
2048). Same maty (i całą część `files`) odświeża `build-media --skip ships,cards,fonts,bases` (bez ruszania
`index.cards`).

Dla zwykłych podstawek aplikacja wczytuje komplet trzech modeli (płyta, oznaczenie gracza, trzpień). Tekstura zależy od rozmiaru, łuków ataku i frakcji. Nakładka zawiera inicjatywę, nazwę i sylwetkę z czcionki lub PNG. Przy niepełnym zestawie zostaje uproszczona bryła z nadrukiem. Część `bases` odbudowuje nadruki oraz komplet modeli. Części `icons` i `objectives` korzystają tylko z lokalnego modu. W celu dodania tych elementów do istniejącej kopii paczki, bez przebudowy kart i modeli statków, wykonaj poniższe polecenie.

```powershell
cargo run -p icewing-pack -- build-media --pack scratch/icewing-play-27/pack --skip ships,cards,files,fonts
```

W plikach skanów `servomotorsfoils`, `integratedsfoils`, `stabilizedsfoils` i `pivotwing` strona Open ma nazwę podstawową, Closed ma końcówkę `-sideb`. Katalog zasad ma kolejność odwrotną. Klucz skanu i kadrowania w aplikacji określa `upgrade_image_key`. Plików nie zamienia się ręcznie. Szczegóły kontroli w [audycie stołu](tts-audit.md).

`index.json`: `{format: 1, ships: {xws: {model, states[], textures{klucz: ścieżka}, default_texture?}},
pilot_models: {xws pilota: ścieżka}, cards: {pilots|upgrades: {xws: ścieżka}}, files: {ścieżka w repo modu: ścieżka w paczce}}`.
`card_crops` (opcjonalne, od UI.0; `MEDIA_FORMAT` zostaje 1): `{upgrades: {xws[-sideb]: "left"|"right"}}`, czyli po której
stronie obrazu karty ulepszenia leży szary panel boczny (ikona slotu i ramka ograniczeń). Brak klucza = bez
przycinania (karty pilotów, karty nowego układu bez panelu). Aplikacja przycina o stałą `GRAY_FRAC` = 0,400 szerokości
(zmierzona mediana 0,397-0,399): przy `left` uv x 0,40..1,0, przy `right` 0,0..0,60 (`MediaIndex::card_crop`);
powiększenie pokazuje całą kartę. `build-media` NIE analizuje obrazów: każda karta z `cards.upgrades` dostaje `left`,
chyba że jest na liście wyjątków `crates\icewing-pack\overrides\card-crops.json` (wkompilowany): `{"right": [...]}`
(panel po prawej, 48 kluczy: konfiguracje, strony B, dział) i `{"none": [...]}` (bez panelu, 32 klucze: karty
`-legendsandrelics` i `-rsl`). Listy wyznaczono jednorazowo pomiarem pikseli (szary = nasycenie HSV < 0,20, jasność
> 60/255; porównanie kolumn 2%-36% i 64%-98% w pasie wierszy 8%-45%) i sprawdzono ręcznie na obrazach. Nowa karta, której
nie ma na liście, dostaje `left`; po dodaniu kart z nowego układu albo z panelem po prawej trzeba dopisać je do listy.
Raport: sekcja "Przycięcie kart ulepszeń". Nie wchodzi do `data_hash`.
`image_sizes` (opcjonalne; `MEDIA_FORMAT` zostaje 1): `{ścieżka w paczce: [szerokość, wysokość]}` w pikselach,
dziś tylko maty (`media/mats/<plik>`, część `files`). Stara paczka bez pola: wszystkie maty w grupie "Standard".

Tekstura pilota: `textures[pilot.model.texture]`, a bez niej `default_texture` (`standard`, inaczej pierwsza alfabetycznie).

Modele (`.glb`, glTF 2.0): jeden węzeł, jedna siatka, jeden prymityw bez materiału (POSITION, NORMAL, TEXCOORD_0,
indeksy u32). Aplikacja ładuje `<plik>#Mesh0/Primitive0` i nakłada jeden `StandardMaterial` z teksturą.
- Osie i jednostki jak w OBJ modu: Y w górę, przód modelu to -Z, +X to prawa burta (sprawdzone na YT-1300: kokpit
  po +X, żuchwy po -Z; nos X-winga po -Z). To są wprost lokalne osie Bevy, więc model nie wymaga obrotu.
- UV: V odwrócone przy konwersji (OBJ ma początek u dołu, glTF u góry). Wielokąty dzielone wachlarzem, brakujące
  normalne wygładzane z sąsiednich ścian.
- `manifest.json` `media.model_scale` = 0,629 / 0,03637 = 17,2945 mm na jednostkę (`Dim.mm_ship_scale` i
  `Dim.mm_igu_ratio` z `Dim.lua`; kontrola: `bases\small\base.obj` ma 2,312 j. = 40,0 mm).
  `media.ship_height_mm` = 63,0: początek modelu nad blatem (`shipoffset` 2,2 j. TTS ze `Spawner.lua` + 0,145 j.
  modelu od spodu bazy do jej początku).

Tekstury statków i grafiki stołu: dłuższy bok najwyżej 2048 px; JPEG w limicie zostaje bez zmian, PNG bez
przezroczystości jest zapisywany jako JPEG q90, PNG z przezroczystością zostaje PNG (w grafikach stołu PNG zostaje PNG
zawsze). Aplikacja dokłada mipmapy przy wczytaniu tekstury statku (filtr 2x2, próbkowanie trójliniowe, anizotropia 8).

Karty: z goldenrod `cards-2.5` (`media_origins`), a dla kart tylko z zestawu X2PO najpierw `cards-2.0-legacy`
(druga baza to zapas). Karta 2.5 ma 503 x 700 px. Plik do 256 kB mieszczący się w 1400 x 700 jest kopiowany (PNG),
inne są zmniejszane do 1400 x 700 i zapisywane jako JPEG q90 na tle (27, 27, 27) w miejscu przezroczystych
narożników (PNG RGBA z pełną grafiką mają 0,5-2,8 MB). Pod jednym `xws` jest jeden obraz: wersja 2.5, a Legacy
tylko dla kart spoza 2.5.

Pozostałe grafiki: `assets\Items\tokens` i `condition` -> `tokens\`, `assets\dial`, `Items\dials3d` -> `dials\`,
`Items\*Dice*` i `textures\Dice` -> `dice\`, `textures\Mats`, `Items\playmat-tiles` -> `mats\`,
`Items\asteroids`, `textures\obstacles`, `models\obstacles` -> `obstacles\`, `textures\bombs` -> `bombs\`.
OBJ -> GLB (bez skalowania), obrazy do 2048 px (maty do 4096 na krótszym boku, wyżej). Pomijane: siatki kolizji (`*collider*`, `*-col.obj`), `.psd`, `.blend`,
`.unity3d`, `.mtl`, wideo. Nie przetwarzamy `assets\ships` (stare modele) ani `assets\HotAC`.

Kości 3D (12b.7, `dice3d.rs`) biorą z `dice\`: `InfiniteDice.glb` (zaokrąglony ośmiościan z modu)
z teksturą typu kości `dice\Attack Dice\<typ>\*Infinite.jpg` / `dice\Defence Dice\<typ>\*Infinite.jpg`
(klucze `assets/textures/Dice/...`; typ z ustawienia `dice.attack`/`dice.defense`) i `GlitterDice.glb`
(typ `crystal`, tylko atak). Mapowanie ścianek na wyniki aplikacja liczy przy wczytaniu (UV płaskich
trójkątów ścianek / liczba trójkątów symboli) i sprawdza rozkład; bez plików: ośmiościan z
`RedDice.jpg`/`GreenDice.jpg` albo z atlasem liczonym w kodzie. Nowej części `build-media` nie ma:
wszystko było w części `files` od początku.

Nadruki podstawek (część `bases`, UI.7c): obrazy `assets\ships-v2\bases\{small,medium,large}\<łuki>\<frakcja>.png`
-> `bases\` bez zmian (84 pliki; bez `huge`, bez `init\`, bez siatek). Same nadruki odświeża
`build-media --skip ships,cards,files,fonts`, same czcionki `--skip ships,cards,files,bases`; oba przebiegi przeliczają
też `card_crops` i nie ruszają `index.cards`.

Brak pliku w `ref\`: pobranie z `media_origins.mod` + ścieżka (kodowana procentowo); 404 trafia do raportu.

## Karty Legacy (archiwum od 2026-11-29)

Karta wyłącznie Legacy (bez `--legacy` poza paczką, z `--legacy` w paczce, ale bez aliasu YASB, więc nie dostaje tekstu
od innej karty YASB; decyzja użytkownika "legacy nas nie obchodzi"):
- pilot i ulepszenie: wg baz modu tylko w `LegacyPilotDb.ttslua`/`LegacyUpgradeDb.ttslua`, poza `PilotDb`/`UpgradeDb`
  i bazami XWA, czyli `rulesets == ["X2PO"]` (klucze `-lsl`, `-rsl`, `-wat1`, `-swz103-lsl-*`, np. `outrider2023`);
- statek: bez żadnego pilota spoza Legacy i jednocześnie z pilotem Legacy albo tylko z `LegacyShipDb.ttslua`
  (2026-11-29: `yt2400lightfreighter2023`). Statek bez pilotów spoza modu (np. `syliureclasshyperspacering` z samego
  xwing-data2) nie jest kartą Legacy, tak samo ulepszenia tylko z xwing-data2 (`rulesets` puste).
Stan 2026-11-29: 89 pilotów, 11 ulepszeń, 1 statek. Grafiki tych kart w `media\` zostają (nie wpływają na skróty).
Raport ma sekcję "Legacy" z listami i liczbę kart bez tekstu także "bez Legacy".

## Karty tylko AMG (archiwum od 2026-11-29)

Wg baz modu każda karta z `PilotDb`/`UpgradeDb` należy też do XWA (`rulesets` `["AMG","XWA"]`), więc "tylko AMG" nie da
się wyczytać z `rulesets`; definicja idzie po punktach. Karta tylko AMG (bez `--amg` poza paczką; z `--amg` w paczce):
- pilot i ulepszenie z punktami w zestawie AMG (xwing-points) i bez punktów w zestawie XWA, bez wpisu w
  `XwaPilotDb`/`XwaUpgradeDb` modu i bez odpowiednika w YASB (ten sam klucz albo cel aliasu z próbnego złożenia pełnej
  paczki; przy `--no-yasb` ten warunek odpada). Karta bez punktów w AMG (tylko xwing-data2, koszt `?`) zostaje;
- statek: ma piloty usuwane i żadnego pozostającego.
Bez `--amg` znika też `data\points\AMG.json`, zestaw `AMG` z `rulesets.json` i wpis `AMG` z `rulesets` pozostałych kart.
Raport ma sekcję "AMG" z liczbami i listami. Grafiki w `media\` zostają.

## Karty Epic i spoza XWA (archiwum od 2026-11-29)

Decyzja użytkownika ("tak samo jak z legacy do archiwum"): paczka wystawia tylko karty XWA. Bez `--epic` poza paczką
są karty formatu Epic, bez `--non-xwa` karty spoza XWA (kod zostaje, flagi je przywracają). Klasyfikacja
(`crates\icewing-pack\src\scope.rs`) idzie na próbnym złożeniu danych efektywnych (baza + YASB):
- Epic, pilot i ulepszenie: `legal` z punktów XWA (xwing-points) tylko `epic`; bez `legal` `formats` xwing-data2 tylko
  `epic`; bez obu: klucz z segmentem `epicsl`, pilot na statku huge, ulepszenie ograniczone do statków huge, nazwa
  YASB z dopiskiem "(Epic)" albo karta wyposażenia standardowego YASB używana tylko przez pilotów Epic;
- spoza XWA: brak wpisu w punktach XWA danych efektywnych i karta nieznana YASB. Zostają karty, które YASB zna bez
  kosztu (w YASB 2026-11-29 każde ulepszenie bez `points` ma `standard: true`, czyli jest kartą wyposażenia
  standardowego), i ulepszenia `standard_loadout_only`. Darmowe karty XWA mają w punktach koszt `0`. Raport podaje
  przy każdej karcie karty o tej samej nazwie z punktami XWA (inne wersje tej samej postaci);
- statek: ma pilotów i wszyscy są wyłączani (statek Epic, gdy wszyscy są kartami Epic).
Wyłączone karty bazy znikają z `data\`, a ich klucze YASB (klucz rekordu i aliasy, o ile są w migawce) trafiają do
`yasb_aliases.json` `excluded`; `overlay::apply` (także w aplikacji) usuwa je z kart YASB przed scaleniem, a
`build-data` przed wyliczeniem aliasów. Po usunięciu kart aliasy liczą się od nowa, więc krok jest powtarzany, aż
nic nowego nie wypadnie. Raport: sekcje "Epic", "Spoza XWA" (listy z powodem), karty bez punktów, które zostają,
i klucze YASB z `excluded`. Ostatnia paczka z tymi kartami: `scratch\archive\pack-data-2026-11-29-nonxwa\`.
Stan 2026-11-29: Epic 27 pilotów, 118 ulepszeń, 7 statków (wszystkie huge); spoza XWA 2 piloci (Dash Rendar i
"Leebo" w wersji Scum bez SL: obraz to karta rebeliancka, XWA i YASB mają tylko wersję Scum SL) i 8 ulepszeń
(niestandardowe karty Command modu, "The YASB epic pack Upgrades" w `UpgradeDb.lua`, poza punktami XWA i YASB).

## Ręczne poprawki (`crates\icewing-pack\overrides\overrides.json`)

Plik w repo, wkompilowany w `icewing-pack` (`overrides.rs`); każdy wpis ma uzasadnienie (`source`/`why`), raport je
wypisuje. `texts`: `{pilots|upgrades: {xws: {ability?, text?, source}}}`, tekst odczytany z obrazu karty, wpisany do
warstwy bazowej (rekord dostaje źródło `overrides`; tekst YASB, jeśli jest, i tak wygrywa w nakładce). `mod_keys`:
`{pilots|upgrades: {klucz modu: {to, why}}}`, rekord modu przenoszony pod inny klucz (wszystkie przeniesienia naraz).
`yasb_aliases`: `{pilots|upgrades: {klucz YASB: {to, why}}}`, alias dopisany do `yasb_aliases.json`, gdy reguły
dopasowania pary nie znajdują (wpis niemożliwy do zastosowania trafia do "dopasowania niejednoznaczne").

## Zdolności klikalne i manewry zamienne (`data\abilities.json`, krok 10c.4)

Źródło: `crates\icewing-pack\overrides\abilities.json` (pisany ręcznie, wkompilowany w `icewing-pack`,
`src\abilities.rs`); `build-data` kopiuje do `data\abilities.json` wpisy kart obecnych w warstwie bazowej i zapisuje
plik zawsze (także pusty), więc wchodzi do `data_hash`. Pola źródła poza formatem: `about` (opis) i `not_ported`
(`{klucz: powód}`: karty z `docs\abilities-mod.md` bez tabeli; tylko do raportu).

```json
{ "pilots":   { "<xws>": { "abilities": [ { "label": "Charge: gain evade",
                                            "ops": [ {"card_charge": -1}, {"token": "Evade", "delta": 1} ],
                                            "when": "AttackEnd", "source": "flycasual:<plik>", "note": "..." } ],
                           "maneuver_options": { "bs2": ["bs2", "wk2"] } } },
  "upgrades": { "<xws>" | "<xws>-sideb": { ... } } }
```

- `ops` 1:1 z `AbilityOp` rdzenia, każda pozycja ma dokładnie jeden rodzaj: `card_charge`, `force`, `shields`
  (delta `i8`, nie 0), `token` + `delta` (nazwa z białej listy `icewing_data::abilities::TOKENS`, bez namierzenia),
  `flip: true` (tylko ulepszenie). Najwyżej 8 pozycji; `label` 1-40 znaków.
- `when`: moment z `docs\flycasual-port.md` (sekcja 8, `abilities::MOMENTS`), tylko tekst po najechaniu. `source`:
  `flycasual:<ścieżka względem SecondEdition\>` albo `card-text`. `note`: uwaga dla gracza (warunek, różnica
  FlyCasual i tekstu karty).
- `maneuver_options`: klucz i wartości to kody modu z kolorem (`b`/`w`/`r`/`p` + kod ruchu jak w
  `geometry::parse_code`: `bl2`, `tl3t`, `bl3s`, `bl1z`, `k4`, `s0`, `tl0`). Klucz dopasowuje się do manewru
  odsłoniętego bez koloru; kolor wartości to kolor wykonania (`ExecuteManeuverAs`).
- `options_note` (pole karty, opcjonalne): uwaga do manewrów zamiennych (ograniczenie, warunek), w podpowiedzi
  przycisku i w raporcie (`Zdolności: ograniczenia manewrów zamiennych`).
- `red_while_stressed` (pole karty, opcjonalne, domyślnie `false`; krok 12b.5): manewry zamienne tej karty
  wykonuje się czerwone także przy stresie ("You can execute red maneuvers even while stressed"); interfejs
  wysyła je z `ExecuteManeuverAs::keep_red`. Ustawione tylko dla `sicko` (Sickening Maneuver).
- Wpis karty z błędem (zły kod, nieznany żeton albo moment, nieznane pole, karta spoza paczki, `-sideb` karty
  jednostronnej) jest odrzucany w całości z wpisem w raporcie (`Zdolności: odrzucone wpisy`); reszta pliku zostaje.
  Aplikacja czyta wpisy kart pojedynczo (`abilities::parse_bytes`): zły wpis, zły typ, liczba poza zakresem, nieznane
  pole w `ops`, a nawet plik, który nie jest JSON-em, dają ostrzeżenie (`PackData::ability_warnings`), nie błąd
  wczytania paczki. `PackData::abilities` trzyma bajty pliku, więc `to_files` zwraca je bez zmian.
- Szukanie: `PackData::pilot_abilities(xws)` i `upgrade_abilities(xws, side_b)` (klucze YASB przez aliasy).

## Programy kart (`data\ability_specs.json`, krok P.13.7)

Źródło: pliki RON `crates\icewing-pack\overrides\abilities\*.ron` (opis: `docs\ability-authoring.md`, wkompilowane w
`icewing-pack`, `src\ability_src.rs`). `build-data` zapisuje **wszystkie** wpisy (`Specs::to_file`, wspólny pisarz) bez
filtrowania po kartach: warstwa bazowa nie zna kart dodanych przez YASB, więc zgodność kluczy z kartami sprawdza
`check-abilities` na danych efektywnych. Plik zmienia `data_hash` (jak `abilities.json`) i jest sprawdzany bajt w bajt
przez `check-pack` (przez `to_files`).

- Sekcje i klucze: `pilots` (`xws` pilota), `upgrades` (`xws`, strona B `<xws>-sideb`), `conditions` (stany z
  `conditions.json`), `devices` (urządzenia i zdalne z `conditions.json`, rozpoznane po linii `Types:` w tekście:
  `icewing_data::abilities::condition_kind`), `ship_abilities` (zdolność statku pilota, klucz z
  `icewing_data::abilities::ship_ability_groups`: nazwa zapisana `a-z0-9`; gdy ta sama nazwa ma kilka różnych tekstów,
  grupa z największą liczbą pilotów bierze samą nazwę, pozostałe `<nazwa>-<statek pierwszego pilota>`).
- Wpis: `{"Program": {...}}`, `{"Same": "<klucz>"}` (jednokrokowo, ta sama sekcja) albo `{"None": "powód"}`.
- Wczytanie (`PackData::reindex`): wpis po wpisie; zły program (`CardProgram::check`), błąd typu albo `Same` bez celu
  odpada z ostrzeżeniem (`PackData::ability_spec_warnings`), reszta działa. `Same` jest rozwiązywane do kopii programu.
  Dostęp: `pilot_program`, `ship_program(nazwa, tekst)`, `upgrade_program(xws, strona_b)`, `extra_program(xws)`.
- Import eskadry (`icewing_data::squad::import`): `ShipCard::program`/`ship_program`, `UpgradeCard::program`/`program_b`;
  `Squad.extras` zawiera stany i urządzenia, do których odwołują się kroki `Step::Condition`, `Step::Drop` i
  `Step::Launch`, również pośrednio przez inne programy. Nazwę pobiera się z danych, program z sekcji
  `conditions` lub `devices`. Nieznany klucz lub przekroczenie `MAX_EXTRAS` powoduje uwagę w `Resolved::warnings`.
  Przy detonacji silnik używa programu urządzenia z eskadry właściciela, również po utracie statku.
  [Obrysy i pomiary](device-geometry.md) należą do rdzenia, więc odtwarzanie zapisu działa bez paczki.
- `icewing-pack check-abilities [pack] [--list]`: raport pokrycia (karty z tekstem zdolności po sekcjach: zautomatyzowane =
  program albo `Same` z przypadkiem w `cases\`, program bez przypadku, `None`, `manual` = bez wpisu, `manual XWA`,
  programy z `Special`), wpisy bez karty w danych, przypadki bez wpisu i nazwy z programów, których nie ma w danych
  (`CardName`, `ShipType`, `HasShipAbility`, `HasCondition`, `HasUpgrade`, `Step::Condition`).
  Raport uwzględnia wyposażenie stałe pilotów XWA, również bez ceny własnej i bez wpisu w `rulesets`.
  Najpierw sprawdza listę pilota, potem listę w punktach. Rozpoznaje aliasy tak jak import XWS.
  Kontrola zwraca kod 1, gdy programu XWA brakuje, nie ma próby programu, brakuje wbudowanego
  ulepszenia, nazwa jest nieznana albo `ability_specs.json` w paczce jest nieobecny lub różny od
  źródeł. Aktualne wpisy trzeba włączyć do paczki przez `build-data` przed kontrolą.

## Broń specjalna i wieżyczka z tekstu kart (krok 12b.4)

Paczka tych pól nie zapisuje (nie wchodzą do `data_hash`): liczy je import eskadry
(`icewing_data::squad`) z tekstu kart danych w użyciu i kładzie w `ShipCard`/`CardAttack` rdzenia
(`#[serde(default)]`, więc ręcznie pisane eskadry w skryptach RON mogą je pominąć).

- `attack_terms(ability)` na tekście strony A ulepszenia z `attack`: nagłówek `Attack ([A], [B], or [C]):`
  w dowolnym miejscu tekstu (też `Attack:` i samo `Attack`) -> `requires` (`[Lock]`, `[Focus]`, `[Calculate]`;
  wystarczy jeden, namierzenie na obrońcę); `Spend N [Charge]` zaraz po dwukropku nagłówka -> `charge_cost`
  (najwyżej 9); `inflict ion|tractor|jam tokens instead of damage` -> `on_hit` `Ion`/`Tractor`/`Jam`;
  `Then cancel all [Hit]/[Critical Hit] results` (`magpulsewarheads`) i `Then cancel all dice results`
  (`xx23sthreadtracers`) -> `NoDamage` (wynik ataku 0/0, skutek karty gracz robi sam; krok 12b.5)
  (domyślnie `Damage`).
- `turret_terms(text)` na `ship_ability.text` pilota i pierwszej strony ulepszeń: "rotate your [Single Turret Arc]
  indicator only to your [Front Arc] or [Rear Arc]" -> `ShipCard::turret_front_rear`; "treat the [Front Arc]
  requirement of your equipped [Missile]/[Cannon] upgrades as [Single Turret Arc]" -> `ShipCard::turret_slots`
  (nazwy slotów jak `UpgradeCard::slot`).
- Tekst, który nie pasuje do wzorca (brak nagłówka, nieznany symbol w nawiasie, nieznany żeton "instead of damage",
  inna forma "cancel all" niż dwie wyżej), daje wartości domyślne (bez wymagań, bez kosztu, zwykłe
  obrażenia; koszt i skutek ręcznie) i trafia do raportu `build-data` (`attack terms: N cards, M unmatched`
  i lista "Broń specjalna: tekst niedopasowany..."). `overrides.json` tego nie poprawia (pola nie są w paczce);
  poprawka to zmiana wzorca albo nowy wariant `OnHit` w kodzie.

## Warstwa YASB: migawka, aliasy, dane efektywne

```
pack\yasb\<sha40>\cards-common.coffee   kopie bajt w bajt plików YASB spod commitu <sha40>
pack\yasb\<sha40>\cards-en.coffee
pack\yasb\<sha40>\LICENSE               nota MIT YASB (wymagana przy plikach)
```

Tylko jeden commit (ten z `manifest.yasb.sha`); `build-data` kasuje `pack\yasb\` przed zapisem, a `--no-yasb` go usuwa.
Migawka nie wchodzi do `data_hash`. Aplikacja bez sieci liczy z niej dane efektywne (wersja `bundled`).

`data\yasb_aliases.json` liczy `build-data` przed skrótem bazy (plik leży w `data\`), tylko dla kart niedopasowanych po
`xws` po obu stronach, i tylko z par jednoznacznych z obu stron. Reguły `icewing_data::yasb::matching::derive_aliases`
(sufiksy modu, nazwa + frakcja + statek/slot z inicjatywą, statki po nazwie albo po pilotach, stany po nazwie), potem
dwie reguły tylko w `icewing-pack` (`yasbsrc.rs`) dla ulepszeń:
1. wydanie: nazwa YASB `"R2-A3 (BoY)"` -> klucz bazowy `r2a3-battleofyavin`; tabelę znacznik -> sufiks (`BoY` ->
   `battleofyavin`, `BoE` -> `battleoverendor`, ...) wyznaczają już przyjęte aliasy; slot może się różnić (raport go podaje);
2. nazwa kanoniczna przed nawiasem + slot, bez frakcji, gdy po obu stronach jest dokładnie jedna karta.
Klucz powtórzony w samym YASB nie dostaje wspólnego aliasu. Nakładka rozdziela `chewbacca-crew` według wydania
Scum, BoY i AaD, żeby zachować właściwe wyposażenie standardowe Hana Solo. Pozostałe nierozstrzygnięte kolizje
trafiają do raportu odrzuconych rekordów.

Dane efektywne = `overlay::apply(PackData::load(pack), parse(yasb\<sha>\))`: pełny zestaw plików w formacie `data\`
(ten sam pisarz `PackData::to_files`). Pierwszeństwo (PLAN.md "Pierwszeństwo pól w nakładce"): z YASB nazwa, podpis,
inicjatywa, limit, sloty, ładunki, Moc, słowa kluczowe, teksty, akcje, statystyki i tarcze statków, stany, punkty XWA;
z bazy `model`, `arcs`, `mod`, `mod_move_set`, `mod_xws`, `rulesets`, standardowe wyposażenie, talia uszkodzeń, frakcje,
`rulesets.json`, punkty AMG (i X2PO). Nakładka niczego nie usuwa (pomija tylko klucze YASB z `yasb_aliases.json`
`excluded`); karta tylko w YASB staje się nowym rekordem pod
kluczem YASB (bez modelu i obrazu). Tarcza YASB z nieznaną kolumną lub wartością (2026-11-29: statki huge, manewr
prędkości 0) zostaje bazowa z ostrzeżeniem.

Od wersji XWA 50P22 nakładka obsługuje także krótki zapis rewizji `50P-2.2`. Uzupełnia brakujące
`standard_loadout` według nazw i wydań kart w YASB. Przy aktualizacji limitów `restricted` zachowuje wartości
bazowe, gdy starsza migawka nie zawiera odpowiedniej tabeli. Dane o zakazach i ograniczeniach kart należą
do `restrictions`. Pole `pilot_names` wskazuje pilota wyposażanego statku, `names` wymaga nazwy w eskadrze,
a `squad_keywords` wymaga słowa kluczowego w eskadrze. `factions` i `squad_keywords` w tym samym rekordzie
to alternatywa z `FactionOrKeyword`. Osobne rekordy muszą być spełnione łącznie.

Magazyn gracza zapisuje `overlay_revision` w metadanych wersji. Po zmianie interpretacji migawki automatyczny
wybór wersji przelicza ją również offline z lokalnej kopii źródeł. Przypięte wersje i zapisy gry korzystają
z zachowanych danych i dotychczasowych skrótów.

## `manifest.json` i `data_hash`

`{format: 1, built, data_hash, base_hash?, yasb?: {sha, content_hash, xwa_version?, effective_hash?},
sources: [{id, url, revision?, version?, license?}], media_origins: {...}, media?: {built, model_scale, ship_height_mm, index}}`.

- `data_hash`: skrót plików `data\` paczki, czyli warstwy bazowej; `base_hash` ma tę samą wartość (w danych
  efektywnych z magazynu aplikacji `data_hash` to skrót wyniku nakładki, a `base_hash` wskazuje bazę).
- `yasb.sha`: commit migawki; `yasb.content_hash`: `overlay::yasb_content_hash` (blake3: długość u64 LE i treść
  `cards-common.coffee`, potem `cards-en.coffee`); `yasb.xwa_version`: wersja punktów z `cards-en.coffee`;
  `yasb.effective_hash`: `data_hash` danych efektywnych `overlay(baza, migawka)`. Ten skrót peery porównują w `Hello`.
- Paczka `--no-yasb`: bez `yasb` i bez `yasb_aliases.json`; dane efektywne to baza bajt w bajt.

`data_hash` = blake3 z ciągu bajtów: dla każdego pliku `data\` w kolejności posortowanych ścieżek względnych (separator `/`):
ścieżka UTF-8, bajt `0`, długość pliku jako `u64` little-endian, treść pliku. Zapis 64 znaki hex. `built` i `media\`
nie wchodzą do hasha. Dwa buildy z tych samych źródeł dają ten sam `data_hash` (sprawdzone).

## Scalanie i pierwszeństwo (warstwa bazowa)

1. xwing-data2 dla wszystkiego, co ma. 2. Mod dla modeli, łuków, menu akcji, zachowań i kart, których xwing-data2 nie ma
(rekord z bazy XWA/Legacy, gdy brak go w bazie AMG). 3. xwing-points dla punktów i jako zapas `slots`, `keywords`, `caption`
pilotów spoza xwing-data2 (kolejność XWA, X2PO, AMG; zestaw X2PO jest wczytywany zawsze jako zapas opisu, ale do paczki
trafia tylko z `--legacy`). YASB nie wchodzi do warstwy bazowej (od kroku 8b.2); stoi nad nią jako nakładka (wyżej).

YASB: parser CoffeeScript i dopasowanie kluczy są w `icewing_data::yasb` (bez IO, nic nie jest wykonywane; funkcje
`modifier_func` są pomijane, a `'…'.canonicalize()` liczone tą samą regułą). Klucz YASB jak w `setupCommonCardData`: jawne
`xws`, `canonical-xwsaddon`, albo `canonical(-statek|-slot)` przy nawiasie w nazwie. Dopasowanie: ten sam `xws` (pilot: ta sama
frakcja), potem sufiksy modu (`-lsl` -> `-sl` lub bez sufiksu, `-rsl` -> `-sl`, `-wat1` -> `-wartime`), potem nazwa + frakcja +
statek (pilot, z inicjatywą) albo slot (ulepszenie), z pominięciem kart YASB, których klucz należy do innej karty paczki.
Statek YASB dla statku paczki wynika z dopasowanych pilotów (np. "BTA-NR2-W Y-wing" -> `btanr2ywing-wartime`).

Klucze statków: mod ma kilka innych niż xwing-data2 (np. `tiededefender` i `tieddefender`). Para jest ustalana z danych:
wszyscy wspólni piloci statku modu leżą na jednym statku xwing-data2 bez rekordu w modzie. Klucz modu zostaje w `mod_xws`.
`LegacyShipDb.ttslua` dokłada statki, których `ShipDb.lua` nie ma (mod jej nie ładuje, a piloci Legacy z niej korzystają).
`ModelDB.lua` nie jest czytany: zawiera tylko rozpoznawanie starych modeli TTS po adresach steamusercontent.

Tarcza: obowiązuje xwing-data2; `move_set` modu jest zachowany w `mod_move_set`, a różnice trafiają do raportu.
Statek tylko w modzie dostaje tarczę z `move_set` i statystyki z `hull/shield/agility/energy` (bez ataku i akcji).

## Piaskownica Lua (`crates\icewing-pack\src\lua.rs`)

Każdy plik bazy w osobnym stanie mlua (Lua 5.4) bez bibliotek standardowych, tylko tryb tekstowy, puste `_ENV`.
Atrapy: `vector(x, y, z)` i `cardBackDB[k]` (zwraca `"cardback:<k>"`). Każdy inny global przerywa wczytanie błędem.
Limity: 256 MB pamięci, 200 mln instrukcji. Funkcje w tabelach nie są wywoływane, zostają jako znacznik.

## Raport `build-report.txt`

Nagłówek: `data_hash` bazy, skrót danych efektywnych, stan Legacy, AMG, Epic i kart spoza XWA, liczby nadpisań, punkty zestawów (po nakładce), liczby rekordów
"baza / dane efektywne", piloci i ulepszenia bez tekstu przed nakładką i po niej (wszystkie i bez Legacy). Sekcja
"Legacy" (liczby i listy kart wyłącznie Legacy), "AMG", "Epic", "Spoza XWA", nadpisania i piloci z wyposażeniem
standardowym spoza paczki, linia `attack terms: N cards, M unmatched` (ulepszenia z atakiem w danych efektywnych
i te, których tekst nie pasuje do `squad::attack_terms`; lista z powodami w sekcji "Broń specjalna"; to samo
`build-data` wypisuje na konsoli). Potem listy luk: inne klucze statków, statki tylko w jednym źródle, bez modelu,
z modelem nieobecnym w `ref\`, różnice tarcz, piloci i ulepszenia tylko w jednym źródle, nadpisania baz XWA/Legacy,
niezgodności xwing-data2 i modu, piloci z własną tarczą, a dla każdego zestawu: karty bez punktów, punkty bez karty,
wpisy pominięte i koszty zmienne (liczone na danych efektywnych). Sekcje `YASB:` podają SHA i datę commita, liczby
z `OverlayReport` (scalone, nowe, zmienione), aliasy (z opisem reguły), niejednoznaczne dopasowania, decyzję o punktach
XWA, zgodność tarcz, wynik `overlay::sanity`, próbkę tekstów, nowe karty (ulepszenia z nazwą YASB i kartami bazy o tej
samej nazwie), klucze powtórzone w YASB, karty tylko w bazie, karty bez tekstu po nakładce, różnice tarcz i statystyk,
pola pominięte, rekordy odrzucone i ostrzeżenia nakładki. Na końcu ostrzeżenia (m.in. nieznane pola źródeł).
