//! Obrazy: zmniejszenie do limitu i wybór formatu zapisu.

use image::{DynamicImage, GenericImageView, ImageFormat, imageops::FilterType};

/// Jakość JPEG przy ponownym kodowaniu.
const JPEG_QUALITY: u8 = 90;

/// Wynik: bajty pliku, rozszerzenie (`jpg` albo `png`) i wymiary zapisanego obrazu (px).
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub size: (u32, u32),
}

fn has_transparency(img: &DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    match img {
        DynamicImage::ImageRgba8(b) => b.pixels().any(|p| p.0[3] < 255),
        DynamicImage::ImageLumaA8(b) => b.pixels().any(|p| p.0[1] < 255),
        other => other.pixels().any(|(_, _, p)| p.0[3] < 255),
    }
}

fn encode_jpeg(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    rgb.write_with_encoder(enc).map_err(|e| e.to_string())?;
    Ok(out)
}

fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Obraz zmniejszony tak, by dłuższy bok nie przekraczał `max_side`.
///
/// `keep_png`: PNG zostaje PNG (karty, żetony). W przeciwnym razie obraz bez przezroczystości
/// jest zapisywany jako JPEG. Plik, którego nie trzeba zmieniać, jest kopiowany bez
/// ponownego kodowania.
pub fn process(bytes: &[u8], max_side: u32, keep_png: bool) -> Result<Encoded, String> {
    process_fit(bytes, max_side, max_side, keep_png)
}

/// Jak [`process`], ale z osobnymi limitami dłuższego (`max_long`) i krótszego (`max_short`)
/// boku. Maty epickie 2:1: aplikacja używa środkowego kwadratu, więc o szczegółach decyduje
/// krótszy bok.
pub fn process_fit(
    bytes: &[u8],
    max_long: u32,
    max_short: u32,
    keep_png: bool,
) -> Result<Encoded, String> {
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    let img = image::load_from_memory_with_format(bytes, format).map_err(|e| e.to_string())?;
    let (w, h) = img.dimensions();
    let resize = w.max(h) > max_long || w.min(h) > max_short;
    let img = if !resize {
        img
    } else if max_short >= max_long {
        // Jeden limit: jak przed podziałem limitów (te same wymiary w istniejących plikach).
        img.resize(max_long, max_long, FilterType::Lanczos3)
    } else {
        let k = (max_long as f64 / w.max(h) as f64).min(max_short as f64 / w.min(h) as f64);
        let nw = ((w as f64 * k).round() as u32).max(1);
        let nh = ((h as f64 * k).round() as u32).max(1);
        img.resize_exact(nw, nh, FilterType::Lanczos3)
    };
    let size = img.dimensions();
    match format {
        ImageFormat::Jpeg => Ok(Encoded {
            bytes: if resize {
                encode_jpeg(&img)?
            } else {
                bytes.to_vec()
            },
            ext: "jpg",
            size,
        }),
        ImageFormat::Png if keep_png || has_transparency(&img) => Ok(Encoded {
            bytes: if resize {
                encode_png(&img)?
            } else {
                bytes.to_vec()
            },
            ext: "png",
            size,
        }),
        _ if has_transparency(&img) => Ok(Encoded {
            bytes: encode_png(&img)?,
            ext: "png",
            size,
        }),
        _ => Ok(Encoded {
            bytes: encode_jpeg(&img)?,
            ext: "jpg",
            size,
        }),
    }
}

/// Tło wstawiane pod przezroczyste narożniki kart zapisywanych jako JPEG (tło panelu egui).
const CARD_BACKGROUND: [u8; 3] = [27, 27, 27];

/// Pliki kart do tej wielkości (zwykle PNG z paletą, ok. 0,1 MB) są kopiowane bez zmian.
const CARD_COPY_MAX_BYTES: usize = 256 * 1024;

/// Obraz karty: mieści się w `max_w` x `max_h`. Mały plik w limicie zostaje bez zmian (PNG),
/// pozostałe są zmniejszane i zapisywane jako JPEG na ciemnym tle (PNG RGBA z pełną
/// grafiką mają 0,5-2,8 MB, JPEG ok. 0,1-0,2 MB).
pub fn process_card(bytes: &[u8], max_w: u32, max_h: u32) -> Result<Encoded, String> {
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    let img = image::load_from_memory_with_format(bytes, format).map_err(|e| e.to_string())?;
    let (w, h) = img.dimensions();
    if w <= max_w && h <= max_h && bytes.len() <= CARD_COPY_MAX_BYTES {
        return Ok(Encoded {
            bytes: bytes.to_vec(),
            ext: if format == ImageFormat::Jpeg {
                "jpg"
            } else {
                "png"
            },
            size: (w, h),
        });
    }
    let small = if w > max_w || h > max_h {
        img.resize(max_w, max_h, FilterType::Lanczos3)
    } else {
        img
    }
    .to_rgba8();
    let mut rgb = image::RgbImage::new(small.width(), small.height());
    for (d, s) in rgb.pixels_mut().zip(small.pixels()) {
        let a = s.0[3] as u32;
        for ((out, src), bg) in d.0.iter_mut().zip(s.0).zip(CARD_BACKGROUND) {
            *out = ((src as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8;
        }
    }
    let size = rgb.dimensions();
    Ok(Encoded {
        bytes: encode_jpeg(&DynamicImage::ImageRgb8(rgb))?,
        ext: "jpg",
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn png(img: DynamicImage) -> Vec<u8> {
        encode_png(&img).unwrap()
    }

    #[test]
    fn opaque_png_becomes_jpeg_and_is_resized() {
        let src = png(DynamicImage::ImageRgb8(RgbImage::from_pixel(
            300,
            100,
            Rgb([10, 200, 30]),
        )));
        let out = process(&src, 150, false).unwrap();
        assert_eq!(out.ext, "jpg");
        let img = image::load_from_memory(&out.bytes).unwrap();
        assert_eq!(img.dimensions(), (150, 50));
    }

    #[test]
    fn transparent_png_stays_png_and_small_is_copied() {
        let mut b = RgbaImage::from_pixel(20, 10, Rgba([1, 2, 3, 255]));
        b.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let src = png(DynamicImage::ImageRgba8(b));
        let out = process(&src, 2048, false).unwrap();
        assert_eq!(out.ext, "png");
        assert_eq!(out.bytes, src);
    }

    #[test]
    fn cards_in_limit_are_copied_and_big_become_jpeg() {
        let small = png(DynamicImage::ImageRgba8(RgbaImage::new(50, 70)));
        let out = process_card(&small, 1400, 700).unwrap();
        assert_eq!((out.ext, out.bytes == small), ("png", true));
        let big = png(DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            1000,
            1400,
            Rgba([0, 0, 0, 0]),
        )));
        let out = process_card(&big, 1400, 700).unwrap();
        assert_eq!(out.ext, "jpg");
        let img = image::load_from_memory(&out.bytes).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (500, 700));
        // Przezroczystość zamieniona na tło panelu.
        let p = img.get_pixel(0, 0).0;
        assert!(
            p.iter()
                .zip(CARD_BACKGROUND)
                .all(|(a, b)| a.abs_diff(b) <= 3)
        );
    }

    #[test]
    fn fit_limits_long_and_short_side() {
        // Mata epicka 2:1: krótszy bok do 100, dłuższy może mieć 200.
        let src = png(DynamicImage::ImageRgb8(RgbImage::new(400, 200)));
        let out = process_fit(&src, 300, 100, true).unwrap();
        assert_eq!(out.size, (200, 100));
        let img = image::load_from_memory(&out.bytes).unwrap();
        assert_eq!(img.dimensions(), (200, 100));
        // Dłuższy bok ponad limit decyduje.
        let out = process_fit(&src, 300, 250, true).unwrap();
        assert_eq!(out.size, (300, 150));
        // W limitach: kopia bez zmian.
        let out = process_fit(&src, 400, 200, true).unwrap();
        assert_eq!((out.size, out.bytes == src), ((400, 200), true));
    }

    #[test]
    fn keep_png_keeps_opaque_png() {
        let src = png(DynamicImage::ImageRgb8(RgbImage::new(8, 8)));
        let out = process(&src, 2048, true).unwrap();
        assert_eq!(out.ext, "png");
    }
}
