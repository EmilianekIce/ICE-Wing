//! Trwająca partia i jej zegar pozostają w oknie gracza. Samouczek z menu
//! uruchamia własny stół bez połączenia z sesją ani dostępu do jej zapisu.

use bevy::prelude::{AppExit, MessageWriter, Resource};

use crate::pack::Pack;

#[derive(Resource, Default)]
pub struct Standalone(pub bool);

#[cfg(not(target_arch = "wasm32"))]
fn command(args: &crate::args::Args, pack: &Pack) -> Result<std::process::Command, String> {
    if args.scripted() || args.practice_window {
        return Err("The tutorial cannot open another window in this mode.".into());
    }
    // Buduj polecenie od zera. Nie kopiuj zaproszenia, roli, ścieżki
    // wznowienia ani innych parametrów bieżącej sesji.
    let mut cmd = crate::observer::window_command(pack).map_err(|e| e.to_string())?;
    cmd.arg("--practice-window")
        .stdin(std::process::Stdio::null());
    if let Some(dir) = &args.data_dir {
        cmd.arg("--data-dir").arg(dir);
    }
    Ok(cmd)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn launch(pack: &Pack) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static OPEN: AtomicBool = AtomicBool::new(false);

    let args = crate::args::Args::parse(std::env::args().skip(1))?;
    let mut cmd = command(&args, pack)?;
    if OPEN.swap(true, Ordering::Relaxed) {
        return Err("The tutorial is already open in another window.".into());
    }
    let mut child = cmd.spawn().map_err(|e| {
        OPEN.store(false, Ordering::Relaxed);
        format!("Could not open the tutorial: {e}")
    })?;
    std::thread::spawn(move || {
        let _ = child.wait();
        OPEN.store(false, Ordering::Relaxed);
    });
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn launch(_pack: &Pack) -> Result<(), String> {
    if crate::web::open_practice() {
        Ok(())
    } else {
        Err("Could not open the tutorial. Allow pop-ups for this site and try again.".into())
    }
}

pub fn finish(exit: &mut MessageWriter<AppExit>) {
    #[cfg(target_arch = "wasm32")]
    crate::web::close_practice();
    exit.write(AppExit::Success);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::args::Args;

    #[test]
    fn child_gets_pack_and_preferences_without_session_arguments() {
        let parent = Args {
            host: true,
            ticket_file: Some("private.txt".into()),
            data_dir: Some("test profile".into()),
            observer: true,
            ..Default::default()
        };
        let pack = Pack {
            dir: Some("test pack".into()),
            ..Default::default()
        };
        let cmd = command(&parent, &pack).unwrap();
        let child = Args::parse(cmd.get_args().map(|s| s.to_str().unwrap().to_owned())).unwrap();
        assert_eq!(
            child,
            Args {
                practice_window: true,
                offline: true,
                data_dir: parent.data_dir,
                pack: pack.dir,
                ..Default::default()
            }
        );
    }

    #[test]
    fn scripts_cannot_open_another_window() {
        let parent = Args {
            script: Some("test.ron".into()),
            ..Default::default()
        };
        assert!(command(&parent, &Pack::default()).is_err());
    }
}
