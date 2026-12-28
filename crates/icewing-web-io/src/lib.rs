//! Browser storage for ICE-Wing assets and the local player's profile.
//!
//! The loader provides a read-only `pack/` namespace. Only files under
//! `profile/` can be written. Each file and its timestamp share one atomic
//! localStorage entry, so a failed write leaves the previous file intact.

#[cfg(any(test, target_arch = "wasm32"))]
mod record {
    use data_encoding::BASE64;
    use std::io;
    use std::path::{Component, Path};

    pub const PREFIX: &str = "icewing:v1:";

    pub fn file(path: &Path) -> io::Result<&str> {
        let name = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        if !path.components().all(|c| matches!(c, Component::Normal(_)))
            || name.split('/').any(|p| p.is_empty() || p == ".")
            || name.contains(['\\', '\0'])
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(name)
    }

    pub fn key(path: &Path) -> io::Result<String> {
        let name = file(path)?;
        if !name.starts_with("profile/") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(format!("{PREFIX}{name}"))
    }

    pub fn encode(millis: u64, bytes: &[u8]) -> String {
        let mut value = format!("{millis}:");
        BASE64.encode_append(bytes, &mut value);
        value
    }

    pub fn split(value: &str) -> io::Result<(u64, &str)> {
        let (stamp, encoded) = value.split_once(':').ok_or(io::ErrorKind::InvalidData)?;
        Ok((
            stamp.parse().map_err(|_| io::ErrorKind::InvalidData)?,
            encoded,
        ))
    }

    pub fn decode(value: &str) -> io::Result<Vec<u8>> {
        BASE64
            .decode(split(value)?.1.as_bytes())
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }
}

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::*;

#[cfg(test)]
mod tests {
    use super::record::*;
    use std::path::Path;

    #[test]
    fn profile_cannot_overwrite_pack_or_escape_namespace() {
        assert_eq!(
            key(Path::new("profile/host.key")).unwrap(),
            "icewing:v1:profile/host.key"
        );
        for bad in [
            "pack/data.json",
            "profile/../pack",
            "profile/",
            "profile//a",
            "profile/./key",
            "/profile/key",
            "profile/a\\b",
        ] {
            assert!(key(Path::new(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn timestamps_and_bytes_roundtrip_and_bad_records_are_reported() {
        for data in [vec![], (0..=255).collect()] {
            let record = encode(123456789, &data);
            assert_eq!(split(&record).unwrap().0, 123456789);
            assert_eq!(decode(&record).unwrap(), data);
        }
        for bad in ["", "key", ":AAA=", "123:=="] {
            assert_eq!(
                decode(bad).unwrap_err().kind(),
                std::io::ErrorKind::InvalidData
            );
        }
    }
}
