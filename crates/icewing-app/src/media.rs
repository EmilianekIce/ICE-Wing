//! Grafika z paczki w trakcie pracy: mipmapy tekstur statków, zamienniki przy błędzie
//! wczytania i znacznik gotowości (tryb zrzutu czeka, aż wszystko się wczyta).

use bevy::asset::LoadState;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureDimension, TextureFormat};

// Tylko małe zasoby potrzebne synchronicznie przy budowie obiektów. Na WWW
// pozostałe modele i tekstury pobiera na żądanie AssetServer spod `pack/`.
#[cfg(target_arch = "wasm32")]
pub(crate) use icewing_web_io::read as read_file;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::fs::read as read_file;

/// Ile klatek najwyżej czekamy na wczytanie grafik przed zrzutem.
pub const MAX_WAIT_FRAMES: u32 = 900;

/// Model statku wczytywany z paczki; po błędzie dostaje zamiennik.
#[derive(Component)]
pub struct PendingModel {
    pub mesh: Handle<Mesh>,
    pub fallback_mesh: Handle<Mesh>,
    pub fallback_material: Handle<StandardMaterial>,
    pub fallback_transform: Transform,
}

/// Tekstura statku: po wczytaniu dostaje mipmapy, po błędzie materiał traci teksturę.
pub struct TrackedTexture {
    pub image: Handle<Image>,
    pub material: Handle<StandardMaterial>,
    pub fallback_color: Color,
}

/// Wszystko, na co trzeba poczekać przed zrzutem ekranu.
#[derive(Resource, Default)]
pub struct MediaLoads {
    pub textures: Vec<TrackedTexture>,
    /// Siatki konfiguracji wczytywane obok domyślnego modelu statku.
    pub variants: Vec<Handle<Mesh>>,
    /// Inne obrazy (karty w panelu): wystarczy, że się wczytają albo zawiodą.
    pub images: Vec<Handle<Image>>,
    /// Scena w trakcie podmiany grafiki maty (UI.7c).
    pub scene_pending: bool,
}

/// Czy wszystkie zlecone grafiki są gotowe (albo zawiodły i mają zamiennik).
#[derive(Resource, Default, Debug)]
pub struct MediaReady(pub bool);

pub struct MediaPlugin;

impl Plugin for MediaPlugin {
    fn build(&self, app: &mut App) {
        // Also cover images loaded outside MediaLoads, before render extraction.
        #[cfg(target_arch = "wasm32")]
        app.add_systems(
            PostUpdate,
            prepare_web_images.after(bevy::asset::AssetEventSystems),
        );
        app.init_resource::<MediaLoads>()
            .init_resource::<MediaReady>()
            .add_systems(
                PostUpdate,
                (
                    finish_textures.before(bevy::asset::AssetEventSystems),
                    finish_models,
                    update_ready,
                )
                    .chain(),
            );
    }
}

// PNGs such as the TFA asteroid atlas decode to Rgba16Unorm, which the
// browser WebGPU backend cannot map. Keep linear sampling and the full
// alpha range. HDR render targets use Float and must remain untouched.
#[cfg(any(target_arch = "wasm32", test))]
fn web_texture(image: &mut Image) {
    let format = match image.texture_descriptor.format {
        TextureFormat::R16Unorm => TextureFormat::R8Unorm,
        TextureFormat::Rg16Unorm => TextureFormat::Rg8Unorm,
        TextureFormat::Rgba16Unorm => TextureFormat::Rgba8Unorm,
        _ => return,
    };
    if let Some(data) = image.data.as_mut() {
        // Bevy stores decoded samples in native byte order, including mips.
        for i in 0..data.len() / 2 {
            let value = u16::from_ne_bytes([data[2 * i], data[2 * i + 1]]);
            data[i] = ((u32::from(value) + 128) / 257) as u8;
        }
        data.truncate(data.len() / 2);
    }
    image.texture_descriptor.format = format;
}

#[cfg(target_arch = "wasm32")]
fn prepare_web_images(
    mut events: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in events.read() {
        if let AssetEvent::Added { id } | AssetEvent::Modified { id } = event
            && let Some(image) = images.get_mut_untracked(*id)
        {
            web_texture(image);
        }
    }
}

fn is_failed(server: &AssetServer, id: impl Into<bevy::asset::UntypedAssetId>) -> bool {
    matches!(server.load_state(id), LoadState::Failed(_))
}

fn finish_textures(
    server: Res<AssetServer>,
    mut loads: ResMut<MediaLoads>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    #[cfg(target_arch = "wasm32")] preloaded: Option<Res<crate::table::PreloadedHulls>>,
) {
    // Prepare the texture before its first GPU upload, even if the ship has
    // no material yet. The normal spawn path still owns errors and fallbacks.
    #[cfg(target_arch = "wasm32")]
    if let Some(hulls) = preloaded {
        for texture in &hulls.textures {
            prepare_mips(&mut images, texture);
        }
    }
    // Uchwyty gotowych grafik należą do materiałów na stole. Pozostawienie
    // drugiego kompletu w kolejce utrzymywało w pamięci wszystkie poprzednie gry.
    loads.textures.retain(|t| {
        if is_failed(&server, &t.image) {
            warn!("tekstura statku nie wczytana: {:?}", t.image.path());
            if let Some(mut m) = materials.get_mut(&t.material) {
                m.base_color_texture = None;
                m.base_color = t.fallback_color;
            }
            return false;
        }
        !prepare_mips(&mut images, &t.image)
    });
}

/// Returns false only while the image is missing. Several models may share
/// an image, so avoid get_mut on a prepared texture and another GPU upload.
fn prepare_mips(images: &mut Assets<Image>, handle: &Handle<Image>) -> bool {
    let Some(img) = images.get(handle) else {
        return false;
    };
    if img.texture_descriptor.mip_level_count == 1
        && img.data.is_some()
        && let Some(mut img) = images.get_mut(handle)
    {
        #[cfg(target_arch = "wasm32")]
        web_texture(&mut img);
        #[cfg(target_arch = "wasm32")]
        if handle
            .path()
            .is_some_and(|p| p.path().starts_with("media/ships"))
        {
            // Bound mip memory on touch devices and software renderers.
            if crate::mobile::lightweight() {
                mipmaps(&mut img, if crate::mobile::touch_ui() { 256 } else { 512 });
            } else {
                add_mipmaps(&mut img);
            }
            img.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            return true;
        }
        add_mipmaps(&mut img);
    }
    true
}

fn finish_models(
    mut commands: Commands,
    server: Res<AssetServer>,
    meshes: Res<Assets<Mesh>>,
    models: Query<(Entity, &PendingModel)>,
) {
    for (e, p) in &models {
        if is_failed(&server, &p.mesh) {
            warn!("model statku nie wczytany: {:?}", p.mesh.path());
            commands.entity(e).remove::<PendingModel>().insert((
                Mesh3d(p.fallback_mesh.clone()),
                MeshMaterial3d(p.fallback_material.clone()),
                p.fallback_transform,
            ));
        } else if meshes.get(&p.mesh).is_some() {
            commands.entity(e).remove::<PendingModel>();
        }
    }
}

fn update_ready(
    server: Res<AssetServer>,
    mut loads: ResMut<MediaLoads>,
    models: Query<(), With<PendingModel>>,
    stands: Query<(), With<crate::bases::PendingStand>>,
    mut ready: ResMut<MediaReady>,
) {
    if !loads.variants.is_empty() {
        loads
            .variants
            .retain(|h| !server.is_loaded(h) && !is_failed(&server, h));
    }
    loads
        .images
        .retain(|h| !server.is_loaded(h) && !is_failed(&server, h));
    ready.0 = models.is_empty()
        && stands.is_empty()
        && loads.variants.is_empty()
        && loads.textures.is_empty()
        && loads.images.is_empty()
        && !loads.scene_pending;
}

/// Dokłada łańcuch mipmap (filtr pudełkowy 2x2) do tekstury RGBA8 i ustawia próbkowanie
/// trójliniowe z anizotropią. Bez mipmap tekstura 2048 px na statku wielkości 150 px
/// na ekranie migocze i szumi.
pub fn add_mipmaps(image: &mut Image) -> bool {
    mipmaps(image, usize::MAX)
}

pub(crate) fn mipmaps(image: &mut Image, max_side: usize) -> bool {
    let max_side = max_side.max(1);
    let desc = &image.texture_descriptor;
    if desc.mip_level_count > 1
        || desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || !matches!(
            desc.format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
    {
        return false;
    }
    let (mut w, mut h) = (desc.size.width as usize, desc.size.height as usize);
    let Some(data) = image.data.as_mut() else {
        return false;
    };
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(data.len()) {
        return false;
    }
    // Wszystkie poziomy w jednym buforze. Na WASM kopie pełnej tekstury
    // powiększały stertę nawet po zwolnieniu pamięci tymczasowej.
    let levels = w.max(h).ilog2() + 1;
    let skip = (0..levels).take_while(|i| w.max(h) >> i > max_side).count() as u32;
    let Some(total) = (skip..levels).try_fold(0usize, |sum, i| {
        sum.checked_add((w >> i).max(1) * (h >> i).max(1) * 4)
    }) else {
        return false;
    };
    if data
        .try_reserve_exact(total.saturating_sub(data.len()))
        .is_err()
    {
        return false;
    }
    let mut start = 0;
    data.resize(total.max(data.len()), 0);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        // A discarded level can be overwritten from the front. Each output
        // pixel sits at or before all four source pixels, including 1×N.
        let next = if w.max(h) > max_side {
            0
        } else {
            start + w * h * 4
        };
        for y in 0..nh {
            let top = start + y * 2 * w * 4;
            let bottom = if h == 1 { top } else { top + w * 4 };
            let dx = if w == 1 { 0 } else { 4 };
            for x in 0..nw {
                let rgba = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
                let a = rgba(top + x * 8);
                let b = rgba(top + x * 8 + dx);
                let c = rgba(bottom + x * 8);
                let d = rgba(bottom + x * 8 + dx);
                // Average red/blue and green/alpha in independent 16-bit lanes.
                let avg = |shift: u32| {
                    let pair = |v: u32| (v >> shift) & 0x00ff00ff;
                    ((pair(a) + pair(b) + pair(c) + pair(d) + 0x00020002) >> 2) & 0x00ff00ff
                };
                let pixel = avg(0) | (avg(8) << 8);
                let dst = next + (y * nw + x) * 4;
                data[dst..dst + 4].copy_from_slice(&pixel.to_le_bytes());
            }
        }
        start = next;
        w = nw;
        h = nh;
    }
    data.truncate(total);
    let desc = &mut image.texture_descriptor;
    desc.size.width = (desc.size.width >> skip).max(1);
    desc.size.height = (desc.size.height >> skip).max(1);
    desc.mip_level_count = levels - skip;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::Extent3d;

    #[test]
    fn web_asteroid_texture_keeps_rgba_order_transparency_and_mips() {
        let rgba = [0u16, 257, 32768, 65535, 65535, 256, 32767, 0];
        let mut img = Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba.into_iter().flat_map(u16::to_ne_bytes).collect(),
            TextureFormat::Rgba16Unorm,
            RenderAssetUsages::default(),
        );
        web_texture(&mut img);
        assert_eq!(img.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        assert!(add_mipmaps(&mut img));
        web_texture(&mut img);
        assert_eq!(img.texture_descriptor.mip_level_count, 2);
        assert_eq!(
            img.data.as_deref().unwrap(),
            &[0, 1, 128, 255, 255, 1, 127, 0, 128, 1, 128, 128]
        );
        let mut hdr = Image::default();
        hdr.texture_descriptor.format = TextureFormat::Rgba16Float;
        web_texture(&mut hdr);
        assert_eq!(hdr.texture_descriptor.format, TextureFormat::Rgba16Float);
    }

    #[test]
    fn reduced_hull_mips_match_full_chain_for_odd_sizes_and_alpha() {
        for (width, height) in [(16, 16), (13, 7), (1, 9), (8, 1), (3, 17)] {
            let pixels = (0..width * height * 4)
                .map(|i| (i * 117 + 219) as u8)
                .collect();
            let mut img = Image::new(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                pixels,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            let mut full = img.clone();
            assert!(add_mipmaps(&mut full));
            assert!(mipmaps(&mut img, 4));
            assert!(img.width().max(img.height()) <= 4);
            let mut reference = Vec::new();
            let mut level = full.data.as_ref().unwrap()[..(width * height * 4) as usize].to_vec();
            let (mut w, mut h) = (width as usize, height as usize);
            loop {
                reference.extend_from_slice(&level);
                if w == 1 && h == 1 {
                    break;
                }
                let mut next = Vec::new();
                for y in 0..(h / 2).max(1) {
                    for x in 0..(w / 2).max(1) {
                        for c in 0..4 {
                            let mut sum = 2u16;
                            for dy in 0..2 {
                                for dx in 0..2 {
                                    sum += level[((y * 2 + dy).min(h - 1) * w
                                        + (x * 2 + dx).min(w - 1))
                                        * 4
                                        + c] as u16;
                                }
                            }
                            next.push((sum / 4) as u8);
                        }
                    }
                }
                level = next;
                w = (w / 2).max(1);
                h = (h / 2).max(1);
            }
            assert_eq!(full.data.unwrap(), reference);
            assert!(reference.ends_with(img.data.as_ref().unwrap()));
        }
    }

    #[test]
    fn mips_average_adjacent_rows_in_place_even_after_width_reaches_one() {
        let mut img = Image::new(
            Extent3d {
                width: 1,
                height: 5,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            [0, 100, 150, 200, 250]
                .into_iter()
                .flat_map(|x| [x; 4])
                .collect(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        assert!(add_mipmaps(&mut img));
        assert_eq!(img.texture_descriptor.mip_level_count, 3);
        assert_eq!(
            &img.data.unwrap()[20..],
            &[[50; 4], [175; 4], [113; 4]].concat()
        );
    }

    #[test]
    fn mip_chain_has_all_levels() {
        let mut img = Image::new_fill(
            Extent3d {
                width: 5,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[200, 100, 50, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        assert!(add_mipmaps(&mut img));
        // 5x2 -> 2x1 -> 1x1
        assert_eq!(img.texture_descriptor.mip_level_count, 3);
        assert_eq!(img.data.as_ref().unwrap().len(), (10 + 2 + 1) * 4);
        assert_eq!(&img.data.as_ref().unwrap()[48..52], &[200, 100, 50, 255]);
        // Drugi raz nic nie robi.
        assert!(!add_mipmaps(&mut img));
    }
}
