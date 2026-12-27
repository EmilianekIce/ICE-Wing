use std::{env, fs, path::PathBuf};

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::{FilterType, resize};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Raster z wektorowego znaku. Odświeżanie bez zależności od katalogu paczki:
    // gdk-pixbuf-thumbnailer -s 256 assets/icewing.svg assets/icewing.png
    println!("cargo:rerun-if-changed=assets/icewing.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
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
