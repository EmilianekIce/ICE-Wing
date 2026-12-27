//! Opcjonalne efekty z profilu. Sprawdzamy je raz, przy ładowaniu banku.
use bevy::audio::AudioSource;
use lewton::{
    inside_ogg::OggStreamReader,
    samples::{InterleavedSamples, Samples},
};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_SECONDS: usize = 4;

pub(super) fn clip(profile: &Path, name: &str) -> Option<AudioSource> {
    if !super::NAMES.contains(&name) {
        return None;
    }
    let dir = profile.join("sounds");
    // Odrzucamy także dowiązania do plików lub katalogów spoza profilu.
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let path = dir.join(format!("{name}.ogg"));
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    checked(bytes)
}

pub(super) fn checked(bytes: Vec<u8>) -> Option<AudioSource> {
    // AudioSource::decoder w Bevy zakłada poprawny plik. Nie przekazujemy
    // na wątek odtwarzania próbki, której dekoder nie odczytał do końca.
    std::panic::catch_unwind(|| validate(&bytes, MAX_SECONDS)).ok()??;
    Some(AudioSource {
        bytes: bytes.into(),
    })
}

fn validate(bytes: &[u8], seconds: usize) -> Option<()> {
    check_pages(bytes)?;
    let mut stream = OggStreamReader::new(Cursor::new(bytes)).ok()?;
    let rate = stream.ident_hdr.audio_sample_rate;
    if !(8_000..=96_000).contains(&rate) || !matches!(stream.ident_hdr.audio_channels, 1 | 2) {
        return None;
    }
    // Czas liczymy z faktycznie zdekodowanych ramek, nie z metadanych.
    let mut frames = 0;
    while let Some(packet) = stream
        .read_dec_packet_generic::<InterleavedSamples<f32>>()
        .ok()?
    {
        frames += packet.num_samples();
        if frames > rate as usize * seconds || !packet.samples.iter().all(|s| s.is_finite()) {
            return None;
        }
    }
    (frames > 0).then_some(())
}

// Lewton akceptuje połączone strumienie i EOF na granicy stron.
// Efekt musi być jednym domkniętym strumieniem. CRC sprawdza sam dekoder.
fn check_pages(mut bytes: &[u8]) -> Option<()> {
    let serial = bytes.get(14..18)?;
    let mut page = 0_u32;
    while !bytes.is_empty() {
        let (header, rest) = bytes.split_at_checked(27)?;
        if !header.starts_with(b"OggS\0")
            || &header[14..18] != serial
            || header[18..22] != page.to_le_bytes()
        {
            return None;
        }
        let (segments, payload) = rest.split_at_checked(header[26] as usize)?;
        let len = segments.iter().map(|&n| n as usize).sum();
        let (data, tail) = payload.split_at_checked(len)?;
        if (header[5] & 4 != 0) != tail.is_empty() {
            return None;
        }
        if page == 0 {
            // W Vorbis nagłówek identyfikacyjny zajmuje pierwszą stronę sam.
            if header[5] != 2 || segments != [30] || !data.starts_with(b"\x01vorbis") {
                return None;
            }
        } else if page == 1 {
            let end = segments.iter().position(|&n| n < 255)?;
            let comment = data.get(..end * 255 + segments[end] as usize)?;
            check_comments(comment.strip_prefix(b"\x03vorbis")?)?;
        }
        bytes = tail;
        page += 1;
    }
    (page >= 3).then_some(())
}

// Dekoder rezerwuje pamięć według długości zadeklarowanych w komentarzu.
// Dla krótkich efektów cały komentarz powinien mieścić się na jednej stronie.
fn check_comments(data: &[u8]) -> Option<()> {
    fn skip_string(data: &[u8]) -> Option<&[u8]> {
        let (len, tail) = data.split_first_chunk::<4>()?;
        tail.get(u32::from_le_bytes(*len) as usize..)
    }
    let (count, mut rest) = skip_string(data)?.split_first_chunk::<4>()?;
    for _ in 0..u32::from_le_bytes(*count) {
        rest = skip_string(rest)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{BANK, Clip};

    #[test]
    fn rejects_damaged_chained_and_overlong_audio() {
        let bytes = BANK[Clip::Fly as usize];
        assert!(validate(bytes, MAX_SECONDS).is_some());
        assert!(validate(bytes, 1).is_none());
        assert!(validate(&bytes[..bytes.len() - 1], MAX_SECONDS).is_none());
        assert!(validate(&[bytes, bytes].concat(), MAX_SECONDS).is_none());
        let mut corrupt = bytes.to_vec();
        *corrupt.last_mut().unwrap() ^= 1;
        assert!(validate(&corrupt, MAX_SECONDS).is_none());
        assert!(check_comments(&[0xff; 8]).is_none());
    }

    #[test]
    fn only_loads_known_small_files_from_the_profile_sound_directory() {
        let id = crate::profile::hex(&icewing_net::random_bytes::<8>());
        let root = std::env::temp_dir().join(format!("icewing-sound-{id}"));
        let dir = root.join("sounds");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("click.ogg");
        let good = BANK[Clip::Confirm as usize];
        std::fs::write(root.join("click.ogg"), good).unwrap();
        std::fs::write(dir.join("unknown.ogg"), good).unwrap();
        assert!(clip(&root, "click").is_none());
        assert!(clip(&root, "../click").is_none());
        assert!(clip(&root, "unknown").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("click.ogg"), &path).unwrap();
            assert!(clip(&root, "click").is_none());
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::write(&path, b"wrong format").unwrap();
        assert!(clip(&root, "click").is_none());
        std::fs::write(&path, good).unwrap();
        assert_eq!(clip(&root, "click").unwrap().bytes.as_ref(), good);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(clip(&root, "click").is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
