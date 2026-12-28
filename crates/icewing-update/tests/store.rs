//! Magazyn wersji i aktualizator (PLAN.md, krok 8b.3, kryterium (1)). Bez sieci: atrapa
//! `Fetcher` i folder tymczasowy. Fikstury syntetyczne z `icewing-data\tests\fixtures`.

use icewing_data::overlay::{self, SanityLimits};
use icewing_data::yasb::{self, COMMON_FILE, EN_FILE};
use icewing_data::{PackData, YasbInfo, read_data_files, to_json_bytes};
use icewing_update::{
    FetchError, Fetcher, Origin, STATE_FILE, Store, StoreError, UpdateOutcome, check_now,
    fetch_exact, hex_to_bytes, to_hex,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures")
}

/// Folder tymczasowy kasowany po teście.
struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Tmp {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "icewing-update-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn yasb_files() -> (Vec<u8>, Vec<u8>) {
    let d = fixtures().join("yasb");
    (
        std::fs::read(d.join(COMMON_FILE)).unwrap(),
        std::fs::read(d.join(EN_FILE)).unwrap(),
    )
}

/// Wariant treści YASB (inny tekst ulepszenia), żeby powstała inna wersja danych.
fn yasb_variant(tag: &str) -> (Vec<u8>, Vec<u8>) {
    let (c, e) = yasb_files();
    let e = String::from_utf8(e)
        .unwrap()
        .replace("YASB coil text.", &format!("YASB coil text {tag}."));
    (c, e.into_bytes())
}

/// Paczka w układzie po kroku 8b.2: `data\` (baza bez YASB), `yasb\<sha>\` i `manifest.yasb`
/// z `effective_hash` policzonym tak jak `build-data` (nakładka w pamięci).
/// Zwraca (folder paczki, effective_hash).
fn make_pack(root: &Path, with_snapshot: bool) -> (PathBuf, String) {
    let pack = root.join("pack");
    let files = read_data_files(&fixtures().join("pack/data")).unwrap();
    for (rel, bytes) in &files {
        let p = pack.join("data").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    let base = PackData::load(&fixtures().join("pack")).unwrap();
    let mut manifest = base.manifest.clone();
    manifest.base_hash = Some(manifest.data_hash.clone());
    let mut effective = manifest.data_hash.clone();
    if with_snapshot {
        let (c, e) = yasb_files();
        let cards = yasb::parse(
            std::str::from_utf8(&c).unwrap(),
            std::str::from_utf8(&e).unwrap(),
        )
        .unwrap();
        let (out, rep) = overlay::apply(&base, &cards);
        assert!(rep.failed.is_none());
        effective = out.manifest.data_hash.clone();
        manifest.yasb = Some(YasbInfo {
            sha: SHA_A.into(),
            content_hash: overlay::yasb_content_hash(&c, &e),
            xwa_version: yasb::xwa_version(std::str::from_utf8(&e).unwrap()),
            effective_hash: Some(effective.clone()),
        });
        let y = pack.join("yasb").join(SHA_A);
        std::fs::create_dir_all(&y).unwrap();
        std::fs::write(y.join(COMMON_FILE), &c).unwrap();
        std::fs::write(y.join(EN_FILE), &e).unwrap();
        std::fs::write(y.join("LICENSE"), b"MIT (fikstura)\n").unwrap();
    }
    std::fs::write(pack.join("manifest.json"), to_json_bytes(&manifest)).unwrap();
    (pack, effective)
}

/// Progi dopasowane do małej fikstury (4 piloci, 3 ulepszenia).
fn small_limits() -> SanityLimits {
    SanityLimits {
        min_pilots: 3,
        min_upgrades: 2,
        min_percent_of_previous: 90,
    }
}

fn open(dir: &Path) -> Store {
    let mut s = Store::open(dir).unwrap();
    s.set_limits(small_limits());
    s.set_min_check_interval(0);
    s
}

/// Atrapa źródła: SHA `master` i pliki po (sha, nazwa); liczy wywołania `file`.
struct Mock {
    head: Result<String, FetchError>,
    files: BTreeMap<(String, String), Vec<u8>>,
    file_calls: Mutex<Vec<String>>,
}

impl Mock {
    fn new(head: &str) -> Mock {
        Mock {
            head: Ok(head.into()),
            files: BTreeMap::new(),
            file_calls: Mutex::new(Vec::new()),
        }
    }
    fn with(mut self, sha: &str, (c, e): (Vec<u8>, Vec<u8>)) -> Mock {
        self.files.insert((sha.into(), COMMON_FILE.into()), c);
        self.files.insert((sha.into(), EN_FILE.into()), e);
        self
    }
    fn calls(&self) -> usize {
        self.file_calls.lock().unwrap().len()
    }
}

impl Fetcher for Mock {
    fn head_sha(&self) -> Result<String, FetchError> {
        self.head.clone()
    }
    fn file(&self, sha: &str, name: &str) -> Result<Vec<u8>, FetchError> {
        self.file_calls
            .lock()
            .unwrap()
            .push(format!("{sha}/{name}"));
        self.files
            .get(&(sha.to_string(), name.to_string()))
            .cloned()
            .ok_or(FetchError::Status(404))
    }
}

/// Zawartość folderu (ścieżki i treści) do porównania "magazyn bez zmian".
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn base(pack: &Path) -> PackData {
    PackData::load(pack).unwrap()
}

#[test]
fn read_only_web_bundle_matches_desktop_without_mutating_sources() {
    for with_snapshot in [true, false] {
        let tmp = Tmp::new("web-bundle");
        let (pack, effective) = make_pack(&tmp.0, with_snapshot);
        let before = snapshot(&pack);
        let web = Store::from_bundle(&pack).unwrap();
        let desktop = open(&tmp.0.join("store")).startup(Some(&pack));
        assert_eq!(to_hex(&web.data_hash), effective);
        assert_eq!(web.data_hash, desktop.data_hash);
        assert_eq!(web.base_hash, desktop.base_hash);
        assert_eq!(web.yasb_sha, desktop.yasb_sha);
        assert_eq!(snapshot(&pack), before);
        if with_snapshot {
            std::fs::write(pack.join("yasb").join(SHA_A).join(EN_FILE), b"changed").unwrap();
            assert!(matches!(
                Store::from_bundle(&pack),
                Err(StoreError::Rejected(_))
            ));
        }
    }
}

#[test]
fn first_start_offline_gives_bundled_with_effective_hash() {
    let t = Tmp::new("bundled");
    let (pack, effective) = make_pack(t.path(), true);
    let mut store = open(&t.path().join("ds"));
    let a = store.startup(Some(&pack));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let info = a.info.clone().expect("wersja w magazynie");
    assert_eq!(info.origin, Origin::Bundled);
    assert_eq!(a.data_hash_hex(), effective);
    assert_eq!(info.data_hash, effective);
    assert_eq!(a.yasb_sha, hex_to_bytes::<20>(SHA_A).unwrap());
    let b = base(&pack);
    assert_eq!(to_hex(&a.base_hash), b.manifest.data_hash);
    assert_eq!(info.xwa_version.as_deref(), Some("50P-2.1.1"));
    // Dane efektywne mają tekst z YASB.
    let data = a.data.as_ref().unwrap();
    assert_eq!(data.manifest.data_hash, effective);
    assert_eq!(store.active(), Some(effective.as_str()));
    // Wersja z magazynu daje się wczytać, a drugi start nie tworzy nowej.
    assert!(store.load(&effective).is_ok());
    let a2 = store.startup(Some(&pack));
    assert_eq!(a2.data_hash_hex(), effective);
    assert_eq!(store.versions().len(), 1);
}

#[test]
fn yasb_links_only_accept_the_active_snapshot() {
    let t = Tmp::new("yasb-links");
    let (pack, _) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    let mut data = store.startup(Some(&pack)).data.unwrap();
    assert!(Store::yasb_links(&data, None, Some(&pack)).is_ok());

    let dir = ds.join("yasb").join(SHA_A);
    std::fs::create_dir_all(&dir).unwrap();
    let (common, en) = yasb_files();
    std::fs::write(dir.join(COMMON_FILE), &common).unwrap();
    std::fs::write(dir.join(EN_FILE), en).unwrap();
    assert!(Store::yasb_links(&data, Some(&ds), None).is_ok());

    // Prawidłowe źródła o innej treści pod tym samym SHA nie pasują do wersji kart.
    std::fs::write(dir.join(EN_FILE), yasb_variant("other").1).unwrap();
    let path = ds.to_string_lossy();
    assert!(
        Store::yasb_links(&data, Some(&ds), None)
            .is_err_and(|e| e.contains("XWS") && !e.contains(path.as_ref()))
    );
    assert!(Store::yasb_links(&data, Some(&ds), Some(&pack)).is_ok());

    // Nawet jeśli taka ścieżka prowadzi do właściwej migawki, nie jest to SHA.
    data.manifest.yasb.as_mut().unwrap().sha = format!("../yasb/{SHA_A}");
    assert!(Store::yasb_links(&data, None, Some(&pack)).is_err());

    std::fs::write(dir.join(EN_FILE), [0xff]).unwrap();
    let info = data.manifest.yasb.as_mut().unwrap();
    info.sha = SHA_A.into();
    info.content_hash = overlay::yasb_content_hash(&common, &[0xff]);
    assert!(Store::yasb_links(&data, Some(&ds), None).is_err());
    data.manifest.yasb = None;
    assert!(Store::yasb_links(&data, None, Some(&pack)).is_err());
}

#[test]
fn older_overlay_is_rebuilt_from_local_sources_but_pinned_data_stays_intact() {
    let t = Tmp::new("overlay");
    let (pack, bundled) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    store.startup(Some(&pack));
    let (c, e) = yasb_variant("v2");
    let mock = Mock::new(SHA_B).with(SHA_B, (c.clone(), e.clone()));
    let UpdateOutcome::NewVersion { info, .. } = check_now(&mut store, &base(&pack), &mock) else {
        panic!("brak wersji");
    };
    // Odtwarzamy stary indeks bez wersji nakładki. Dla tej samej treści
    // źródeł stary kod dawał inne dane (tu symulowane zestawem bundled).
    let file = ds.join(STATE_FILE);
    let mut state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let versions = state["versions"].as_array_mut().unwrap();
    versions.retain(|v| v["data_hash"] == bundled);
    let old = &mut versions[0];
    old.as_object_mut().unwrap().remove("overlay_revision");
    old["origin"] = "github".into();
    old["yasb_sha"] = SHA_B.into();
    old["yasb_content_hash"] = overlay::yasb_content_hash(&c, &e).into();
    state["pinned"] = bundled.clone().into();
    std::fs::write(&file, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut again = open(&ds);
    assert_eq!(again.startup(Some(&pack)).data_hash_hex(), bundled);
    again.pin(None).unwrap();
    let updated = again.startup(Some(&pack));
    assert!(updated.warnings.is_empty(), "{:?}", updated.warnings);
    assert_eq!(updated.data_hash_hex(), info.data_hash);
    assert_eq!(again.startup(Some(&pack)).data_hash_hex(), info.data_hash);
    assert!(again.load(&bundled).is_ok());
    assert_eq!(mock.calls(), 2);
}

#[test]
fn pack_without_snapshot_is_base_only_and_no_pack_is_empty() {
    let t = Tmp::new("baseonly");
    let (pack, effective) = make_pack(t.path(), false);
    let mut store = open(&t.path().join("ds"));
    let a = store.startup(Some(&pack));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    assert_eq!(a.data_hash_hex(), effective);
    assert_eq!(a.base_hash, a.data_hash);
    assert_eq!(a.yasb_sha, [0; 20]);
    assert_eq!(a.info.as_ref().unwrap().yasb_sha, None);

    let none = store.startup(None);
    assert!(none.data.is_none());
    assert_eq!(none.data_hash, [0; 32]);
}

#[test]
fn new_sha_with_new_content_becomes_active_after_restart() {
    let t = Tmp::new("newver");
    let (pack, effective) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    store.set_now(Some(1_000));
    store.startup(Some(&pack));
    let mock = Mock::new(SHA_B).with(SHA_B, yasb_variant("v2"));
    store.set_now(Some(2_000));
    let out = check_now(&mut store, &base(&pack), &mock);
    let UpdateOutcome::NewVersion { sha, info, report } = out else {
        panic!("{out}");
    };
    assert_eq!(sha, SHA_B);
    assert_eq!(info.origin, Origin::Github);
    assert_ne!(info.data_hash, effective);
    assert!(
        report.changed_upgrades.iter().any(|u| u == "boostcoil"),
        "{report:?}"
    );
    assert!(ds.join("yasb").join(SHA_B).join(COMMON_FILE).is_file());
    assert_eq!(store.state().head_sha.as_deref(), Some(SHA_B));

    // Nowy proces: ponowny start wybiera nową wersję.
    let mut again = open(&ds);
    let a = again.startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), info.data_hash);
    assert_eq!(a.info.unwrap().origin, Origin::Github);
    assert_eq!(a.yasb_sha, hex_to_bytes::<20>(SHA_B).unwrap());

    // Ten sam SHA drugi raz: bez pobierania.
    let n = mock.calls();
    let out = check_now(&mut again, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::UpToDate { .. }), "{out}");
    assert_eq!(mock.calls(), n);
}

#[test]
fn new_sha_with_same_content_creates_no_version() {
    let t = Tmp::new("samecontent");
    let (pack, _) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    store.startup(Some(&pack));
    let mock = Mock::new(SHA_C).with(SHA_C, yasb_files());
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(
        matches!(&out, UpdateOutcome::UpToDate { sha } if sha == SHA_C),
        "{out}"
    );
    assert_eq!(store.versions().len(), 1);
    assert_eq!(store.state().head_sha.as_deref(), Some(SHA_C));
    assert!(!ds.join("yasb").join(SHA_C).exists());
    // Znany SHA: drugie sprawdzenie nic nie pobiera.
    let n = mock.calls();
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::UpToDate { .. }), "{out}");
    assert_eq!(mock.calls(), n);
}

#[test]
fn content_below_limits_is_rejected_and_not_fetched_again() {
    let t = Tmp::new("rejected");
    let (pack, effective) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = Store::open(&ds).unwrap(); // progi domyślne: 400 pilotów, 300 ulepszeń
    store.set_min_check_interval(0);
    let a = store.startup(Some(&pack)); // `bundled` bez progów
    assert_eq!(a.data_hash_hex(), effective);
    let mock = Mock::new(SHA_B).with(SHA_B, yasb_variant("small"));
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(
        matches!(&out, UpdateOutcome::Rejected { sha, .. } if sha == SHA_B),
        "{out}"
    );
    assert_eq!(store.state().rejected, vec![SHA_B.to_string()]);
    assert_eq!(store.versions().len(), 1);
    let n = mock.calls();
    assert_eq!(n, 2);
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::Skipped(_)), "{out}");
    assert_eq!(mock.calls(), n);
    // Aktywna zostaje stara wersja.
    let a = open(&ds).startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), effective);
}

#[test]
fn fetcher_error_is_offline_and_leaves_store_unchanged() {
    let t = Tmp::new("offline");
    let (pack, _) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    store.startup(Some(&pack));
    let before = snapshot(&ds);

    let mut mock = Mock::new(SHA_B);
    mock.head = Err(FetchError::Network("brak sieci".into()));
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::Offline(_)), "{out}");
    assert_eq!(snapshot(&ds), before);

    // SHA jest, ale plików nie ma (404): też Offline i bez zmian.
    let mock = Mock::new(SHA_B);
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::Offline(_)), "{out}");
    assert_eq!(snapshot(&ds), before);
}

#[test]
fn check_is_throttled_to_ten_minutes() {
    let t = Tmp::new("throttle");
    let (pack, _) = make_pack(t.path(), true);
    let mut store = Store::open(&t.path().join("ds")).unwrap();
    store.set_limits(small_limits());
    store.startup(Some(&pack));
    let mock = Mock::new(SHA_C).with(SHA_C, yasb_files());
    store.set_now(Some(10_000));
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::UpToDate { .. }), "{out}");
    store.set_now(Some(10_000 + 599));
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::Skipped(_)), "{out}");
    store.set_now(Some(10_000 + 600));
    let out = check_now(&mut store, &base(&pack), &mock);
    assert!(matches!(out, UpdateOutcome::UpToDate { .. }), "{out}");
}

#[test]
fn install_bundle_checks_hash() {
    let t = Tmp::new("bundle");
    let (pack, effective) = make_pack(t.path(), true);
    let mut host = open(&t.path().join("host"));
    host.startup(Some(&pack));
    let bytes = host.bundle(&effective).unwrap();

    let mut guest = open(&t.path().join("guest"));
    let wrong = "0".repeat(63) + "1";
    let err = guest.install_bundle(&bytes, &wrong).unwrap_err();
    assert!(matches!(err, StoreError::Bundle(_)), "{err}");
    let mut bad = bytes.clone();
    let n = bad.len();
    bad[n - 3] ^= 0x55;
    assert!(guest.install_bundle(&bad, &effective).is_err());
    assert!(guest.versions().is_empty());

    let info = guest.install_bundle(&bytes, &effective).unwrap();
    assert_eq!(info.origin, Origin::Host);
    assert_eq!(info.data_hash, effective);
    assert_eq!(info.yasb_sha.as_deref(), Some(SHA_A));
    assert!(guest.load(&effective).is_ok());
    // Wersja hosta nie jest wybierana sama przy starcie bez paczki, ale da się ją aktywować.
    assert!(guest.startup(None).data.is_none());
    let a = guest.activate(&effective).unwrap();
    assert_eq!(a.data_hash_hex(), effective);
}

#[test]
fn fetch_exact_takes_host_version_only_with_equal_hash() {
    let t = Tmp::new("exact");
    let (pack, _) = make_pack(t.path(), true);
    // Host ma nowszą wersję z GitHuba.
    let mut host = open(&t.path().join("host"));
    host.startup(Some(&pack));
    let mock = Mock::new(SHA_B).with(SHA_B, yasb_variant("host"));
    let UpdateOutcome::NewVersion { info: hv, .. } = check_now(&mut host, &base(&pack), &mock)
    else {
        panic!("host bez nowej wersji");
    };

    let gds = t.path().join("guest");
    let mut guest = open(&gds);
    guest.startup(Some(&pack));
    // Zły skrót oczekiwany: błąd i nic nie zapisane.
    let wrong = "1".repeat(64);
    let err = fetch_exact(&mut guest, &base(&pack), &mock, SHA_B, &wrong).unwrap_err();
    assert!(matches!(err, StoreError::HashMismatch { .. }), "{err}");
    assert_eq!(guest.versions().len(), 1);
    assert!(!gds.join("yasb").join(SHA_B).exists());

    let got = fetch_exact(&mut guest, &base(&pack), &mock, SHA_B, &hv.data_hash).unwrap();
    assert_eq!(got.data_hash, hv.data_hash);
    assert_eq!(got.origin, Origin::Host);
    assert!(guest.load(&hv.data_hash).is_ok());
    // Drugi raz z magazynu, bez pobierania.
    let n = mock.calls();
    fetch_exact(&mut guest, &base(&pack), &mock, SHA_B, &hv.data_hash).unwrap();
    assert_eq!(mock.calls(), n);
    // Po sesji gość wraca do własnej wersji (host nie jest wybierany przy starcie).
    let a = guest.startup(Some(&pack));
    assert_eq!(a.info.unwrap().origin, Origin::Bundled);

    // Błąd sieci: Fetch.
    let mut off = Mock::new(SHA_C);
    off.head = Err(FetchError::Timeout);
    let err = fetch_exact(&mut guest, &base(&pack), &off, SHA_C, &wrong).unwrap_err();
    assert!(matches!(err, StoreError::Fetch(_)), "{err}");
}

#[test]
fn cleanup_keeps_active_pinned_and_ten_recent() {
    let t = Tmp::new("cleanup");
    let (pack, effective) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    let mut store = open(&ds);
    store.set_now(Some(1_000));
    store.startup(Some(&pack)); // aktywna: bundled, najstarsza
    let b = base(&pack);
    let mut made = Vec::new();
    for i in 0..13u64 {
        store.set_now(Some(2_000 + i));
        let sha = format!("{:040x}", 0xd000 + i);
        let (c, e) = yasb_variant(&format!("n{i}"));
        let (info, _) = store
            .build_from_yasb(&b, &sha, &c, &e, Origin::Github)
            .unwrap();
        made.push(info);
    }
    store.pin(Some(&made[0].data_hash)).unwrap();
    store.set_now(Some(3_000));
    let removed = store.cleanup().unwrap();
    assert_eq!(removed, 2);
    let have: Vec<&str> = store
        .versions()
        .iter()
        .map(|v| v.data_hash.as_str())
        .collect();
    assert_eq!(have.len(), 12);
    assert!(have.contains(&effective.as_str()), "aktywna");
    assert!(have.contains(&made[0].data_hash.as_str()), "przypięta");
    for (i, m) in made.iter().enumerate() {
        let kept = have.contains(&m.data_hash.as_str());
        assert_eq!(kept, i == 0 || i >= 3, "wersja {i}");
        assert_eq!(ds.join("versions").join(&m.data_hash).is_dir(), kept);
        let sha = m.yasb_sha.as_ref().unwrap();
        assert_eq!(ds.join("yasb").join(sha).is_dir(), kept, "yasb {i}");
    }
    // Przypięta wygrywa przy starcie.
    let a = open(&ds).startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), made[0].data_hash);
    store.pin(None).unwrap();
    assert!(store.pin(Some(&"e".repeat(64))).is_err());
}

#[test]
fn two_stores_on_one_folder_writing_the_same_version() {
    let t = Tmp::new("twostores");
    let (pack, _) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    open(&ds).startup(Some(&pack));
    let b = base(&pack);
    let (c, e) = yasb_variant("race");
    let barrier = std::sync::Barrier::new(4);
    let results: Vec<_> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut st = open(&ds);
                    barrier.wait();
                    st.build_from_yasb(&b, SHA_B, &c, &e, Origin::Github)
                        .map(|(i, _)| i.data_hash)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let first = results[0].as_ref().unwrap().clone();
    for r in &results {
        assert_eq!(r.as_ref().unwrap(), &first);
    }
    let store = open(&ds);
    assert_eq!(store.versions().len(), 2);
    assert!(store.load(&first).is_ok());
    // Bez pozostałości tymczasowych.
    let leftovers: Vec<String> = std::fs::read_dir(ds.join("versions"))
        .unwrap()
        .chain(std::fs::read_dir(ds.join("yasb")).unwrap())
        .chain(std::fs::read_dir(&ds).unwrap())
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let st: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ds.join(STATE_FILE)).unwrap()).unwrap();
    assert_eq!(st["versions"].as_array().unwrap().len(), 2);
}

#[test]
fn broken_state_is_rebuilt_and_bad_version_folder_removed() {
    let t = Tmp::new("broken");
    let (pack, effective) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    open(&ds).startup(Some(&pack));
    std::fs::write(ds.join(STATE_FILE), b"{ to nie jest json").unwrap();
    // Kopia wersji pod cudzą nazwą: skrót się nie zgadza, folder ma zniknąć.
    let fake = "f".repeat(64);
    let src = ds.join("versions").join(&effective);
    let dst = ds.join("versions").join(&fake);
    for f in read_data_files(&src.join("data")).unwrap() {
        let p = dst.join("data").join(&f.0);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, f.1).unwrap();
    }
    std::fs::copy(src.join("manifest.json"), dst.join("manifest.json")).unwrap();

    let mut store = open(&ds);
    assert_eq!(store.versions().len(), 1);
    assert_eq!(store.versions()[0].data_hash, effective);
    assert!(!dst.exists());
    let a = store.startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), effective);

    // Uszkodzony plik w wersji: start ją kasuje i buduje od nowa z migawki.
    let pilots = src.join("data").join("pilots.json");
    std::fs::write(&pilots, b"[]\n").unwrap();
    let a = open(&ds).startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), effective);
    assert!(
        a.warnings.iter().any(|w| w.contains("uszkodzona")),
        "{:?}",
        a.warnings
    );
    assert!(open(&ds).load(&effective).is_ok());
}

#[test]
fn spawn_check_reports_through_channel() {
    let t = Tmp::new("spawn");
    let (pack, _) = make_pack(t.path(), true);
    let ds = t.path().join("ds");
    open(&ds).startup(Some(&pack));
    let mock = Mock::new(SHA_C).with(SHA_C, yasb_files());
    let rx = icewing_update::spawn_check_with(ds.clone(), pack.clone(), mock);
    let out = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(matches!(out, UpdateOutcome::UpToDate { .. }), "{out}");
    // Główny wątek widzi zmianę po `refresh`.
    let mut store = Store::open(&ds).unwrap();
    store.refresh();
    assert_eq!(store.state().head_sha.as_deref(), Some(SHA_C));
}

#[test]
fn master_equal_to_host_version_becomes_own_version() {
    let t = Tmp::new("hostmaster");
    let (pack, _) = make_pack(t.path(), true);
    let mut host = open(&t.path().join("host"));
    host.startup(Some(&pack));
    let mock = Mock::new(SHA_B).with(SHA_B, yasb_variant("m"));
    let UpdateOutcome::NewVersion { info: hv, .. } = check_now(&mut host, &base(&pack), &mock)
    else {
        panic!("host bez nowej wersji");
    };
    let mut guest = open(&t.path().join("guest"));
    guest.startup(Some(&pack));
    fetch_exact(&mut guest, &base(&pack), &mock, SHA_B, &hv.data_hash).unwrap();
    // Własne sprawdzenie widzi ten sam `master`: wersja przechodzi na `github` i jest aktywna.
    let out = check_now(&mut guest, &base(&pack), &mock);
    let UpdateOutcome::NewVersion { info, .. } = out else {
        panic!("{out}");
    };
    assert_eq!(info.data_hash, hv.data_hash);
    assert_eq!(info.origin, Origin::Github);
    assert_eq!(guest.versions().len(), 2);
    let a = guest.startup(Some(&pack));
    assert_eq!(a.data_hash_hex(), hv.data_hash);
}
