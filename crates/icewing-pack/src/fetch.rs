//! `icewing-pack fetch`: pobiera archiwa zip źródeł otwartych z GitHuba (bez gita)
//! i rozpakowuje je do `<dir>\<nazwa>\` (bez folderu najwyższego poziomu z archiwum),
//! a pliki danych YASB spod jednego commitu (domyślnie bieżący `master`) do
//! `<dir>\yasb\<sha40>\`.

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub struct Source {
    pub name: &'static str,
    pub repo: &'static str,
    pub branch: &'static str,
}

/// xwing-data2 ma tylko gałąź `master`; xwing-points ma `main` (docs\sources.md).
pub const SOURCES: &[Source] = &[
    Source {
        name: "xwing-data2",
        repo: "xwingtmg/xwing-data2",
        branch: "master",
    },
    Source {
        name: "xwing-points",
        repo: "eirikmun/xwing-points",
        branch: "main",
    },
];

/// YASB 2.5 (`raithos/xwing`, MIT): pliki danych kart pobierane pojedynczo spod konkretnego
/// commitu (repo ma też kod strony i grafiki, więc archiwum byłoby zbędnie duże).
pub const YASB_REPO: &str = "raithos/xwing";
/// Gałąź, której bieżący commit `fetch` bierze, gdy nie podano `--yasb-rev`.
pub const YASB_BRANCH: &str = "master";
/// (ścieżka w repo, nazwa pliku w `<dir>\yasb\<sha40>\`). `LICENSE` (MIT) musi jechać z plikami.
pub const YASB_FILES: &[(&str, &str)] = &[
    (
        "coffeescripts/content/cards-common.coffee",
        "cards-common.coffee",
    ),
    ("coffeescripts/content/cards-en.coffee", "cards-en.coffee"),
    ("LICENSE", "LICENSE"),
];
/// Limit pojedynczego pliku YASB (jak w aktualizatorze aplikacji, PLAN.md "Bezpieczeństwo").
const MAX_YASB_FILE: u64 = 4 * 1024 * 1024;

const MAX_ZIP: u64 = 64 * 1024 * 1024;
const MAX_ENTRY: u64 = 32 * 1024 * 1024;

/// Zapisywane obok rozpakowanych plików; trafia do `manifest.json`.
#[derive(Serialize, Deserialize, Default)]
pub struct SourceStamp {
    pub url: String,
    /// Commit z komentarza archiwum GitHuba (YASB: commit, spod którego pobrano pliki).
    pub commit: Option<String>,
    /// Data commita (ISO 8601), jeśli dało się ją ustalić (YASB: API GitHuba, bez gwarancji).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Czas pobrania (UTC, ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched: Option<String>,
}

pub const STAMP_FILE: &str = ".icewing-source.json";

pub fn read_stamp(dir: &Path) -> Option<SourceStamp> {
    let bytes = std::fs::read(dir.join(STAMP_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

impl Source {
    pub fn zip_url(&self) -> String {
        format!(
            "https://github.com/{}/archive/refs/heads/{}.zip",
            self.repo, self.branch
        )
    }
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    download_with(url, None, MAX_ZIP)
}

fn download_with(url: &str, accept: Option<&str>, limit: u64) -> Result<Vec<u8>, String> {
    let mut req = ureq::get(url).header("User-Agent", "icewing-pack");
    if let Some(a) = accept {
        req = req.header("Accept", a);
    }
    let mut resp = req.call().map_err(|e| format!("{url}: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

/// Pełny SHA commita: 40 znaków `[0-9a-f]`.
pub fn is_sha40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// SHA gałęzi z odpowiedzi `info/refs?service=git-upload-pack` (linie pkt-line
/// `<4 hex długości><40 hex> refs/heads/<gałąź>`; pierwsza linia ma po `\0` listę możliwości).
pub fn sha_from_info_refs(body: &[u8], branch: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let want = format!(" refs/heads/{branch}");
    for line in text.split('\n') {
        let line = line.split('\0').next().unwrap_or("");
        let Some(head) = line.strip_suffix(want.as_str()) else {
            continue;
        };
        if head.len() >= 40 {
            let sha = &head[head.len() - 40..];
            if is_sha40(sha) {
                return Some(sha.to_string());
            }
        }
    }
    None
}

/// Bieżący commit gałęzi YASB: najpierw `info/refs` (poza limitem API), zapasowo API GitHuba.
fn yasb_head() -> Result<String, String> {
    let refs = format!("https://github.com/{YASB_REPO}.git/info/refs?service=git-upload-pack");
    let first = download_with(&refs, None, 4 * 1024 * 1024).and_then(|b| {
        sha_from_info_refs(&b, YASB_BRANCH)
            .ok_or_else(|| format!("{refs}: brak refs/heads/{YASB_BRANCH}"))
    });
    match first {
        Ok(sha) => Ok(sha),
        Err(e) => {
            eprintln!("fetch: {e}; próba przez API");
            let api = format!("https://api.github.com/repos/{YASB_REPO}/commits/{YASB_BRANCH}");
            let b = download_with(&api, Some("application/vnd.github.sha"), 1024)?;
            let sha = String::from_utf8_lossy(&b).trim().to_string();
            if is_sha40(&sha) {
                Ok(sha)
            } else {
                Err(format!("{api}: odpowiedź nie jest SHA"))
            }
        }
    }
}

/// Data commita z API GitHuba (`commit.committer.date`); brak przy błędzie (np. limit API).
fn yasb_commit_date(sha: &str) -> Option<String> {
    let api = format!("https://api.github.com/repos/{YASB_REPO}/commits/{sha}");
    let b = download_with(&api, Some("application/vnd.github+json"), 8 * 1024 * 1024).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
    v.pointer("/commit/committer/date")?
        .as_str()
        .map(str::to_string)
}

/// Ścieżka wpisu bez pierwszego składnika (`repo-branch/`); `None` dla samego folderu głównego.
fn strip_top(p: &Path) -> Option<PathBuf> {
    let mut comps = p.components();
    match comps.next() {
        Some(Component::Normal(_)) => {}
        _ => return None,
    }
    let rest: PathBuf = comps.collect();
    if rest.as_os_str().is_empty() {
        None
    } else {
        Some(rest)
    }
}

pub fn extract(zip_bytes: &[u8], dest: &Path) -> Result<Option<String>, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let comment = String::from_utf8_lossy(archive.comment())
        .trim()
        .to_string();
    if dest.exists() {
        std::fs::remove_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name() else {
            return Err(format!("niebezpieczna ścieżka w archiwum (wpis {i})"));
        };
        let Some(rel) = strip_top(&name) else {
            continue;
        };
        let out = dest.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            continue;
        }
        if entry.size() > MAX_ENTRY {
            return Err(format!(
                "{}: plik za duży ({} B)",
                rel.display(),
                entry.size()
            ));
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut buf = Vec::new();
        entry
            .by_ref()
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("{}: {e}", rel.display()))?;
        std::fs::write(&out, buf).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    let commit =
        (comment.len() == 40 && comment.bytes().all(|b| b.is_ascii_hexdigit())).then_some(comment);
    Ok(commit)
}

/// `yasb_rev`: SHA commita YASB; `None` to bieżący `master`.
pub fn run(dir: &Path, yasb_rev: Option<&str>) -> Result<(), String> {
    let yasb_sha = match yasb_rev {
        Some(r) if is_sha40(r) => r.to_string(),
        Some(r) => {
            return Err(format!(
                "--yasb-rev: oczekiwany pełny SHA (40 znaków hex, małe litery), jest '{r}'"
            ));
        }
        None => yasb_head()?,
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for s in SOURCES {
        let url = s.zip_url();
        println!("fetch: {url}");
        let bytes = download(&url)?;
        let zip_path = dir.join(format!("{}-{}.zip", s.name, s.branch));
        std::fs::write(&zip_path, &bytes).map_err(|e| format!("{}: {e}", zip_path.display()))?;
        let dest = dir.join(s.name);
        let commit = extract(&bytes, &dest)?;
        let stamp = SourceStamp {
            url: format!("https://github.com/{}", s.repo),
            commit: commit.clone(),
            date: None,
            fetched: Some(crate::build::now_utc()),
        };
        let json = serde_json::to_string_pretty(&stamp).map_err(|e| e.to_string())?;
        std::fs::write(dest.join(STAMP_FILE), json + "\n").map_err(|e| e.to_string())?;
        println!(
            "fetch: {} -> {} ({} B, commit {})",
            s.name,
            dest.display(),
            bytes.len(),
            commit.as_deref().unwrap_or("?")
        );
    }
    fetch_yasb(&dir.join("yasb"), &yasb_sha)
}

/// Pobiera pliki YASB do `<root>\<sha40>\` i zapisuje znacznik w obu folderach; znacznik
/// w `<root>` wskazuje ostatnio pobrany commit (domyślne źródło `build-data`).
fn fetch_yasb(root: &Path, sha: &str) -> Result<(), String> {
    let dest = root.join(sha);
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    for (path, file) in YASB_FILES {
        let url = format!("https://raw.githubusercontent.com/{YASB_REPO}/{sha}/{path}");
        println!("fetch: {url}");
        let bytes = download_with(&url, None, MAX_YASB_FILE)?;
        let out = dest.join(file);
        std::fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
        println!("fetch: yasb/{sha}/{file} ({} B)", bytes.len());
    }
    let stamp = SourceStamp {
        url: format!("https://github.com/{YASB_REPO}"),
        commit: Some(sha.to_string()),
        date: yasb_commit_date(sha),
        fetched: Some(crate::build::now_utc()),
    };
    println!(
        "fetch: yasb commit {sha} ({})",
        stamp.date.as_deref().unwrap_or("data nieznana")
    );
    let json = serde_json::to_string_pretty(&stamp).map_err(|e| e.to_string())? + "\n";
    std::fs::write(dest.join(STAMP_FILE), &json).map_err(|e| e.to_string())?;
    std::fs::write(root.join(STAMP_FILE), &json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_refs_master() {
        let a = "0123456789abcdef0123456789abcdef01234567";
        let b = "89abcdef0123456789abcdef0123456789abcdef";
        let body = format!(
            "001e# service=git-upload-pack\n0000015b{a} HEAD\0multi_ack thin-pack\n003f{b} refs/heads/master\n003e{a} refs/heads/mastery\n0000"
        );
        assert_eq!(
            sha_from_info_refs(body.as_bytes(), "master").as_deref(),
            Some(b)
        );
        assert_eq!(sha_from_info_refs(body.as_bytes(), "dev"), None);
        assert!(is_sha40(a));
        assert!(!is_sha40("0123"));
        assert!(!is_sha40(&a.to_uppercase()));
    }
}
