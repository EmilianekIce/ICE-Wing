# Wydania portable

Gotowe pliki dla graczy znajdują się w [GitHub Releases](https://github.com/EmilianekIce/ICE-Wing/releases/latest). Instrukcja poniżej jest dla osób budujących aplikację. Wykonuj polecenia z katalogu głównego projektu.

## Przygotowanie

Użyj tego samego kodu, pliku `Cargo.lock` i katalogu paczki na obu platformach. Wersja programu pochodzi z `workspace.package.version` w `Cargo.toml`. Zwiększ ją przed każdym wydaniem i uaktualnij plik blokady. Zachowaj osobne numery protokołu, formatu zapisu i danych kart.

Do budowy potrzebujesz Rusta z [rust-toolchain.toml](../rust-toolchain.toml) i narzędzi systemowych dla Bevy. Do pakowania wystarcza Python 3.10+, do sprawdzenia metadanych obrazów także Pillow. Podpisywanie korzysta z Pythona 3.11+ i biblioteki `cryptography` w wersji co najmniej 40. Gracze nie potrzebują Pythona.

Katalog `pack` powinien zawierać gotową [paczkę](pack-format.md). Jeżeli masz już wydanie portable, możesz wykorzystać jego rozpakowany katalog `pack` w `bundles/<id>` w profilu. Sprawdź [źródła i prawa do materiałów](third-party-assets.md) przed dalszym rozpowszechnianiem.

```sh
cargo run --locked -p icewing-pack -- check-pack pack
python docs/scripts/clean-pack.py pack scratch/release-pack
cargo run --locked -p icewing-pack -- check-pack scratch/release-pack
```

Skrypt tworzy osobną kopię. Sprawdza zgodność pikseli po usunięciu metadanych. Po pobraniu zależności dla obu platform uruchom `python docs/scripts/rust-licenses.py` (Python 3.11+, fontTools i ripgrep). Dołącz wygenerowane informacje o licencjach zależności w pliku `scratch/Rust-dependencies.txt` przy pomocy opcji `--rust-notices`. Przejrzyj nowe zasoby, licencje i zbudowane pliki pod kątem prywatnych danych, w tym lokalnych ścieżek w kodzie natywnym. Do kompilacji wydania użyj `--remap-path-prefix` dla katalogów roboczych, narzędzi i profilu.

## Kompilacja

Do własnych kompilacji pomiń funkcję `self-update`, jeśli aplikacja nie powinna aktualizować się z oficjalnych wydań ICE-Wing. Zwykła kompilacja bez `portable` szuka osobnego katalogu `pack`. W trybie `portable` przed uruchomieniem dopisz do programu archiwum lub podaj `--pack`.

### Windows x64, PowerShell

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build/user --remap-path-prefix=$PWD=/build/src"
cargo rustc --locked --release -p icewing-app --features portable,self-update --bin icewing -- -C target-feature=+crt-static -C link-arg=/NODEFAULTLIB:MSVCRT
python docs/scripts/portable.py target/release/icewing.exe scratch/release-pack dist/ICE-Wing-windows-x86_64.exe --rust-notices scratch/Rust-dependencies.txt
```

Jeśli katalogi zawierają spacje, użyj `CARGO_ENCODED_RUSTFLAGS` z separatorem ASCII 31. Uwzględnij katalogi Cargo i Rustup, jeśli leżą poza profilem. Podane opcje linkują statycznie środowisko uruchomieniowe Visual C++.

### Linux x86-64

```sh
export RUSTFLAGS="--remap-path-prefix=$HOME=/build/user --remap-path-prefix=$PWD=/build/src"
cargo build --locked --release -p icewing-app --features portable,self-update
python3 docs/scripts/portable.py target/release/icewing scratch/release-pack dist/ICE-Wing-linux-x86_64 --rust-notices scratch/Rust-dependencies.txt
```

Wymagany jest sterownik Vulkan oraz biblioteki pulpitu, dźwięku i urządzeń wejściowych. Dla X11 sprawdź obecność `libxkbcommon-x11.so.0`. Po skopiowaniu pliku przez Windows przywróć uprawnienia przez `chmod +x`.

## Sprawdzenie i publikacja

Skrypt pakujący nie nadpisuje istniejącego wyniku. Dodaje do gry manifest, dane, media, migawkę YASB i licencje. Sprawdza CRC. Nie dołączaj kluczy, profili, kodów zaproszeń ani zapisów do katalogu danych. Wypróbuj oba pliki na pustym profilu. W Windows przykładem jest

```powershell
./dist/ICE-Wing-windows-x86_64.exe --offline --data-dir scratch/portable-check --script docs/scripts/uip-click-r2.ron --screenshot scratch/portable-check.png --size 1280x720 --exit-after 60
```

W Linuksie zamień ścieżkę programu na `./dist/ICE-Wing-linux-x86_64`. Do sprawdzenia połączenia użyj [instrukcji rozgrywki](playtest.md).

1. Przetestuj oba pliki i sprawdź, czy pochodzą z tego samego commita. Umieść je w jednym folderze `dist`. Zachowaj podane wyżej nazwy.
2. Podpisz wydanie na komputerze wydawcy przez `python docs/scripts/sign-release.py --dir dist`. Skrypt porównuje identyfikatory paczek i klucz publiczny. Zapisuje podpisany manifest `dist/update.json`.
3. Oznacz sprawdzony commit tagiem `vX.Y.Z`, gdzie `X.Y.Z` odpowiada wersji Cargo. Wyślij commit i tag do GitHuba. Przygotuj opis zmian w `scratch/notes.md`. Z czystego checkoutu uruchom `python docs/scripts/publish-release.py --dir dist --publish scratch/notes.md` z zalogowanym GitHub CLI. Skrypt tworzy szkic i publikuje go jako Latest dopiero po porównaniu sum plików na serwerze. Bez opcji `--publish` sprawdza tylko lokalny podpis i pliki.
4. Uruchom każdy plik z opcją `--check-update`. Program pobiera tylko manifest z GitHub Releases. Sprawdź, czy zgłasza bieżącą wersję. W Windows odczytaj wynik przez przekierowanie wyjścia.

Klucz prywatny jest chroniony przez Windows DPAPI na koncie wydawcy i znajduje się poza repozytorium. Zachowaj bezpieczną kopię profilu wydawcy wraz z danymi odzyskiwania DPAPI. Samo przeniesienie zaszyfrowanego pliku na inne konto nie wystarcza. Program zawiera wyłącznie [klucz publiczny](../crates/icewing-update/src/release-key.hex). Opcja `--init` służy wyłącznie nowemu, niezależnemu projektowi, który ustawił własny adres wydań i nie ma jeszcze pary kluczy.

## Jak działa aktualizacja

Aplikacja pobiera przez HTTPS mały manifest. Przed użyciem jego treści sprawdza podpis Ed25519. Akceptuje wyłącznie nowszą stabilną wersję dla własnej platformy. Sama ustala adres pliku na podstawie wersji i stałej nazwy. Zapisuje pobrany program obok uruchomionego, porównuje rozmiar i SHA-256 z podpisanym manifestem, a następnie zachowuje poprzednią wersję w osobnym katalogu i podmienia program. Nowa wersja działa od kolejnego uruchomienia. Jeżeli w folderze istnieje już kopia o tej nazwie, program jej nie nadpisze.

Do odtworzenia starszej partii uruchom poprzednią wersję z `--offline`. Każda zawartość ma osobny katalog `bundles/<id>`. W razie uszkodzenia zawartości zamknij wszystkie okna i przenieś tylko właściwy katalog z `bundles` poza profil. Kolejne uruchomienie odtworzy zasoby.
