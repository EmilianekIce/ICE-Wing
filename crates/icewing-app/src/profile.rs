//! Folder danych gracza: stałe klucze endpointu, autozapisy i sekrety.
//!
//! Domyślnie `%APPDATA%\ICE-Wing\` (na innych systemach `$HOME/.icewing`), zmiana przez
//! `--data-dir`. Układ:
//! - `host.key`, `guest.key`: 32 losowe bajty, klucze endpointu iroh. Stały klucz gościa
//!   jest konieczny, żeby po restarcie programu host przyjął go z powrotem (host przyjmuje
//!   tylko `EndpointId` pierwszego gościa). Osobne pliki dla ról, żeby host i gość na jednym
//!   komputerze miały różne `EndpointId`.
//! - `saves\host-<game_id>.icesave`: autozapis partii hosta (wczytywany z ekranu startowego).
//! - `saves\guest-v<format>-<id hosta>.icesave`: autozapis gościa; dołączenie z ticketu tego samego
//!   hosta wczytuje go, więc gość po restarcie dostaje tylko brakujące wpisy (`LogTail`).
//! - `*.icesecret` obok każdego zapisu: własne nonce tarcz i ziarna rzutów.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use icewing_core::{save::SAVE_FORMAT, state::GameId};
use icewing_net::random_bytes;

/// Rola, dla której trzymamy klucz endpointu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRole {
    Host,
    Guest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub dir: PathBuf,
}

/// Zapis partii hosta na liście `Continue` ekranu startowego.
#[derive(Debug, Clone)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Tekst hex (64 znaki) -> 32 bajty.
#[cfg(test)]
pub fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

impl Profile {
    /// `explicit` (z `--data-dir`) albo folder domyślny.
    pub fn new(explicit: Option<&Path>) -> Self {
        let dir = match explicit {
            Some(p) => p.to_path_buf(),
            None => match std::env::var_os("APPDATA") {
                Some(a) => PathBuf::from(a).join("ICE-Wing"),
                None => std::env::var_os("HOME")
                    .map(|h| PathBuf::from(h).join(".icewing"))
                    .unwrap_or_else(|| PathBuf::from("icewing-data")),
            },
        };
        Self {
            dir: std::path::absolute(&dir).unwrap_or(dir),
        }
    }

    pub fn saves_dir(&self) -> PathBuf {
        self.dir.join("saves")
    }

    /// Stały klucz endpointu dla roli; tworzony przy pierwszym użyciu.
    pub fn key(&self, role: KeyRole) -> Result<[u8; 32], String> {
        let path = self.dir.join(match role {
            KeyRole::Host => "host.key",
            KeyRole::Guest => "guest.key",
        });
        match std::fs::read(&path) {
            Ok(b) => b
                .try_into()
                .map_err(|_| format!("{}: key must be 32 bytes", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(&self.dir)
                    .map_err(|e| format!("{}: {e}", self.dir.display()))?;
                let key: [u8; 32] = random_bytes();
                std::fs::write(&path, key).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(key)
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Autozapis nowej partii hosta.
    pub fn host_save(&self, game_id: GameId) -> PathBuf {
        self.saves_dir()
            .join(format!("host-{}.icesave", hex(&game_id.0[..8])))
    }

    /// Autozapis gościa dla hosta o danym `EndpointId` (tekst, np. z `fmt_short`).
    pub fn guest_save(&self, host_id: &str) -> PathBuf {
        self.guest_save_for(host_id, SAVE_FORMAT)
    }

    pub fn guest_save_for(&self, host_id: &str, format: u16) -> PathBuf {
        let safe: String = host_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(32)
            .collect();
        // The same endpoint can host incompatible releases. Keep the save,
        // its private sidecar and the observer names separate across upgrades.
        self.saves_dir()
            .join(format!("guest-v{format}-{safe}.icesave"))
    }

    /// Zapisy partii hosta, od najnowszego.
    pub fn host_saves(&self) -> Vec<SaveEntry> {
        let Ok(rd) = std::fs::read_dir(self.saves_dir()) else {
            return Vec::new();
        };
        let mut out: Vec<SaveEntry> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "icesave")
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("host-"))
            })
            .map(|path| SaveEntry {
                modified: std::fs::metadata(&path).and_then(|m| m.modified()).ok(),
                path,
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.modified));
        out
    }
}

/// Plik sekretów obok zapisu.
pub fn secrets_path(save: &Path) -> PathBuf {
    save.with_extension("icesecret")
}

/// Opublikuj pełny plik bez zastępowania istniejącego zapisu. Dowiązanie
/// dotyczy wyłącznie nowej kopii w tym samym katalogu, nigdy oryginału.
fn publish_copy(
    target: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = target.with_file_name(format!(".migration-{}.tmp", hex(&random_bytes::<16>())));
    let mut file = std::fs::File::create_new(&tmp)?;
    let written = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    // rename może nadpisać plik utworzony przez drugą instancję gry.
    let result = written.and_then(|()| std::fs::hard_link(&tmp, target));
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Kopiuj zapis i prywatne pliki razem. Oryginały mają pozostać dostępne
/// dla 0.3.1, a nowa wersja musi móc odsłonić tarcze z poprzedniej.
pub fn copy_save_set(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Wykryj konflikt przed dodaniem sekretów do cudzego zapisu. Po przerwaniu
    // migracji można podjąć ją od pierwszego brakującego pliku.
    let mut missing = Vec::new();
    for extension in ["icesecret", "iceplayers", "icesave"] {
        let from = source.with_extension(extension);
        if extension != "icesave" && !from.try_exists()? {
            continue;
        }
        let to = target.with_extension(extension);
        let data = std::fs::read(from)?;
        if !to.try_exists()? {
            missing.push((to, data));
        } else if std::fs::read(&to)? != data {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
    }
    // Najpierw pliki towarzyszące. Zapis jest widoczny jako ostatni.
    for (to, data) in missing {
        publish_copy(&to, |file| file.write_all(&data))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_stable_and_distinct_per_role() {
        let dir =
            std::env::temp_dir().join(format!("icewing-profile-{}", hex(&random_bytes::<8>())));
        let p = Profile::new(Some(&dir));
        let h1 = p.key(KeyRole::Host).unwrap();
        let g1 = p.key(KeyRole::Guest).unwrap();
        assert_ne!(h1, g1);
        assert_eq!(p.key(KeyRole::Host).unwrap(), h1);
        assert_eq!(p.key(KeyRole::Guest).unwrap(), g1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interrupted_copy_leaves_no_partial_save_and_can_resume_after_sidecars() {
        use std::io::Write;
        let dir =
            std::env::temp_dir().join(format!("icewing-interrupted-{}", hex(&random_bytes::<8>())));
        std::fs::create_dir(&dir).unwrap();
        let old = dir.join("old.icesave");
        let new = dir.join("new.icesave");
        std::fs::write(&old, b"complete").unwrap();
        std::fs::write(secrets_path(&old), b"secret").unwrap();
        std::fs::write(secrets_path(&new), b"secret").unwrap();
        let result = publish_copy(&new, |file| {
            file.write_all(b"partial")?;
            assert!(!new.exists());
            Err(std::io::Error::other("interrupted"))
        });
        assert!(result.is_err());
        assert!(!new.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        copy_save_set(&old, &new).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"complete");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        assert!(publish_copy(&new, |f| f.write_all(b"other")).is_err());
        assert_eq!(std::fs::read(&new).unwrap(), b"complete");
        std::fs::remove_file(secrets_path(&new)).unwrap();
        std::fs::write(&new, b"continued").unwrap();
        assert!(copy_save_set(&old, &new).is_err());
        assert!(!secrets_path(&new).exists());
        assert_eq!(std::fs::read(&old).unwrap(), b"complete");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_keeps_old_guest_files_and_private_choices() {
        let dir =
            std::env::temp_dir().join(format!("icewing-migrate-{}", hex(&random_bytes::<8>())));
        let p = Profile::new(Some(&dir));
        std::fs::create_dir_all(p.saves_dir()).unwrap();
        let old = p.guest_save_for("a1b2c3", 25);
        let new = p.guest_save("a1b2c3");
        for ext in ["icesave", "icesecret", "iceplayers"] {
            std::fs::write(old.with_extension(ext), ext).unwrap();
        }
        copy_save_set(&old, &new).unwrap();
        for ext in ["icesave", "icesecret", "iceplayers"] {
            assert_eq!(
                std::fs::read(new.with_extension(ext)).unwrap(),
                ext.as_bytes()
            );
            assert_eq!(
                std::fs::read(old.with_extension(ext)).unwrap(),
                ext.as_bytes()
            );
        }
        std::fs::write(&new, b"continued").unwrap();
        assert!(copy_save_set(&old, &new).is_err());
        assert_eq!(std::fs::read(&new).unwrap(), b"continued");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guest_does_not_replace_pre_upgrade_files_for_the_same_host() {
        let directory =
            std::env::temp_dir().join(format!("icewing-upgrade-{}", hex(&random_bytes::<8>())));
        let p = Profile::new(Some(&directory));
        std::fs::create_dir_all(p.saves_dir()).unwrap();
        let old = p.saves_dir().join("guest-a1b2c3.icesave");
        let current = p.guest_save("a1b2c3");
        for extension in ["icesave", "icesecret", "iceplayers"] {
            let previous = old.with_extension(extension);
            std::fs::write(&previous, b"old").unwrap();
            std::fs::write(current.with_extension(extension), b"new").unwrap();
            assert_eq!(std::fs::read(previous).unwrap(), b"old");
            assert_eq!(
                std::fs::read(p.guest_save("a1b2c3").with_extension(extension)).unwrap(),
                b"new"
            );
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn save_names() {
        let p = Profile::new(Some(Path::new("x")));
        let s = p.host_save(GameId([0xab; 16]));
        assert!(s.ends_with("saves/host-abababababababab.icesave"));
        let guest = p.guest_save("a1b2/c3");
        assert!(guest.ends_with(format!("saves/guest-v{SAVE_FORMAT}-a1b2c3.icesave")));
        assert_eq!(
            secrets_path(&s).extension().and_then(|e| e.to_str()),
            Some("icesecret")
        );
        assert_eq!(parse_hex32(&hex(&[7u8; 32])), Some([7u8; 32]));
        assert_eq!(parse_hex32("zz"), None);
    }
}
