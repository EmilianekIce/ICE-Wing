use std::{env, fs, path::PathBuf};

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::{FilterType, resize};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Raster z wektorowego znaku. Odświeżanie bez zależności od katalogu paczki:
    // gdk-pixbuf-thumbnailer -s 256 assets/icewing.svg assets/icewing.png
    println!("cargo:rerun-if-changed=assets/icewing.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    local_audio(&out)?;
    let icon = image::open("assets/icewing.png")?.into_rgba8();
    assert_eq!(icon.dimensions(), (256, 256));
    let pixels = |n| resize(&icon, n, n, FilterType::Lanczos3).into_raw();
    match env::var("CARGO_CFG_TARGET_OS")?.as_str() {
        "windows" => {
            let path = out.join("icewing.ico");
            let mut frames = vec![];
            for n in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
                frames.push(IcoFrame::as_png(
                    &pixels(n),
                    n,
                    n,
                    image::ExtendedColorType::Rgba8,
                )?);
            }
            IcoEncoder::new(fs::File::create(&path)?).encode_images(&frames)?;
            winresource::WindowsResource::new()
                .set("ProductName", "ICE-Wing")
                .set("FileDescription", "ICE-Wing")
                .set_icon(path.to_str().ok_or("Invalid icon path")?)
                .compile()?;
        }
        // 128² RGBA mieści się w pojedynczym komunikacie _NET_WM_ICON na X11.
        "linux" => fs::write(out.join("icewing.rgba"), pixels(128))?,
        _ => {}
    }
    Ok(())
}

// Opcjonalny miks prywatny. Zwykła kompilacja nie szuka plików
// użytkownika w repozytorium i nie dołącza ich do wydań publicznych.
fn local_audio(out: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=ICEWING_SFX_DIR");
    let mut entries = Vec::new();
    if let Some(dir) = env::var_os("ICEWING_SFX_DIR") {
        let dir = fs::canonicalize(dir)?;
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("ogg")
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|x| x.to_str())
                .ok_or("Invalid audio path")?;
            if !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || entry.metadata()?.len() > 512 * 1024
            {
                return Err("Invalid local effect name or size".into());
            }
            entries.push(format!("({name:?}, include_bytes!({path:?}) as &[u8]),"));
        }
    }
    entries.sort();
    let code = format!("&[{}]", entries.join("\n"));
    fs::write(out.join("local_audio.rs"), code)?;
    Ok(())
}
