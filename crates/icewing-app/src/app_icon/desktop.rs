//! Wayland wyszukuje ikonę po app_id i wpisie .desktop. X11 używa też WM_CLASS.
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use super::APP_ID;
use crate::args::Args;

const ICON: &[u8] = include_bytes!("../../assets/icewing.png");

#[cfg(all(target_os = "linux", feature = "portable"))]
pub fn register(args: &Args) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    if !regular_launch(args, &exe) {
        return Ok(());
    }
    let absolute = |name| {
        std::env::var_os(name)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let Some(data) =
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|d| d.join(".local/share")))
    else {
        return Ok(());
    };
    install(&data, &exe)
}

fn regular_launch(args: &Args, exe: &Path) -> bool {
    args.data_dir.is_none()
        && !args.scripted()
        && !args.view_only()
        && args.ui_gallery.is_none()
        && args.exit_after.is_none()
        && !exe
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name.to_string_lossy().contains(".previous-"))
}

// Najpierw cytowanie argumentu Exec, potem kodowanie znaków w wartości klucza.
fn quoted_path(exe: &Path) -> io::Result<String> {
    let path = exe
        .to_str()
        .filter(|s| !s.chars().any(char::is_control) && !s.contains('='))
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "Unsupported launcher path"))?;
    let mut quoted = String::new();
    for ch in path.chars() {
        match ch {
            '"' | '$' | '`' => quoted.push_str(r"\\"),
            '\\' => quoted.push_str(r"\\\"),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(ch);
    }
    Ok(quoted)
}

fn launcher(exe: &str) -> String {
    // GIO sprawdza istnienie programu, zanim rozwinie %% do %. W takiej
    // ścieżce przekaż plik jako jeden argument, bez interpretera poleceń.
    let prefix = if exe.contains('%') {
        "/usr/bin/env "
    } else {
        ""
    };
    format!(
        "[Desktop Entry]\nType=Application\nName=ICE-Wing\nCategories=Game;BoardGame;\n\
             Icon={APP_ID}\nStartupWMClass={APP_ID}\nExec={prefix}\"{exe}\"\nX-ICE-Wing-Portable={exe}\n"
    )
}

// Po przeniesieniu programu odświeżamy tylko wpis, który nadal w całości odpowiada
// naszemu szablonowi. Zmiana nawet samego Exec przez użytkownika ma pierwszeństwo.
fn install(data: &Path, exe: &Path) -> io::Result<()> {
    let entry = launcher(&quoted_path(exe)?);
    let applications = data.join("applications");
    let file = applications.join(format!("{APP_ID}.desktop"));
    if file.is_symlink() {
        return Ok(());
    }
    let existing = match fs::read_to_string(&file) {
        Ok(text) => {
            if text
                .lines()
                .next_back()
                .and_then(|line| line.strip_prefix("X-ICE-Wing-Portable="))
                .is_none_or(|path| text != launcher(path))
            {
                return Ok(());
            }
            Some(text)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };

    let icons = data.join("icons/hicolor/256x256/apps");
    fs::create_dir_all(&icons)?;
    match fs::File::create_new(icons.join(format!("{APP_ID}.png"))) {
        Ok(mut f) => f.write_all(ICON)?,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    if existing.is_none() {
        fs::create_dir_all(&applications)?;
        fs::File::create_new(file)?.write_all(entry.as_bytes())?;
    } else if existing.as_ref() != Some(&entry) {
        let tmp = file.with_extension(format!("tmp-{}", std::process::id()));
        fs::File::create_new(&tmp)?.write_all(entry.as_bytes())?;
        fs::rename(tmp, file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_launch_registers_the_program() {
        let exe = Path::new("/games/ICE-Wing");
        let args = Args::default();
        assert!(regular_launch(&args, exe));
        assert!(!regular_launch(
            &args,
            Path::new("/games/ICE-Wing.previous-0.2.0/ICE-Wing")
        ));
        for arg in ["--data-dir", "--screenshot", "--script", "--observe-save"] {
            let args = Args::parse([arg.to_string(), "example".into()]).unwrap();
            assert!(!regular_launch(&args, exe));
        }
    }

    #[test]
    fn quoted_executable_cannot_add_fields_or_arguments() {
        assert_eq!(
            quoted_path(Path::new("/My games/50% $\"\\")).unwrap(),
            r#"/My games/50%% \\$\\"\\\\"#
        );
        assert!(quoted_path(Path::new("/game\nExec=another")).is_err());
        assert!(launcher("/50%%").contains("Exec=/usr/bin/env \"/50%%\"\n"));
    }

    #[test]
    fn moved_program_updates_its_own_launcher_only() {
        let id = u64::from_le_bytes(icewing_net::random_bytes());
        let root = std::env::temp_dir().join(format!("icewing-desktop-{id}"));
        let file = root.join(format!("applications/{APP_ID}.desktop"));
        let icon = root.join(format!("icons/hicolor/256x256/apps/{APP_ID}.png"));
        let old = Path::new("/games/ICE-Wing");
        let new = Path::new("/new path/ICE-Wing");
        install(&root, old).unwrap();
        assert_eq!(fs::read(&icon).unwrap(), ICON);
        install(&root, new).unwrap();
        let entry = fs::read_to_string(&file).unwrap();
        assert!(entry.contains("Exec=\"/new path/ICE-Wing\"\n"));
        assert!(entry.contains(&format!("Icon={APP_ID}\n")));
        let edited = entry.replace("Exec=\"", "Exec=\"/custom");
        fs::write(&file, &edited).unwrap();
        fs::write(&icon, b"custom").unwrap();
        install(&root, old).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), edited);
        assert_eq!(fs::read(icon).unwrap(), b"custom");
        fs::remove_dir_all(root).unwrap();
    }
}
