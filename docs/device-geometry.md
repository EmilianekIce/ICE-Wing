# Geometria bomb, min i przeszkód z kart

[Rdzeń](../crates/icewing-core/src/geometry/device.rs) i widok stołu korzystają ze wspólnej [tabeli wierzchołków](../crates/icewing-core/src/geometry/device_data.rs) w mikrometrach. Kształty są częścią programu. Do odtwarzania logu nie potrzeba modeli, obrazów ani paczki.

## Ustawienie

Zgodnie z [Rules Reference 1.4.6, s. 10–11, 15, 17, 25–26 i 34](https://www.xwing.life/rules/rules-reference-v1.4.6.pdf) prowadnice urządzenia są przy końcu szablonu. Należą do obrysu przy pomiarze zasięgu, nakładaniu i przelocie. Po stronie statku do zasięgu używamy płytki, do kolizji także bolców. Styk krawędzi daje odległość zero. Mina wybucha przy nałożeniu lub przelocie. Przy ruchu częściowym liczą się końcowa pozycja i wykorzystany fragment szablonu. Po utracie bezpiecznika kolejny ruch może wyzwolić minę, nawet gdy statek z niej startuje.

Kąt żetonu wyznacza kierunek od statku. Dla prostej wystrzelenie zachowuje kurs statku, zrzut obraca żeton o 180°, a boczne ustawienie szablonu zmienia kąt o ±90°. Odległość początku układu żetonu od środka statku to suma połowy boku podstawki, długości prostej (40 mm razy prędkość 1–5) i głębokości z tabeli. Dla małego statku w środku maty skierowanego ku +Y bomba po zrzucie prostą 1 ma środek w (0, −75,5) mm i kąt 180°.

Szablony łuku i skrętu korzystają z promienia i kąta tego samego szablonu manewru. Kierunek lewy i prawy liczy się od prowadnic, patrząc od statku. Głębokość żetonu dodajemy wzdłuż stycznej na końcu łuku. Dla tej samej małej podstawki i bomby po przednim łuku 1 w prawo otrzymujemy (34,392, 87,529) mm i 45°. Wynik jest zaokrąglany do mikrometrów i tysięcznych stopnia.

Wybór dozwolonego szablonu wynika z karty. Silnik sprawdza cały obrys urządzenia przy krawędzi maty. W przypadku Cluster Mines wszystkie trzy żetony muszą zmieścić się przed wystawieniem zestawu. Każdy zachowuje odrębny obrys i wybucha osobno.

| Żeton | Głębokość w mm | Szerokość × długość modelu z prowadnicami w mm | Liczba części wypukłych |
|---|---:|---:|---:|
| Bomba standardowa | 15,5 | 32,970 × 33,914 | 3 |
| Proximity Mine | 35 | 71,144 × 72,440 | 4 |
| Conner Net | 41 | 50,208 × 87,734 | 20 |
| Cluster Mine, środek | 20 | 44,033 × 45,926 | 14 |
| Cluster Mine, bok | — | 45 × 45 | 1 |

Wspólny obrys bomb obejmuje Proton Bomb, Ion Bomb, Seismic Charge, Bomblet, Thermal Detonator, Electro-Proton Bomb i Concussion Bomb. Rozmiary są wynikami obliczeń z materiałów modu. Wymiarów fizycznych żetonów nie potwierdzono.

## Źródła i odtworzenie pomiarów

Lokalna kopia TTS X-Wing 2.0 ma rewizję `8a0fccbc6a804ae700951b9fcce958cf5926e290`. Skrypty Lua służyły wyłącznie do odczytu danych. Ścieżki poniżej dotyczą tej kopii.

1. W `TTS_xwing/src/Global.lua` funkcje `BombModule.SpawnDrop` i `BombModule.OnTokenDrop` oraz tabela `BombModule.tokenOffset` podają położenie względem końcowej pozycji statku. Po uwzględnieniu poprawki dla średniej i dużej podstawki od końca szablonu zostaje 20 mm plus przesunięcie modelu. Dla bomb wynosi ono −4,5 mm, dla Proximity Mine +15 mm, dla Conner Net +21 mm, dla środka Cluster Mines 0 mm. `BombModule.ExpandCluster` podaje przesunięcia bocznych min względem centralnej o ±43,5 mm w bok i 1,5 mm w stronę statku.
2. W `older_versions/Beta.json` bomby i Proximity Mine mają skalę poziomą 0,375. Przelicznik z `TTS_xwing/src/Dim.lua` to 0,03637 jednostki stołu na mm. Funkcja `contour` z [generatora przeszkód](../crates/icewing-pack/tools/obstacles.py) dostaje skalę zaokrągloną do 10 311 µm na jednostkę modelu. Użyte kolidery to `assets/Items/arcranges/new/bomb_collider.obj` i `assets/Items/tokens/devices/proximity-col.obj`. Po obrocie obrysu o ćwierć obrotu współrzędne lokalne urządzenia to (Z, X) modelu. Prowadnice są przy −Y.
3. Dwa żetony bez modelu OBJ mają obrys odczytany z nieprzezroczystej części `assets/Items/tokens/devices/conner.png` i `assets/textures/bombs/clustermine.png`. Dla Conner Net zapis stołu wskazuje zewnętrzny plik. Przyjęto lokalną wersję o wymiarach 579 × 1011 px. Użyto największego zewnętrznego konturu przy alfie co najmniej 128 (OpenCV 5.0.0). Środkiem jest połowa sumy skrajnych indeksów w każdej osi. Na środkowej kolumnie ostatni piksel między prowadnicami ma indeks Y odpowiednio 977 i 522. Daje to skalę 41/472 oraz 20/243 mm na piksel. Przy osi Y rosnącej ku górze uproszczenie obrysu z tolerancją 0,15 mm i zaokrąglenie do µm zmieniają pole o mniej niż 0,5% według różnicy symetrycznej.
4. Boczne żetony z `assets/textures/bombs/clustermine-side.png` są okrągłe. Ich średnica jest oszacowana. Przyjęto 45 mm, żeby mieściły się we wcięciach modelu środkowego przy rozstawie z modu. Okrąg przybliża wpisany 64-kąt foremny. Szczególnie ten wymiar oraz wielkość obu żetonów wyznaczonych z obrazów warto porównać z fizycznym zestawem.
5. Każdy obrys zapisano przeciwnie do ruchu wskazówek zegara od najmniejszej leksykograficznie pary (X, Y). Funkcja `decompose` z generatora przeszkód dzieli obrys na części wypukłe. Weryfikacja obejmuje pola, rozłączność wnętrz, obrót, wcięcia i graniczne odległości.

```powershell
cargo test -p icewing-core --lib geometry::device
```

## Blazer Bomb i przeszkody wystawiane podczas gry

[Ustawienie](../crates/icewing-core/src/geometry/special_obstacle.rs) i [obrysy](../crates/icewing-core/src/geometry/special_obstacle_data.rs) korzystają z tych samych jednostek i podziału na części wypukłe. Wymiary w tabeli dotyczą cyfrowych obrysów. Nie sprawdzono ich na fizycznych żetonach.

| Żeton | Punkt odniesienia | Szerokość × długość modelu z prowadnicami w mm | Liczba części wypukłych |
|---|---|---:|---:|
| Blazer Bomb | 15,5 mm od końca szablonu | 32,996 × 35,746 | 9 |
| Blaze | 53 mm od środka bomby | 72,089 × 73,403 | 4 |
| Electro-Chaff Cloud | 32,5 mm od końca szablonu i 0,05 mm w lewo | 116,539 × 40,883 | 28 |
| Loose Cargo | 29,5 mm od końca szablonu | 90,796 × 65,006 | 35 |
| Spare Parts | 22,072 mm za tylną krawędzią podstawki | 46,297 × 46,518 | 23 |

Według RR s. 26–27 prowadnice Blaze obejmują wypustkę Blazer Bomb. Żeton zachowuje kierunek bomby. Odstęp pochodzi z `SpawnBlaze` w `TTS_xwing/src/Device/Bomb/BlazeBomb.lua`. Wypustka Spare Parts przylega bezpośrednio do podstawki między tylnymi prowadnicami. Głębokość wynika tu z najdalej wysuniętego punktu wypustki w modelu. Oznaczenie zrzutu prostą 1 w interfejsie silnika dla Spare Parts nie dodaje długości szablonu. Dla Loose Cargo i Electro-Chaff wartości z `BombModule.tokenOffset` to odpowiednio +9,5 mm i +12,5 mm oraz poprawka poprzeczna −0,05 mm dla chmury. Przy skręcie przesunięcie liczy się wzdłuż stycznej na końcu szablonu.

Modele w katalogu `assets` lokalnej kopii TTS przeliczono metodą z punktu 2. Skale pochodzą z `older_versions/Beta.json`.

* Blazer Bomb korzysta z `Items/tokens/devices/BlazeBomb.obj` w skali 0,375 (10 311 µm/j.), w osiach (Z, X). Użyto widocznego modelu, ponieważ rzut kolidera rozdziela wypustkę od reszty obrysu.
* Blaze korzysta z `Items/tokens/devices/proximity-col.obj` w skali 0,38 (10 448 µm/j.), w osiach (Z, X). Ten sam model dla Proximity Mine ma inną skalę.
* Electro-Chaff korzysta z `models/obstacles/electrochaff-col.obj` w skali 0,345 (9486 µm/j.), w osiach (Z, X). Początek układu jest przesunięty ku przedniej krawędzi.
* Dla Spare Parts przyjęto lokalny odpowiednik zewnętrznego modelu, `Items/tokens/devices/spare-parts-model.obj` w skali 0,6174997 (16 978 µm/j.), w osiach (X, −Z).
* Loose Cargo w zapisie stołu to `Custom_Token`. Rozmiar oszacowano z `Items/tokens/devices/cargo.png` (264 × 203 px). Zastosowano ten sam próg alfa i wybór konturu co w punkcie 3. Oś prowadnic leży na kolumnie 130, krawędź między prowadnicami w wierszu 18. Dla piksela (u, v) po obrocie o 180° współrzędne w mm wynoszą (130 − u, v − 101,5) × 29,5/83,5. Uproszczenie obrysu z tolerancją 0,22 mm i zaokrąglenie do µm dają różnicę symetryczną poniżej 0,27% pola.

```powershell
cargo test -p icewing-core --lib geometry::special_obstacle
```

## Obiekty zdalne w wersji 23

To przybliżenia z lokalnej kopii modeli modu. Nie potwierdzono ich pomiarem fizycznych żetonów. Współrzędne w `geometry/device_data.rs` są w µm. Ten sam obrys służy do rysowania, wskazywania i pomiarów.

| Obiekt | Wymiary w mm | Podstawa oszacowania |
|---|---|---|
| DRK-1 Probe Droid | 45,590 × 43,358 | `DRKProbe.obj` oraz `token_offset` z `DarkEyeProbeDroid.lua`. Od środka do szablonu 18,1 mm. Pięć par prowadnic w odstępach 72°. |
| Buzz Droid Swarm | 32,100 × 41,300 | `buzz-droid-swarm-collider.obj`. Odcinek od środka do krawędzi styku z płytką statku wynosi 20,7 mm. |
| Sensor Buoy | 41,900 × 55,150 | `BuoyCollider.obj` i porównanie szerokości z `R1_Buoy.obj`. Przyjęto około 27,85 mm na jednostkę modelu. Łuki o promieniach 20,95 i 13,23 mm mają środki odpowiednio 6,65 i −14,32 mm względem punktu obrotu. |
| Oddziały komandosów | 36 × 36 | Przybliżony kontur z czterema prowadnicami, od środka do styku z szablonem 15,1 mm. Położenia i kierunki z `Commandos.lua` i `ObjectiveTokenData.lua` przy 100 mm na jednostkę. |

Przy zrzucie oddziału prowadnice żetonu wyznaczają jego zwrot. Pomiar zasięgu obejmuje wystające prowadnice. Do odtworzenia przedniego łuku przyjęto po 44° na stronę. Kontur i kąt wymagają porównania z rzeczywistym żetonem.

Dla boi sprawdzamy każdy wierzchołek obróconego obrysu. Odległość od najbliższej krawędzi maty musi być większa niż 200 mm. Przy relokacji sondy pozycja końcowa uwzględnia głębokość prowadnicy na obu końcach szablonu.
