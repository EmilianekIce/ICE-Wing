//! Signed portable releases. The server cannot choose a filesystem path or a download host.
//! The caller decides when to restart the application after installation.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempPath};

use crate::{USER_AGENT, hex_to_bytes};

const RELEASES: &str = "https://github.com/EmilianekIce/ICE-Wing/releases";
const PUBLIC_KEY: &str = include_str!("release-key.hex");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_MANIFEST: u64 = 16 * 1024;
const MAX_BINARY: u64 = 2 * 1024 * 1024 * 1024 - 1;

fn platform() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("ICE-Wing-windows-x86_64.exe"),
        ("linux", "x86_64") => Ok("ICE-Wing-linux-x86_64"),
        _ => Err("No portable release for this platform".into()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    product: String,
    version: String,
    assets: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    size: u64,
    sha256: String,
}

struct Release {
    version: Version,
    name: &'static str,
    size: u64,
    hash: [u8; 32],
}

fn parse(
    bytes: &[u8],
    key: &VerifyingKey,
    current: &str,
    name: &'static str,
) -> Result<Option<Release>, String> {
    let bad = "Invalid update manifest";
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err(bad.into());
    }
    let signed: Envelope = serde_json::from_slice(bytes).map_err(|_| bad)?;
    let signature = Signature::from_bytes(&hex_to_bytes(&signed.signature).ok_or(bad)?);
    key.verify_strict(signed.payload.as_bytes(), &signature)
        .map_err(|_| "Invalid update signature")?;
    let mut manifest: Manifest = serde_json::from_str(&signed.payload).map_err(|_| bad)?;
    let version = Version::parse(&manifest.version).map_err(|_| bad)?;
    if manifest.product != "ICE-Wing/1" || !version.pre.is_empty() || !version.build.is_empty() {
        return Err(bad.into());
    }
    let asset = manifest.assets.remove(name).ok_or(bad)?;
    let hash = hex_to_bytes(&asset.sha256).ok_or(bad)?;
    if !(1..=MAX_BINARY).contains(&asset.size) {
        return Err(bad.into());
    }
    if version <= Version::parse(current).map_err(|_| bad)? {
        return Ok(None);
    }
    Ok(Some(Release {
        version,
        name,
        size: asset.size,
        hash,
    }))
}

fn request(url: &str, seconds: u64) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(5)
        .user_agent(USER_AGENT)
        // A large release can take an hour in total, but a stalled connection
        // should not keep the player waiting for the entire download budget.
        .timeout_resolve(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into();
    let response = agent
        .get(url)
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|_| "Cannot reach GitHub Releases")?;
    if response.status().as_u16() != 200 {
        return Err("Unexpected GitHub response".into());
    }
    Ok(response.into_body())
}

fn latest() -> Result<Option<Release>, String> {
    let name = platform()?;
    let key =
        VerifyingKey::from_bytes(&hex_to_bytes(PUBLIC_KEY.trim()).ok_or("Invalid public key")?)
            .map_err(|_| "Invalid public key")?;
    let bytes = request(&format!("{RELEASES}/latest/download/update.json"), 20)?
        .with_config()
        .limit(MAX_MANIFEST)
        .read_to_vec()
        .map_err(|_| "Cannot read update manifest")?;
    parse(&bytes, &key, CURRENT, name)
}

/// Queries the signed manifest only. Does not access the user's profile.
pub fn check_latest() -> Result<Option<String>, String> {
    Ok(latest()?.map(|r| r.version.to_string()))
}

fn download(
    input: impl Read,
    file: &mut File,
    release: &Release,
    mut progress: impl FnMut(u8),
) -> Result<(), String> {
    let mut stream = input.take(release.size + 1);
    let mut left = release.size;
    let mut last_percent = 0;
    let mut digest = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = stream.read(&mut buf).map_err(|_| "Download interrupted")?;
        if n == 0 {
            break;
        }
        left = left
            .checked_sub(n as u64)
            .ok_or("Update larger than expected")?;
        digest.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|_| "Cannot save update")?;
        let percent = ((release.size - left) * 100 / release.size) as u8;
        if percent != last_percent {
            progress(percent);
            last_percent = percent;
        }
    }
    if left != 0 || digest.finalize()[..] != release.hash {
        return Err("Update size or checksum mismatch".into());
    }
    file.sync_all().map_err(|_| "Cannot flush update".into())
}

struct Install {
    exiting: bool,
    staged: Option<TempPath>,
}

static INSTALL: Mutex<Install> = Mutex::new(Install {
    exiting: false,
    staged: None,
});

/// Serialize exit with the final rename. Do not wait for a slow network.
pub fn before_exit() {
    if let Ok(mut state) = INSTALL.lock() {
        state.exiting = true;
        state.staged.take();
    }
}

// One backup per version. create_dir also prevents concurrent game windows
// replacing each other's installations. Never overwrite an existing backup.
fn replace(exe: &Path, staged: &Path) -> io::Result<()> {
    let name = exe.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut backup_name = name.to_os_string();
    backup_name.push(format!(".previous-{CURRENT}"));
    let dir = exe.with_file_name(backup_name);
    let backup = dir.join(name);
    fs::create_dir(&dir)?;
    #[cfg(windows)]
    let result = fs::rename(exe, &backup).and_then(|()| {
        if let Err(e) = fs::rename(staged, exe) {
            fs::rename(&backup, exe)?;
            return Err(e);
        }
        Ok(())
    });
    #[cfg(not(windows))]
    let result = fs::hard_link(exe, &backup).and_then(|()| {
        if let Err(e) = fs::rename(staged, exe) {
            fs::remove_file(&backup)?;
            return Err(e);
        }
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_dir(&dir);
    }
    result
}

/// Install only the release signed for this OS and version. No shell, elevation or auto-launch.
pub fn install_latest() -> Result<Option<String>, String> {
    install_latest_with_progress(|_, _| {})
}

/// Reports a newer signed release before staging it, then whole download percentages.
/// Only the return value indicates a successful verification and installation.
pub fn install_latest_with_progress(
    progress: impl FnMut(&str, u8),
) -> Result<Option<String>, String> {
    install_latest_for_restart(progress).map(|result| result.map(|(version, _)| version))
}

/// Return the exact replacement path on success. After replacing the running
/// executable, current_exe() can point to the backup or a deleted file.
pub fn install_latest_for_restart(
    mut progress: impl FnMut(&str, u8),
) -> Result<Option<(String, PathBuf)>, String> {
    let Some(release) = latest()? else {
        return Ok(None);
    };
    let version = release.version.to_string();
    progress(&version, 0);
    let exe = std::env::current_exe().map_err(|_| "Cannot locate application")?;
    let dir = exe.parent().ok_or("Cannot locate application directory")?;
    let mut file = {
        let mut state = INSTALL.lock().map_err(|_| "Update stopped")?;
        if state.exiting || state.staged.is_some() {
            return Ok(None);
        }
        let (file, path) = NamedTempFile::new_in(dir)
            .map_err(|_| "Update requires a writable application directory")?
            .into_parts();
        state.staged = Some(path);
        file
    };
    let url = format!("{RELEASES}/download/v{}/{}", release.version, release.name);
    let result = request(&url, 3600).and_then(|mut body| {
        download(body.as_reader(), &mut file, &release, |percent| {
            progress(&version, percent);
        })
    });
    drop(file);
    let mut state = INSTALL.lock().map_err(|_| "Update stopped")?;
    let Some(path) = state.staged.take() else {
        return Ok(None);
    };
    result?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .map_err(|_| "Cannot make the update executable")?;
    }
    replace(&exe, &path).map_err(
        |_| "Cannot replace program. Check folder permissions and previous version backup.",
    )?;
    Ok(Some((version, exe)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;

    const NAME: &str = "ICE-Wing-linux-x86_64";

    fn envelope(key: &SigningKey, version: &str, size: u64) -> Vec<u8> {
        let payload = json!({
            "product": "ICE-Wing/1",
            "version": version,
            "assets": { (NAME): { "size": size, "sha256": crate::to_hex(&Sha256::digest(b"abc")) } }
        })
        .to_string();
        let sig = key.sign(payload.as_bytes());
        serde_json::to_vec(&json!({"payload":payload, "signature":crate::to_hex(&sig.to_bytes())}))
            .unwrap()
    }

    #[test]
    fn only_a_newer_signed_stable_version_for_this_platform() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = key.verifying_key();
        let blob = envelope(&key, "1.10.0", 3);
        assert!(parse(&blob, &public, "1.9.9", NAME).unwrap().is_some());
        assert!(parse(&blob, &public, "1.10.0", NAME).unwrap().is_none());
        assert!(parse(&blob, &public, "2.0.0", NAME).unwrap().is_none());
        assert!(parse(&blob, &public, "1.0.0", "wrong-os").is_err());
        assert!(
            parse(
                &blob,
                &SigningKey::from_bytes(&[8; 32]).verifying_key(),
                "1.0.0",
                NAME
            )
            .is_err()
        );
        let mutated = String::from_utf8(blob).unwrap().replace("1.10.0", "9.10.0");
        assert!(parse(mutated.as_bytes(), &public, "1.0.0", NAME).is_err());
        for v in ["1.0.0-beta", "1.2.3+build", "../latest", "v2"] {
            assert!(parse(&envelope(&key, v, 3), &public, "0.1.0", NAME).is_err());
        }
        for size in [0, MAX_BINARY + 1] {
            assert!(parse(&envelope(&key, "2.0.0", size), &public, "1.0.0", NAME).is_err());
        }
    }

    #[test]
    fn exact_download_length_digest_backup_and_rollback() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let release = parse(
            &envelope(&key, "1.0.1", 3),
            &key.verifying_key(),
            "1.0.0",
            NAME,
        )
        .unwrap()
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        for bad in ["abcd", "ab", "xyz"] {
            let mut tmp = NamedTempFile::new_in(root.path()).unwrap();
            assert!(download(bad.as_bytes(), tmp.as_file_mut(), &release, |_| {}).is_err());
        }
        let exe = root.path().join("game");
        let staged = root.path().join("new");
        let backup = root.path().join(format!("game.previous-{CURRENT}/game"));
        fs::write(&exe, b"old").unwrap();
        assert!(replace(&exe, &staged).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        let mut progress = Vec::new();
        download(
            b"a".as_slice().chain(b"bc".as_slice()),
            &mut File::create(&staged).unwrap(),
            &release,
            |percent| progress.push(percent),
        )
        .unwrap();
        assert_eq!(progress, [33, 100]);
        replace(&exe, &staged).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"abc");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::write(&staged, b"later").unwrap();
        assert!(replace(&exe, &staged).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"abc");
    }
}
