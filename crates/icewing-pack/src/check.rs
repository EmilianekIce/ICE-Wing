//! `icewing-pack check-pack <pack>`: kontrola gotowej paczki tak, jak wczyta ją aplikacja.
//!
//! 1. `PackData::load` (format, `data_hash` równy skrótowi plików, walidacja, aliasy).
//! 2. `to_files(load(pack))` bajt w bajt równe plikom `pack\data\` (wspólny pisarz).
//! 3. `base_hash` w manifeście równy `data_hash` (w paczce `data\` to warstwa bazowa).
//! 4. Gdy manifest ma `yasb`: migawka `pack\yasb\<sha>\` z `LICENSE`, skrót treści równy
//!    `yasb.content_hash`, a `overlay::apply(baza, migawka)` daje `yasb.effective_hash`.

use crate::fetch;
use crate::yasbsrc;
use icewing_data as d;
use icewing_data::overlay;
use std::path::Path;

/// Wynik kontroli (do wypisania).
#[derive(Debug)]
pub struct Checked {
    pub data_hash: String,
    pub files: usize,
    /// `Some(effective_hash)`, gdy paczka ma migawkę YASB.
    pub effective_hash: Option<String>,
    pub yasb_sha: Option<String>,
}

pub fn check(pack_dir: &Path) -> Result<Checked, String> {
    let pack = d::PackData::load(pack_dir).map_err(|e| format!("wczytanie paczki: {e}"))?;
    let disk = d::read_data_files(&pack_dir.join("data")).map_err(|e| e.to_string())?;
    let mem = pack.to_files();
    if mem != disk {
        let mut diff = Vec::new();
        for k in disk.keys().chain(mem.keys()) {
            if disk.get(k) != mem.get(k) && !diff.contains(k) {
                diff.push(k.clone());
            }
        }
        return Err(format!(
            "to_files(load(paczka)) różne od plików data\\: {}",
            diff.join(", ")
        ));
    }
    let m = &pack.manifest;
    if let Some(b) = &m.base_hash
        && *b != m.data_hash
    {
        return Err(format!(
            "manifest: base_hash {b} różny od data_hash {} (data\\ ma być warstwą bazową)",
            m.data_hash
        ));
    }
    let yasb_root = pack_dir.join("yasb");
    let mut out = Checked {
        data_hash: m.data_hash.clone(),
        files: disk.len(),
        effective_hash: None,
        yasb_sha: None,
    };
    let Some(y) = &m.yasb else {
        if yasb_root.exists() {
            return Err(format!(
                "{}: migawka YASB bez wpisu `yasb` w manifeście",
                yasb_root.display()
            ));
        }
        return Ok(out);
    };
    if !fetch::is_sha40(&y.sha) {
        return Err(format!("manifest.yasb.sha '{}' nie jest pełnym SHA", y.sha));
    }
    let dir = yasb_root.join(&y.sha);
    let mut files = Vec::new();
    for f in yasbsrc::SNAPSHOT_FILES {
        let p = dir.join(f);
        files.push(std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    let ch = overlay::yasb_content_hash(&files[0], &files[1]);
    if ch != y.content_hash {
        return Err(format!(
            "migawka {}: skrót treści {ch}, w manifeście {}",
            dir.display(),
            y.content_hash
        ));
    }
    let cards = yasbsrc::parse_files(&files[0], &files[1])?;
    if cards.xwa_version != y.xwa_version {
        return Err(format!(
            "wersja XWA migawki {:?}, w manifeście {:?}",
            cards.xwa_version, y.xwa_version
        ));
    }
    let (eff, rep) = overlay::apply(&pack, &cards);
    if let Some(e) = rep.failed {
        return Err(format!("nakładka na migawce: {e}"));
    }
    let want = y
        .effective_hash
        .as_deref()
        .ok_or("manifest.yasb bez effective_hash")?;
    if eff.manifest.data_hash != want {
        return Err(format!(
            "skrót danych efektywnych {} różny od manifest.yasb.effective_hash {want}",
            eff.manifest.data_hash
        ));
    }
    let extra: Vec<String> = std::fs::read_dir(&yasb_root)
        .map_err(|e| format!("{}: {e}", yasb_root.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| *n != y.sha)
        .collect();
    if !extra.is_empty() {
        return Err(format!(
            "{}: nadmiarowe wpisy {}",
            yasb_root.display(),
            extra.join(", ")
        ));
    }
    out.effective_hash = Some(eff.manifest.data_hash);
    out.yasb_sha = Some(y.sha.clone());
    Ok(out)
}

pub fn run(pack_dir: &Path) -> Result<(), String> {
    let c = check(pack_dir)?;
    println!(
        "check-pack: {} plików data\\ zgodnych z to_files(load), data_hash (baza) {}",
        c.files, c.data_hash
    );
    match (&c.yasb_sha, &c.effective_hash) {
        (Some(s), Some(e)) => {
            println!("check-pack: migawka YASB {s}, skrót danych efektywnych {e}")
        }
        _ => println!("check-pack: paczka bez migawki YASB"),
    }
    Ok(())
}

/// Dane efektywne paczki: baza z `data\`, a gdy manifest ma `yasb`, nakładka migawki z
/// `yasb\<sha>\` (to samo, co widzi aplikacja). Bez pełnej kontroli jak w [`check`].
pub fn effective(pack_dir: &Path) -> Result<d::PackData, String> {
    let pack = d::PackData::load(pack_dir).map_err(|e| format!("wczytanie paczki: {e}"))?;
    let Some(y) = &pack.manifest.yasb else {
        return Ok(pack);
    };
    let dir = pack_dir.join("yasb").join(&y.sha);
    let mut files = Vec::new();
    for f in yasbsrc::SNAPSHOT_FILES {
        let p = dir.join(f);
        files.push(std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    let cards = yasbsrc::parse_files(&files[0], &files[1])?;
    let (eff, rep) = overlay::apply(&pack, &cards);
    match rep.failed {
        Some(e) => Err(format!("nakładka na migawce: {e}")),
        None => Ok(eff),
    }
}
