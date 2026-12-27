//! Zasoby dopisane do PE lub ELF przez docs/scripts/portable.py.
//! Profil, zapisy i klucze nigdy nie trafiają do archiwum.
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek};
use std::path::{Component, Path, PathBuf};

pub fn unpack(profile: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let exe = File::open(std::env::current_exe()?)?;
    extract(BufReader::new(exe), &profile.join("bundles"))
}

fn extract(source: impl Read + Seek, root: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut zip = zip::ZipArchive::new(source)?;
    let id = std::str::from_utf8(zip.comment())?
        .strip_prefix("ICE-Wing-")
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Invalid ICE-Wing bundle")?;
    let dir = root.join(id);
    fs::create_dir_all(&dir)?;
    // Dwa okna mogą wystartować równocześnie. Po przerwaniu kopiowania
    // kolejne uruchomienie dokończy tylko brakujące lub niepełne pliki.
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".lock"))?;
    lock.lock()?;
    let staging = dir.join(".partial");
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        let name = entry.enclosed_name().ok_or("Invalid bundle path")?;
        if !name.components().all(|c| matches!(c, Component::Normal(_)))
            || entry.is_symlink()
            || name.starts_with(".partial")
            || name.starts_with(".lock")
        {
            return Err("Invalid ICE-Wing resource".into());
        }
        let path = dir.join(name);
        let size = entry.size();
        drop(entry);
        if path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == size)
        {
            continue;
        }
        fs::create_dir_all(path.parent().ok_or("Missing directory")?)?;
        let mut file = zip.by_index(i)?;
        if io::copy(&mut file, &mut File::create(&staging)?)? != size {
            return Err("Incomplete ICE-Wing resource".into());
        }
        fs::rename(&staging, path)?;
    }
    let pack = dir.join("pack");
    if !pack.join("manifest.json").is_file() || !pack.join("media/index.json").is_file() {
        return Err("Missing ICE-Wing data or media".into());
    }
    Ok(pack)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    fn bundle(extra: &str) -> Cursor<Vec<u8>> {
        let mut data = Cursor::new(Vec::new());
        data.write_all(b"ICE-Wing executable stub").unwrap();
        let mut zip = zip::ZipWriter::new(data);
        zip.set_comment(format!("ICE-Wing-{}", "a".repeat(64)))
            .unwrap();
        for name in ["pack/manifest.json", "pack/media/index.json", extra] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"{}").unwrap();
        }
        zip.finish().unwrap()
    }

    #[test]
    fn repairs_incomplete_cache_and_rejects_parent_paths() {
        let id = u64::from_le_bytes(icewing_net::random_bytes());
        let root = std::env::temp_dir().join(format!("icewing-portable-{id}"));
        let zip = bundle("pack/data/test.json");
        let pack = extract(zip.clone(), &root).unwrap();
        let path = pack.join("data/test.json");
        fs::write(&path, b"{").unwrap();
        fs::remove_file(pack.join("media/index.json")).unwrap();
        assert_eq!(extract(zip, &root).unwrap(), pack);
        assert_eq!(fs::read(path).unwrap(), b"{}");
        assert!(extract(bundle("../outside"), &root).is_err());
        assert!(!root.join("outside").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
