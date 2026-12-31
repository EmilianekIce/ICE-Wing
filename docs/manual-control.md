# Kontrola ręczna w ICE-Wing

## Jak grać w bieżącym kodzie

Obaj gracze potrzebują tej samej wersji [protokołu gry](protocol.md) i tych samych danych. Po ujawnieniu obu eskadr kliknij **Manual** na górnym pasku lub w **Tools** na telefonie. Dokończ rozpoczęty rzut przed włączeniem edycji. Zegar zachowuje normalne zachowanie, w tym ręczną pauzę. Rozłączenie zamyka niezatwierdzony szkic.

**W grze z botem** samodzielnie edytujesz obie eskadry. Bot wstrzymuje grę na czas edycji i potwierdza zmiany lub ich odwrócenie po Twoim **Accept all**. Po zatwierdzeniu albo odrzuceniu szkicu bot wraca do wybranego tempa gry. Jeśli chcesz mieć czas na użycie **Reverse** przed kolejnym ruchem bota, przełącz go na **Bot: manual**.

1. Wskaż dowolny statek. W **Tokens** klikaj −/+, wybierz liczbę, żeby ją wpisać, albo wskaż cel dla Lock. Zgodnie z [zasadami stołu](rules-notes.md) bomby i miny nie mogą być celem namierzenia. W lewej kolumnie i przy kartach zmieniaj kadłub, osłony, Moc i ładunki. Przy kartach dostępne są też ich żetony, strony i stan użycia obsługiwanych zdolności.
2. W **Fly** wybierz manewr lub akcję. **Effects** dodaje ręczny skutek, **Used** zmienia oznaczenie użytej akcji. **More** zawiera pozostałe szablony, ustawienie statku, statusy, uszkodzenia i pomijanie obsługiwanych decyzji. Ruch z szablonu pojawia się tylko na liście. Przeciąganie statku widać na żywo po obu stronach, Q/E obraca go o 15°. W **Attack** wybierz broń i cel, zmieniaj krok ataku i dostępne wyniki kości.
3. Przez **Objects** przestawiaj przeszkody, cele na macie i urządzenia. Można wystawić urządzenie, które silnik potrafi rozliczyć dla danej eskadry, zmienić jego bezpieczniki albo je usunąć. Przy wyniku wybierz pierwszego gracza i ustaw punkty za cele w odpowiedniej rundzie fazy End.
4. **Pass control** przekazuje edycję, **Request control** prosi o nią. **Changes** otwiera listę. Można poprawić liczby, zmienić kolejność, usunąć wpisy albo odrzucić całość. **Undo** i **Redo** w szkicu dotyczą ostatnich edycji. **Next phase** przesuwa fazę szkicu bez kosztów, odnowień, zdejmowania żetonów i automatycznego rozliczania kart. Gracze wpisują skutki sami.
5. **Accept** pokazuje podsumowanie obu stronom. **Back to editing** kasuje głosy. Dopiero dwa oddzielne **Accept all** zatwierdzają jeden wpis i wznawiają zwykłą grę. **Reverse** otwiera wspólne cofnięcie ostatniego ręcznego zestawu. Po następnej akcji gry trzeba wprowadzić nową korektę. Czat nie zamyka możliwości cofnięcia.

### Granice bieżącej wersji

- Edytor obsługuje maksymalnie 256 wpisów. [Lista operacji](../crates/icewing-core/src/manual.rs) określa dokładny zakres. Reguły zwykłego kroku nie ograniczają zakładek. Pozostają wymagania spójności stanu, w tym poprawne rozstawienie na koniec Setup, przypisania kart, rozstrzygnięte okna blokujące zmianę fazy i potrzebne tarcze przy powrocie do aktywacji. Niektóre skutki techniczne, np. usunięcie zniszczonego statku i zmiana wyniku, są przeliczane przy przeglądzie.
- Wciąż brak pełnej ręcznej edycji rezerwy i dokowania, wszystkich powiązań misji i efektów czasowych, tworzenia dowolnych kart i operacji na tajnych wyborach. Nie ma cofnięcia zatwierdzonego zestawu przez późniejsze akcje ani automatycznego wyliczenia korekty konfliktów. Tryb jest dostępny w grze dwuosobowej i z botem. Samouczek pozostaje osobny.
- [Próba w aplikacji](scripts/manual-control.ron) używa dwóch sesji i tych samych poleceń co interfejs. Po przygotowaniu pozycji włącza reguły gry. Obie strony muszą zakończyć z tym samym skrótem. Do prób używać własnego katalogu `--data-dir`.
