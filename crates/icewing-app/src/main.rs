//! ICE-Wing: stół 3D do X-Wing 2.5.
#![cfg_attr(all(windows, feature = "portable"), windows_subsystem = "windows")]

mod abilities_ui;
#[cfg(any(windows, target_os = "linux"))]
mod app_icon;
#[cfg(feature = "self-update")]
mod app_update;
// Browsers use Args as launch settings but don't have a command line.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod args;
mod camera;
mod capture;
// Nadruk podstawek statków (krok UI.7c).
mod bases;
mod coords;
mod data_update;
mod game;
mod hud;
mod manual;
mod media;
mod mobile;
mod pack;
#[cfg(feature = "portable")]
mod portable;
mod practice_window;
mod profile;
mod queue;
// Krok UI.7b: światło, cienie, otoczenie, ustawienia grafiki.
mod scene;
mod script;
mod sound;
mod squad_ui;
mod table;
mod testships;
mod text;
// Krok 10b.4.
mod measure;
mod move_preview;
mod ship_moves;
// Krok 10b.5.
mod pointer;
// Krok 12a.
mod tokens_ui;
// Krok 12b.7.
mod dice3d;
mod dice_sim;
// Etap UI (do UI.8 jako `ui2`).
mod observer;
mod ui2;
#[cfg(target_arch = "wasm32")]
mod web;

use std::process::ExitCode;

use std::net::SocketAddr;

use bevy::asset::AssetMetaCheck;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::log::{DEFAULT_FILTER, LogPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::{WindowPosition, WindowResolution};
use bevy_egui::EguiPlugin;
use icewing_net::RelayChoice;

#[cfg(not(target_arch = "wasm32"))]
use crate::args::{Args, USAGE};
use crate::capture::{CaptureConfig, CapturePlugin};
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox, NetSettings};
use crate::profile::Profile;
use crate::script::{LoadedScript, Script, ScriptPlugin, ScriptRunner};

#[cfg(not(target_arch = "wasm32"))]
fn main() -> ExitCode {
    run()
}

// wasm-bindgen invokes main when the module is instantiated. Only prepare the
// read-only bundle here. JS starts Bevy once the player has chosen a mode.
#[cfg(target_arch = "wasm32")]
fn main() {
    web::prepare_bundle();
}

fn run() -> ExitCode {
    #[cfg(target_arch = "wasm32")]
    let args = web::args();
    #[cfg(not(target_arch = "wasm32"))]
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("icewing: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    if args.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if args.check_update {
        println!("ICE-Wing {}", env!("CARGO_PKG_VERSION"));
        match icewing_update::release::check_latest() {
            Ok(Some(version)) => println!("Available update: {version}"),
            Ok(None) => println!("Up to date"),
            Err(error) => {
                eprintln!("Update check failed: {error}");
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }
    let script = match args.script.as_deref().map(Script::load).transpose() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("icewing: {e}");
            return ExitCode::from(2);
        }
    };

    let profile = Profile::new(args.data_dir.as_deref());
    #[cfg(target_arch = "wasm32")]
    let pack_dir = Some(std::path::PathBuf::from(web::PACK_DIR));
    #[cfg(not(target_arch = "wasm32"))]
    let pack_dir = match args.no_pack {
        true => None,
        #[cfg(feature = "portable")]
        false if args.pack.is_none() => match portable::unpack(&profile.dir) {
            Ok(dir) => Some(dir),
            Err(e) => {
                eprintln!("icewing: {e}");
                return ExitCode::FAILURE;
            }
        },
        false => match pack::locate(args.pack.as_deref()) {
            Ok(d) => d.or_else(|| cached_portable_pack(&profile.dir)),
            Err(e) => {
                eprintln!("icewing: {e}");
                return ExitCode::from(2);
            }
        },
    };
    // Folder paczki jest katalogiem assetów: ścieżki z `media/index.json` ładują się wprost.
    #[cfg(target_arch = "wasm32")]
    let asset_root = web::asset_root();
    #[cfg(not(target_arch = "wasm32"))]
    let asset_root = pack_dir
        .as_ref()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|| "assets".into());

    let target_frame = args.target_frame();
    // Tryb skryptu i zrzutów: stałe okno 1920x1080 (albo `--size`) w skali 1,0, ustawienia
    // domyślne bez pliku, animacje w stanie końcowym (zrzuty mają być porównywalne i
    // powtarzalne).
    // `--live`: kroki skryptu w zwykłym oknie; profil nietknięty (ustawienia domyślne, bez zapisu).
    let headless = args.headless();
    let scripted = args.scripted() || args.view_only();
    let app_settings = if scripted {
        // Skrypty pomijają oba pytania. Setting pozwala pokazać je na potrzeby prób.
        AppSettings {
            player_name: "Player".into(),
            seen_help: true,
            ..AppSettings::default()
        }
    } else {
        AppSettings::load(&profile.dir)
    };
    #[cfg(target_arch = "wasm32")]
    let app_settings = if args.practice_window {
        app_settings
    } else {
        web::apply_launch_quality(app_settings, &profile.dir)
    };
    // Ćwiczenie korzysta z preferencji sterowania i grafiki. Systemom gry
    // nie przekazujemy jednak folderu kluczy i zapisów właściwej partii.
    let profile = if args.practice_window {
        Profile {
            dir: profile.dir.join("tutorial"),
        }
    } else {
        profile
    };
    let window = if args.view_only() {
        let (w, h) = args
            .size
            .unwrap_or(if headless { (1920, 1080) } else { (1280, 720) });
        Window {
            title: observer::TITLE.into(),
            visible: !(args.observer_pipe && headless),
            resolution: WindowResolution::new(w, h).with_scale_factor_override(1.0),
            ..default()
        }
    } else if headless {
        let (w, h) = args.headless_size();
        Window {
            title: "ICE-Wing".into(),
            resolution: WindowResolution::new(w, h).with_scale_factor_override(1.0),
            ..default()
        }
    } else {
        // Skala systemu (DPI) zostaje. Rozmiar i położenie okna zwykłego z ustawień;
        // maksymalizację (domyślną) przywraca `ui2::settings::restore_window`.
        let ws = &app_settings.window;
        let (w, h) = ws.start_size();
        Window {
            title: if args.practice_window {
                "ICE-Wing Tutorial".into()
            } else {
                "ICE-Wing".into()
            },
            resolution: WindowResolution::new(w, h),
            position: ws.position.map_or(WindowPosition::Automatic, |(x, y)| {
                WindowPosition::At(IVec2::new(x, y))
            }),
            ..default()
        }
    };
    #[cfg(target_arch = "wasm32")]
    let window = Window {
        canvas: Some("#icewing".into()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        resolution: web::resolution(),
        ..window
    };
    #[cfg(target_os = "linux")]
    let window = Window {
        name: Some(app_icon::APP_ID.into()),
        ..window
    };
    #[cfg(all(target_os = "linux", feature = "portable"))]
    if !args.practice_window
        && let Err(error) = app_icon::desktop::register(&args)
    {
        eprintln!("Could not register the ICE-Wing desktop icon: {error}");
    }
    let default_plugins = DefaultPlugins
        .set(AssetPlugin {
            file_path: asset_root,
            meta_check: AssetMetaCheck::Never,
            ..default()
        })
        .set(WindowPlugin {
            primary_window: Some(window),
            ..default()
        })
        .set(LogPlugin {
            // iroh na poziomie info zasypuje konsolę szczegółami sieci.
            filter: format!("{DEFAULT_FILTER}iroh=warn,iroh_relay=warn,noq=warn,noq_proto=warn"),
            ..default()
        })
        .set(RenderPlugin {
            // W trybie bez oczu potoki kompilujemy synchronicznie: przy kompilacji w tle
            // siatki pojawiają się dopiero po kilkuset klatkach i zrzut z klatki 60 jest pusty.
            // (Według dokumentacji Bevy nie działa to na macOS.)
            synchronous_pipeline_compilation: target_frame.is_some() && !args.live,
            ..default()
        });

    let mut app = App::new();
    app.init_resource::<mobile::Controls>();
    #[cfg(target_arch = "wasm32")]
    {
        app.add_systems(Last, web::ready);
        if mobile::touch_ui() {
            app.add_systems(
                PreUpdate,
                mobile::touch_input.after(bevy_egui::EguiPreUpdateSet::BeginPass),
            );
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    app.add_systems(PreUpdate, app_icon::set_window_icon);
    if args.view_only() {
        // The silent director needs no playback device or browser audio gesture.
        app.add_plugins(default_plugins.disable::<bevy::audio::AudioPlugin>());
        return observer::run(app, &args, pack_dir, profile);
    }
    app.insert_resource(practice_window::Standalone(args.practice_window));
    app.insert_resource(observer::WindowFeed::new(args.observer));
    #[cfg(target_arch = "wasm32")]
    app.add_systems(
        PreUpdate,
        web::selection_shortcut.before(bevy_egui::EguiPreUpdateSet::ProcessInput),
    );
    app.add_plugins((
        default_plugins,
        EguiPlugin::default(),
        FrameTimeDiagnosticsPlugin::default(),
        camera::OrbitCameraPlugin,
        media::MediaPlugin,
        game::GamePlugin,
        sound::SoundPlugin,
        table::TablePlugin,
        hud::HudPlugin,
        squad_ui::SquadUiPlugin,
        ui2::card_dock::CardDockPlugin,
        data_update::DataUpdatePlugin,
        ScriptPlugin,
        queue::QueuePlugin,
    ));
    // Podgląd wyrównania (krok 10b.4); konsola statku jest w `ui2` (UI.4).
    app.add_plugins(move_preview::MovePreviewPlugin);
    // Miarki i łuki (etap 11).
    app.add_plugins(measure::MeasurePlugin);
    // Wskazywanie przeciwnikowi (krok 10b.5); w trybie skryptu i zrzutu znaczniki stoją.
    app.add_plugins(pointer::PointerPlugin { frozen: headless });
    // Żetony przy statkach, akcje statku, wybór po zagłuszeniu (krok 12a).
    app.add_plugins(tokens_ui::TokensUiPlugin);
    // Kości 3D w tackach (krok 12b.7). W trybie zrzutu stan końcowy od pierwszej klatki;
    // `ICEWING_DICE_T=<s>` zamraża ruch w danej chwili (oglądanie toru na zrzutach).
    app.add_plugins(dice3d::DicePlugin {
        freeze_at: target_frame.filter(|_| !args.live).map(|_| {
            std::env::var("ICEWING_DICE_T")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(f32::MAX)
        }),
    });
    // Scena: światło, cienie, tło, mata, ustawienia grafiki (krok UI.7b).
    app.add_plugins(scene::ScenePlugin { headless });
    app.add_plugins(ui2::UiPlugin {
        gallery: args.ui_gallery,
        frozen: headless,
    });
    // Dane kart z magazynu, bez sieci (sprawdzanie YASB idzie w tle). Bez paczki: zera.
    let card = data_update::CardData::init(&data_update::DataOptions {
        profile_dir: &profile.dir,
        explicit_dir: args.data_dir.is_some(),
        bundle_only: args.practice_window,
        pack_dir: pack_dir.as_deref(),
        no_pack: args.no_pack,
        offline: args.offline,
        headless: scripted,
        check_updates: app_settings.check_updates,
    });
    let mut pack = pack::Pack::new(pack_dir, card.own().clone());
    pack.store_dir = card.store_dir().map(ToOwned::to_owned);
    app.insert_resource(pack);
    app.insert_resource(card);

    let bot = script.as_ref().is_some_and(|s| s.bot);
    // Nazwa: `--name`, potem zapamiętana w ustawieniach, potem `Player`.
    let name = args
        .name
        .clone()
        .or_else(|| {
            let n = app_settings.player_name.trim();
            (!n.is_empty()).then(|| n.to_string())
        })
        .unwrap_or_else(default_name);
    app.insert_resource(ui2::settings::SettingsFile {
        dir: (!scripted && !args.practice_window).then(|| profile.dir.clone()),
    });
    #[cfg(feature = "self-update")]
    app.insert_resource(app_update::AppUpdate::start(&args, &app_settings))
        .add_systems(PreUpdate, app_update::poll_update);
    app.insert_resource(app_settings);
    let mut settings = NetSettings {
        profile,
        name,
        relay: if args.no_relay {
            RelayChoice::Disabled
        } else {
            RelayChoice::Default
        },
        bind: args.bind,
        ticket_file: args.ticket_file.clone(),
    };
    if bot {
        // Gość w tym samym procesie: tylko pętla lokalna, bez usług zewnętrznych.
        settings.relay = RelayChoice::Disabled;
        settings.bind = Some(SocketAddr::from(([127, 0, 0, 1], 0)));
    }
    app.insert_resource(settings);
    let start = if let Some(t) = &args.join {
        Some(GameCmd::Join { ticket: t.clone() })
    } else if let Some(p) = &args.load {
        Some(GameCmd::Host {
            load: Some(p.clone()),
        })
    } else if args.host || script.as_ref().is_some_and(|s| s.host || s.bot) {
        Some(GameCmd::Host { load: None })
    } else {
        None
    };
    app.insert_resource(GameInbox(start.into_iter().collect()));
    let mut game = Game::default();
    game.want_bot = bot;
    app.insert_resource(game);
    if let Some(script) = script {
        let mut runner = ScriptRunner::new(&script);
        runner.restore_rules = args.live;
        app.insert_resource(runner);
        app.insert_resource(LoadedScript(script));
    }
    if let Some(frame) = target_frame {
        app.add_plugins(CapturePlugin(CaptureConfig {
            frame,
            screenshot: args.screenshot.clone(),
        }));
    }
    let result = app.run();
    #[cfg(feature = "self-update")]
    icewing_update::release::before_exit();
    match result {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(code) => ExitCode::from(code.get()),
    }
}

/// Wersja bez osadzonej paczki może użyć danych już rozpakowanych przez portable.
/// Kilka paczek wymaga jawnego --pack, bo różne wersje mogą mieć niezgodne dane.
#[cfg(not(target_arch = "wasm32"))]
fn cached_portable_pack(profile: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut found = None;
    for entry in std::fs::read_dir(profile.join("bundles")).ok()? {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_dir()
            || !entry
                .file_name()
                .to_str()
                .is_some_and(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let pack = entry.path().join("pack");
        if pack.join("manifest.json").is_file() && found.replace(pack).is_some() {
            return None;
        }
    }
    found
}

/// Domyślna nazwa gracza (nie bierzemy nazwy konta systemu: idzie do przeciwnika w `Hello`).
fn default_name() -> String {
    "Player".into()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cached_pack_requires_one_unambiguous_bundle() {
    let id = u64::from_le_bytes(icewing_net::random_bytes());
    let profile = std::env::temp_dir().join(format!("icewing-bundles-{id}"));
    let add = |name: &str| {
        let dir = profile.join("bundles").join(name).join("pack");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest.json"), b"{}").unwrap();
        dir
    };
    assert_eq!(cached_portable_pack(&profile), None);
    add("invalid");
    add(&"z".repeat(64));
    let first = add(&"0".repeat(64));
    assert_eq!(cached_portable_pack(&profile), Some(first));
    add(&"a".repeat(64));
    assert_eq!(cached_portable_pack(&profile), None);
    std::fs::remove_dir_all(profile).unwrap();
}
