# Spis `execute_options` w modzie TTS_X-Wing2.0 - krok 10c.0

Sprawdzone 2026-11-29 (tylko odczyt klonu `ref\TTS_X-Wing2.0`). Katalog bazowy: `ref\TTS_X-Wing2.0\TTS_xwing\src\Game\Component\Spawner\`. W tabelach ścieżki skrócone do nazwy pliku.

Wszystkie 31 wystąpień ciągu `execute_options` w `TTS_xwing\src` (grep: DataPad 8, PilotDb 11, UpgradeDb 10, XwaPilotDb 1, XwaUpgradeDb 1; poza tym jedno trafienie w `older_versions\TS_Save_110.json`, nie w kodzie). Podział: 23 definicje kart (12 pilotów, 11 ulepszeń) + 8 wierszy kodu w `DataPad.lua`, który je składa.

## Jak to działa

- `execute_options` to **tabela zamiany manewru**: klucz = kod manewru odsłoniętego na tarczy, wartość = lista kodów manewrów do wyboru (pierwszy jest zwykle oryginał). To nie są zdolności z kosztem; koszt (ładunek, Moc) pilnuje opis karty, nie ta tabela.
- Kod manewru: litera trudności (`r` czerwony, `w` biały, `b` niebieski, `p` fioletowy), potem rodzaj (`s` prosto, `tl`/`tr` zakręt, `bl`/`br` łuk, `k` koiogran), potem prędkość. Sufiksy (`s`, `t`, `z`) to warianty ruchu w danych modu (np. `rbl3s`, `rtl2t`, `rbl3z`); ich dokładnego sensu nie rozszyfrowano w tym kroku (potrzebne jest zajrzenie w `ShipDb.lua`/wyliczenia szablonów przy 10c.4).
- Składanie w `DataPad.lua`: tabela pilota (`Data.executeOptions`) jest kopiowana, potem dla każdego ulepszenia statku wołana jest funkcja `execute_options(idTable, pilotId)` i wynik wchodzi przez `combineExecuteOptions` (DataPad.lua:3221): dla tego samego klucza opcje są dopisywane bez duplikatów, nowe klucze dodawane.
- `squad_execute_options` (funkcja wołana z listą eskadry i pilotem, też łączona przez `combineExecuteOptions`) jest czytana w `DataPad.lua`, ale **żadna karta jej nie definiuje** w tym klonie (4 trafienia, wszystkie w `DataPad.lua`).

## A. Piloci: tabele stałe (12 pozycji)

| # | Plik:linia | Karta (xws) | Statek | Tabela zamian |
|---|---|---|---|---|
| 1 | PilotDb.lua:555 | Hera Syndulla (`herasyndulla`) | `attackshuttle` | rtl1, rtr1, rtl3, rtr3, rk4 -> każdy: rtl1 \| rtr1 \| rtl3 \| rtr3 \| rk4; bs1, bbl1, bbr1, bs2 -> każdy: bs1 \| bbl1 \| bbr1 \| bs2 |
| 2 | PilotDb.lua:994 | Hera Syndulla (`herasyndulla-vcx100lightfreighter`) | `vcx100lightfreighter` | czerwone jak w #1 (rtl1, rtr1, rtl3, rtr3, rk4 -> rtl1 \| rtr1 \| rtl3 \| rtr3 \| rk4); bs1, bbl2, bbr2, bs2 -> każdy: bs1 \| bbl2 \| bbr2 \| bs2 |
| 3 | PilotDb.lua:1242 | Ved Foslo (`vedfoslo`) | `tieadvancedx1` | ws1 -> ws1 \| ws2; bs2 -> bs1 \| bs2 \| bs3; bs3 -> bs2 \| bs3 \| bs4; ws4 -> ws3 \| ws4 \| ws5; ws5 -> ws4 \| ws5; bbl1 -> bbl1 \| bbl2; bbr1 -> bbr1 \| bbr2; bbl2 -> bbl1 \| bbl2 \| bbl3; bbr2 -> bbr1 \| bbr2 \| bbr3; wbl3 -> wbl2 \| wbl3; wbr3 -> wbr2 \| wbr3; wtl2 -> wtl1 \| wtl2 \| wtl3; wtr2 -> wtr1 \| wtr2 \| wtr3; wtl3 -> wtl2 \| wtl3; wtr3 -> wtr2 \| wtr3; rtl3t -> rtl2t \| rtl3t; rtr3t -> rtr2t \| rtr3t; rk4 -> rk3 \| rk4 \| rk5 (czyli +-1 prędkości w obrębie tego samego kształtu) |
| 4 | PilotDb.lua:1630 | Countess Ryad (`countessryad`) | `tiededefender` | bs2 -> bs2 \| wk2; bs3 -> bs3 \| wk3; bs4 -> bs4 \| wk4; bs5 -> bs5 \| wk5 |
| 5 | PilotDb.lua:2550 | IG-88D (`ig88d`) | `aggressorassaultfighter` | rbl3s -> rtl3s \| rbl3s \| rk3; rbr3s -> rk3 \| rbr3s \| rtr3s |
| 6 | PilotDb.lua:5363 | Captain Hark (`captainhark`) | `gauntletfighter` | rs0 -> rbl1z \| rs0 \| rbr1z |
| 7 | PilotDb.lua:5648 | "Slider" (`slider`) | `clonez95headhunter` | bbl2 -> bbl2 \| bbl2z; bbr2 -> bbr2 \| bbr2z |
| 8 | PilotDb.lua:5983 | "Dark Curse" (`darkcurse-battleofyavin`) | `tielnfighter` | rk3 -> rk3 \| rbl3s \| rbr3s |
| 9 | PilotDb.lua:6465 | Keo Venzee (`keovenzee`) | `rz1awing` | wtl1 -> wtl1 \| rtl1z; wtr1 -> wtr1 \| rtr1z; btl2 -> btl2 \| wtl2z; bbl2 -> bbl2 \| wbl2z; bbr2 -> bbr2 \| wbr2z; btr2 -> btr2 \| wtr2z; wtl3 -> wtl3 \| rtl3z; wbl3 -> wbl3 \| rbl3z; wbr3 -> wbr3 \| rbr3z; wtr3 -> wtr3 \| rtr3z |
| 10 | PilotDb.lua:6542 | "Sicko" (`sicko`) | `laatigunship` | wbl1 -> wbl1 \| wbl1z; wbr1 -> wbr1 \| wbr1z; wtl2 -> wtl2 \| wtl2z; wbl2 -> wbl2 \| wbl2z; wbr2 -> wbr2 \| wbr2z; wtr2 -> wtr2 \| wtr2z; rtl3 -> rtl3 \| rtl3z; wbl3 -> wbl3 \| wbl3z; wbr3 -> wbr3 \| wbr3z; rtr3 -> rtr3 \| rtr3z; bs1 -> bs1 \| rk1; bs2 -> bs2 \| rk2; ws3 -> ws3 \| rk3; rs4 -> rs4 \| rk4 |
| 11 | PilotDb.lua:6880 | "Klick" (`klick-siegeofcoruscant`) | `nimbusclassvwing` | rk2 -> rk2 \| rbl2s \| rbr2s |
| 12 | XwaPilotDb.lua:288 | Bo-Katan Kryze (`bokatankryze-armedanddangerous`) | `gauntletfighter` | wtl2 -> wtl2 \| rtl2t; wtr2 -> wtr2 \| rtr2t; rtl3 -> rtl3 \| rtl3t; rtr3 -> rtr3 \| rtr3t |

Uwagi: dla Hery (#1, #2) każdy z wymienionych kluczy daje całą grupę (pięć lub cztery manewry do wyboru, w tym ten odsłonięty). Wszystkie 12 to stałe tabele Lua (zmienne tylko po stronie `combineExecuteOptions`, gdy ulepszenie dodaje tę samą pozycję).

## B. Ulepszenia (11 pozycji): wszystkie to funkcje Lua

Wszystkie ulepszenia mają `execute_options` jako **funkcję** (`function(list, pilotid)`, `function(moves)` albo `function()`). Siedem z nich zwraca stałą tabelę niezależną od statku (funkcja jest tylko opakowaniem); cztery (#13, #14, #17, #18) liczą tabelę z danych statku lub eskadry.

| # | Plik:linia | Karta (xws) | Slot / ograniczenie | Postać | Treść |
|---|---|---|---|---|---|
| 13 | UpgradeDb.lua:301 | Seasoned Navigator (`seasonednavigator`) | Crew | **funkcja liczona z `move_set` statku** (arg: id pilota; bez pilota zwraca `{}`) | Dla każdego manewru `m` ze zbioru manewrów statku o prędkości `v`: opcje to `m` oraz każdy inny manewr statku o tej samej prędkości i o jeden stopień trudniejszej barwie (niebieski -> biały, biały -> czerwony; czerwony i fioletowy pomijane), podany jako ta barwa + reszta kodu. Wpis tylko jeśli jest co wybierać. |
| 14 | UpgradeDb.lua:969 | IG-2000 (`ig2000`) | Title, scum, `aggressorassaultfighter` | **funkcja warunkowa na liście eskadry** (arg: lista, id własne) | Jeśli w eskadrze jest inny pilot IG-88D z ulepszeniem IG-2000, zwraca tabelę z #5: rbl3s -> rtl3s \| rbl3s \| rk3, rbr3s -> rk3 \| rbr3s \| rtr3s; w przeciwnym razie `{}`. |
| 15 | UpgradeDb.lua:1022 | Slave I (`slavei`) | Title, scum, `firesprayclasspatrolcraft` | funkcja, stała tabela | bbl1 -> bbl1 \| bbr1; bbr1 -> bbr1 \| bbl1; wbl2 -> wbl2 \| wbr2; wbr2 -> wbr2 \| wbl2; wbl3 -> wbl3 \| wbr3; wbr3 -> wbr3 \| wbl3; wtl1 -> wtl1 \| wtr1; wtr1 -> wtr1 \| wtl1; wtl2 -> wtl2 \| wtr2; wtr2 -> wtr2 \| wtl2 (lustrzane odbicie w poziomie). |
| 16 | UpgradeDb.lua:1529 | Grappling Struts (`grapplingstruts`) | Configuration, `vultureclassdroidfighter` | funkcja, stała tabela | rk1 -> rk1 \| bs0; wtl1 -> wtl1 \| btl0; wtr1 -> wtr1 \| btr0; wbl2 -> wbl2 \| btl0; wbr2 -> wbr2 \| btr0; btl2 -> btl2 \| btl0; btr2 -> btr2 \| btr0; rtl2t -> rtl2t \| btl0; rtr2t -> rtr2t \| btr0; rbl3 -> rbl3 \| btl0; rbr3 -> rbr3 \| btr0; wtl3 -> wtl3 \| btl0; wtr3 -> wtr3 \| btr0; bs3 -> bs3 \| bs0; bs4 -> bs4 \| bs0; ws5 -> ws5 \| bs0 (manewr zamieniany na zwrot/stop o prędkości 0). |
| 17 | UpgradeDb.lua:1616 | Kaydel Connix (`kaydelconnix`) | Crew, resistance | **funkcja liczona z `move_set` statku** (arg: id pilota) | Dla każdego manewru `m` o prędkości `v`: opcje to `m` oraz manewry statku o rodzaju z listy "prędkość v+1" (tabela `basicman`: indeks 0 -> prędkość 1, 1 -> 2, 2 -> 3, 3 -> 4, 4 -> 5), z barwą o stopień trudniejszą (b -> w, w -> r, r -> r, p -> p). Czyli "o 1 szybciej za cenę trudności". |
| 18 | UpgradeDb.lua:1686 | R2-A6 (`r2a6`) | Astromech, republic | **funkcja liczona z `move_set` statku** (arg: id pilota) | Dla każdego manewru `m`: opcje to `m` oraz każdy manewr tego samego rodzaju o prędkości o 1 mniejszej lub o 1 większej (barwa jak na kodzie manewru statku). |
| 19 | UpgradeDb.lua:1752 | Landing Struts (`landingstruts`) | Configuration, separatist, `hyenaclassdroidbomber` | funkcja, stała tabela | ws1 -> ws1 \| bs0; rbl1 -> rbl1 \| btl0; rbr1 -> rbr1 \| btr0; wtl1 -> wtl1 \| btl0; wtr1 -> wtr1 \| btr0; wbl2 -> wbl2 \| btl0; wbr2 -> wbr2 \| btr0; btl2 -> btl2 \| btl0; btr2 -> btr2 \| btr0; rk2 -> rk2 \| bs0; rtl2t -> rtl2t \| btl0; rtr2t -> rtr2t \| btr0; wtl3 -> wtl3 \| btl0; wtr3 -> wtr3 \| btr0; bs3 -> bs3 \| bs0; ws4 -> ws4 \| bs0; rs5 -> rs5 \| bs0. |
| 20 | UpgradeDb.lua:2103 | Repulsorlift Stabilizers (`repulsorliftstabilizers`) | Configuration, `hmpdroidgunship` | funkcja, stała tabela | rbl1 -> rbl1 \| rbl1z; rbr1 -> rbr1 \| rbr1z; btl2 -> btl2 \| btl2z; wbl2 -> wbl2 \| wbl2z; wbr2 -> wbr2 \| wbr2z; btr2 -> btr2 \| btr2z; wtl3 -> wtl3 \| wtl3z; rbl3 -> rbl3 \| rbl3z; rbr3 -> rbr3 \| rbr3z; wtr3 -> wtr3 \| wtr3z. |
| 21 | UpgradeDb.lua:2280 | Precision Ion Engines (`precisionionengines`) | Modification, ładunki 2, TIE | funkcja, stała tabela | rk1 -> rk1 \| rbl1s \| rbr1s; rk2 -> rk2 \| rbl2s \| rbr2s; rk3 -> rk3 \| rbl3s \| rbr3s; wk1 -> wk1 \| wbl1s \| wbr1s; wk2 -> wk2 \| wbl2s \| wbr2s; wk3 -> wk3 \| wbl3s \| wbr3s. |
| 22 | UpgradeDb.lua:4010 | Force Adept Pilot (`forceadeptpilot`) | Command, `has_force` | funkcja, stała tabela | Zakręty i łuki o prędkości 1-3 w dowolnym kierunku: czerwone r(tl\|tr\|bl\|br)(1-3) -> to samo \| `...z`; białe w(...) i niebieskie b(...) -> to samo \| czerwony wariant `r...z` (np. wtl1 -> wtl1 \| rtl1z, btl2 -> btl2 \| rtl2z, bbr3 -> bbr3 \| rbr3z). 36 kluczy. |
| 23 | XwaUpgradeDb.lua:58 | Winged Reversal (`wingedreversal-legendsandrelics`) | Configuration, ładunki 2, `gauntletfighter` lub `ut60duwing` | funkcja, stała tabela | btl1/2/3, btr1/2/3 -> to samo \| `wtl?t`/`wtr?t` (niebieski -> biały wariant t); wtl1/2/3, wtr1/2/3 -> to samo \| `rtl?t`/`rtr?t`; rtl1/2/3, rtr1/2/3 -> to samo \| `rtl?t`/`rtr?t` (18 kluczy). |

## C. Kod składający i czytający (DataPad.lua, 8 wystąpień)

To nie są karty, tylko miejsca w kodzie spawnera.

| # | Plik:linia | Co robi |
|---|---|---|
| 24 | DataPad.lua:1152 | `fList.Pilots[k].Data.executeOptions = masterPilotDB[pilot].execute_options or {}`: kopiuje tabelę pilota (karty #1-#12) do danych statku. |
| 25 | DataPad.lua:1156 | Sprawdza `squad_execute_options` pilota (`~= nil`). |
| 26 | DataPad.lua:1157 | Dopisuje je do `fList.SqdExecOptions`. Żaden pilot w klonie tego nie definiuje. |
| 27 | DataPad.lua:1325 | Komentarz diagnostyczny (`print`) o `execute_options` ulepszenia. |
| 28 | DataPad.lua:1326 | Sprawdza, czy ulepszenie ma `execute_options`. |
| 29 | DataPad.lua:1328 | Woła `execute_options(idTable, idTable.Pilots[k])` (id całej listy i id pilota). Wynik wchodzi przez `combineExecuteOptions` (DataPad.lua:3221, scala bez duplikatów). |
| 30 | DataPad.lua:1333 | Sprawdza `squad_execute_options` ulepszenia. |
| 31 | DataPad.lua:1334 | Dopisuje je do `fList.SqdExecOptions` (przy końcu: pętla od linii 1391 wywołuje je dla każdego pilota listy i łączy z `executeOptions`). Żadne ulepszenie w klonie tego nie definiuje. |

Uwaga do numeracji: pozycje 1-12 to piloci (#12 = Bo-Katan z XwaPilotDb), 13-23 ulepszenia, 24-31 kod. W akapicie planu "12 pilotów, 11 ulepszeń" zgadza się; "31" obejmuje 8 miejsc w kodzie.

## Podsumowanie

- Karty: 23 (12 pilotów, 11 ulepszeń). Piloci: 12 stałych tabel. Ulepszenia: 11 funkcji Lua.
- Funkcje Lua liczące tabelę z danych: 4 (Seasoned Navigator #13, Kaydel Connix #17, R2-A6 #18 z `move_set` statku; IG-2000 #14 z listy eskadry). Pozostałych 7 ulepszeń to funkcje zwracające stałą tabelę (Slave I, Grappling Struts, Landing Struts, Repulsorlift Stabilizers, Precision Ion Engines, Force Adept Pilot, Winged Reversal).
- Razem 31 wystąpień: 12 stałych tabel pilotów + 11 funkcji ulepszeń (w tym 4 liczące) + 8 wierszy kodu składającego.
- Konsekwencja dla 10c.4: tabele stałe da się przenieść do `abilities.json` wprost; trzy funkcje liczone z `move_set` (#13, #17, #18) trzeba przeliczyć raz na statek z danych (zbiór manewrów) i zapisać jako tabelę; #14 to warunek na liście eskadry (dwa IG-88D z IG-2000). Sufiksy `s`, `t`, `z` w kodach manewrów wymagają mapowania na szablony w naszych danych.
