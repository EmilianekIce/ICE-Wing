//! Sprawdzanie YASB (punkty 2-3 "Aktualizacji przy starcie") i ścieżka gościa (wersja hosta).

#[cfg(not(target_arch = "wasm32"))]
use crate::fetch::GithubFetcher;
use crate::fetch::{FetchError, Fetcher};
use crate::state::{OVERLAY_REVISION, Origin, VersionInfo};
use crate::store::{Store, StoreError, base_hash_of};
use crate::{is_hash, is_sha};
use icewing_data::PackData;
use icewing_data::overlay::{self, OverlayReport};
use icewing_data::yasb::{COMMON_FILE, EN_FILE};
use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::{path::PathBuf, sync::mpsc, time::Duration};

/// Wynik sprawdzenia `master` YASB.
#[derive(Clone, Debug)]
pub enum UpdateOutcome {
    /// `master` bez nowej treści (SHA znany albo treść jak w znanej wersji tej bazy).
    UpToDate { sha: String },
    /// Sprawdzenie pominięte (próg 10 minut, SHA odrzucony wcześniej, brak paczki...).
    Skipped(String),
    /// Nowa wersja zapisana w magazynie; przy następnym `startup` zostanie aktywna.
    NewVersion {
        sha: String,
        info: VersionInfo,
        report: Box<OverlayReport>,
    },
    /// Treść spod `sha` nie przeszła kontroli; SHA trafił do `rejected`.
    Rejected { sha: String, reason: String },
    /// Brak sieci, błąd albo przekroczony czas; magazyn bez zmian.
    Offline(String),
}

impl fmt::Display for UpdateOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateOutcome::UpToDate { sha } => write!(f, "UpToDate sha={sha}"),
            UpdateOutcome::Skipped(r) => write!(f, "Skipped: {r}"),
            UpdateOutcome::NewVersion { sha, info, report } => write!(
                f,
                "NewVersion sha={sha} data_hash={} xwa={} added_pilots={} changed_pilots={} \
                 added_upgrades={} changed_upgrades={}",
                info.data_hash,
                info.xwa_version.as_deref().unwrap_or("none"),
                report.added_pilots.len(),
                report.changed_pilots.len(),
                report.added_upgrades.len(),
                report.changed_upgrades.len()
            ),
            UpdateOutcome::Rejected { sha, reason } => {
                write!(f, "Rejected sha={sha} reason={reason}")
            }
            UpdateOutcome::Offline(r) => write!(f, "Offline: {r}"),
        }
    }
}

fn fetch_pair(f: &dyn Fetcher, sha: &str) -> Result<(Vec<u8>, Vec<u8>), FetchError> {
    Ok((f.file(sha, COMMON_FILE)?, f.file(sha, EN_FILE)?))
}

/// Sprawdza `master` YASB i przy nowej treści buduje wersję (blokujące, z siecią).
///
/// `base` to warstwa bazowa bieżącej paczki (`PackData::load(pack)`), nie dane efektywne.
/// Kolejność: próg [`Store::min_check_interval`] od ostatniego udanego sprawdzenia; SHA
/// `master`; SHA znany (`head_sha` z wersją tej bazy) -> `UpToDate`, odrzucony -> `Skipped`;
/// pobranie obu plików; treść jak w znanej wersji tej bazy -> tylko `head_sha`; inaczej
/// parser, nakładka, kontrola i zapis. Błąd sieci w dowolnym kroku: `Offline`, magazyn bez zmian.
pub fn check_now(store: &mut Store, base: &PackData, f: &dyn Fetcher) -> UpdateOutcome {
    store.refresh();
    let now = store.now();
    if let Some(t) = store.state().last_check
        && now >= t
        && now - t < store.min_check_interval()
    {
        return UpdateOutcome::Skipped(format!(
            "sprawdzono {} s temu (head {})",
            now - t,
            store.state().head_sha.as_deref().unwrap_or("none")
        ));
    }
    let sha = match f.head_sha() {
        Ok(s) if is_sha(&s) => s,
        Ok(s) => return UpdateOutcome::Offline(format!("zły SHA master '{s}'")),
        Err(e) => return UpdateOutcome::Offline(e.to_string()),
    };
    let bh = base_hash_of(base);
    let st = store.state();
    // Wersja `host` się nie liczy: start jej sam nie wybiera, więc treść `master` równa wersji
    // hosta daje własną wersję (ten sam folder, pochodzenie zmienione na `github`).
    let has_content = |c: &Option<String>| {
        c.is_some()
            && st.versions.iter().any(|v| {
                v.base_hash == bh
                    && v.yasb_content_hash == *c
                    && v.origin != Origin::Host
                    && v.overlay_revision == OVERLAY_REVISION
            })
    };
    if st.head_sha.as_deref() == Some(sha.as_str()) && has_content(&st.head_content) {
        return finish(store, now, None, UpdateOutcome::UpToDate { sha });
    }
    if st.rejected.contains(&sha) {
        return finish(
            store,
            now,
            None,
            UpdateOutcome::Skipped(format!("SHA {sha} odrzucony wcześniej")),
        );
    }
    let (common, en) = match fetch_pair(f, &sha) {
        Ok(p) => p,
        Err(e) => return UpdateOutcome::Offline(e.to_string()),
    };
    let content = Some(overlay::yasb_content_hash(&common, &en));
    if has_content(&content) {
        let head = Some((sha.clone(), content));
        return finish(store, now, head, UpdateOutcome::UpToDate { sha });
    }
    match store.build_from_yasb(base, &sha, &common, &en, Origin::Github) {
        Ok((info, report)) => {
            let head = Some((sha.clone(), info.yasb_content_hash.clone()));
            finish(
                store,
                now,
                head,
                UpdateOutcome::NewVersion {
                    sha,
                    info,
                    report: Box::new(report),
                },
            )
        }
        Err(StoreError::Rejected(reason)) => {
            let s = sha.clone();
            if let Err(w) = store.update_state(|st, _| {
                st.rejected.push(s);
                st.last_check = Some(now);
            }) {
                return UpdateOutcome::Skipped(format!("zapis stanu: {w}"));
            }
            UpdateOutcome::Rejected { sha, reason }
        }
        Err(e) => UpdateOutcome::Skipped(format!("zapis wersji: {e}")),
    }
}

/// Zapisuje `last_check` (i nowy `head`) po udanym sprawdzeniu.
fn finish(
    store: &mut Store,
    now: u64,
    head: Option<(String, Option<String>)>,
    out: UpdateOutcome,
) -> UpdateOutcome {
    let r = store.update_state(|st, _| {
        st.last_check = Some(now);
        if let Some((sha, content)) = head {
            st.head_sha = Some(sha);
            st.head_content = content;
        }
    });
    match r {
        Ok(()) => out,
        Err(e) => UpdateOutcome::Skipped(format!("zapis stanu: {e}")),
    }
}

/// Ścieżka gościa: dokładnie wersja hosta (`expected_hash`) z YASB spod `sha` nałożonego na
/// `base` (wołający sprawdza, że `base_hash` hosta jest równy bazie gościa). Najpierw magazyn;
/// wynik spoza magazynu liczy się tylko przy równym skrócie i dopiero wtedy jest zapisany
/// (pochodzenie `host`). Limit czasu daje `Fetcher` (np. `GithubFetcher::with_limit(10 s)`).
pub fn fetch_exact(
    store: &mut Store,
    base: &PackData,
    f: &dyn Fetcher,
    sha: &str,
    expected_hash: &str,
) -> Result<VersionInfo, StoreError> {
    if !is_sha(sha) {
        return Err(StoreError::Invalid(format!("zły SHA YASB '{sha}'")));
    }
    if !is_hash(expected_hash) {
        return Err(StoreError::Invalid(format!("zły skrót '{expected_hash}'")));
    }
    store.refresh();
    if store.version(expected_hash).is_some() && store.load(expected_hash).is_ok() {
        let _ = store.touch(expected_hash);
        return store
            .version(expected_hash)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(expected_hash.into()));
    }
    let (common, en) = fetch_pair(f, sha).map_err(StoreError::Fetch)?;
    let b = store.build(base, sha, &common, &en, Origin::Host)?;
    if b.info.data_hash != expected_hash {
        return Err(StoreError::HashMismatch {
            expected: expected_hash.into(),
            actual: b.info.data_hash,
        });
    }
    let info = store.write_version(&b.data, None, b.info)?;
    store.write_sources(sha, &common, &en)?;
    Ok(info)
}

/// Wątek tła: własny `Store` na `dir`, baza z `pack`, [`check_now`] z [`GithubFetcher`].
/// Wynik odbiera wątek główny (`try_recv` co klatkę).
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_check(dir: PathBuf, pack: PathBuf) -> mpsc::Receiver<UpdateOutcome> {
    spawn_check_with(dir, pack, GithubFetcher::new())
}

/// [`spawn_check`] z własnym źródłem (atrapa w testach).
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_check_with<F: Fetcher + Send + 'static>(
    dir: PathBuf,
    pack: PathBuf,
    fetcher: F,
) -> mpsc::Receiver<UpdateOutcome> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("icewing-update".into())
        .spawn(move || {
            let out = (|| {
                let mut store =
                    Store::open(&dir).map_err(|e| format!("magazyn {}: {e}", dir.display()))?;
                let base =
                    PackData::load(&pack).map_err(|e| format!("paczka {}: {e}", pack.display()))?;
                Ok::<_, String>(check_now(&mut store, &base, &fetcher))
            })()
            .unwrap_or_else(UpdateOutcome::Skipped);
            let _ = tx.send(out);
        });
    if let Err(e) = spawned {
        let (tx2, rx2) = mpsc::channel();
        let _ = tx2.send(UpdateOutcome::Skipped(format!("wątek: {e}")));
        return rx2;
    }
    rx
}

/// Wątek tła dla gościa: [`fetch_exact`] z [`GithubFetcher::with_limit`].
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_fetch_exact(
    dir: PathBuf,
    pack: PathBuf,
    sha: String,
    expected_hash: String,
    limit: Duration,
) -> mpsc::Receiver<Result<VersionInfo, StoreError>> {
    spawn_fetch_exact_with(dir, pack, sha, expected_hash, move || {
        GithubFetcher::with_limit(limit)
    })
}

/// [`spawn_fetch_exact`] z własnym źródłem. `make` tworzy je w wątku tła (żeby limit czasu
/// `GithubFetcher::with_limit` liczył się od startu pobierania).
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_fetch_exact_with<F: Fetcher, M: FnOnce() -> F + Send + 'static>(
    dir: PathBuf,
    pack: PathBuf,
    sha: String,
    expected_hash: String,
    make: M,
) -> mpsc::Receiver<Result<VersionInfo, StoreError>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("icewing-fetch-exact".into())
        .spawn(move || {
            let out = (|| {
                let mut store = Store::open(&dir).map_err(|e| StoreError::Io(e.to_string()))?;
                let base = PackData::load(&pack)?;
                let f = make();
                fetch_exact(&mut store, &base, &f, &sha, &expected_hash)
            })();
            let _ = tx.send(out);
        });
    if let Err(e) = spawned {
        let (tx2, rx2) = mpsc::channel();
        let _ = tx2.send(Err(StoreError::Io(format!("wątek: {e}"))));
        return rx2;
    }
    rx
}
