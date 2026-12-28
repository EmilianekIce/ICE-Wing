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
        app.init_resource::<MediaLoads>()
            .init_resource::<MediaReady>()
            .add_systems(
                PostUpdate,
                (finish_textures, finish_models, update_ready).chain(),
            );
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
) {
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
        let Some(img) = images.get(&t.image) else {
            return true;
        };
        // Kilka modeli może korzystać z jednej grafiki. Ponowne get_mut
        // oznaczyłoby ją do niepotrzebnego wysłania na GPU.
        if img.texture_descriptor.mip_level_count == 1
            && img.data.is_some()
            && let Some(mut img) = images.get_mut(&t.image)
        {
            add_mipmaps(&mut img);
            #[cfg(target_arch = "wasm32")]
            if t.image
                .path()
                .is_some_and(|p| p.path().starts_with("media/ships"))
            {
                img.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            }
        }
        false
    });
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
    let Some(total) = (1..levels).try_fold(data.len(), |sum, i| {
        sum.checked_add((w >> i).max(1) * (h >> i).max(1) * 4)
    }) else {
        return false;
    };
    if data.try_reserve_exact(total - data.len()).is_err() {
        return false;
    }
    let mut start = 0;
    data.resize(total, 0);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let (prev, next) = data[start..].split_at_mut(w * h * 4);
        for y in 0..nh {
            let y0 = (y * 2).min(h - 1);
            let y1 = (y * 2 + 1).min(h - 1);
            for x in 0..nw {
                let x0 = (x * 2).min(w - 1);
                let x1 = (x * 2 + 1).min(w - 1);
                for c in 0..4 {
                    let s = prev[(y0 * w + x0) * 4 + c] as u32
                        + prev[(y0 * w + x1) * 4 + c] as u32
                        + prev[(y1 * w + x0) * 4 + c] as u32
                        + prev[(y1 * w + x1) * 4 + c] as u32;
                    next[(y * nw + x) * 4 + c] = ((s + 2) / 4) as u8;
                }
            }
        }
        start += prev.len();
        w = nw;
        h = nh;
    }
    image.texture_descriptor.mip_level_count = levels;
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
