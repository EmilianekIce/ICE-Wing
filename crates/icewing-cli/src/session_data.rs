//! Dane kart dla `host` i `join` (krok 8b.5): wersja z magazynu (`icewing-update`), wersja
//! z zapisu u hosta i ścieżka gościa (magazyn, potem YASB po SHA hosta, inaczej koniec).
//! Danych kart nie przesyłamy przez sesję.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use icewing_core::save::SaveFile;
use icewing_core::state::Digest;
use icewing_data::{Manifest, PackData};
use icewing_net::{DataVersion, Session, SquadVerifier};
use icewing_update::{Active, Store, StoreError, VersionInfo, hex_to_bytes, to_hex};

use crate::data_cmd::find_pack;

/// Limit czasu pobrania wersji hosta z YASB.
const FETCH_LIMIT: Duration = Duration::from_secs(10);

fn is_zero(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0)
}

fn hex_or_none(b: &[u8]) -> String {
    if is_zero(b) { "none".into() } else { to_hex(b) }
}

fn version_of(a: &Active) -> DataVersion {
    DataVersion {
        data_hash: a.data_hash,
        base_hash: a.base_hash,
        yasb_sha: a.yasb_sha,
    }
}

pub struct CliData {
    pub verifier: Option<SquadVerifier>,
    store: Option<Store>,
    store_dir: Option<PathBuf>,
    pack: Option<PathBuf>,
    pack_base: Option<Digest>,
    offline: bool,
    pub version: DataVersion,
    pub origin: String,
    /// Pobieranie wersji hosta w tle: wersja, wynik, start.
    fetch: Option<(DataVersion, FetchRx, Instant)>,
}

type FetchRx = Receiver<Result<VersionInfo, StoreError>>;

fn verifier(active: Active) -> Option<SquadVerifier> {
    let data = active.data?;
    Some(SquadVerifier::new(move |squad| {
        icewing_data::squad::matches_pack(squad, &data)
    }))
}

pub struct Options<'a> {
    pub pack: Option<&'a Path>,
    pub data_dir: Option<&'a Path>,
    pub no_pack: bool,
    pub offline: bool,
    pub load: Option<&'a SaveFile>,
}

impl CliData {
    /// Wersja na start sesji (bez sieci). Ostrzeżenia na stderr.
    pub fn open(o: &Options) -> Result<CliData, String> {
        let pack = if o.no_pack {
            None
        } else {
            match find_pack(o.pack) {
                Some(p) if p.join("manifest.json").is_file() => Some(p),
                Some(p) => return Err(format!("--pack {}: brak manifest.json", p.display())),
                None => None,
            }
        };
        let pack_base = pack.as_ref().and_then(|p| {
            let m: Manifest =
                serde_json::from_slice(&std::fs::read(p.join("manifest.json")).ok()?).ok()?;
            hex_to_bytes(m.base_hash.as_deref().unwrap_or(&m.data_hash))
        });
        let store_dir = o
            .data_dir
            .map(Path::to_path_buf)
            .or_else(icewing_update::default_dir);
        let mut store = match &store_dir {
            Some(d) => match Store::open(d) {
                Ok(s) => Some(s),
                Err(e) => {
                    eprintln!("[dane] magazyn {}: {e}", d.display());
                    None
                }
            },
            None => None,
        };
        let mut active = match (&mut store, &pack) {
            _ if o.no_pack => None,
            (Some(s), p) => Some(s.startup(p.as_deref())),
            (None, Some(p)) => {
                let d = PackData::load(p).map_err(|e| format!("{}: {e}", p.display()))?;
                let h = hex_to_bytes(&d.manifest.data_hash).unwrap_or([0; 32]);
                Some(Active {
                    data: Some(d),
                    data_hash: h,
                    base_hash: pack_base.unwrap_or(h),
                    yasb_sha: [0; 20],
                    info: None,
                    warnings: Vec::new(),
                })
            }
            (None, None) => None,
        };
        let (mut version, mut origin) = match &active {
            Some(a) => {
                for w in &a.warnings {
                    eprintln!("[dane] ostrzeżenie: {w}");
                }
                let origin = a
                    .info
                    .as_ref()
                    .map_or("pack", |i| i.origin.as_str())
                    .to_string();
                (version_of(a), origin)
            }
            None => (DataVersion::default(), "none".to_string()),
        };
        // Host przy wznowieniu: wersja z zapisu, jeśli jest w magazynie.
        if let Some(save) = o.load
            && save.data_hash != version.data_hash
        {
            let hex = to_hex(&save.data_hash);
            match store.as_mut().map(|s| s.activate(&hex)) {
                Some(Ok(a)) if !is_zero(&save.data_hash) => {
                    println!("[dane] wersja danych z zapisu: {hex}");
                    version = version_of(&a);
                    origin = a
                        .info
                        .as_ref()
                        .map_or("pack", |i| i.origin.as_str())
                        .to_string();
                    active = Some(a);
                }
                _ => eprintln!(
                    "[dane] zapis ma dane kart {}, których nie ma w magazynie; gram na bieżących",
                    hex_or_none(&save.data_hash)
                ),
            }
        }
        if let Some(s) = store.as_mut()
            && !is_zero(&version.data_hash)
        {
            let _ = s.touch(&to_hex(&version.data_hash));
        }
        Ok(CliData {
            verifier: active.and_then(verifier),
            store,
            store_dir,
            pack,
            pack_base,
            offline: o.offline,
            version,
            origin,
            fetch: None,
        })
    }

    /// Gość: host gra na wersji `need`. Magazyn, potem YASB po SHA, inaczej `data_unavailable`.
    pub fn on_needed(&mut self, session: &mut Session, need: DataVersion) {
        self.fetch = None;
        if is_zero(&need.data_hash) {
            println!("[dane] host gra bez danych kart; gramy bez nich");
            session.set_data([0; 32], [0; 32], [0; 20]);
            return;
        }
        let hex = to_hex(&need.data_hash);
        if let Some(s) = self.store.as_mut() {
            s.refresh();
            if s.version(&hex).is_some() {
                match s.activate(&hex) {
                    Ok(active) => {
                        println!("[dane] Using host's card data {hex} (z magazynu)");
                        session.set_verified_data(need, verifier(active));
                        return;
                    }
                    Err(e) => eprintln!("[dane] wersja {hex} z magazynu: {e}"),
                }
            }
        }
        let reason = if self.store.is_none() {
            Some("magazyn danych kart niedostępny".to_string())
        } else if is_zero(&need.yasb_sha) {
            Some("dane hosta nie mają warstwy YASB, a tej wersji nie ma w magazynie".into())
        } else if self.pack_base != Some(need.base_hash) {
            Some(format!(
                "host ma inną paczkę bazową ({}); potrzebna ta sama paczka co u hosta",
                hex_or_none(&need.base_hash)
            ))
        } else if self.offline {
            Some("--offline: bez pobierania z YASB, a wersji hosta nie ma w magazynie".into())
        } else {
            None
        };
        if let Some(r) = reason {
            session.data_unavailable(r);
            return;
        }
        let (Some(dir), Some(pack)) = (self.store_dir.clone(), self.pack.clone()) else {
            session.data_unavailable("brak magazynu albo paczki");
            return;
        };
        let sha = to_hex(&need.yasb_sha);
        println!("[dane] pobieram wersję hosta z YASB {sha} (limit 10 s)");
        let rx = icewing_update::spawn_fetch_exact(dir, pack, sha, hex, FETCH_LIMIT);
        self.fetch = Some((need, rx, Instant::now()));
    }

    /// Gość: wynik pobierania (bez czekania).
    pub fn poll(&mut self, session: &mut Session) {
        let Some((need, rx, started)) = &self.fetch else {
            return;
        };
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(StoreError::Io("wątek pobierania".into())),
        };
        let (need, took) = (*need, started.elapsed());
        self.fetch = None;
        match res {
            Ok(info) => {
                let active = self.store.as_mut().and_then(|s| {
                    s.refresh();
                    s.activate(&info.data_hash).ok()
                });
                let Some(check) = active.and_then(verifier) else {
                    session.data_unavailable("nie udało się aktywować danych hosta");
                    return;
                };
                println!(
                    "[dane] Using host's card data {} (YASB, origin={}, {} ms)",
                    info.data_hash,
                    info.origin.as_str(),
                    took.as_millis()
                );
                session.set_verified_data(need, Some(check));
            }
            Err(e) => session.data_unavailable(format!("pobranie wersji hosta z YASB: {e}")),
        }
    }
}
