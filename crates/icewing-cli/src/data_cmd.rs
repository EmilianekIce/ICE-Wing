//! `icewing-cli data ...`: magazyn wersji danych kart i sprawdzanie YASB (`icewing-update`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use icewing_data::PackData;
use icewing_update::{GithubFetcher, Store, UpdateOutcome, check_now, format_time};

const USAGE: &str = "\
Użycie:
  icewing-cli data status                  wersja aktywna (start bez sieci)
  icewing-cli data check                   sprawdza master YASB (z siecią, co najwyżej co 10 min)
  icewing-cli data list                    wersje w magazynie (* aktywna, P przypięta)
  icewing-cli data pin <hash|none>         przypina wersję (początek skrótu, min. 6 znaków)
  icewing-cli data export-bundle <hash> <plik>   blok danych wersji

Opcje:
  --pack <folder>       paczka (domyślnie: pack\\ w bieżącym folderze, obok exe,
                        %APPDATA%\\ICE-Wing\\packs\\default)
  --data-dir <folder>   magazyn (domyślnie ICEWING_DATA_DIR albo %APPDATA%\\ICE-Wing\\data)
  --offline             bez żadnego połączenia sieciowego";

struct Args {
    cmd: String,
    rest: Vec<String>,
    pack: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    offline: bool,
}

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        cmd: String::new(),
        rest: Vec::new(),
        pack: None,
        data_dir: None,
        offline: false,
    };
    while let Some(s) = it.next() {
        match s.as_str() {
            "--pack" => a.pack = Some(it.next().ok_or("--pack wymaga folderu")?.into()),
            "--data-dir" => a.data_dir = Some(it.next().ok_or("--data-dir wymaga folderu")?.into()),
            "--offline" => a.offline = true,
            "-h" | "--help" => return Err(String::new()),
            o if o.starts_with("--") => return Err(format!("nieznana opcja {o}")),
            _ if a.cmd.is_empty() => a.cmd = s,
            _ => a.rest.push(s),
        }
    }
    if a.cmd.is_empty() {
        return Err("brak polecenia".into());
    }
    Ok(a)
}

/// Paczka: `--pack`, `pack\` w bieżącym folderze, obok exe, `%APPDATA%\ICE-Wing\packs\default`.
pub(crate) fn find_pack(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    let mut cands = vec![PathBuf::from("pack")];
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        cands.push(d.join("pack"));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        cands.push(
            PathBuf::from(a)
                .join("ICE-Wing")
                .join("packs")
                .join("default"),
        );
    }
    cands
        .into_iter()
        .find(|p| p.join("manifest.json").is_file())
}

fn or_none(s: Option<&str>) -> &str {
    s.unwrap_or("none")
}

fn short(s: &str) -> &str {
    &s[..s.len().min(12)]
}

pub fn run(args: impl Iterator<Item = String>) -> ExitCode {
    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}\n");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match exec(&a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("błąd: {e}");
            ExitCode::FAILURE
        }
    }
}

fn exec(a: &Args) -> Result<(), String> {
    let dir = a
        .data_dir
        .clone()
        .or_else(icewing_update::default_dir)
        .ok_or("nie ustalono folderu magazynu; podaj --data-dir")?;
    let mut store = Store::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let pack = find_pack(a.pack.as_deref());
    match a.cmd.as_str() {
        "status" => {
            startup(&mut store, pack.as_deref());
            Ok(())
        }
        "check" => {
            startup(&mut store, pack.as_deref());
            let out = if a.offline {
                UpdateOutcome::Skipped("--offline: sprawdzanie wyłączone".into())
            } else if let Some(p) = &pack {
                let base = PackData::load(p).map_err(|e| format!("{}: {e}", p.display()))?;
                check_now(&mut store, &base, &GithubFetcher::new())
            } else {
                UpdateOutcome::Skipped("brak paczki".into())
            };
            let master = match &out {
                UpdateOutcome::UpToDate { sha }
                | UpdateOutcome::NewVersion { sha, .. }
                | UpdateOutcome::Rejected { sha, .. } => Some(sha.as_str()),
                _ => None,
            };
            if let Some(m) = master {
                println!("master={m}");
            } else {
                println!(
                    "master={} (ostatnio znany)",
                    or_none(store.state().head_sha.as_deref())
                );
            }
            println!("check: {out}");
            if let UpdateOutcome::NewVersion { report, .. } = &out {
                for w in &report.warnings {
                    eprintln!("ostrzeżenie nakładki: {w}");
                }
                println!("nowa wersja będzie aktywna od następnego startu (poza grą)");
            }
            Ok(())
        }
        "list" => {
            startup(&mut store, pack.as_deref());
            let active = store.active().map(str::to_string);
            let pinned = store.state().pinned.clone();
            let mut v = store.versions().to_vec();
            v.sort_by_key(|i| std::cmp::Reverse(i.created));
            for i in &v {
                let mark_a = if active.as_deref() == Some(&i.data_hash) {
                    '*'
                } else {
                    ' '
                };
                let mark_p = if pinned.as_deref() == Some(&i.data_hash) {
                    'P'
                } else {
                    ' '
                };
                println!(
                    "{mark_a}{mark_p} {} origin={} yasb={} xwa={} created={} last_used={}",
                    i.data_hash,
                    i.origin.as_str(),
                    i.yasb_sha.as_deref().map(short).unwrap_or("none"),
                    or_none(i.xwa_version.as_deref()),
                    format_time(i.created),
                    format_time(i.last_used)
                );
            }
            if v.is_empty() {
                println!("(magazyn pusty)");
            }
            Ok(())
        }
        "pin" => {
            let h = a.rest.first().ok_or("pin wymaga skrótu albo none")?;
            if h == "none" {
                store.pin(None).map_err(|e| e.to_string())?;
                println!("pinned=none");
            } else {
                let full = store
                    .resolve(h)
                    .map(|v| v.data_hash.clone())
                    .ok_or_else(|| format!("brak jednoznacznej wersji '{h}'"))?;
                store.pin(Some(&full)).map_err(|e| e.to_string())?;
                println!("pinned={full}");
            }
            Ok(())
        }
        "export-bundle" => {
            let (Some(h), Some(out)) = (a.rest.first(), a.rest.get(1)) else {
                return Err("export-bundle wymaga <hash> <plik>".into());
            };
            let full = store
                .resolve(h)
                .map(|v| v.data_hash.clone())
                .ok_or_else(|| format!("brak jednoznacznej wersji '{h}'"))?;
            let bytes = store.bundle(&full).map_err(|e| e.to_string())?;
            std::fs::write(out, &bytes).map_err(|e| format!("{out}: {e}"))?;
            println!("export-bundle: {full} -> {out} ({} B)", bytes.len());
            Ok(())
        }
        o => Err(format!("nieznane polecenie data {o}\n\n{USAGE}")),
    }
}

/// `Store::startup` i linia `active=... base=... yasb=... xwa=... origin=...`.
fn startup(store: &mut Store, pack: Option<&Path>) {
    let a = store.startup(pack);
    for w in &a.warnings {
        eprintln!("ostrzeżenie: {w}");
    }
    let none_if_zero = |b: &[u8]| {
        if b.iter().all(|x| *x == 0) {
            "none".to_string()
        } else {
            icewing_update::to_hex(b)
        }
    };
    let xwa = a
        .data
        .as_ref()
        .and_then(|d| d.manifest.yasb.as_ref())
        .and_then(|y| y.xwa_version.clone());
    let origin = match (&a.info, &a.data) {
        (Some(i), _) => i.origin.as_str(),
        (None, Some(_)) => "unsaved",
        (None, None) => "none",
    };
    println!(
        "active={} base={} yasb={} xwa={} origin={origin}",
        none_if_zero(&a.data_hash),
        none_if_zero(&a.base_hash),
        none_if_zero(&a.yasb_sha),
        or_none(xwa.as_deref()),
    );
}
