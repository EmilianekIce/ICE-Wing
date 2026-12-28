use crate::record;
use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};
use wasm_bindgen::prelude::*;
use web_sys::Storage;
use web_time::{Duration, SystemTime, UNIX_EPOCH};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = icewingRead)]
    fn pack_read(name: &str) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_name = icewingExists)]
    fn pack_exists(name: &str) -> bool;
    #[wasm_bindgen(js_name = icewingFiles)]
    fn pack_files(prefix: &str) -> js_sys::Array;
}

fn unavailable(_: JsValue) -> Error {
    Error::new(
        ErrorKind::PermissionDenied,
        "Enable site storage for ICE-Wing in your browser.",
    )
}

fn storage() -> io::Result<Storage> {
    web_sys::window()
        .ok_or_else(|| unavailable(JsValue::NULL))?
        .local_storage()
        .map_err(unavailable)?
        .ok_or_else(|| unavailable(JsValue::NULL))
}

fn get(path: &Path) -> io::Result<Option<String>> {
    storage()?
        .get_item(&record::key(path)?)
        .map_err(unavailable)
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    if path.starts_with("pack") {
        return pack_read(record::file(path)?).ok_or_else(|| ErrorKind::NotFound.into());
    }
    record::decode(&get(path)?.ok_or(ErrorKind::NotFound)?)
}

pub fn exists(path: impl AsRef<Path>) -> io::Result<bool> {
    let path = path.as_ref();
    if path.starts_with("pack") {
        return Ok(pack_exists(record::file(path)?));
    }
    Ok(get(path)?.is_some())
}

/// Relative paths, including nested directories, for the immutable card data.
pub fn pack_entries(path: &Path) -> io::Result<Vec<String>> {
    if !path.starts_with("pack") {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut files = pack_files(record::file(path)?)
        .iter()
        .map(|name| {
            let name = name.as_string().ok_or(ErrorKind::InvalidData)?;
            record::file(Path::new(&name))?;
            Ok(name)
        })
        .collect::<io::Result<Vec<_>>>()?;
    files.sort_unstable();
    Ok(files)
}

pub fn write(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> io::Result<()> {
    let key = record::key(path.as_ref())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let value = record::encode(now.as_millis() as u64, data.as_ref());
    storage()?.set_item(&key, &value).map_err(|_| {
        Error::other("Unable to save. Check the browser's storage permissions and free space.")
    })
}

/// Read timestamps only for the selected files, skipping unrelated site data
/// and private sidecars without fetching any of their contents.
pub fn files(
    dir: &Path,
    accept: impl Fn(&Path) -> bool,
) -> io::Result<Vec<(PathBuf, Option<SystemTime>)>> {
    let storage = storage()?;
    let prefix = format!("{}/", record::key(dir)?);
    let mut entries = Vec::new();
    for i in 0..storage.length().map_err(unavailable)? {
        let Some(key) = storage.key(i).map_err(unavailable)? else {
            continue;
        };
        let Some(name) = key.strip_prefix(&prefix) else {
            continue;
        };
        if name.contains('/') || record::file(Path::new(name)).is_err() || !accept(Path::new(name))
        {
            continue;
        }
        let Some(value) = storage.get_item(&key).map_err(unavailable)? else {
            continue;
        };
        let stamp = record::split(&value)
            .ok()
            .and_then(|(ms, _)| UNIX_EPOCH.checked_add(Duration::from_millis(ms)));
        entries.push((dir.join(name), stamp));
    }
    Ok(entries)
}
