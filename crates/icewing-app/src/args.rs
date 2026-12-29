//! Argumenty wiersza poleceń.

use std::net::SocketAddr;
use std::path::PathBuf;

/// Liczba klatek do zrzutu, gdy podano `--screenshot` bez `--exit-after`.
pub const DEFAULT_SCREENSHOT_FRAME: u32 = 60;

pub const USAGE: &str = "\
Użycie: icewing [opcje]

  --pack <folder>         paczka danych (domyślnie: pack obok exe, potem
                          %APPDATA%\\ICE-Wing\\packs\\default, pack w folderze bieżącym,
                          na końcu jedyna paczka portable w profilu)
  --no-pack               bez paczki (statki zastępcze; data_hash = zera)
  --host                  od razu nowa gra jako host (bez ekranu startowego)
  --join <ticket>         od razu dołącz do gry z ticketu
  --load <plik.icesave>   od razu wznów partię hosta z zapisu
  --name <nazwa>          nazwa gracza (domyślnie: Player)
  --data-dir <folder>     klucze, zapisy, ustawienia i magazyn danych kart w <folder>\\data
                          (domyślnie %APPDATA%\\ICE-Wing; magazyn: ICEWING_DATA_DIR albo
                          %APPDATA%\\ICE-Wing\\data)
  --offline               wyłącza aktualizacje programu i kart, gra przez sieć działa dalej
  --check-update          sprawdź wersję programu na GitHubie bez instalacji i zakończ
  --ticket-file <plik>    host: zapisz ticket do pliku
  --no-relay              bez relay i usług n0, tylko adresy IP z ticketu (sieć lokalna)
  --bind <ip:port>        lokalny adres UDP (np. 127.0.0.1:0 do prób na jednym komputerze)
  --script <plik.ron>     skrypt wykonywany po starcie (kamera, statki, akcje gry)
  --observer              otwórz drugie okno ICE-Wing Observer po rozpoczęciu gry
  --watch <link>          oglądaj publiczny stół na żywo z linku obserwatora
  --observe-save <plik>   odtwórz jawny przebieg zapisu do OBS w oknie obserwatora
  --screenshot <out.png>  zapisz zrzut okna i zakończ
  --exit-after <klatki>   zakończ po tylu klatkach (ze zrzutem: zrzut w tej klatce)
  --size <WxH>            rozmiar okna w trybie --script/--screenshot w pikselach, np. 1280x720
                          (domyślnie 1920x1080, skala 1,0)
  --live                  z --script: kroki skryptu w zwykłym oknie (skala systemu, animacje,
                          gaśnięcie znaczników), bez zrzutu; wymaga --data-dir, bez --size
  --ui-gallery <tryb>     galeria widżetów (gallery) albo makieta ekranu gry (mock)
                          zamiast interfejsu; narzędzie do oceny wyglądu
  -h, --help              ta pomoc";

/// Tryb `--ui-gallery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiGallery {
    /// Plansza wszystkich widżetów w stanach.
    Gallery,
    /// Makieta ekranu gry z danymi na sztywno.
    Mock,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    pub pack: Option<PathBuf>,
    pub no_pack: bool,
    pub host: bool,
    pub observer: bool,
    pub observer_pipe: bool,
    /// Osobne okno samouczka uruchomione z trwającej partii.
    pub practice_window: bool,
    pub watch_token: Option<String>,
    pub observe_save: Option<PathBuf>,
    pub join: Option<String>,
    pub load: Option<PathBuf>,
    pub name: Option<String>,
    pub data_dir: Option<PathBuf>,
    pub ticket_file: Option<PathBuf>,
    pub no_relay: bool,
    pub offline: bool,
    pub check_update: bool,
    pub bind: Option<SocketAddr>,
    pub script: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub exit_after: Option<u32>,
    /// `--size WxH`: okno trybu skryptu i zrzutów (px).
    pub size: Option<(u32, u32)>,
    pub ui_gallery: Option<UiGallery>,
    /// `--live`: skrypt w zwykłym oknie (bez trybu zrzutu).
    pub live: bool,
    pub help: bool,
}

/// Okno trybu skryptu i zrzutów bez `--size` (px, skala 1,0).
pub const HEADLESS_SIZE: (u32, u32) = (1920, 1080);

/// `1920x1080` -> (1920, 1080); boki 320..=8192.
fn parse_size(v: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--size: zły rozmiar '{v}' (np. 1920x1080)");
    let (w, h) = v
        .trim()
        .to_ascii_lowercase()
        .split_once('x')
        .map(|(w, h)| (w.trim().parse::<u32>(), h.trim().parse::<u32>()))
        .ok_or_else(bad)?;
    let (w, h) = (w.map_err(|_| bad())?, h.map_err(|_| bad())?);
    if !(320..=8192).contains(&w) || !(240..=8192).contains(&h) {
        return Err(format!("--size: {w}x{h} poza zakresem 320x240..8192x8192"));
    }
    Ok((w, h))
}

impl Args {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self, String> {
        let mut out = Args::default();
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let mut value =
                |name: &str| it.next().ok_or_else(|| format!("brak wartości po {name}"));
            match arg.as_str() {
                "--pack" => out.pack = Some(value("--pack")?.into()),
                "--no-pack" => out.no_pack = true,
                "--observer" => out.observer = true,
                "--observer-pipe" => out.observer_pipe = true,
                "--practice-window" => {
                    out.practice_window = true;
                    out.offline = true;
                }
                "--watch" => {
                    let link = value("--watch")?;
                    let (_, token) = link
                        .trim()
                        .split_once("#watch=")
                        .ok_or("Podaj link obserwatora z menu gry.")?;
                    out.watch_token = Some(token.to_owned());
                }
                "--observe-save" => out.observe_save = Some(value("--observe-save")?.into()),
                "--host" => out.host = true,
                "--join" => out.join = Some(value("--join")?),
                "--load" => out.load = Some(value("--load")?.into()),
                "--name" => out.name = Some(value("--name")?),
                "--data-dir" => out.data_dir = Some(value("--data-dir")?.into()),
                "--ticket-file" => out.ticket_file = Some(value("--ticket-file")?.into()),
                "--no-relay" => out.no_relay = true,
                "--offline" => out.offline = true,
                "--check-update" => {
                    if out != Args::default() || it.next().is_some() {
                        return Err("--check-update wymaga uruchomienia bez innych opcji".into());
                    }
                    out.check_update = true;
                }
                "--bind" => {
                    let v = value("--bind")?;
                    out.bind = Some(v.parse().map_err(|_| format!("--bind: zły adres '{v}'"))?);
                }
                "--script" => out.script = Some(value("--script")?.into()),
                "--screenshot" => out.screenshot = Some(value("--screenshot")?.into()),
                "--exit-after" => {
                    let v = value("--exit-after")?;
                    let n: u32 = v
                        .parse()
                        .map_err(|_| format!("--exit-after: zła liczba klatek '{v}'"))?;
                    if n == 0 {
                        return Err("--exit-after: liczba klatek musi być > 0".into());
                    }
                    out.exit_after = Some(n);
                }
                "--live" => out.live = true,
                "--size" => out.size = Some(parse_size(&value("--size")?)?),
                "--ui-gallery" => {
                    out.ui_gallery = Some(match value("--ui-gallery")?.as_str() {
                        "gallery" => UiGallery::Gallery,
                        "mock" => UiGallery::Mock,
                        v => {
                            return Err(format!(
                                "--ui-gallery: nieznany tryb '{v}' (gallery|mock)"
                            ));
                        }
                    })
                }
                "-h" | "--help" => out.help = true,
                other => return Err(format!("nieznany argument '{other}'")),
            }
        }
        let starts = usize::from(out.host)
            + usize::from(out.join.is_some())
            + usize::from(out.load.is_some());
        if out.practice_window
            && (starts != 0
                || out.view_only()
                || out.observer
                || out.script.is_some()
                || out.ui_gallery.is_some())
        {
            return Err(
                "Okna samouczka nie można łączyć z sesją, obserwatorem ani skryptem.".into(),
            );
        }
        if out.view_only()
            && (starts != 0
                || out.live
                || out.script.is_some()
                || out.observer
                || out.ui_gallery.is_some()
                || out.observer_pipe && out.observe_save.is_some()
                || out.watch_token.is_some()
                    && (out.observer_pipe || out.observe_save.is_some() || out.no_relay))
        {
            return Err("Okna obserwatora nie można łączyć z sesją gracza ani skryptem.".into());
        }
        if starts > 1 {
            return Err("--host, --join i --load wykluczają się".into());
        }
        if out.no_pack && out.pack.is_some() {
            return Err("--pack i --no-pack wykluczają się".into());
        }
        if out.live {
            if out.script.is_none() {
                return Err("--live wymaga --script".into());
            }
            if out.screenshot.is_some() {
                return Err("--live nie robi zrzutów (bez --screenshot)".into());
            }
            if out.data_dir.is_none() {
                return Err(
                    "--live wymaga --data-dir (skrypt nie może ruszać ustawień profilu)".into(),
                );
            }
        }
        if out.size.is_some() && !out.headless() && !out.view_only() {
            return Err(
                "--size tylko z --script albo --screenshot (zwykłe okno pamięta swój rozmiar)"
                    .into(),
            );
        }
        Ok(out)
    }

    /// Proces czytający wyłącznie publiczny widok. Nie uruchamia sesji gracza.
    pub fn view_only(&self) -> bool {
        self.observer_pipe || self.observe_save.is_some() || self.watch_token.is_some()
    }

    /// Tryb skryptu i zrzutów: stałe okno, zamrożone animacje i znaczniki. Nie obejmuje `--live`.
    pub fn headless(&self) -> bool {
        self.scripted() && !self.live
    }

    /// Jest skrypt albo zrzut (także `--live`): ustawienia domyślne bez pliku profilu.
    pub fn scripted(&self) -> bool {
        self.script.is_some() || self.screenshot.is_some()
    }

    /// Rozmiar okna trybu skryptu i zrzutów (px).
    pub fn headless_size(&self) -> (u32, u32) {
        self.size.unwrap_or(HEADLESS_SIZE)
    }

    /// Klatka, w której robimy zrzut lub kończymy (`None` = zwykła praca okna).
    pub fn target_frame(&self) -> Option<u32> {
        match (self.exit_after, &self.screenshot) {
            (Some(n), _) => Some(n),
            (None, Some(_)) => Some(DEFAULT_SCREENSHOT_FRAME),
            (None, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &[&str]) -> Result<Args, String> {
        Args::parse(s.iter().map(|s| s.to_string()))
    }

    #[test]
    fn check_update_only_runs_on_its_own() {
        assert!(parse(&["--check-update"]).unwrap().check_update);
        assert!(parse(&["--check-update", "--offline"]).is_err());
        assert!(parse(&["--host", "--check-update"]).is_err());
        assert!(parse(&["--check-update", "--script", "s.ron"]).is_err());
    }

    #[test]
    fn practice_window_is_offline_and_cannot_start_a_session() {
        let a = parse(&["--practice-window", "--pack", "p"]).unwrap();
        assert!(a.practice_window && a.offline && !a.view_only());
        for extra in [
            &["--host"][..],
            &["--join", "invite"],
            &["--load", "game.icesave"],
            &["--observer"],
            &["--observer-pipe"],
            &["--watch", "#watch=token"],
            &["--observe-save", "game.icesave"],
            &["--script", "s.ron"],
            &["--ui-gallery", "mock"],
        ] {
            let mut args = vec!["--practice-window"];
            args.extend_from_slice(extra);
            assert!(parse(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn parses_all_options() {
        let a = parse(&[
            "--screenshot",
            "scratch/e2.png",
            "--exit-after",
            "60",
            "--script",
            "s.ron",
            "--pack",
            "p",
        ])
        .unwrap();
        assert_eq!(a.screenshot, Some(PathBuf::from("scratch/e2.png")));
        assert_eq!(a.exit_after, Some(60));
        assert_eq!(a.script, Some(PathBuf::from("s.ron")));
        assert_eq!(a.pack, Some(PathBuf::from("p")));
        assert_eq!(a.target_frame(), Some(60));
    }

    #[test]
    fn screenshot_defaults_frame() {
        let a = parse(&["--screenshot", "x.png"]).unwrap();
        assert_eq!(a.target_frame(), Some(DEFAULT_SCREENSHOT_FRAME));
        assert_eq!(parse(&[]).unwrap().target_frame(), None);
    }

    #[test]
    fn parses_session_options() {
        let a = parse(&[
            "--join",
            "icewing1abc",
            "--no-relay",
            "--bind",
            "127.0.0.1:0",
            "--data-dir",
            "d",
            "--name",
            "Ala",
        ])
        .unwrap();
        assert_eq!(a.join.as_deref(), Some("icewing1abc"));
        assert!(a.no_relay && !a.host && !a.offline);
        assert!(parse(&["--offline"]).unwrap().offline);
        assert_eq!(a.bind, Some("127.0.0.1:0".parse().unwrap()));
        assert_eq!(a.data_dir, Some(PathBuf::from("d")));
        assert_eq!(a.name.as_deref(), Some("Ala"));
        assert!(parse(&["--host", "--join", "x"]).is_err());
        assert!(parse(&["--bind", "nope"]).is_err());
        assert!(parse(&["--pack", "p", "--no-pack"]).is_err());
    }

    #[test]
    fn parses_ui_gallery() {
        assert_eq!(
            parse(&["--ui-gallery", "mock"]).unwrap().ui_gallery,
            Some(UiGallery::Mock)
        );
        assert_eq!(
            parse(&["--ui-gallery", "gallery"]).unwrap().ui_gallery,
            Some(UiGallery::Gallery)
        );
        assert!(parse(&["--ui-gallery", "x"]).is_err());
        assert!(parse(&["--ui-gallery"]).is_err());
        assert_eq!(parse(&[]).unwrap().ui_gallery, None);
    }

    #[test]
    fn parses_live() {
        let a = parse(&["--live", "--script", "s.ron", "--data-dir", "d"]).unwrap();
        assert!(a.live && a.scripted() && !a.headless());
        assert!(!parse(&["--script", "s.ron"]).unwrap().live);
        assert!(parse(&["--live", "--data-dir", "d"]).is_err());
        assert!(parse(&["--live", "--script", "s.ron"]).is_err());
        assert!(
            parse(&[
                "--live",
                "--script",
                "s.ron",
                "--data-dir",
                "d",
                "--screenshot",
                "x.png"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--live",
                "--script",
                "s.ron",
                "--data-dir",
                "d",
                "--size",
                "1280x720"
            ])
            .is_err()
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--exit-after"]).is_err());
        assert!(parse(&["--exit-after", "abc"]).is_err());
        assert!(parse(&["--exit-after", "0"]).is_err());
        assert!(parse(&["--bogus"]).is_err());
    }

    #[test]
    fn parses_window_size_only_for_scripts() {
        let a = parse(&["--screenshot", "x.png", "--size", "1280x720"]).unwrap();
        assert_eq!(a.headless_size(), (1280, 720));
        let a = parse(&["--script", "s.ron"]).unwrap();
        assert_eq!(a.headless_size(), HEADLESS_SIZE);
        assert_eq!(
            parse(&["--script", "s.ron", "--size", "2560X1440"])
                .unwrap()
                .size,
            Some((2560, 1440))
        );
        assert!(parse(&["--size", "1280x720"]).is_err());
        assert!(parse(&["--script", "s", "--size", "1280"]).is_err());
        assert!(parse(&["--script", "s", "--size", "10x10"]).is_err());
        assert!(parse(&["--script", "s", "--size", "ax720"]).is_err());
    }
}
