# Tabela automatyzacji kart (PLAN.md, etap UI-P, krok P.11)

Test szkicu "silnika zdolności v2" (`AbilitySpec`, `TargetSpec`, `Effect`, PLAN.md P-D10) na kartach, które w FlyCasual
operują na żetonach. Dokument, bez kodu. Tabela: `docs\ability-automation.csv` (wiersz na kartę, kolumna `stan` dla P.14).

## Źródła i zakres

- Lista kart: 264 wiersze `docs\flycasual-cards.csv` (piloci i ulepszenia z niepustym `ops_token`; 143 pilotów, 121 ulepszeń),
  kolejność i numer wiersza (`fc_idx`) jak w tym filtrze.
- Teksty: dane efektywne XWA z magazynu gracza (`%APPDATA%\ICE-Wing\data\versions\2227f8dd...\data`, paczka bazowa
  `pack\data` + YASB `b2522283`). Przynależność do XWA: `rulesets` w `pack\data`. Każda karta oceniona po tekście, kolumny
  FlyCasual tylko pomocniczo.
- Poprawione klucze `xws` (spis z 10c.4a zostawił je puste albo przypisał przedruk bazie): `sharabey-rz1awing`, `066`,
  `r2a3-battleofyavin`, `roilinganger-legendsandrelics`, `garvendreis-battleofyavin`, `r2d2-battleofyavin`,
  `r2d2-republic`, `r2d2-resistance`, `c3po-republic`, `c3po-crew` (plik `C3POResistance.cs`), `chewbacca-battleofyavin`,
  `chewbacca-crew` (plik `ChewbaccaScumCrew.cs`).
- **Poza XWA (policzone osobno, bez fali): 5** - `r2a3-battleofyavin`, `r2d2-battleofyavin`, `r2f2-battleofyavin`,
  `chewbacca-battleofyavin`, `vengeful-battleofyavin`. **Kart XWA: 259.**

## Kolumny CSV

`fc_idx, xws, typ, xwa, fala, fala_bazowa, may_must, braki_twarde, braki_miekkie, elementy_v2, uwaga, zrodlo, abilities_json, tekst, stan`

- `fala_bazowa`: rodzaj karty niezależnie od braków modelu. `F1` tylko własny statek, dzisiejsze `ops` (warianty jako
  osobne zdolności, jak Derek Klivian); `F2` cel = inny statek (zasięg, łuk, strona) i ewentualnie wariant; `F3` skutek
  obowiązkowy w momencie ("gain", "must"), także z celem; `D` kości i rozstrzyganie ataku (12b, 12b.9; rzut poza atakiem
  = okno zdarzenia); `M` ruch, obrót, przeszkody, urządzenia, maskowanie (etap 14). Karta z kilkoma częściami dostaje
  falę najtrudniejszej części (kolejność F1 < F2 < F3 < D < M).
- `fala`: `X`, gdy jest choć jeden brak twardy (karty nie da się zapisać bez utraty skutku), inaczej `fala_bazowa`.
- `elementy_v2`: dla każdej zapisanej zdolności: cel (`kto`, `+ty` = cel może być sobą, zasięg, łuk), `wybór N`
  (liczba wariantów), moment, `auto` (obowiązkowe).
- `abilities_json`: proponowany wpis (niżej). Dla kart `X` pusty albo tylko część, którą da się zapisać.

## Proponowany zapis w `abilities.json` (szkic v2 + to, czego brakuje)

```json
{ "label": "Force: focus or Force", "when": "AfterManeuver",
  "cost":    [ {"force": -1} ],                                        // AbilitySpec.cost (zawsze własny statek)
  "target":  { "who": "friendly", "other": false, "range": [0, 3], "arc": "Front" },   // TargetSpec
  "effects": [ {"on": "self", "token": "Stress", "delta": -1} ],      // Effect::OnSelf / OnTarget
  "options": [ [ {"on": "target", "token": "Focus", "delta": 1} ], [ {"on": "target", "force": 1} ] ],
  "auto": true }                                                       // ROZSZERZENIE: brak w szkicu (F3)
```

Pozostałe pola jak dziś (`source`, `note`). `arc: "firing"` (dowolny łuk ataku) i `range` bez limitu (zapisane jako 0-9)
nie mają dziś odpowiednika w `ArcKind`/`(u8,u8)` - patrz braki miękkie.

## Wynik

| Fala (karty XWA) | F1 | F2 | F3 | D | M | X | razem |
|---|---|---|---|---|---|---|---|
| `fala` | 19 | 44 | 24 | 51 | 15 | 106 | 259 |
| `fala_bazowa` | 44 | 74 | 48 | 71 | 22 | - | 259 |
| w tym X | 25 | 30 | 24 | 20 | 7 | 106 | |

**Test progu: karty o bazie F1+F2 = 118, z nich X = 55, czyli 46,6% (próg 30% przekroczony).** Wszystkie karty XWA:
X = 106 z 259 (40,9%). Z 63 kart F1+F2, które się mieszczą, 49 ma brak miękki (najczęściej warunek, którego silnik nie
sprawdza, albo cel z kontekstu zdarzenia).

Szacunek planu "po F2 ok. połowa z 264" się nie potwierdza: F1+F2 w szkicu v2 to 63 karty (24%), z F3 i D (po dodaniu
pola wyzwalacza i `DiceChange`) 138 (53%).

### Braki twarde (pojęcia, których nie ma w szkicu; liczba kart XWA, w nawiasie F1+F2)

| Kod | Czego brakuje | Kart | F1+F2 |
|---|---|---|---|
| LOCK | operacja na namierzeniu: wydanie, przeniesienie, zdobycie (`AbilityOp::Token` wyklucza `Lock`) | 23 | 13 |
| ACT | wykonanie akcji albo ataku dodatkowego z karty, zmiana koloru/zakresu akcji | 21 | 16 |
| DMG | obrażenia, naprawa, odsłonięcie karty uszkodzeń | 19 | 10 |
| MULTI | wiele celów naraz ("each ship at range..."), zbiór wyznacza silnik | 13 | 3 |
| UNLESS | decyzja przeciwnika ("unless it chooses", obrońca wybiera żeton) | 12 | 4 |
| COUNT | liczba zależna od stanu ("all", "for each", "any number") | 12 | 7 |
| RULE | trwała zmiana zasady (dostępność akcji, inicjatywa, podgląd tarczy, zasięg koordynacji) | 11 | 3 |
| COND | karta stanu (condition), też tajna | 6 | 6 |
| CARDTOK | żetony leżące na karcie | 5 | 2 |
| OTHERCARD | ładunek innej karty niż ta (wybrane ulepszenie, karta statku) | 4 | 2 |
| TWOTGT | dwa różne cele w jednej zdolności | 3 | 3 |
| REPLACE | zastąpienie zdarzenia ("instead", "before you would gain") | 3 | 3 |
| RELRANGE | zasięg celu liczony od innego statku niż źródło | 2 | 0 |
| ATKFX | skutek trafienia broni spoza wzorca `inflict` z 12b | 1 | 0 |

Ile kart F1+F2 zostaje w X po dodaniu pojęć (zachłannie): ACT -> 39,0%; +LOCK -> 31,4%; +DMG -> 25,4%; +COND -> 20,3%;
+COUNT -> 16,1%; +UNLESS -> 12,7%. Dla wszystkich kart XWA po tych sześciu: 15,1%.

### Braki miękkie (karta się mieści, ale silnik sprawdza mniej, niż mówi tekst)

WAR warunek stanu (54 karty: "if you are not stressed", "if an enemy is in your bullseye"; dziś w `note`, gracz pilnuje);
CTX cel z kontekstu zdarzenia (30: atakujący, obrońca, statek który dostał żeton; gracz wskazuje, silnik sprawdza zasięg
i stronę); TRIG wyzwalacz skutku obowiązkowego (29; w szkicu nie ma pola, tu `auto`); ARCF łuk "firing arc" (5);
ARC2 dwa łuki naraz albo alternatywa (4); TGTCOST koszt płacony żetonem innego statku (4); DUR skutek do końca
rundy/fazy (3, kości); FILTER filtr celu po cechach (2: akcja na pasku, nazwa pilota); REPLACE_SOFT (1, Jyn Erso).
Przy decyzji "wydanie dopiero, gdy każda karta jest zautomatyzowana" WAR i CTX też trzeba będzie zamknąć (warunki
i kontekst ataku w stanie), więc to druga lista pojęć dla P.13, nie kosmetyka.

## Wszystkie karty X (XWA, 106), z powodem

Baza F1 (25): corranhorn (ACT RULE), vultskerris (ACT), whirlwind (COUNT), bodicavenj (ACT), sicko (COND), torphun (ACT),
quinnjast (OTHERCARD), q90 (ACT), zamwesell pilot (COND), dbs32c (ACT), countdooku (ACT), 066 (ACT), r2d2-republic (DMG),
stabilizedsfoils (LOCK ACT), bazemalbus (ACT COUNT), chewbacca-crew (DMG), fives (CARDTOK), zamwesell crew (COND),
heightenedperception (RULE), babufrik (CARDTOK REPLACE), feedbackarray (MULTI DMG), electronicbaffle (DMG),
independentcalculations (ACT), cutthroat (OTHERCARD), deuteriumpowercells (REPLACE).

Baza F2 (30): captainkagi (LOCK MULTI), asajjventress (UNLESS), zertikstrom (LOCK DMG), isbjingoist (UNLESS),
herasyndulla-asf01bwing (LOCK), herasyndulla-rz1awing (LOCK), bokatankryze (LOCK ACT), naboohandmaiden (COND),
oldteroch (COUNT), hondoohnaka pilot (ACT TWOTGT), maul pilot (ACT), manaroo (COUNT), lattsrazzi pilot (LOCK),
fearsomepredator (COND), phlacarphoccprototype (LOCK RULE), aurrasing (TWOTGT COUNT), gorgol (DMG), ig111 (DMG),
kelrodoaiholdout (LOCK COUNT), darthvader crew (UNLESS DMG), ga97 (COND), hondoohnaka crew (ACT TWOTGT), plokoon (DMG),
000 (UNLESS), sabinewren-gunner (COUNT MULTI), wolfpack (LOCK), staticdischargevanes (REPLACE DMG),
synchronizedconsole (LOCK), kalani (LOCK), biohexacryptcodes (LOCK ACT).

Baza F3 (24): toranikulda (MULTI DMG UNLESS), unkarplutt (MULTI), chopper-gauntletfighter (MULTI), chopper (MULTI),
wilsateshlo (UNLESS OTHERCARD), takajamoreesa (RELRANGE), genesisred (COUNT), dgs047 (LOCK), c110p (ACT),
targetassistmgk300 (COUNT), c3po-crew (RULE), captainphasma (MULTI), hansolo-crew (COUNT), herasyndulla crew (DMG RULE),
korrsella (COUNT), bossk (ACT), overtunedmodulators (COUNT), burnoutthrusters (RULE), ta175 (MULTI),
proudtradition (UNLESS DMG RULE), automatedtargetpriority (CARDTOK RULE), ferrospherepaint (UNLESS LOCK),
hyperspacetrackingdata (MULTI RULE), blackone (RULE).

Baza D (20): moffgideon (RELRANGE), countdown (DMG), static (LOCK), lieutenantlehuse (LOCK), sharabey (LOCK),
sharabey-rz1awing (LOCK), jekporkins (DMG), jekporkins-battleofyavin (DMG), r2ha (LOCK), alpha3bbesh (LOCK),
agentterex (CARDTOK), commandermalarus crew (DMG), freelanceslicer (LOCK), jangofett (LOCK), landocalrissian crew (UNLESS),
clonecaptainrex (MULTI ACT), hotshotgunner (UNLESS), suppressivegunner (UNLESS DMG), magpulsewarheads (ATKFX DMG),
k2b4 (UNLESS).

Baza M (7): nightfall (MULTI), padric (MULTI), sabinewren crew (CARDTOK), precognitivereflexes (ACT),
sparepartscanisters (OTHERCARD), ionlimiteroverride (ACT), sensorscramblers (RULE).

## Karty wzorcowe dla P.13

- F1: `r2astromech` (koszt ładunek + rozbrojenie, skutek tarcza +1; moment `DialRevealed`).
- F2 z celem: `garvendreis-t65xwing` (przyjazny w zasięgu 1-3 dostaje skupienie).
- F2 z wyborem: `majorvonreg` (wróg w bullseye, wariant deplete albo strain) albo `leiaorgana` (koszt Moc, cel 0-3
  łącznie z sobą, wariant skupienie albo Moc na celu).

## Ograniczenia

- Ocena ręczna, jedna osoba, bez drugiego przeglądu; granica "twardy/miękki" to decyzja tego dokumentu: brak twardy
  = silnik zastosowałby zły skutek albo żaden; miękki = skutek dobry, ale część warunków sprawdza gracz.
- Karty bez operacji na żetonach w FlyCasual (np. same kości albo ruch) nie są w tabeli; plan liczy tylko listę 264.
- Bronie z `inflict ion/jam/tractor` (5 kart) zaliczone do D jako część `CardAttack` z 12b.4, nie do v2.
- `fala_bazowa` dla kart mieszanych to najtrudniejsza część; część F1 takich kart (np. Rook Kast "gain strain") da się
  wpisać wcześniej, wpis jest w `abilities_json`.
- Odtworzenie (z korzenia repo, skrypty poza gitem): `python -I scratch\tools\ability_automation_dump.py <lista.txt>`
  (zestawia wiersze CSV FlyCasual z tekstami; ścieżka magazynu wpisana w skrypcie), potem
  `python -I scratch\tools\ability_automation_classify.py <lista.txt> docs\ability-automation.csv <podsumowanie.txt>`
  (klasyfikacja ręczna jest w tablicy `K` skryptu). Liczby w tym pliku pochodzą z wygenerowanego CSV.
