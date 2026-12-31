//! Scena stołu (krok UI.7b, UI.7e): światło, cienie, otoczenie (IBL) dla połysku kadłubów, tło
//! za stołem, mata z grafiką (do wyboru, UI.7c) z grubością neoprenu, drewniany blat, poświata
//! (bloom), SSAO i ustawienia grafiki.
//!
//! Ustawienia (`AppSettings::graphics`) przełączają się bez restartu ([`apply_gfx`],
//! [`apply_light`]): jakość `Potato`/`Low`/`Medium`/`High` (`Auto`: osobna karta `High`,
//! zintegrowana `Medium`, nieznana `Low`; w trybie skryptu i zrzutu `Auto` = `Low`), osobne
//! przełączniki cieni, odbić, poświaty i SSAO (SSAO tylko na wyraźne włączenie) oraz światło:
//! siła słońca, doświetlenie cieni, azymut i wysokość słońca ([`light_rig`]). `Low`: bez cieni,
//! IBL, lakieru, HDR, bloomu i SSAO, z tonemappingiem TonyMcMapface. W przeglądarce
//! MSAA 4x i mapy normalnych stołu włączamy od `Medium`, na pulpicie od `Low`. `Potato`
//! dodatkowo bez MSAA, tła z mgławicą, kontry i map normalnych, mata 1024 px.
//!
//! Efekty siedzą na kamerze stołu (encja z [`OrbitCamera`]), nie w zasobach globalnych, więc
//! kamery tacek kości z własną warstwą ich nie dziedziczą. Krawędź maty to geometria
//! (zaokrąglenie, bok, przyciemnienie blatu); siatki na macie nie ma (UI.7c: pomagałaby
//! odmierzać). Obrazy liczone są deterministycznie, cienie filtrem Gaussa albo sprzętowym 2x2
//! (bez szumu zmiennego w czasie), więc zrzuty są powtarzalne.

use std::f32::consts::PI;

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::RenderAssetUsages;
use bevy::camera::Hdr;
use bevy::core_pipeline::prepass::{DepthPrepass, NormalPrepass};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap,
    EnvironmentMapLight, GeneratedEnvironmentMapLight, NotShadowCaster, NotShadowReceiver,
    ShadowFilteringMethod, Skybox,
};
use bevy::pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel};
use bevy::platform::time::Instant;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::RenderAdapterInfo;

use bevy::image::ImageLoaderSettings;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};

use crate::camera::OrbitCamera;
use crate::coords::MAT_SIZE_MM;
use crate::data_update::{
    AppSettings, FILL_PCT, GraphicsPreset, GraphicsSettings, LIGHT_PCT, MAT_STARS,
    SUN_AZIMUTH_DEFAULT, SUN_ELEVATION,
};
use crate::game::{Game, GameSet};
use crate::media::{MediaLoads, add_mipmaps};
use crate::pack::{MatEntry, Pack};

mod trench;
#[cfg(target_arch = "wasm32")]
mod web_mat;
#[cfg(any(test, target_arch = "wasm32"))]
mod web_quality;
#[cfg(target_arch = "wasm32")]
mod web_ssao;

pub(crate) const WEBGL2: bool = cfg!(all(feature = "webgl2", target_arch = "wasm32"));

/// Domyślna grafika maty z paczki (mod TTS, `textures\Mats`), gdy gracz nie wybrał innej:
/// pierwsza istniejąca; bez nich mata z gwiazdami liczona tutaj. Średnio jasny granat
/// z gwiazdami: na nim widać cienie statków i otoczki (czarne maty kosmosu połykają cienie).
const MAT_DEFAULTS: [&str; 3] = [
    "standard-19-blue-starfield-planets",
    "standard-02-dark-blue-nebula",
    "standard-03-deep-space-starfield",
];
/// Bok tekstury maty (px): wg boku kwadratu źródła (1:1, bez przepróbkowania), ale co najmniej
/// `MAT_TEX_MIN` (0,45 mm na teksel: krawędź maty wtopiona w teksturę zostaje ostra także przy
/// grafice 500-1000 px) i najwyżej 4096 (0,22 mm na teksel) przy jakości `High`, 2048 przy
/// `Low` (zintegrowana karta: 21 zamiast 85 MB pamięci tekstur).
const MAT_TEX_MIN: usize = 2048;
const MAT_TEX_MAX_HIGH: usize = 4096;
const MAT_TEX_MAX_LOW: usize = 2048;

/// Bok tekstury maty dla grafiki o boku kwadratu `src_side` (`None`: mata z gwiazdami).
fn mat_tex_side(src_side: Option<usize>, high: bool) -> usize {
    let max = if high {
        MAT_TEX_MAX_HIGH
    } else {
        MAT_TEX_MAX_LOW
    };
    src_side.unwrap_or(MAT_TEX_MIN).clamp(MAT_TEX_MIN, max)
}

/// Bok tekstury maty w trybie `Potato` (5 zamiast 21 MB; 0,9 mm na teksel).
const MAT_TEX_POTATO: usize = 1024;

/// Bok tekstury maty wg ustawień grafiki.
fn mat_side(src_side: Option<usize>, gfx: Gfx) -> usize {
    if gfx.potato || (crate::mobile::touch_ui() && !gfx.medium && !gfx.high) {
        MAT_TEX_POTATO
    } else {
        mat_tex_side(src_side, gfx.high)
    }
}

/// Mata świeci słabo własnym obrazem (grafika czytelna także w cieniu); mnożone przez
/// doświetlenie cieni ([`LightRig::mat_emissive`]).
const MAT_EMISSIVE: f32 = 0.05;
/// Rozjaśnienie grafiki maty (liniowo: wzmocnienie i granatowe podniesienie czerni). Czarna
/// grafika kosmosu nie pokazałaby cieni statków ani styku podstawki.
const MAT_GAIN: f32 = 1.0;
const MAT_LIFT: [f32; 3] = [0.006, 0.008, 0.014];
/// Mata z neoprenu (UI.7e): grubość, promień zaokrąglenia górnej krawędzi (mm). Wierzch na
/// Y = 0, blat na Y = -`MAT_THICK_MM`; krawędź maty to geometria (zaokrąglenie z grafiką maty,
/// ciemny bok z gumy, cień i AO na blacie), nie jasny pas w teksturze.
pub(crate) const MAT_THICK_MM: f32 = 3.0;
const MAT_BEVEL_MM: f32 = 1.5;
/// Wysokość (Bevy Y, mm) wierzchu maty, na którym stoją podstawki. Nakładki leżące na macie
/// (pasma zasięgu P.7, znaczniki) biorą wysokość od tej stałej z małym odstępem, nie od 0
/// wpisanego na sztywno; blat leży niżej o `MAT_THICK_MM`.
pub const MAT_SURFACE_Y: f32 = 0.0;
/// Faktura tkaniny wierzchu maty (mapa normalnych, powtarzana): bok kafla (mm) i (px).
const FABRIC_TILE_MM: f32 = 4.8;
const FABRIC_TEX: usize = 256;
/// Przyciemnienie blatu przy macie (AO): odległości pierścieni od krawędzi maty (mm).
const MAT_AO_RINGS_MM: [f32; 8] = [0.0, 1.0, 2.5, 5.0, 9.0, 15.0, 25.0, 40.0];

/// Blat: bok (mm), promień, od którego blat ciemnieje do czerni (mm).
const TABLE_MM: f32 = 6000.0;
const TABLE_FADE_FROM_MM: f32 = 650.0;
const TABLE_FADE_TO_MM: f32 = 1900.0;
/// Drewno blatu (UI.7e): kafel powtarzany `TABLE_TILE_MM` x `TABLE_TILE_MM` z `TABLE_PLANKS`
/// deskami wzdłuż X, tekstura `TABLE_TEX` px z mapą normalnych.
const TABLE_TILE_MM: f32 = 1280.0;
const TABLE_TEX: usize = 2048;
const TABLE_PLANKS: usize = 8;

/// Niebo (tło) i źródło mapy otoczenia: bok ściany sześcianu (px).
const SKY_FACE: usize = 1024;
const ENV_FACE: usize = 256;
/// Mgławica liczona w niskiej rozdzielczości i rozciągana (jest gładka).
const NEBULA_FACE: usize = 96;
/// Jasność tła i mapy otoczenia (cd/m^2; przy domyślnej ekspozycji 1000 = wartość 1,0).
const SKY_BRIGHTNESS: f32 = 1000.0;
pub const ENV_INTENSITY: f32 = 2600.0;

/// Światło przy ustawieniach domyślnych (UI.7e; 100% suwaków): główne (słońce, lux)
/// i kontrowe (chłodne, naprzeciw słońca, nisko, bez cieni).
const KEY_LUX: f32 = 12000.0;
const RIM_LUX: f32 = 1100.0;
const RIM_OFFSET_DEG: f32 = 178.0;
const RIM_ELEVATION_DEG: f32 = 20.0;
/// Światło otoczenia kamery stołu bez mapy otoczenia i z nią.
const AMBIENT_PLAIN: f32 = 240.0;
const AMBIENT_WITH_ENV: f32 = 90.0;
/// Udział mapy otoczenia kamery stołu: stała część (połysk kadłubów zostaje także przy
/// zerowym doświetleniu) i część rosnąca z doświetleniem.
const ENV_BASE_SHARE: f32 = 0.35;
const ENV_FILL_SHARE: f32 = 0.5;

/// Kierunek do słońca (Bevy) z azymutu jak kurs rdzenia (0 = +Y rdzenia, zgodnie z zegarem
/// w widoku z góry) i wysokości nad matą (stopnie). Rdzeń (x, y) = Bevy (x, -z).
pub fn sun_dir(azimuth_deg: f32, elevation_deg: f32) -> Vec3 {
    let (a, e) = (azimuth_deg.to_radians(), elevation_deg.to_radians());
    Vec3::new(e.cos() * a.sin(), e.sin(), -e.cos() * a.cos())
}

/// Kierunki świateł, dla których liczona jest mapa otoczenia (łuna słońca i pasy kontry);
/// przy innym azymucie mapa jest obracana ([`LightRig::env_rotation`]).
fn key_pos() -> Vec3 {
    sun_dir(f32::from(SUN_AZIMUTH_DEFAULT), f32::from(SUN_ELEVATION.1))
}

fn rim_pos() -> Vec3 {
    sun_dir(
        f32::from(SUN_AZIMUTH_DEFAULT) + RIM_OFFSET_DEG,
        RIM_ELEVATION_DEG,
    )
}

/// Światło sceny z ustawień (UI.7e). Suwak siły słońca zmienia kontrast, nie tylko jasność:
/// słońce rośnie liniowo, doświetlenie cieni maleje jak odwrotność pierwiastka, więc przy 200%
/// stosunek światła do cienia rośnie 2,8 razy, a obraz jaśnieje tylko 2 razy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightRig {
    pub key_lux: f32,
    /// Kierunek do słońca (Bevy).
    pub key_dir: Vec3,
    pub rim_lux: f32,
    pub rim_dir: Vec3,
    pub ambient_plain: f32,
    pub ambient_env: f32,
    pub env_intensity: f32,
    /// Obrót mapy otoczenia: łuna słońca i kontra w niej idą za azymutem.
    pub env_rotation: Quat,
    pub mat_emissive: f32,
}

pub fn light_rig(g: &GraphicsSettings) -> LightRig {
    let light = f32::from(g.light.clamp(LIGHT_PCT.0, LIGHT_PCT.2)) / 100.0;
    let fill = f32::from(g.fill.clamp(FILL_PCT.0, FILL_PCT.2)) / 100.0 / light.sqrt();
    let az = f32::from(g.sun_azimuth % 360);
    let el = f32::from(g.sun_elevation.clamp(SUN_ELEVATION.0, SUN_ELEVATION.2));
    LightRig {
        key_lux: KEY_LUX * light,
        key_dir: sun_dir(az, el),
        rim_lux: RIM_LUX * fill,
        rim_dir: sun_dir(az + RIM_OFFSET_DEG, RIM_ELEVATION_DEG),
        ambient_plain: AMBIENT_PLAIN * fill,
        ambient_env: AMBIENT_WITH_ENV * fill,
        env_intensity: ENV_INTENSITY * (ENV_BASE_SHARE + ENV_FILL_SHARE * fill),
        env_rotation: Quat::from_rotation_y((f32::from(SUN_AZIMUTH_DEFAULT) - az).to_radians()),
        mat_emissive: MAT_EMISSIVE * fill,
    }
}

/// Rozdzielczość mapy cieni (bok kaskady): `High` 4096, `Potato` 1024, inaczej 2048.
fn shadow_map_size(gfx: Gfx) -> usize {
    if gfx.high {
        4096
    } else if gfx.potato {
        1024
    } else {
        2048
    }
}

/// Ujemne przesunięcie poziomu mipmap kamery stołu: tekstury kadłubów, podstawek i maty
/// o ćwierć do pół poziomu ostrzejsze (filtr pudełkowy mipmap rozmywa), bez migotania przy
/// MSAA (sprawdzone na zbliżeniu; -0,5 dawało jeszcze 4% więcej ostrości).
const MIP_BIAS: f32 = -0.35;

/// Kaskady cieni dopasowane do odległości kamery od punktu obrotu (mm): pierwsza kończy się
/// tuż za punktem obrotu (tam patrzy gracz), druga za dalszą krawędzią maty. Stałe granice
/// (do UI.7d: 1,7 m i 5,2 m) dawały przy zbliżeniu teksel cienia ok. 1,4 mm.
fn shadow_cascades(distance: f32) -> CascadeShadowConfig {
    let d = distance.max(50.0);
    CascadeShadowConfigBuilder {
        // Bevy w WebGL2 obsługuje jedną kaskadę. Musi obejmować też dalszą krawędź.
        num_cascades: if WEBGL2 { 1 } else { 2 },
        minimum_distance: 5.0,
        first_cascade_far_bound: d + 150.0,
        maximum_distance: d + 1500.0,
        overlap_proportion: 0.2,
    }
    .build()
}

pub struct ScenePlugin {
    /// Tryb skryptu i zrzutu: `Auto` = `Low` (zrzuty nie zależą od karty graficznej).
    pub headless: bool,
}

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        #[cfg(target_arch = "wasm32")]
        web_quality::install(app);
        #[cfg(target_arch = "wasm32")]
        if crate::mobile::lightweight() {
            web_mat::install(app);
        }
        #[cfg(target_arch = "wasm32")]
        if !WEBGL2 {
            web_ssao::install(app);
        }
        app.insert_resource(SceneHeadless(self.headless))
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .init_resource::<Gfx>()
            .init_resource::<SceneGlow>()
            .add_systems(Startup, setup_scene)
            .add_systems(
                Update,
                (
                    resolve_gfx,
                    apply_gfx,
                    apply_gloss,
                    apply_light,
                    fit_shadows,
                    throttle_env,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (select_mat, finish_mat, share_mat, trench::sync)
                    .chain()
                    .after(resolve_gfx)
                    .after(GameSet),
            )
            .add_systems(Update, smooth_hull_normals);
        if std::env::var_os("ICEWING_BENCH").is_some() {
            app.add_systems(Update, bench);
        }
    }
}

/// Pomiar wydajności (UI.7e): `ICEWING_BENCH=1` wyłącza synchronizację pionową i co 300
/// klatek (po rozgrzaniu) pisze średni i najdłuższy czas klatki.
fn bench(
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    time: Res<Time<Real>>,
    gfx: Res<Gfx>,
    mut acc: Local<(u32, f64, f64)>,
) {
    for mut w in &mut windows {
        if w.present_mode != bevy::window::PresentMode::AutoNoVsync {
            w.present_mode = bevy::window::PresentMode::AutoNoVsync;
        }
    }
    let dt = time.delta_secs_f64() * 1000.0;
    // Pierwsze 300 klatek: wczytywanie i kompilacja potoków.
    acc.0 += 1;
    if acc.0 <= 300 {
        return;
    }
    acc.1 += dt;
    acc.2 = acc.2.max(dt);
    if acc.0.is_multiple_of(300) {
        let avg = acc.1 / 300.0;
        info!(
            "bench: {gfx:?} średnio {avg:.2} ms ({:.0} FPS), najdłuższa {:.2} ms",
            1000.0 / avg,
            acc.2
        );
        acc.1 = 0.0;
        acc.2 = 0.0;
    }
}

#[derive(Resource, Clone, Copy)]
struct SceneHeadless(bool);

/// Ograniczenia renderera dotyczą bieżącego widoku. Ustawienia profilu pozostają
/// wspólne z WebGPU, także po otwarciu strony z innej przeglądarki.
#[derive(Resource, Clone, Copy)]
pub(crate) struct GraphicsSupport {
    pub bloom: bool,
    pub ssao: bool,
    large_textures: bool,
}

impl GraphicsSupport {
    #[cfg(all(feature = "webgl2", target_arch = "wasm32"))]
    fn webgl2(
        device: &bevy::render::renderer::RenderDevice,
        adapter: &bevy::render::renderer::RenderAdapter,
    ) -> Self {
        use bevy::render::render_resource::{TextureFormatFeatureFlags, TextureUsages};

        // Bloom wymaga dwóch celów HDR. W WebGL2 rozszerzenia buforów koloru
        // zmiennoprzecinkowego są opcjonalne, również na komputerach.
        let renderable = |format| {
            let caps = adapter.get_texture_format_features(format);
            caps.allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
                && caps.flags.contains(TextureFormatFeatureFlags::BLENDABLE)
        };
        let hdr = TextureFormat::Rgba16Float;
        Self {
            bloom: renderable(TextureFormat::Rg11b10Ufloat)
                && renderable(hdr)
                && adapter
                    .get_texture_format_features(hdr)
                    .flags
                    .contains(TextureFormatFeatureFlags::MULTISAMPLE_X4),
            // Ani SSAO Bevy, ani odczyt prepassu głębi w web_ssao nie działa w WebGL2.
            ssao: false,
            large_textures: device.limits().max_texture_dimension_2d >= 4096,
        }
    }

    fn apply(self, gfx: Gfx) -> Gfx {
        Gfx {
            high: gfx.high && self.large_textures,
            medium: gfx.medium || (gfx.high && !self.large_textures),
            ssao: gfx.ssao && self.ssao,
            bloom: gfx.bloom && self.bloom,
            ..gfx
        }
    }
}

/// Ustawienia grafiki po rozstrzygnięciu `Auto` i "wg jakości".
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gfx {
    /// `High`: mapa cieni 4096 z filtrem Gaussa, mata do 4096 px, poświata.
    pub high: bool,
    /// `Medium` (UI.7e): cienie (2048, najtańszy filtr) i odbicia jak w `High`, bez poświaty.
    pub medium: bool,
    /// `Potato` (UI.7e): poniżej `Low` - bez wygładzania krawędzi (MSAA), bez tła z mgławicą
    /// (jednolity kolor), bez światła kontrowego, mata 1024 px, mapy normalnych blatu i maty
    /// wyłączone.
    pub potato: bool,
    pub shadows: bool,
    pub reflections: bool,
    pub bloom: bool,
    pub ssao: bool,
}

impl Gfx {
    fn software_low(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return !self.table_detail()
            && !self.bloom
            && !self.ssao
            && !self.shadows
            && !self.reflections
            && crate::mobile::lightweight();
        #[cfg(not(target_arch = "wasm32"))]
        false
    }

    fn table_detail(&self) -> bool {
        !self.potato && (!cfg!(target_arch = "wasm32") || self.medium || self.high)
    }

    /// `auto`: jakość z wykrycia sprzętu dla `Auto` ([`auto_preset`]). Domyślnie: cienie
    /// i odbicia od `Medium`, poświata w `High`. SSAO tylko na wyraźne włączenie (UI.7e): w Bevy
    /// wymaga wyłączenia MSAA, a zastępcze SMAA zmiękcza krawędzie, przy niewielkim zysku na
    /// stole widzianym z góry.
    pub fn resolve(g: &GraphicsSettings, auto: GraphicsPreset) -> Gfx {
        let preset = match g.preset {
            GraphicsPreset::Auto => auto,
            p => p,
        };
        let high = preset == GraphicsPreset::High;
        let medium = preset == GraphicsPreset::Medium;
        Gfx {
            high,
            medium,
            potato: preset == GraphicsPreset::Potato,
            shadows: g.shadows.unwrap_or(high || medium),
            reflections: g.reflections.unwrap_or(high || medium),
            bloom: g.bloom.unwrap_or(high),
            ssao: g.ssao.unwrap_or(false),
        }
    }
}

/// `Auto`: tylko osobna karta graficzna daje `High`; zintegrowana, programowa, wirtualna albo
/// nieznana (także zanim renderer poda dane) = `Low` ("przy wątpliwości Low"). Typ urządzenia
/// wgpu porównujemy po nazwie wariantu, bo Bevy nie eksportuje `wgpu::DeviceType`.
pub fn auto_high(device_type: Option<&str>, headless: bool) -> bool {
    !headless && device_type == Some("DiscreteGpu")
}

/// Jakość dla `Auto` (UI.7e): osobna karta `High`, zintegrowana `Medium`, reszta (programowa,
/// wirtualna, nieznana, tryb skryptu i zrzutu) `Low`.
pub fn auto_preset(device_type: Option<&str>, headless: bool) -> GraphicsPreset {
    if auto_high(device_type, headless) {
        GraphicsPreset::High
    } else if !headless && device_type == Some("IntegratedGpu") {
        GraphicsPreset::Medium
    } else {
        GraphicsPreset::Low
    }
}

/// Mnożnik jasności nakładek na stole (otoczki, pierścień i podświetlenie wyboru): przy
/// poświacie nakładki świecą mocniej, żeby bloom dał im delikatną aureolę.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct SceneGlow(pub f32);

impl Default for SceneGlow {
    fn default() -> Self {
        SceneGlow(1.0)
    }
}

/// Jasność nakładek przy włączonej poświacie.
const GLOW_GAIN: f32 = 1.7;

/// Kadłub statku (model albo zastępcza bryła): lakier (clearcoat) wg przełącznika odbić.
#[derive(Component)]
pub struct HullGloss;

/// Lakier kadłuba przy włączonych odbiciach: siła i chropowatość. Bez odbić kadłub jest
/// półmatowy jak przed UI.7b (`Low` = dawny wygląd).
const HULL_CLEARCOAT: f32 = 0.25;
const HULL_CLEARCOAT_ROUGHNESS: f32 = 0.2;

/// Uchwyty sceny potrzebne po starcie.
#[derive(Resource)]
struct SceneAssets {
    sky: Handle<Image>,
    env: Handle<Image>,
    /// Przy niskim limicie tekstur magazynowych WebGPU Bevy nie uruchamia
    /// filtra map otoczenia. Wtedy liczymy mapę światła rozproszonego na CPU.
    fallback_diffuse: Option<Handle<Image>>,
    #[cfg(target_arch = "wasm32")]
    fallback_ssao: Option<web_ssao::ContactShadows>,
    mat_material: Handle<StandardMaterial>,
    /// Materiał blatu i mapy normalnych blatu i faktury maty (wyłączane w `Potato`).
    table_material: Handle<StandardMaterial>,
    table_normal: Handle<Image>,
    fabric_normal: Handle<Image>,
    /// Grafika maty z paczki w trakcie wczytywania (tylko w pamięci głównej, bez kopii na GPU).
    mat_source: Option<Handle<Image>>,
    /// Wypiekanie tekstury maty w tle (`AsyncComputeTaskPool`; 4096 px to ułamek sekundy, ale
    /// nie w klatce).
    mat_task: Option<Task<Image>>,
    /// Mata na stole (nazwa z `Pack::mats` albo `MAT_STARS`) i spodziewany bok tekstury;
    /// `None` przed pierwszym wyborem.
    mat_shown: Option<(String, usize)>,
}

/// Mapa otoczenia sceny (źródło IBL) dla innych kamer, np. kamer tacek kości (`dice3d.rs`).
#[derive(Resource, Clone)]
pub struct SceneEnv(pub Handle<Image>);

/// Światło rzucające cienie.
#[derive(Component)]
struct KeyLight;

/// Światło kontrowe.
#[derive(Component)]
struct RimLight;

#[derive(Component)]
struct TableBackground;

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    #[cfg(target_arch = "wasm32")] device: Res<bevy::render::renderer::RenderDevice>,
    #[cfg(target_arch = "wasm32")] adapter: Res<bevy::render::renderer::RenderAdapter>,
    #[cfg(target_arch = "wasm32")] mut shaders: ResMut<Assets<Shader>>,
) {
    let started = Instant::now();
    // Blat pod matą: deski z orzecha (kafel powtarzany, mapa normalnych), w oddali gaśnie do
    // czerni (łączy się z dołem tła). Wierzch blatu pod spodem maty (Y = -grubość maty).
    // Bound startup work even for the scenery hidden by the mobile Low preset.
    #[cfg(target_arch = "wasm32")]
    let divisor = if crate::mobile::touch_ui() {
        8
    } else if crate::mobile::lightweight() {
        2
    } else {
        1
    };
    #[cfg(not(target_arch = "wasm32"))]
    let divisor = 1;
    let detail_divisor = if crate::mobile::touch_ui() { 4 } else { 1 };
    let (wood, wood_normal) = wood_images(TABLE_TEX / divisor);
    let table_normal = images.add(wood_normal);
    let table_material = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(wood)),
        normal_map_texture: Some(table_normal.clone()),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(TABLE_MM / TABLE_TILE_MM)),
        // Satynowy lakier: słaby odblask (mocny rozjaśniałby blat pod kątem aż po horyzont,
        // gdzie zanikanie w kolorze wierzchołków nie sięga odbić).
        perceptual_roughness: 0.62,
        reflectance: 0.12,
        ..default()
    });
    commands.spawn((
        Name::new("Blat"),
        TableBackground,
        Mesh3d(meshes.add(table_mesh())),
        MeshMaterial3d(table_material.clone()),
        Transform::from_xyz(0.0, MAT_SURFACE_Y - MAT_THICK_MM, 0.0),
        NotShadowCaster,
    ));

    // Mata: 914,4 x 914,4 mm, środek (0,0), wierzch na Y = 0; neopren grubości
    // `MAT_THICK_MM` z zaokrągloną górną krawędzią (grafika maty zachodzi na zaokrąglenie),
    // bok z ciemnej gumy (rzuca cień na blat) i przyciemnienie blatu przy macie (AO).
    // Pierwsza klatka, zanim select_mat wczyta wybraną grafikę lub wygeneruje
    // gwiazdy w docelowej jakości. Nie licz pełnej tekstury dwa razy na starcie.
    let mat_tex = images.add(bake_mat(None, 256));
    let fabric_normal = images.add(fabric_normal_image(FABRIC_TEX / detail_divisor));
    let mat_material = materials.add(StandardMaterial {
        base_color_texture: Some(mat_tex.clone()),
        emissive_texture: Some(mat_tex),
        emissive: LinearRgba::gray(MAT_EMISSIVE),
        // Tkanina: matowa, z fakturą splotu (mapa normalnych w drugim kanale UV, powtarzana).
        perceptual_roughness: 0.9,
        reflectance: 0.2,
        normal_map_texture: Some(fabric_normal.clone()),
        normal_map_channel: bevy::mesh::UvChannel::Uv1,
        ..default()
    });
    commands.spawn((
        Name::new("Mata"),
        #[cfg(target_arch = "wasm32")]
        web_mat::MatSurface,
        Mesh3d(meshes.add(mat_top_mesh())),
        MeshMaterial3d(mat_material.clone()),
        Transform::from_xyz(0.0, MAT_SURFACE_Y, 0.0),
        NotShadowCaster,
    ));
    commands.spawn((
        Name::new("Mata - bok"),
        Mesh3d(meshes.add(mat_side_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.028, 0.028, 0.03),
            perceptual_roughness: 0.85,
            reflectance: 0.3,
            ..default()
        })),
        Transform::from_xyz(0.0, MAT_SURFACE_Y, 0.0),
    ));
    commands.spawn((
        Name::new("Mata - cień na blacie"),
        TableBackground,
        Mesh3d(meshes.add(mat_ao_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::BLACK,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(0.0, MAT_SURFACE_Y - MAT_THICK_MM + 0.15, 0.0),
        NotShadowCaster,
        NotShadowReceiver,
    ));

    // Światło główne (cienie wg ustawień) i kontrowe; kierunek, siłę i kaskady cieni
    // ustawiają `apply_light` i `fit_shadows`.
    let rig = light_rig(&GraphicsSettings::default());
    commands.spawn((
        Name::new("Światło główne"),
        KeyLight,
        DirectionalLight {
            illuminance: rig.key_lux,
            color: Color::srgb(1.0, 0.965, 0.92),
            shadow_maps_enabled: false,
            // Jednostka sceny to 1 mm: przesunięcie głębi w mm.
            shadow_depth_bias: 0.5,
            shadow_normal_bias: 1.6,
            ..default()
        },
        shadow_cascades(OrbitCamera::default().distance),
        Transform::from_translation(rig.key_dir * 1000.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    if !WEBGL2 {
        commands.spawn((
            Name::new("Światło kontrowe"),
            RimLight,
            DirectionalLight {
                illuminance: rig.rim_lux,
                color: Color::srgb(0.70, 0.80, 1.0),
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(rig.rim_dir * 1000.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }

    let nebula = Nebula::new();
    let sky = images.add(cube_image(
        SKY_FACE / divisor,
        |d, n| sky_radiance(d, n, &nebula),
        true,
    ));
    let sky_ms = started.elapsed();
    let env = images.add(cube_image(
        ENV_FACE / detail_divisor,
        |d, (f, _, _, u, v)| env_radiance(d, nebula.at(f, u, v)),
        false,
    ));
    #[cfg(target_arch = "wasm32")]
    let fallback_diffuse = (device.limits().max_storage_textures_per_shader_stage < 6)
        .then(|| images.add(diffuse_cube()));
    #[cfg(not(target_arch = "wasm32"))]
    let fallback_diffuse = None;
    #[cfg(all(feature = "webgl2", target_arch = "wasm32"))]
    commands.insert_resource(GraphicsSupport::webgl2(&device, &adapter));
    #[cfg(not(all(feature = "webgl2", target_arch = "wasm32")))]
    commands.insert_resource(GraphicsSupport {
        bloom: true,
        ssao: true,
        large_textures: true,
    });
    commands.insert_resource(SceneEnv(env.clone()));
    commands.insert_resource(SceneAssets {
        sky,
        env,
        fallback_diffuse,
        #[cfg(target_arch = "wasm32")]
        fallback_ssao: if WEBGL2 {
            None
        } else {
            web_ssao::fallback(&device, &adapter, &mut shaders)
        },
        mat_material,
        table_material,
        table_normal,
        fabric_normal,
        mat_source: None,
        mat_task: None,
        mat_shown: None,
    });
    info!(
        "scena: tekstury policzone w {:?} (tło {sky_ms:?})",
        started.elapsed()
    );
}

/// Mata do pokazania wg ustawienia (UI.7c): nazwa maty z paczki i jej ścieżka albo `None`
/// (mata z gwiazdami). Pusty wybór = pierwsza istniejąca z `MAT_DEFAULTS`; wybór, którego nie
/// ma w paczce, też daje domyślną.
fn wanted_mat(choice: &str, mats: &[MatEntry]) -> Option<MatEntry> {
    if choice == MAT_STARS {
        return None;
    }
    let find = |n: &str| mats.iter().find(|e| e.name == n).cloned();
    find(choice)
        .or_else(|| trench::fallback(choice).and_then(find))
        .or_else(|| MAT_DEFAULTS.iter().find_map(|n| find(n)))
}

/// Wysyłamy nazwę rozwiązaną z lokalnej paczki, również gdy w profilu wybrano domyślną
/// matę albo trzeba było zastąpić uszkodzony obraz gwiazdami. Sesja pomija duplikaty.
fn share_mat(assets: Option<Res<SceneAssets>>, mut game: ResMut<Game>) {
    if let Some((id, _)) = assets.as_ref().and_then(|a| a.mat_shown.as_ref())
        && let Some(session) = game.session.as_mut()
    {
        session.set_host_mat(id);
    }
}

/// Wybór hosta obowiązuje tylko w sesji. Zakończenie jej przywraca lokalne ustawienie.
/// Ścieżka pochodzi wyłącznie z indeksu paczki. Jakość grafiki pozostaje lokalna.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn select_mat(
    settings: Res<AppSettings>,
    game: Res<Game>,
    mut last_choice: Local<String>,
    gfx: Res<Gfx>,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    assets: Option<ResMut<SceneAssets>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut loads: ResMut<MediaLoads>,
) {
    let Some(mut assets) = assets else { return };
    let choice = trench::mat(&game).unwrap_or_else(|| {
        game.session
            .as_ref()
            .and_then(|s| s.remote_mat())
            .unwrap_or(&settings.mat)
    });
    if assets.mat_shown.is_some() && last_choice.as_str() == choice && !gfx.is_changed() {
        return;
    }
    choice.clone_into(&mut last_choice);
    let want = wanted_mat(choice, &pack.mats());
    // Zmiana jakości wypieka matę od nowa tylko wtedy, gdy zmienia to rozmiar tekstury (bez
    // wymiarów w indeksie: zawsze).
    let key = match &want {
        Some(e) => (
            e.name.clone(),
            mat_side(Some(e.side.map_or(MAT_TEX_MAX_HIGH, |s| s as usize)), *gfx),
        ),
        None => (MAT_STARS.to_string(), mat_side(None, *gfx)),
    };
    if assets.mat_shown.as_ref() == Some(&key) {
        return;
    }
    assets.mat_shown = Some(key);
    assets.mat_task = None;
    match want {
        Some(e) => {
            info!(
                "mata: {} ({} px)",
                e.name,
                e.side.map_or("?".into(), |s| s.to_string())
            );
            // Źródło tylko w pamięci głównej: na GPU idzie dopiero wypieczona tekstura.
            assets.mat_source = Some(
                server
                    .load_builder()
                    .with_settings(|s: &mut ImageLoaderSettings| {
                        s.asset_usage = RenderAssetUsages::MAIN_WORLD;
                    })
                    .load(e.path),
            );
            loads.scene_pending = true;
        }
        None => {
            assets.mat_source = None;
            loads.scene_pending = false;
            let handle = images.add(bake_mat(None, mat_side(None, *gfx)));
            set_mat_texture(&mut materials, &assets.mat_material, handle);
        }
    }
}

fn set_mat_texture(
    materials: &mut Assets<StandardMaterial>,
    material: &Handle<StandardMaterial>,
    texture: Handle<Image>,
) {
    if let Some(mut m) = materials.get_mut(material) {
        m.base_color_texture = Some(texture.clone());
        m.emissive_texture = Some(texture);
    }
}

/// Grafika maty z paczki po wczytaniu: wypiekanie w tle (maty epickie 6x3: środkowy kwadrat;
/// rozdzielczość wg [`mat_tex_side`], krawędź, mipmapy), potem podmiana w materiale. Źródło
/// (do 4096 x 4096 px, 64 MB; mata epicka 6912 x 3641, 96 MB) idzie z zasobów do zadania
/// i znika po wypieczeniu.
fn finish_mat(
    assets: Option<ResMut<SceneAssets>>,
    gfx: Res<Gfx>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut loads: ResMut<MediaLoads>,
    server: Res<AssetServer>,
) {
    let Some(mut assets) = assets else { return };
    if let Some(task) = assets.mat_task.as_mut() {
        if let Some(baked) = check_ready(task) {
            assets.mat_task = None;
            let handle = images.add(baked);
            set_mat_texture(&mut materials, &assets.mat_material, handle);
            loads.scene_pending = false;
        }
        return;
    }
    let Some(src) = assets.mat_source.clone() else {
        return;
    };
    let g = *gfx;
    let job: Box<dyn FnOnce() -> Image + Send> =
        if matches!(server.load_state(&src), bevy::asset::LoadState::Failed(_)) {
            warn!("grafika maty nie wczytana: mata z gwiazdami");
            assets.mat_shown = Some((MAT_STARS.into(), mat_side(None, g)));
            Box::new(move || bake_mat(None, mat_side(None, g)))
        } else {
            // Jeszcze się wczytuje: nic do zabrania.
            let Some(img) = images.remove(&src) else {
                return;
            };
            let size = img.texture_descriptor.size;
            let (w, h) = (size.width as usize, size.height as usize);
            let ok_format = matches!(
                img.texture_descriptor.format,
                TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
            );
            match img.data.filter(|d| ok_format && d.len() == w * h * 4) {
                Some(d) => Box::new(move || {
                    let started = Instant::now();
                    let n = mat_side(Some(w.min(h)), g);
                    let out = bake_mat(Some((&d, w, h)), n);
                    info!(
                        "mata: tekstura {n} px z {w} x {h} px w {:?}",
                        started.elapsed()
                    );
                    out
                }),
                None => {
                    warn!("grafika maty w nieobsługiwanym formacie: mata z gwiazdami");
                    assets.mat_shown = Some((MAT_STARS.into(), mat_side(None, g)));
                    Box::new(move || bake_mat(None, mat_side(None, g)))
                }
            }
        };
    assets.mat_source = None;
    assets.mat_task = Some(AsyncComputeTaskPool::get().spawn(async move { job() }));
}

/// Czytelna nazwa maty z nazwy pliku modu (`standard-02-dark-blue-nebula` -> `Dark Blue
/// Nebula`; maty epickie z dopiskiem, bo na stole jest ich środkowy kwadrat).
pub fn mat_label(name: &str) -> String {
    let (epic, rest) = match name.split_once('-') {
        Some(("standard", r)) => (false, r),
        Some(("epic", r)) => (true, r),
        _ => (false, name),
    };
    // Numer porządkowy z modu pomijamy.
    let rest = match rest.split_once('-') {
        Some((num, r)) if num.chars().all(|c| c.is_ascii_digit()) => r,
        _ => rest,
    };
    let words: Vec<String> = rest
        .split('-')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        })
        .collect();
    let label = words.join(" ");
    if epic {
        format!("{label} (epic, centre)")
    } else {
        label
    }
}

/// Rozstrzyga ustawienia grafiki (przy każdej zmianie ustawień albo po wykryciu sprzętu).
fn resolve_gfx(
    settings: Res<AppSettings>,
    #[cfg(target_arch = "wasm32")] quality: Res<web_quality::Current>,
    support: Res<GraphicsSupport>,
    adapter: Option<Res<RenderAdapterInfo>>,
    headless: Res<SceneHeadless>,
    mut gfx: ResMut<Gfx>,
    mut glow: ResMut<SceneGlow>,
) {
    let changed = settings.is_changed() || adapter.as_ref().is_some_and(|a| a.is_changed());
    #[cfg(target_arch = "wasm32")]
    let changed = changed || quality.is_changed();
    if !changed {
        return;
    }
    let device = adapter.map(|a| format!("{:?}", a.device_type));
    let auto = auto_preset(device.as_deref(), headless.0);
    // BrowserWebGpu reports Other even on a discrete GPU.
    #[cfg(target_arch = "wasm32")]
    let auto = if quality.0 == GraphicsPreset::Auto {
        auto
    } else {
        quality.0
    };
    let next = support.apply(Gfx::resolve(&settings.graphics, auto));
    if *gfx != next {
        info!("grafika: {next:?}");
        *gfx = next;
    }
    let g = SceneGlow(if next.bloom { GLOW_GAIN } else { 1.0 });
    if *glow != g {
        *glow = g;
    }
}

/// Przestawia światło i kamerę stołu wg [`Gfx`] (bez restartu). Kamera może powstać później
/// niż zasób, więc stan zastosowany pamiętamy osobno. Siłę i kierunek świateł ustawia
/// [`apply_light`]; tu wartości z [`light_rig`] tylko przy wstawianiu składników.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // parametry systemu Bevy
fn apply_gfx(
    mut commands: Commands,
    gfx: Res<Gfx>,
    #[cfg(target_arch = "wasm32")] game: Res<Game>,
    settings: Res<AppSettings>,
    assets: Option<Res<SceneAssets>>,
    cams: Query<Entity, With<OrbitCamera>>,
    mut lights: Query<&mut DirectionalLight, With<KeyLight>>,
    mut rim: Query<&mut Visibility, With<RimLight>>,
    #[cfg(target_arch = "wasm32")] mut background: Query<
        &mut Visibility,
        (With<TableBackground>, Without<RimLight>),
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut applied: Local<Option<(Entity, Gfx, bool)>>,
) {
    let (Ok(cam), Some(assets)) = (cams.single(), assets) else {
        return;
    };
    // Nie rysuj stołu pod nieprzezroczystym ekranem startowym. Ta sama kamera
    // nadal obsługuje egui. Powtórki i obserwator nie mają własnej sesji.
    #[cfg(target_arch = "wasm32")]
    let lobby = game.session.is_none() && game.observer.is_none();
    #[cfg(not(target_arch = "wasm32"))]
    let lobby = false;
    let g = if lobby {
        Gfx {
            shadows: false,
            reflections: false,
            bloom: false,
            ssao: false,
            ..*gfx
        }
    } else {
        *gfx
    };
    if *applied == Some((cam, g, lobby)) {
        return;
    }
    let previous = applied
        .replace((cam, g, lobby))
        .filter(|(e, _, _)| *e == cam);
    let prev = previous.map(|(_, p, _)| p);
    let lobby_changed = previous.is_none_or(|(_, _, old)| old != lobby);
    let rig = light_rig(&settings.graphics);
    for mut l in &mut lights {
        if l.shadow_maps_enabled != g.shadows {
            l.shadow_maps_enabled = g.shadows;
        }
    }
    let changed = |f: fn(&Gfx) -> bool| prev.is_none_or(|p| f(&p) != f(&g));
    let mut c = commands.entity(cam);
    if prev.is_none() {
        c.insert(bevy::render::camera::MipBias(MIP_BIAS));
        #[cfg(not(target_arch = "wasm32"))]
        c.insert(Tonemapping::TonyMcMapface);
    }
    #[cfg(target_arch = "wasm32")]
    if changed(Gfx::software_low) {
        use bevy::core_pipeline::tonemapping::DebandDither;
        if g.software_low() {
            c.insert((Tonemapping::None, DebandDither::Disabled));
        } else {
            c.insert((Tonemapping::TonyMcMapface, DebandDither::Enabled));
        }
        for mut visibility in &mut background {
            *visibility = if g.software_low() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
    if changed(|g| g.high) {
        // Filtr cieni: Gauss (miękkie, bez ząbków) w `High`, sprzętowy 2x2 (jedno próbkowanie)
        // w pozostałych.
        c.insert(if g.high {
            ShadowFilteringMethod::Gaussian
        } else {
            ShadowFilteringMethod::Hardware2x2
        });
    }
    #[cfg(target_arch = "wasm32")]
    if lobby_changed {
        use bevy::camera::visibility::RenderLayers;
        if lobby {
            c.insert(RenderLayers::none());
        } else {
            c.remove::<RenderLayers>();
        }
    }
    if lobby_changed || changed(|g| g.potato) || changed(Gfx::software_low) {
        // `Potato`: tło jednolite (`ClearColor`), jedno światło, bez map normalnych.
        if g.potato || lobby || g.software_low() {
            c.remove::<Skybox>();
        } else {
            c.insert(Skybox {
                image: Some(assets.sky.clone()),
                brightness: SKY_BRIGHTNESS,
                ..default()
            });
        }
        for mut v in &mut rim {
            *v = if g.potato {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
    if changed(Gfx::table_detail) {
        for (material, normal) in [
            (&assets.table_material, &assets.table_normal),
            (&assets.mat_material, &assets.fabric_normal),
        ] {
            if let Some(mut m) = materials.get_mut(material) {
                m.normal_map_texture = g.table_detail().then(|| normal.clone());
            }
        }
    }
    c.insert(AmbientLight {
        color: Color::srgb(0.86, 0.9, 1.0),
        brightness: ambient(&rig, g),
        ..default()
    });
    if changed(|g| g.reflections) {
        c.remove::<(GeneratedEnvironmentMapLight, EnvironmentMapLight)>();
        if g.reflections {
            if let Some(diffuse) = &assets.fallback_diffuse {
                c.insert(EnvironmentMapLight {
                    diffuse_map: diffuse.clone(),
                    specular_map: assets.env.clone(),
                    intensity: rig.env_intensity,
                    rotation: rig.env_rotation,
                    ..default()
                });
            } else {
                c.insert(GeneratedEnvironmentMapLight {
                    environment_map: assets.env.clone(),
                    intensity: rig.env_intensity,
                    rotation: rig.env_rotation,
                    ..default()
                });
            }
        }
    }
    if changed(|g| g.bloom) {
        if g.bloom {
            c.insert(bloom());
        } else {
            c.remove::<(Bloom, Hdr)>();
        }
    }
    if changed(|g| g.ssao) {
        #[cfg(target_arch = "wasm32")]
        let fallback = assets.fallback_ssao.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        let fallback = false;
        if g.ssao && !fallback {
            c.insert(ScreenSpaceAmbientOcclusion {
                quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
                // Jednostki widoku to mm: zasięg kilku centymetrów (styk podstawki, kadłub
                // nad matą).
                radius: 28.0,
                constant_object_thickness: 6.0,
            });
        } else {
            c.remove::<(ScreenSpaceAmbientOcclusion, DepthPrepass, NormalPrepass)>();
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(effect) = &assets.fallback_ssao {
            if g.ssao {
                c.insert((effect.clone(), DepthPrepass));
            } else {
                c.remove::<web_ssao::ContactShadows>();
            }
        }
    }
    if lobby_changed || changed(|g| g.ssao) || changed(|g| g.potato) || changed(Gfx::table_detail) {
        // SSAO w Bevy wymaga wyłączonego MSAA; krawędzie wygładza wtedy SMAA. `Potato`: bez
        // wygładzania. Próba P.10 (zrzuty 2560x1440, bliski i daleki kadr): MSAA 4x daje
        // najczystsze krawędzie; SMAA zostawia ząbki na długich krawędziach skrzydeł i kropkuje
        // krawędź maty; TAA zmiękcza tekstury kadłubów i podstawek, a przy obrocie kamery
        // rozmywa nadruki podstawek i obwódki kolejki (gizmo bez wektorów ruchu), więc odpada;
        // wyostrzanie CAS wyciąga splot tkaniny maty, więc też nie.
        if g.ssao && !g.potato && !lobby {
            c.insert((
                Msaa::Off,
                Smaa {
                    preset: SmaaPreset::High,
                },
            ));
        } else {
            c.remove::<Smaa>().insert(if g.table_detail() && !lobby {
                Msaa::Sample4
            } else {
                Msaa::Off
            });
        }
    }
}

/// Światło otoczenia kamery stołu: z mapą otoczenia słabsze (mapa sama doświetla); w `Potato`
/// przejmuje część wyłączonej kontry.
fn ambient(rig: &LightRig, g: Gfx) -> f32 {
    if g.reflections {
        rig.ambient_env
    } else if g.potato || WEBGL2 {
        rig.ambient_plain * 1.3
    } else {
        rig.ambient_plain
    }
}

/// Światło wg ustawień (UI.7e, bez restartu): kierunek i siła słońca, kontra, otoczenie
/// kamery stołu, obrót i siła mapy otoczenia, świecenie maty. Tylko przy zmianie wartości.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // parametry systemu Bevy
fn apply_light(
    settings: Res<AppSettings>,
    gfx: Res<Gfx>,
    assets: Option<Res<SceneAssets>>,
    mut key: Query<(&mut DirectionalLight, &mut Transform), With<KeyLight>>,
    mut rim: Query<(&mut DirectionalLight, &mut Transform), (With<RimLight>, Without<KeyLight>)>,
    mut cams: Query<
        (
            Option<&mut AmbientLight>,
            Option<&mut GeneratedEnvironmentMapLight>,
            Option<&mut EnvironmentMapLight>,
        ),
        With<OrbitCamera>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut applied: Local<Option<(LightRig, Gfx, usize)>>,
) {
    let rig = light_rig(&settings.graphics);
    let cams_n = cams.iter().len();
    if applied.as_ref() == Some(&(rig, *gfx, cams_n)) {
        return;
    }
    *applied = Some((rig, *gfx, cams_n));
    let look =
        |dir: Vec3| Transform::from_translation(dir * 1000.0).looking_at(Vec3::ZERO, Vec3::Y);
    for (mut l, mut t) in &mut key {
        l.illuminance = rig.key_lux;
        *t = look(rig.key_dir);
    }
    for (mut l, mut t) in &mut rim {
        l.illuminance = rig.rim_lux;
        *t = look(rig.rim_dir);
    }
    for (amb, generated, env) in &mut cams {
        if let Some(mut a) = amb {
            a.brightness = ambient(&rig, *gfx);
        }
        if let Some(mut e) = generated {
            e.intensity = rig.env_intensity;
            e.rotation = rig.env_rotation;
        }
        if let Some(mut e) = env {
            e.intensity = rig.env_intensity;
            e.rotation = rig.env_rotation;
        }
    }
    if let Some(assets) = assets
        && let Some(mut m) = materials.get_mut(&assets.mat_material)
    {
        m.emissive = LinearRgba::gray(rig.mat_emissive);
    }
}

/// Bevy filters generated environment maps every frame. The table uses a
/// static map, so keep the filtered textures after warm-up and refresh them
/// briefly at intervals to cover pipelines that finished compiling late.
const ENV_WARMUP: u32 = 300;
const ENV_REFRESH: u32 = 1800;

#[allow(clippy::type_complexity)] // zapytania systemu Bevy
fn throttle_env(
    mut commands: Commands,
    gfx: Res<Gfx>,
    settings: Res<AppSettings>,
    assets: Option<Res<SceneAssets>>,
    cams: Query<
        (
            Entity,
            Has<GeneratedEnvironmentMapLight>,
            Option<&EnvironmentMapLight>,
        ),
        With<OrbitCamera>,
    >,
    others: Query<(Entity, &GeneratedEnvironmentMapLight), Without<OrbitCamera>>,
    mut frames: Local<u32>,
) {
    let (Ok((cam, generated, env)), Some(assets)) = (cams.single(), assets) else {
        return;
    };
    // Share the filtered table map with the dice trays. Otherwise Bevy filters
    // the same source separately for every camera, including inactive cameras.
    if let Some(env) = env {
        for (e, g) in &others {
            if g.environment_map == assets.env {
                commands
                    .entity(e)
                    .remove::<(GeneratedEnvironmentMapLight, EnvironmentMapLight)>()
                    .insert(EnvironmentMapLight {
                        diffuse_map: env.diffuse_map.clone(),
                        specular_map: env.specular_map.clone(),
                        intensity: g.intensity,
                        rotation: g.rotation,
                        affects_lightmapped_mesh_diffuse: g.affects_lightmapped_mesh_diffuse,
                    });
            }
        }
    }
    if !gfx.reflections || gfx.is_changed() {
        *frames = 0;
        return;
    }
    if env.is_none() || assets.fallback_diffuse.is_some() {
        // Bevy jeszcze nie założył map docelowych.
        return;
    }
    *frames = frames.saturating_add(1);
    let n = *frames;
    let want = n < ENV_WARMUP || (n - ENV_WARMUP) % ENV_REFRESH < 3;
    if want && !generated {
        let rig = light_rig(&settings.graphics);
        commands.entity(cam).insert(GeneratedEnvironmentMapLight {
            environment_map: assets.env.clone(),
            intensity: rig.env_intensity,
            rotation: rig.env_rotation,
            ..default()
        });
    } else if !want && generated {
        commands
            .entity(cam)
            .remove::<GeneratedEnvironmentMapLight>();
    }
}

/// Mapa cieni: rozdzielczość wg jakości, kaskady wg odległości kamery stołu (co klatkę, gdy
/// odległość zmieni się o ponad 1%).
fn fit_shadows(
    gfx: Res<Gfx>,
    cams: Query<&OrbitCamera>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut lights: Query<&mut CascadeShadowConfig, With<KeyLight>>,
    mut fitted: Local<f32>,
) {
    let size = shadow_map_size(*gfx);
    if map.size != size {
        map.size = size;
    }
    let Ok(cam) = cams.single() else {
        return;
    };
    if (cam.distance - *fitted).abs() <= *fitted * 0.01 {
        return;
    }
    *fitted = cam.distance;
    for mut c in &mut lights {
        *c = shadow_cascades(cam.distance);
    }
}

/// Lakier kadłubów wg przełącznika odbić: po zmianie ustawień wszystkie, poza tym nowe
/// kadłuby i kadłuby z podmienionym materiałem (model nie wczytany = zastępcza bryła).
#[allow(clippy::type_complexity)] // zapytania systemu Bevy
fn apply_gloss(
    gfx: Res<Gfx>,
    all: Query<&MeshMaterial3d<StandardMaterial>, With<HullGloss>>,
    fresh: Query<
        &MeshMaterial3d<StandardMaterial>,
        (
            With<HullGloss>,
            Or<(Added<HullGloss>, Changed<MeshMaterial3d<StandardMaterial>>)>,
        ),
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (coat, rough) = if gfx.reflections {
        (HULL_CLEARCOAT, HULL_CLEARCOAT_ROUGHNESS)
    } else {
        (0.0, 0.5)
    };
    let mut set = |m: &MeshMaterial3d<StandardMaterial>| {
        // Odczyt przed zapisem: `get_mut` oznacza materiał jako zmieniony (ponowne
        // przygotowanie w GPU), więc tylko gdy wartość naprawdę inna.
        if materials.get(&m.0).is_some_and(|x| x.clearcoat != coat)
            && let Some(mut x) = materials.get_mut(&m.0)
        {
            x.clearcoat = coat;
            x.clearcoat_perceptual_roughness = rough;
        }
    };
    if gfx.is_changed() {
        all.iter().for_each(&mut set);
    } else {
        fresh.iter().for_each(&mut set);
    }
}

/// Kąt (stopnie) między sąsiednimi ścianami kadłuba, od którego krawędź zostaje ostra
/// ([`smooth_hull_normals`]). Modele z modu TTS mają 1-6 tys. trójkątów, a normalne z OBJ
/// w dużej części płaskie (23-55% narożników ma normalną swojej ściany, zmierzone na X-wingu,
/// YT-1300, HWK, TIE i B-wingu): obłe kadłuby wyglądały na "pocięte w trójkąty". 40 stopni
/// wygładza krzywizny (kadłub z 8-12 ścian na obwodzie) i zostawia ostre krawędzie skrzydeł.
const HULL_CREASE_DEG: f32 = 40.0;

/// Wygładza normalne wczytanych modeli kadłubów (UI.7e): raz na siatkę (modele tego samego
/// statku dzielą siatkę), na procesorze, przed lub tuż po pierwszym wysłaniu na kartę.
/// Zastępcze bryły (siatki bez ścieżki) zostają bez zmian.
fn smooth_hull_normals(
    hulls: Query<&Mesh3d, With<HullGloss>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut done: Local<bevy::platform::collections::HashSet<AssetId<Mesh>>>,
    #[cfg(target_arch = "wasm32")] preloaded: Option<Res<crate::table::PreloadedHulls>>,
) {
    let handles = hulls.iter().map(|m| &m.0);
    #[cfg(target_arch = "wasm32")]
    let handles = handles.chain(preloaded.iter().flat_map(|h| &h.meshes));
    for handle in handles {
        let id = handle.id();
        if handle.path().is_none() || done.contains(&id) {
            continue;
        }
        let Some(mesh) = meshes.get(id) else {
            continue;
        };
        done.insert(id);
        let pos = match mesh.try_attribute_option(Mesh::ATTRIBUTE_POSITION) {
            Ok(Some(bevy::mesh::VertexAttributeValues::Float32x3(p))) => p,
            _ => continue,
        };
        let nrm = match mesh.try_attribute_option(Mesh::ATTRIBUTE_NORMAL) {
            Ok(Some(bevy::mesh::VertexAttributeValues::Float32x3(n))) => n,
            _ => continue,
        };
        let Ok(Some(idx)) = mesh.try_indices_option() else {
            continue;
        };
        let idx: Vec<u32> = idx.iter().map(|i| i as u32).collect();
        let smoothed = crease_normals(pos, nrm, &idx, HULL_CREASE_DEG.to_radians().cos());
        if let Some(mut mesh) = meshes.get_mut(id) {
            let _ = mesh.try_insert_attribute(Mesh::ATTRIBUTE_NORMAL, smoothed);
        }
    }
}

/// Normalne wygładzone z progiem kąta ("auto smooth"): narożnik dostaje średnią (ważoną kątem
/// w narożniku) normalnych ścian, które stykają się z nim w tym samym punkcie przestrzeni
/// (także przez szwy UV, gdzie wierzchołki są rozdzielone) i odchylają się od którejś z jego
/// własnych ścian o mniej niż próg (`crease_cos` = cos kąta). Wierzchołki bez ścian
/// i zdegenerowane zostają z normalną źródłową `fallback`.
fn crease_normals(
    pos: &[[f32; 3]],
    fallback: &[[f32; 3]],
    idx: &[u32],
    crease_cos: f32,
) -> Vec<[f32; 3]> {
    use std::collections::BTreeMap;
    let n = pos.len();
    let tris: Vec<[usize; 3]> = idx
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|i| i as usize))
        .filter(|t| t.iter().all(|&i| i < n))
        .collect();
    // Spawanie po położeniu (siatka 1e-5 jednostki modelu, ok. 0,2 um).
    let mut groups: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let group: Vec<usize> = pos
        .iter()
        .map(|p| {
            let key = p.map(|c| (f64::from(c) * 1e5).round() as i64);
            let next = groups.len();
            *groups.entry(key).or_insert(next)
        })
        .collect();
    let face_n: Vec<Vec3> = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| Vec3::from(pos[i]));
            (b - a).cross(c - a).normalize_or_zero()
        })
        .collect();
    let mut group_faces: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (f, t) in tris.iter().enumerate() {
        if face_n[f] == Vec3::ZERO {
            continue;
        }
        for &v in t {
            vert_faces[v].push(f);
            if group_faces[group[v]].last() != Some(&f) {
                group_faces[group[v]].push(f);
            }
        }
    }
    // Kąt ściany `f` w narożniku leżącym w punkcie grupy `g`.
    let corner_angle = |f: usize, g: usize| -> f32 {
        let t = tris[f];
        let k = (0..3).find(|&k| group[t[k]] == g).unwrap_or(0);
        let p = Vec3::from(pos[t[k]]);
        let e1 = Vec3::from(pos[t[(k + 1) % 3]]) - p;
        let e2 = Vec3::from(pos[t[(k + 2) % 3]]) - p;
        e1.angle_between(e2)
    };
    (0..n)
        .map(|v| {
            let own = &vert_faces[v];
            if own.is_empty() {
                return fallback.get(v).copied().unwrap_or([0.0, 1.0, 0.0]);
            }
            let g = group[v];
            let mut sum = Vec3::ZERO;
            for &f in &group_faces[g] {
                if own.iter().any(|&o| face_n[f].dot(face_n[o]) >= crease_cos) {
                    sum += face_n[f] * corner_angle(f, g);
                }
            }
            let s = sum.normalize_or_zero();
            if s == Vec3::ZERO {
                fallback.get(v).copied().unwrap_or([0.0, 1.0, 0.0])
            } else {
                s.to_array()
            }
        })
        .collect()
}

/// Delikatna poświata: tylko to, co jaśniejsze od bieli (podświetlenie wyboru, otoczki,
/// najjaśniejsze gwiazdy i odblaski), dostaje aureolę; reszta obrazu bez rozmycia.
fn bloom() -> Bloom {
    Bloom {
        intensity: 0.16,
        low_frequency_boost: 0.5,
        prefilter: BloomPrefilter {
            threshold: 0.85,
            threshold_softness: 0.35,
        },
        composite_mode: BloomCompositeMode::Additive,
        ..Bloom::NATURAL
    }
}

// --- Obrazy liczone na starcie ----------------------------------------------------------------

/// Hasz całkowity -> 0..1.
fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Szum wartości 3D (trójliniowy, wygładzony).
fn noise3(p: Vec3, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let (u, v, w) = (smooth(f.x), smooth(f.y), smooth(f.z));
    let c = |dx, dy, dz| hash(x + dx, y + dy, z + dz, seed);
    let x00 = c(0, 0, 0) + (c(1, 0, 0) - c(0, 0, 0)) * u;
    let x10 = c(0, 1, 0) + (c(1, 1, 0) - c(0, 1, 0)) * u;
    let x01 = c(0, 0, 1) + (c(1, 0, 1) - c(0, 0, 1)) * u;
    let x11 = c(0, 1, 1) + (c(1, 1, 1) - c(0, 1, 1)) * u;
    let y0 = x00 + (x10 - x00) * v;
    let y1 = x01 + (x11 - x01) * v;
    y0 + (y1 - y0) * w
}

fn fbm3(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += amp * noise3(p * freq, seed + o);
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}

/// Kierunek świata (Bevy) dla teksela ściany sześcianu. Ściany w kolejności wgpu (+X, -X,
/// +Y, -Y, +Z, -Z); Bevy próbkuje sześcian z odwróconym Z (sześciany są lewoskrętne), więc
/// kierunek świata ma Z z przeciwnym znakiem.
fn face_dir(face: usize, u: f32, v: f32) -> Vec3 {
    let d = match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    };
    let d = d.normalize();
    Vec3::new(d.x, d.y, -d.z)
}

/// Mgławica w niskiej rozdzielczości (barwa liniowa), czytana dwuliniowo w ścianie.
struct Nebula {
    faces: Vec<Vec<Vec3>>,
}

impl Nebula {
    fn new() -> Self {
        let n = NEBULA_FACE;
        let faces = (0..6)
            .map(|f| {
                let mut v = Vec::with_capacity(n * n);
                for y in 0..n {
                    for x in 0..n {
                        let u = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                        let w = (y as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                        v.push(nebula_color(face_dir(f, u, w)));
                    }
                }
                v
            })
            .collect();
        Nebula { faces }
    }

    /// Wartość w punkcie ściany `face` (u, v w 0..1).
    fn at(&self, face: usize, u: f32, v: f32) -> Vec3 {
        let n = NEBULA_FACE;
        let fx = (u * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let fy = (v * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(n - 1), (y0 + 1).min(n - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let f = &self.faces[face];
        let a = f[y0 * n + x0].lerp(f[y0 * n + x1], tx);
        let b = f[y1 * n + x0].lerp(f[y1 * n + x1], tx);
        a.lerp(b, ty)
    }
}

/// Mgławica: pas fioletu i błękitu ukośnie przez niebo, poszarpany szumem.
fn nebula_color(d: Vec3) -> Vec3 {
    let band_axis = Vec3::new(0.35, 0.55, -0.76).normalize();
    let band = (-(d.dot(band_axis)).powi(2) / 0.16).exp();
    let n = fbm3(d * 2.4 + Vec3::splat(11.0), 5, 7);
    let m = fbm3(d * 3.7 + Vec3::splat(3.0), 4, 19);
    let cloud = ((n - 0.42) * 2.6).clamp(0.0, 1.0).powf(2.2);
    let purple = Vec3::new(0.070, 0.022, 0.110);
    let teal = Vec3::new(0.012, 0.050, 0.120);
    let col = purple.lerp(teal, m.clamp(0.0, 1.0));
    // Cieplejszy rdzeń w gęstszych miejscach.
    let core = Vec3::new(0.14, 0.06, 0.09) * (cloud * cloud * band);
    (col * cloud * (0.15 + 0.85 * band) + core * 0.5) * 0.6
}

/// Tło nad i pod horyzontem bez mgławicy: granat, przy horyzoncie jaśniej, pod nim czerń.
fn sky_base(d: Vec3) -> Vec3 {
    let zenith = Vec3::new(0.0012, 0.0016, 0.0045);
    let horizon = Vec3::new(0.0045, 0.0045, 0.011);
    let floor = Vec3::new(0.0008, 0.0008, 0.0012);
    if d.y >= 0.0 {
        horizon.lerp(zenith, smooth((d.y / 0.6).min(1.0)))
    } else {
        horizon.lerp(floor, smooth((-d.y / 0.18).min(1.0)))
    }
}

/// Zanikanie mgławicy i gwiazd pod horyzontem (pod stołem jest ciemno).
fn above(d: Vec3) -> f32 {
    smooth(((d.y + 0.12) / 0.2).clamp(0.0, 1.0))
}

/// Tło (skybox): granat, mgławica, gwiazdy pojedynczymi tekselami (rzadkie jasne świecą
/// w poświacie).
fn sky_radiance(d: Vec3, texel: (usize, usize, usize, f32, f32), neb: &Nebula) -> Vec3 {
    let (face, x, y, u, v) = texel;
    let visibility = above(d);
    let base = sky_base(d);
    if visibility == 0.0 {
        return base;
    }
    let mut c = base + neb.at(face, u, v) * visibility;
    let h = hash(x as i32, y as i32, face as i32, 1234);
    if h < 0.0016 {
        let b = hash(x as i32, y as i32, face as i32, 99);
        let mag = 0.12 + 0.5 * b * b + 4.0 * b.powi(24);
        let t = hash(x as i32, y as i32, face as i32, 7);
        let tint = Vec3::new(0.8 + 0.2 * t, 0.85, 1.0 - 0.15 * t);
        c += tint * mag * visibility;
    }
    c
}

/// Otoczenie do odbić (IBL): tło z mgławicą, ciepła łuna od światła głównego, chłodne pasy
/// od kontry (połysk krawędzi kadłubów) i ciemny blat w dolnej połowie.
fn env_radiance(d: Vec3, nebula: Vec3) -> Vec3 {
    let mut c = sky_base(d) + nebula * above(d);
    let key = key_pos().normalize();
    let k = d.dot(key).max(0.0);
    c += Vec3::new(1.0, 0.93, 0.82) * (k.powi(40) * 5.0 + k.powi(6) * 0.25);
    let rim = rim_pos().normalize();
    let r = d.dot(rim).max(0.0);
    c += Vec3::new(0.55, 0.70, 1.0) * (r.powi(24) * 2.4 + r.powi(4) * 0.12);
    // Szeroki, miękki "sufit" (studyjne światło z góry) daje połysk na grzbietach kadłubów.
    c += Vec3::new(0.42, 0.44, 0.48) * smooth(((d.y - 0.4) / 0.5).clamp(0.0, 1.0));
    if d.y < 0.0 {
        let table = Vec3::new(0.030, 0.024, 0.020);
        c = c.lerp(table, smooth((-d.y / 0.1).min(1.0)));
    }
    c
}

/// Rozproszone oświetlenie na urządzeniach bez filtra IBL. Całka po półkuli
/// ważona cosinusem, próbki na spirali Fermata. Do odbić zostaje pełna mapa.
#[cfg(any(test, target_arch = "wasm32"))]
fn diffuse_cube() -> Image {
    const SAMPLES: usize = 64;
    let directions: [Vec3; SAMPLES] = std::array::from_fn(|i| {
        let r2 = (i as f32 + 0.5) / SAMPLES as f32;
        let (s, c) = (2.399_963_1 * i as f32).sin_cos();
        Vec3::new(r2.sqrt() * c, r2.sqrt() * s, (1.0 - r2).sqrt())
    });
    cube_image(
        16,
        |n, _| {
            let (a, b) = n.any_orthonormal_pair();
            directions
                .iter()
                .map(|d| env_radiance(a * d.x + b * d.y + n * d.z, Vec3::ZERO))
                .sum::<Vec3>()
                / SAMPLES as f32
        },
        true,
    )
}

/// f32 -> bity f16 (wartości nieujemne i skończone; większe niż 65504 obcinane).
fn f16_bits(v: f32) -> u16 {
    let v = v.clamp(0.0, 65504.0);
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let man = bits & 0x7f_ffff;
    if exp <= 0 {
        // Liczby podnormalne i zero.
        if exp < -10 {
            return 0;
        }
        let m = (man | 0x80_0000) >> (1 - exp);
        return ((m + 0x1000) >> 13) as u16;
    }
    let h = ((exp as u32) << 10) | (man >> 13);
    // Zaokrąglenie do najbliższej.
    (h + ((man >> 12) & 1)) as u16
}

/// RGB -> Rgb9e5Ufloat (wspólny wykładnik; wartości nieujemne, do 65408).
fn rgb9e5(c: Vec3) -> u32 {
    const MAX: f32 = 65408.0;
    let (r, g, b) = (
        c.x.clamp(0.0, MAX),
        c.y.clamp(0.0, MAX),
        c.z.clamp(0.0, MAX),
    );
    let m = r.max(g).max(b);
    // The biased exponent gives floor(log2(m)) directly. For a zero or
    // subnormal maximum the RGB9E5 exponent clamps to zero as well.
    let mut e = (m.to_bits() >> 23).saturating_sub(127 - 16);
    let mut denom = f32::from_bits((127 + e - 15 - 9) << 23);
    if (m / denom + 0.5).floor() as u32 == 512 {
        denom *= 2.0;
        e += 1;
    }
    let q = |v: f32| ((v / denom + 0.5).floor() as u32).min(511);
    q(r) | (q(g) << 9) | (q(b) << 18) | (e << 27)
}

/// Sześcian `face` x `face` x 6 z funkcji radiancji. Tło (`render_only`): Rgb9e5Ufloat
/// (4 bajty na teksel, zakres HDR dla gwiazd w poświacie), tylko w GPU. Źródło mapy
/// otoczenia: Rgba16Float i kopia w świecie głównym (generator czyta jego rozmiar).
fn cube_image(
    face: usize,
    radiance: impl Fn(Vec3, (usize, usize, usize, f32, f32)) -> Vec3,
    render_only: bool,
) -> Image {
    let texel = if render_only { 4 } else { 8 };
    let mut data = Vec::with_capacity(face * face * 6 * texel);
    for f in 0..6 {
        for y in 0..face {
            for x in 0..face {
                let u = (x as f32 + 0.5) / face as f32;
                let v = (y as f32 + 0.5) / face as f32;
                let d = face_dir(f, u * 2.0 - 1.0, v * 2.0 - 1.0);
                let c = radiance(d, (f, x, y, u, v));
                if render_only {
                    data.extend_from_slice(&rgb9e5(c).to_le_bytes());
                } else {
                    for ch in [c.x, c.y, c.z, 1.0] {
                        data.extend_from_slice(&f16_bits(ch).to_le_bytes());
                    }
                }
            }
        }
    }
    let (usage, format) = if render_only {
        (RenderAssetUsages::RENDER_WORLD, TextureFormat::Rgb9e5Ufloat)
    } else {
        (RenderAssetUsages::all(), TextureFormat::Rgba16Float)
    };
    let mut img = Image::new(
        Extent3d {
            width: face as u32,
            height: face as u32,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        format,
        usage,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    img
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Tekstura maty (sRGB, z mipmapami) o boku `n`: grafika z paczki (`src`: RGBA8 sRGB, dowolny
/// rozmiar; z obrazu niekwadratowego środkowy kwadrat) albo granat z gwiazdami. Bez jasnej
/// krawędzi (UI.7e: krawędź maty to geometria, [`mat_top_mesh`]). Bez siatki ani żadnej podziałki (decyzja użytkownika 2026-12-02: siatka pomagałaby
/// odmierzać odległości poza oficjalnymi narzędziami).
///
/// Przepróbkowanie i mipmapy w przestrzeni liniowej: grafika w rozmiarze `n` przechodzi 1:1,
/// mniejsza jest powiększana dwuliniowo, większa uśredniana z pokrytego obszaru (bez
/// aliasingu); mipmapy z uśrednienia liniowego, więc gwiazdy nie gasną z odległości ani pod
/// kątem. Wiersz po wierszu: poza wynikiem w pamięci jest tylko kilka wierszy roboczych.
fn bake_mat(src: Option<(&[u8], usize, usize)>, n: usize) -> Image {
    let lut = SrgbLut::shared();
    let mut out = Vec::with_capacity(n * n * 4 * 4 / 3 + 64);
    // Wiersz w przestrzeni liniowej -> rozjaśnienie, sRGB.
    let mut emit = |_y: usize, row: &[[f32; 3]]| {
        for c in row {
            for (v, lift) in c.iter().zip(MAT_LIFT) {
                out.push(lut.encode(v * MAT_GAIN + lift));
            }
            out.push(255);
        }
    };
    let mut row = vec![[0.0f32; 3]; n];
    match src {
        Some((data, w, h)) => {
            let side = w.min(h);
            let (ox, oy) = ((w - side) / 2, (h - side) / 2);
            let taps = resample_taps(side, n);
            // Wiersz źródła przepróbkowany w poziomie (liniowo).
            let hrow = |j: usize| -> Vec<[f32; 3]> {
                let line = &data[((j + oy) * w + ox) * 4..((j + oy) * w + ox + side) * 4];
                taps.iter()
                    .map(|t| {
                        let mut acc = [0.0f32; 3];
                        for &(i, k) in t {
                            for (c, a) in acc.iter_mut().enumerate() {
                                *a += lut.decode(line[i * 4 + c]) * k;
                            }
                        }
                        acc
                    })
                    .collect()
            };
            // Wiersze źródła potrzebne kolejnym wierszom wyniku rosną: kilka ostatnich w pamięci.
            let mut cache: std::collections::VecDeque<(usize, Vec<[f32; 3]>)> =
                std::collections::VecDeque::new();
            for (y, ty) in taps.iter().enumerate() {
                let first = ty[0].0;
                while cache.front().is_some_and(|(j, _)| *j < first) {
                    cache.pop_front();
                }
                for &(j, _) in ty {
                    if !cache.iter().any(|(k, _)| *k == j) {
                        cache.push_back((j, hrow(j)));
                    }
                }
                row.iter_mut().for_each(|c| *c = [0.0; 3]);
                for &(j, k) in ty {
                    let Some((_, r)) = cache.iter().find(|(kk, _)| *kk == j) else {
                        continue;
                    };
                    for (o, s) in row.iter_mut().zip(r) {
                        for (a, b) in o.iter_mut().zip(s) {
                            *a += b * k;
                        }
                    }
                }
                emit(y, &row);
            }
        }
        None => {
            for y in 0..n {
                for (x, o) in row.iter_mut().enumerate() {
                    let u = x as f32 / n as f32 - 0.5;
                    let v = y as f32 / n as f32 - 0.5;
                    let r = (u * u + v * v).sqrt();
                    let base = Vec3::new(0.008, 0.012, 0.035)
                        .lerp(Vec3::new(0.002, 0.003, 0.010), (r / 0.75).min(1.0));
                    let mut c = base;
                    let h = hash(x as i32, y as i32, 0, 4321);
                    if h < 0.0025 {
                        c += Vec3::splat(0.15 + 0.6 * hash(x as i32, y as i32, 0, 5).powi(6));
                    }
                    *o = [c.x, c.y, c.z];
                }
                emit(y, &row);
            }
        }
    }
    let levels = push_linear_mips(&mut out, n, lut);
    let mut img = Image::new_uninit(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(out);
    img.texture_descriptor.mip_level_count = levels;
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    img
}

/// Tablice sRGB <-> liniowo dla 8 bitów: dekodowanie 256 wartości, kodowanie z 65536 kroków
/// liniowych (najciemniejszy krok sRGB to ok. 20 kroków tablicy).
struct SrgbLut {
    dec: [f32; 256],
    enc: Vec<u8>,
}

impl SrgbLut {
    fn shared() -> &'static Self {
        static LUT: std::sync::LazyLock<SrgbLut> = std::sync::LazyLock::new(SrgbLut::new);
        &LUT
    }

    fn new() -> Self {
        let mut dec = [0.0f32; 256];
        for (i, d) in dec.iter_mut().enumerate() {
            *d = srgb_to_linear(i as f32 / 255.0);
        }
        let enc = (0..=u16::MAX)
            .map(|i| (linear_to_srgb(i as f32 / 65535.0) * 255.0 + 0.5) as u8)
            .collect();
        SrgbLut { dec, enc }
    }

    fn decode(&self, v: u8) -> f32 {
        self.dec[v as usize]
    }

    fn encode(&self, v: f32) -> u8 {
        self.enc[(v.clamp(0.0, 1.0) * 65535.0 + 0.5) as usize]
    }
}

/// Wagi przepróbkowania jednego wymiaru z `src` do `dst` tekseli: dla każdego teksla wyniku
/// lista (teksel źródła, waga), wagi sumują się do 1, teksele źródła rosnąco i bez przerw.
/// Równe rozmiary: 1:1; pomniejszanie: część odcinka źródła pokryta przez teksel (filtr
/// pudełkowy); powiększanie: dwuliniowo między środkami tekseli.
fn resample_taps(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let s = src as f64 / dst as f64;
    (0..dst)
        .map(|i| {
            if src == dst {
                vec![(i, 1.0)]
            } else if s > 1.0 {
                let (a, b) = (i as f64 * s, ((i + 1) as f64 * s).min(src as f64));
                let mut t = Vec::new();
                let mut j = a.floor() as usize;
                while (j as f64) < b && j < src {
                    let cover = b.min(j as f64 + 1.0) - a.max(j as f64);
                    if cover > 1e-9 {
                        t.push((j, (cover / s) as f32));
                    }
                    j += 1;
                }
                t
            } else {
                let c = ((i as f64 + 0.5) * s - 0.5).clamp(0.0, (src - 1) as f64);
                let j0 = c.floor() as usize;
                let f = (c - j0 as f64) as f32;
                if f <= 0.0 || j0 + 1 >= src {
                    vec![(j0, 1.0)]
                } else {
                    vec![(j0, 1.0 - f), (j0 + 1, f)]
                }
            }
        })
        .collect()
}

/// Dokłada do `data` (poziom 0, RGBA8 sRGB, `n` x `n`) łańcuch mipmap do 1 x 1 z uśrednienia
/// 2x2 w przestrzeni liniowej; zwraca liczbę poziomów (jak `floor(log2 n) + 1` w wgpu).
fn push_linear_mips(data: &mut Vec<u8>, n: usize, lut: &SrgbLut) -> u32 {
    let (mut w, mut start, mut levels) = (n, 0usize, 1u32);
    while w > 1 {
        let nw = w / 2;
        let next = data.len();
        for y in 0..nw {
            let (y0, y1) = (2 * y, (2 * y + 1).min(w - 1));
            for x in 0..nw {
                let (x0, x1) = (2 * x, (2 * x + 1).min(w - 1));
                for c in 0..3 {
                    let at = |xx: usize, yy: usize| lut.decode(data[start + (yy * w + xx) * 4 + c]);
                    let v = (at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1)) * 0.25;
                    data.push(lut.encode(v));
                }
                data.push(255);
            }
        }
        start = next;
        w = nw;
        levels += 1;
    }
    levels
}

// Próbkowanie bez zawijania (krawędź maty i blatu nie przecieka na drugą stronę).
fn clamp_sampler(img: &mut Image) {
    if let ImageSampler::Descriptor(d) = &mut img.sampler {
        d.address_mode_u = ImageAddressMode::ClampToEdge;
        d.address_mode_v = ImageAddressMode::ClampToEdge;
        d.anisotropy_clamp = 16;
    }
}

/// Siatka blatu z kolorem wierzchołków: od `TABLE_FADE_FROM_MM` od środka blat gaśnie do
/// czerni. Zanikanie w wierzchołkach, nie w teksturze: przy patrzeniu wzdłuż blatu karta
/// próbkuje najmniejsze mipmapy (średnia całej tekstury), więc zanikanie z tekstury by znikło.
fn table_mesh() -> Mesh {
    let mut mesh = Plane3d::default()
        .mesh()
        .size(TABLE_MM, TABLE_MM)
        .subdivisions(60)
        .build();
    let colors: Option<Vec<[f32; 4]>> = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|a| a.as_float3())
        .map(|ps| {
            ps.iter()
                .map(|p| {
                    let k = table_fade((p[0] * p[0] + p[2] * p[2]).sqrt());
                    [k, k, k, 1.0]
                })
                .collect()
        });
    if let Some(c) = colors {
        // Styczne pod mapę normalnych: płaszczyzna Bevy ma U = +X, V = +Z.
        let tangents = vec![[1.0f32, 0.0, 0.0, 1.0]; c.len()];
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    }
    mesh
}

/// Jasność blatu w odległości `r` mm od środka (1 przy macie, prawie 0 daleko).
fn table_fade(r: f32) -> f32 {
    let t = ((r - TABLE_FADE_FROM_MM) / (TABLE_FADE_TO_MM - TABLE_FADE_FROM_MM)).clamp(0.0, 1.0);
    0.02 + 0.98 * (1.0 - smooth(t))
}

/// Periodic noise along one row. Each pair of lattice values serves 16–256
/// adjacent texels. Repeat the first pair at the end to close the seam.
fn noise_row<const STEP: usize>(n: usize, y: f32, seed: u32) -> impl Fn(usize) -> f32 {
    let iy = y.floor() as i32;
    let v = smooth(y - iy as f32);
    let cells = n / STEP;
    let mut lattice = Vec::with_capacity(cells + 1);
    for x in 0..cells as i32 {
        lattice.push([hash(x, iy, 0, seed), hash(x, iy + 1, 0, seed)]);
    }
    lattice.push(lattice[0]);
    move |x| {
        let i = x / STEP;
        let u = smooth((x % STEP) as f32 / STEP as f32);
        let [a0, b0] = lattice[i];
        let [a1, b1] = lattice[i + 1];
        let a = a0 + (a1 - a0) * u;
        let b = b0 + (b1 - b0) * u;
        a + (b - a) * v
    }
}

/// Drewno blatu (UI.7e): kafel `n` x `n` px powtarzany bez szwu (`TABLE_TILE_MM`), deski
/// orzecha wzdłuż X (`TABLE_PLANKS` na kafel), w każdej desce dwa styki czołowe. Słoje: pasy
/// późnego drewna falujące wzdłuż deski, drobne pory i smugi; każdy kawałek deski ma własny
/// odcień i rytm słojów. Zwraca barwę (sRGB, mipmapy liniowe) i mapę normalnych (fugi
/// i słoje lekko wgłębione). Deterministyczne (hasz, bez losowania).
fn wood_images(n: usize) -> (Image, Image) {
    const DARK: Vec3 = Vec3::new(0.020, 0.0115, 0.0062);
    const LIGHT: Vec3 = Vec3::new(0.066, 0.039, 0.022);
    let mm = TABLE_TILE_MM / n as f32;
    let plank_px = n / TABLE_PLANKS;
    let ni = n as i32;
    // Styki czołowe desek: początek pierwszego kawałka (px w X) i jego długość.
    let joints: Vec<(i32, i32)> = (0..TABLE_PLANKS as i32)
        .map(|p| {
            let j0 = (hash(p, 1, 0, 71) * n as f32) as i32;
            let len = ((0.38 + 0.3 * hash(p, 2, 0, 71)) * n as f32) as i32;
            (j0, len)
        })
        .collect();
    let mut height = vec![0.0f32; n * n];
    let lut = SrgbLut::shared();
    let mut albedo = Vec::with_capacity(n * n * 4 * 4 / 3 + 64);
    for y in 0..n {
        let p = y / plank_px;
        let local_px = (y % plank_px) as f32 + 0.5;
        let v_mm = local_px * mm;
        let edge_px = local_px.min(plank_px as f32 - local_px);
        let (j0, len) = joints[p];
        let pores = noise_row::<16>(n, y as f32, 17);
        let streak = noise_row::<64>(n, y as f32 / 6.0, 19);
        let pieces = [0, 1].map(|piece| {
            let key = p as i32 * 2 + piece;
            let r = |k: i32| hash(key, k, 0, 917);
            let tone = 0.8 + 0.38 * r(1);
            let ring_mm = 4.0 + 6.0 * r(2);
            let warp_amp = 10.0 + 30.0 * r(3);
            let hue = r(4) * 2.0 - 1.0;
            let phase = r(5) * 10.0;
            let coarse = noise_row::<128>(n, v_mm / 45.0 + key as f32 * 3.1, 11);
            let fine = noise_row::<32>(n, v_mm / 12.0 + key as f32 * 5.7, 13);
            let figure = noise_row::<256>(n, v_mm / 60.0 + key as f32 * 1.7, 23);
            move |x| {
                let warp = (coarse(x) - 0.5) * 2.0 * warp_amp + (fine(x) - 0.5) * 3.0;
                let g = (v_mm + warp) / ring_mm + phase;
                (tone, hue, g, figure(x))
            }
        });
        for x in 0..n {
            let rel = (x as i32 - j0).rem_euclid(ni);
            let piece = usize::from(rel >= len);
            let joint_px = rel.min((rel - len).abs()).min(ni - rel) as f32;
            // Słoje: współrzędna w poprzek deski falująca wzdłuż (okres w X = kafel).
            let (tone, hue, g, figure) = pieces[piece](x);
            let t = g - g.floor();
            // Późne drewno: ciemny pas narastający w pierścieniu, ostra granica na początku
            // następnego.
            let late = smooth(((t - 0.5) / 0.4).clamp(0.0, 1.0));
            let pores = pores(x);
            let streak = streak(x);
            let k = (0.62 - 0.22 * late
                + 0.12 * (pores - 0.5)
                + 0.16 * (streak - 0.5)
                + 0.22 * (figure - 0.5))
                .clamp(0.0, 1.0);
            let mut c = DARK.lerp(LIGHT, k) * tone;
            c.x *= 1.0 + 0.06 * hue;
            c.z *= 1.0 - 0.08 * hue;
            // Fuga między deskami i styk czołowy: wąski rowek z fazą.
            let seam = edge_px.min(joint_px + 0.5);
            let groove = (1.0 - seam / 2.2).clamp(0.0, 1.0);
            c *= 1.0 - 0.8 * groove * groove;
            for v in [c.x, c.y, c.z] {
                albedo.push(lut.encode(v));
            }
            albedo.push(255);
            height[y * n + x] = -0.012 * late - 0.008 * (1.0 - pores) - 0.7 * groove * groove;
        }
    }
    let levels = push_linear_mips(&mut albedo, n, lut);
    let mut wood = Image::new_uninit(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    wood.data = Some(albedo);
    wood.texture_descriptor.mip_level_count = levels;
    wood.sampler = repeat_sampler();
    let normal = normal_image(&height, n, mm, 1.0);
    (wood, normal)
}

/// Próbkowanie powtarzane, trójliniowe, anizotropia 16.
fn repeat_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    })
}

/// Mapa normalnych (Rgba8Unorm, mipmapy, powtarzana) z mapy wysokości `n` x `n` (mm, kafel
/// bez szwu). Przestrzeń styczna Bevy: T = kierunek rosnącego U (kolumny), B = w * N x T; przy
/// siatce z U = +X, V = +Z i w = 1 B = -Z, czyli kierunek malejących wierszy.
fn normal_image(height: &[f32], n: usize, mm_per_px: f32, strength: f32) -> Image {
    let row = |y: usize| &height[y * n..(y + 1) * n];
    let mut data = Vec::with_capacity(n * n * 4 * 4 / 3 + 64);
    for y in 0..n {
        let prev = row(if y == 0 { n - 1 } else { y - 1 });
        let cur = row(y);
        let next = row(if y + 1 == n { 0 } else { y + 1 });
        for x in 0..n {
            let left = if x == 0 { n - 1 } else { x - 1 };
            let right = if x + 1 == n { 0 } else { x + 1 };
            let dhdt = (cur[right] - cur[left]) / (2.0 * mm_per_px) * strength;
            let dhdb = (prev[x] - next[x]) / (2.0 * mm_per_px) * strength;
            let nrm = Vec3::new(-dhdt, -dhdb, 1.0).normalize();
            for v in [nrm.x, nrm.y, nrm.z] {
                data.push(((v * 0.5 + 0.5) * 255.0 + 0.5) as u8);
            }
            data.push(255);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    add_mipmaps(&mut img);
    img.sampler = repeat_sampler();
    img
}

/// Faktura wierzchu maty (UI.7e): splot płócienny, kafel `n` px = `FABRIC_TILE_MM` (4 okresy
/// splotu), jako mapa normalnych. Z daleka mipmapy uśredniają ją do płaskiej.
fn fabric_normal_image(n: usize) -> Image {
    let mm = FABRIC_TILE_MM / n as f32;
    // Nitki co pół okresu: 8 nitek w każdą stronę na kafel.
    let threads = 8.0;
    let mut height = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let a = (x as f32 + 0.5) / n as f32 * threads;
            let b = (y as f32 + 0.5) / n as f32 * threads;
            let (ia, ib) = (a.floor(), b.floor());
            // Osnowa (wzdłuż V) i wątek (wzdłuż U): przekrój nitki i przeplot góra-dół.
            let warp = (PI * (a - ia)).sin() * (0.55 + 0.45 * (PI * b + PI * ia).cos());
            let weft = (PI * (b - ib)).sin() * (0.55 - 0.45 * (PI * a + PI * ib).cos());
            height[y * n + x] = 0.04 * warp.max(weft);
        }
    }
    normal_image(&height, n, mm, 0.35)
}

/// Punkt obwodu zaokrąglonego kwadratu: środek łuku narożnika (XZ Bevy) i normalna na zewnątrz.
type RimPoint = (Vec2, Vec2);

/// Obwód kwadratu o pół-boku `half` z narożnikami zaokrąglonymi promieniem `r` (`seg` odcinków
/// na narożnik): środki łuków (punkt obwodu = środek + normalna * `r`) i normalne, w kolejności
/// przeciwnej do zegara w płaszczyźnie XZ.
fn rounded_square(half: f32, r: f32, seg: usize) -> Vec<RimPoint> {
    let c = half - r;
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    let mut out = Vec::with_capacity(4 * (seg + 1));
    for (k, (sx, sz)) in corners.into_iter().enumerate() {
        for i in 0..=seg {
            let a = (k as f32 + i as f32 / seg as f32) * PI / 2.0;
            out.push((Vec2::new(sx * c, sz * c), Vec2::new(a.cos(), a.sin())));
        }
    }
    out
}

/// Wierzchołek siatki budowanej z pierścieni.
#[derive(Clone, Copy)]
struct Vtx {
    pos: Vec3,
    normal: Vec3,
    alpha: f32,
}

/// Siatka z zamkniętych pierścieni o równej liczbie punktów i ewentualnej pokrywy (wachlarz
/// pierwszego pierścienia). Nawinięcie trójkątów wg normalnych wierzchołków (przód = strona
/// normalnej), trójkąty zdegenerowane pomijane. UV0 rzutem z góry na matę (0..1), UV1 w kaflach
/// faktury, styczne pod mapę normalnych, kolor wierzchołków z alfą.
fn ring_mesh(rings: &[Vec<Vtx>], cap: bool) -> Mesh {
    let verts: Vec<Vtx> = rings.iter().flatten().copied().collect();
    let mut idx: Vec<u32> = Vec::new();
    let mut tri = |a: u32, b: u32, c: u32| {
        let (va, vb, vc) = (verts[a as usize], verts[b as usize], verts[c as usize]);
        let n = (vb.pos - va.pos).cross(vc.pos - va.pos);
        if n.length_squared() < 1e-10 {
            return;
        }
        if n.dot(va.normal + vb.normal + vc.normal) >= 0.0 {
            idx.extend([a, b, c]);
        } else {
            idx.extend([a, c, b]);
        }
    };
    let mut start = 0u32;
    for pair in rings.windows(2) {
        let m = pair[0].len() as u32;
        let next = start + m;
        for i in 0..m {
            let i2 = (i + 1) % m;
            tri(start + i, start + i2, next + i);
            tri(next + i, start + i2, next + i2);
        }
        start = next;
    }
    if cap && let Some(r) = rings.first() {
        for i in 1..(r.len() as u32).saturating_sub(1) {
            tri(0, i, i + 1);
        }
    }
    let half = MAT_SIZE_MM / 2.0;
    let pos: Vec<[f32; 3]> = verts.iter().map(|v| v.pos.to_array()).collect();
    let nrm: Vec<[f32; 3]> = verts.iter().map(|v| v.normal.to_array()).collect();
    let uv0: Vec<[f32; 2]> = verts
        .iter()
        .map(|v| {
            [
                (v.pos.x + half) / MAT_SIZE_MM,
                (v.pos.z + half) / MAT_SIZE_MM,
            ]
        })
        .collect();
    let uv1: Vec<[f32; 2]> = verts
        .iter()
        .map(|v| [v.pos.x / FABRIC_TILE_MM, v.pos.z / FABRIC_TILE_MM])
        .collect();
    let tan: Vec<[f32; 4]> = verts
        .iter()
        .map(|v| {
            // T w stronę rosnącego U (+X) w płaszczyźnie stycznej (N x Z = X dla N = Y); na
            // ścianach prostopadłych do Z dowolny prostopadły (faktura tam nie sięga).
            let t = v.normal.cross(Vec3::Z);
            let t = if t.length_squared() > 1e-6 {
                t.normalize()
            } else {
                Vec3::X
            };
            [t.x, t.y, t.z, 1.0]
        })
        .collect();
    let col: Vec<[f32; 4]> = verts.iter().map(|v| [1.0, 1.0, 1.0, v.alpha]).collect();
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv0)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1)
    .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tan)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
    .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

/// Wierzch maty z zaokrągloną krawędzią: płaski kwadrat (pokrywa) i ćwierć-wałek promienia
/// `MAT_BEVEL_MM` schodzący do boku. Grafika maty zachodzi na zaokrąglenie (UV z rzutu z góry),
/// więc pole gry to cały wierzch, jak na prawdziwej macie.
fn mat_top_mesh() -> Mesh {
    let r = MAT_BEVEL_MM;
    let rim = rounded_square(MAT_SIZE_MM / 2.0, r, 6);
    let rings: Vec<Vec<Vtx>> = (0..=4)
        .map(|j| {
            let phi = j as f32 / 4.0 * PI / 2.0;
            rim.iter()
                .map(|(c, n)| {
                    let p = *c + *n * r * phi.sin();
                    Vtx {
                        pos: Vec3::new(p.x, r * (phi.cos() - 1.0), p.y),
                        normal: Vec3::new(n.x * phi.sin(), phi.cos(), n.y * phi.sin()),
                        alpha: 1.0,
                    }
                })
                .collect()
        })
        .collect();
    let mut mesh = ring_mesh(&rings, true);
    mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
    mesh
}

/// Bok maty (guma) od końca zaokrąglenia do blatu; rzuca cień na blat.
fn mat_side_mesh() -> Mesh {
    let r = MAT_BEVEL_MM;
    let rim = rounded_square(MAT_SIZE_MM / 2.0, r, 6);
    let ring = |y: f32| -> Vec<Vtx> {
        rim.iter()
            .map(|(c, n)| {
                let p = *c + *n * r;
                Vtx {
                    pos: Vec3::new(p.x, y, p.y),
                    normal: Vec3::new(n.x, 0.0, n.y),
                    alpha: 1.0,
                }
            })
            .collect()
    };
    let mut mesh = ring_mesh(&[ring(-r), ring(-MAT_THICK_MM)], false);
    mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
    mesh.remove_attribute(Mesh::ATTRIBUTE_UV_1);
    mesh
}

/// Krycie przyciemnienia blatu w odległości `d` mm od krawędzi maty (AO styku maty z blatem);
/// zero na ostatnim pierścieniu.
fn mat_ao(d: f32) -> f32 {
    let last = MAT_AO_RINGS_MM[MAT_AO_RINGS_MM.len() - 1];
    let fade = (1.0 - d / last).clamp(0.0, 1.0);
    (0.5 * (-d / 3.0).exp() + 0.22 * (-d / 14.0).exp()) * fade
}

/// Pierścień przyciemnienia blatu wokół maty (kolor wierzchołków z alfą, materiał bez światła).
fn mat_ao_mesh() -> Mesh {
    let half = MAT_SIZE_MM / 2.0;
    let rings: Vec<Vec<Vtx>> = MAT_AO_RINGS_MM
        .iter()
        .map(|&d| {
            let r = d.max(1e-3);
            rounded_square(half + d, r, 6)
                .iter()
                .map(|(c, n)| {
                    let p = *c + *n * r;
                    Vtx {
                        pos: Vec3::new(p.x, 0.0, p.y),
                        normal: Vec3::Y,
                        alpha: mat_ao(d),
                    }
                })
                .collect()
        })
        .collect();
    let mut mesh = ring_mesh(&rings, false);
    mesh.remove_attribute(Mesh::ATTRIBUTE_UV_1);
    mesh.remove_attribute(Mesh::ATTRIBUTE_TANGENT);
    mesh
}

// Miękki cień styku pod bazą statku (UI.7b, oba tryby): kwadrat o boku `CONTACT_SCALE` boku
/// bazy; środek (pod bazą) ciemny, od krawędzi bazy łagodnie zanika.
pub const CONTACT_SCALE: f32 = 1.7;

/// Tekstura cienia styku (krycie w kanale alfa, kolor czarny).
pub fn contact_image() -> Image {
    let n = 64usize;
    let base_half = 0.5 / CONTACT_SCALE; // pół boku bazy w jednostkach tekstury
    let mut out = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / n as f32 - 0.5;
            let v = (y as f32 + 0.5) / n as f32 - 0.5;
            // Odległość od zaokrąglonego kwadratu bazy.
            let qx = (u.abs() - base_half + 0.02).max(0.0);
            let qy = (v.abs() - base_half + 0.02).max(0.0);
            let d = (qx * qx + qy * qy).sqrt();
            let span = 0.5 - base_half;
            let t = (1.0 - d / span).clamp(0.0, 1.0);
            let a = 0.62 * t * t * t;
            let o = (y * n + x) * 4;
            out[o + 3] = (a * 255.0 + 0.5) as u8;
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        out,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    add_mipmaps(&mut img);
    clamp_sampler(&mut img);
    img
}

/// Materiał cienia styku (bez światła, przezroczysty, nie rzuca i nie przyjmuje cieni).
pub fn contact_material(image: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::BLACK,
        base_color_texture: Some(image),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    }
}

/// Składniki encji cienia styku.
pub fn contact_bundle() -> (NotShadowCaster, NotShadowReceiver) {
    (NotShadowCaster, NotShadowReceiver)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_overrides() {
        use GraphicsPreset::*;
        let mut g = GraphicsSettings::default();
        assert_eq!(Gfx::resolve(&g, Low), Gfx::default());
        // SSAO tylko na wyraźne włączenie, także w `High`.
        let high = Gfx {
            high: true,
            shadows: true,
            reflections: true,
            bloom: true,
            ..Gfx::default()
        };
        assert_eq!(Gfx::resolve(&g, High), high);
        let medium = Gfx::resolve(&g, Medium);
        assert!(medium.medium && medium.shadows && medium.reflections && !medium.bloom);
        g.preset = Potato;
        let potato = Gfx::resolve(&g, High);
        assert!(potato.potato && !potato.shadows && !potato.reflections && !potato.bloom);
        g.preset = High;
        g.shadows = Some(false);
        g.ssao = Some(true);
        let r = Gfx::resolve(&g, Low);
        assert!(r.high && !r.shadows && r.reflections && r.bloom && r.ssao);
        g.preset = Low;
        let r = Gfx::resolve(&g, High);
        assert!(!r.high && !r.shadows && !r.reflections && !r.bloom && r.ssao);
    }

    #[test]
    fn webgl_limits_preserve_shadows_reflections_and_saved_preferences() {
        let settings = GraphicsSettings {
            preset: GraphicsPreset::High,
            ssao: Some(true),
            bloom: Some(true),
            ..default()
        };
        let requested = Gfx::resolve(&settings, GraphicsPreset::Low);
        let support = GraphicsSupport {
            bloom: false,
            ssao: false,
            large_textures: false,
        };
        let limited = support.apply(requested);
        assert!(limited.medium && limited.table_detail());
        assert!(limited.shadows && limited.reflections);
        assert!(!limited.ssao && !limited.bloom);
        assert_eq!(shadow_map_size(limited), 2048);
        assert_eq!(mat_side(Some(4096), limited), 2048);
        let hdr = GraphicsSupport {
            bloom: true,
            large_textures: true,
            ..support
        }
        .apply(requested);
        assert!(hdr.bloom && !hdr.ssao);
        assert_eq!(shadow_map_size(hdr), 4096);
        assert_eq!(mat_side(Some(4096), hdr), 4096);
        assert!(requested.ssao && requested.bloom && requested.high);
    }

    #[test]
    fn web_diffuse_cubemap_lights_upper_surfaces_more_than_the_underside() {
        let image = diffuse_cube();
        let side = image.texture_descriptor.size.width as usize;
        let data = image.data.unwrap();
        assert_eq!(data.len(), side * side * 6 * 4);
        let center = |face: usize| {
            let start = ((face * side + side / 2) * side + side / 2) * 4;
            let bits = u32::from_le_bytes(data[start..start + 4].try_into().unwrap());
            (bits & 511) as f32 * 2f32.powi((bits >> 27) as i32 - 24)
        };
        assert!(center(2) > center(3));
        assert!(center(3) > 0.0);
    }

    #[test]
    fn auto_preset_by_gpu_type() {
        assert_eq!(
            auto_preset(Some("DiscreteGpu"), false),
            GraphicsPreset::High
        );
        assert_eq!(
            auto_preset(Some("IntegratedGpu"), false),
            GraphicsPreset::Medium
        );
        assert_eq!(
            auto_preset(Some("IntegratedGpu"), true),
            GraphicsPreset::Low
        );
        assert_eq!(auto_preset(Some("Cpu"), false), GraphicsPreset::Low);
        assert_eq!(auto_preset(None, false), GraphicsPreset::Low);
    }

    #[test]
    fn sun_follows_azimuth_and_env_map_turns_with_it() {
        // 0 = strona przeciwnika (+Y rdzenia = -Z Bevy), 90 = prawo (+X).
        assert!(sun_dir(0.0, 0.0).distance(Vec3::NEG_Z) < 1e-5);
        assert!(sun_dir(90.0, 0.0).distance(Vec3::X) < 1e-5);
        assert!(sun_dir(0.0, 90.0).distance(Vec3::Y) < 1e-5);
        // Obrót mapy otoczenia przenosi łunę słońca z kierunku domyślnego na wybrany.
        let mut g = GraphicsSettings::default();
        for az in [0u16, 90, 200, 359] {
            g.sun_azimuth = az;
            let rig = light_rig(&g);
            let baked = rig.env_rotation * key_pos();
            let want = sun_dir(f32::from(az), f32::from(SUN_ELEVATION.1));
            assert!(baked.distance(want) < 1e-4, "{az}: {baked} {want}");
            // Kontra naprzeciw słońca, nisko.
            assert!(rig.rim_dir.dot(rig.key_dir) < 0.0);
        }
    }

    #[test]
    fn sun_strength_raises_contrast_not_only_brightness() {
        let mut g = GraphicsSettings::default();
        let base = light_rig(&g);
        g.light = 200;
        let strong = light_rig(&g);
        assert!((strong.key_lux - 2.0 * base.key_lux).abs() < 1e-3);
        // Stosunek słońca do doświetlenia rośnie więcej niż dwukrotnie.
        let ratio = |r: &LightRig| r.key_lux / r.ambient_plain;
        assert!(ratio(&strong) > 2.5 * ratio(&base));
        // Zerowe doświetlenie: bez otoczenia i kontry, odbicia zostają (połysk kadłubów).
        g.fill = 0;
        let dark = light_rig(&g);
        assert_eq!(dark.ambient_plain, 0.0);
        assert_eq!(dark.rim_lux, 0.0);
        assert!(dark.env_intensity > 0.0);
        // Wartości spoza zakresu przycinane.
        g.light = 9999;
        g.sun_elevation = 0;
        let r = light_rig(&g);
        assert!((r.key_lux - KEY_LUX * f32::from(LIGHT_PCT.2) / 100.0).abs() < 1e-3);
        assert!(r.key_dir.y > 0.1);
    }

    #[test]
    fn shadow_cascades_follow_the_camera() {
        let near = shadow_cascades(170.0);
        let far = shadow_cascades(1300.0);
        assert_eq!(near.bounds.len(), 2);
        assert!(near.bounds[0] < 400.0 && far.bounds[0] > 1300.0);
        // Druga kaskada sięga za dalszą krawędź maty.
        assert!(far.bounds[1] >= 1300.0 + MAT_SIZE_MM);
    }

    /// Graniastosłup 12-kątny z płaskimi normalnymi (każdy trójkąt z własnymi wierzchołkami,
    /// jak w OBJ z ostrymi ścianami): bok wygładzony do normalnych promienistych (30 stopni
    /// między ścianami < próg), krawędź z pokrywą (90 stopni) zostaje ostra.
    #[test]
    fn crease_normals_smooth_curves_keep_edges() {
        let seg = 12;
        let ring = |k: usize, y: f32| {
            let a = k as f32 / seg as f32 * 2.0 * PI;
            [a.cos(), y, -a.sin()]
        };
        let mut pos: Vec<[f32; 3]> = Vec::new();
        let mut flat: Vec<[f32; 3]> = Vec::new();
        let mut tri = |p: [[f32; 3]; 3]| {
            let [a, b, c] = p.map(Vec3::from);
            let n = (b - a).cross(c - a).normalize();
            pos.extend(p);
            flat.extend([n.to_array(); 3]);
        };
        for k in 0..seg {
            let (a0, a1, b0, b1) = (
                ring(k, 0.0),
                ring(k + 1, 0.0),
                ring(k, 1.0),
                ring(k + 1, 1.0),
            );
            tri([a0, a1, b1]);
            tri([a0, b1, b0]);
            tri([[0.0, 1.0, 0.0], b0, b1]);
        }
        let idx: Vec<u32> = (0..pos.len() as u32).collect();
        let out = crease_normals(&pos, &flat, &idx, HULL_CREASE_DEG.to_radians().cos());
        for (i, p) in pos.iter().enumerate() {
            let n = Vec3::from(out[i]);
            let cap = i % 9 >= 6;
            if cap {
                assert!(n.dot(Vec3::Y) > 0.999, "pokrywa: {n:?}");
            } else {
                let radial = Vec3::new(p[0], 0.0, p[2]).normalize();
                assert!(n.dot(radial) > 0.999, "bok w {p:?}: {n:?}");
            }
        }
        // Puste indeksy: normalne źródłowe bez zmian.
        assert_eq!(crease_normals(&pos, &flat, &[], 0.5), flat);
    }

    #[test]
    fn mat_meshes_face_outwards() {
        use bevy::mesh::VertexAttributeValues;
        for (name, mesh) in [
            ("top", mat_top_mesh()),
            ("side", mat_side_mesh()),
            ("ao", mat_ao_mesh()),
        ] {
            let Some(VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("{name}: brak pozycji");
            };
            let Some(VertexAttributeValues::Float32x3(nrm)) =
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
            else {
                panic!("{name}: brak normalnych");
            };
            let idx: Vec<usize> = mesh.indices().unwrap().iter().collect();
            assert!(!idx.is_empty(), "{name}");
            for t in idx.chunks(3) {
                let p = |i: usize| Vec3::from(pos[t[i]]);
                let n = (p(1) - p(0)).cross(p(2) - p(0));
                let want = Vec3::from(nrm[t[0]]) + Vec3::from(nrm[t[1]]) + Vec3::from(nrm[t[2]]);
                assert!(n.dot(want) > 0.0, "{name}: trójkąt {t:?} tyłem");
            }
            let half = MAT_SIZE_MM / 2.0;
            for q in pos {
                match name {
                    "ao" => assert!(q[0].abs() >= half - 1e-3 || q[2].abs() >= half - 1e-3),
                    _ => assert!(q[0].abs() <= half + 1e-3 && q[2].abs() <= half + 1e-3),
                }
                assert!(q[1] <= 1e-4 && q[1] >= -MAT_THICK_MM - 1e-4, "{name}");
            }
        }
        // Wierzch płaski na Y = 0 aż do zaokrąglenia; przyciemnienie gaśnie do zera.
        assert!(mat_ao(0.0) > 0.5 && mat_ao(MAT_AO_RINGS_MM[7]) == 0.0);
    }

    #[test]
    fn wood_tiles_without_seams() {
        let n = 256;
        let (wood, normal) = wood_images(n);
        assert!(wood.texture_descriptor.mip_level_count > 1);
        assert_eq!(normal.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        let d = wood.data.as_ref().unwrap();
        let px =
            |x: usize, y: usize| -> i32 { (0..3).map(|c| i32::from(d[(y * n + x) * 4 + c])).sum() };
        // Lewa i prawa kolumna kafla (w środku deski) prawie równe: kafel bez szwu.
        let plank = n / TABLE_PLANKS;
        let diff: i32 = (0..n)
            .filter(|y| (y % plank).abs_diff(plank / 2) < plank / 3)
            .map(|y| (px(0, y) - px(n - 1, y)).abs())
            .sum::<i32>()
            / n as i32;
        let inner: i32 = (0..n)
            .filter(|y| (y % plank).abs_diff(plank / 2) < plank / 3)
            .map(|y| (px(n / 2, y) - px(n / 2 + 1, y)).abs())
            .sum::<i32>()
            / n as i32;
        assert!(diff <= inner + 6, "szew {diff}, wewnątrz {inner}");
        // Drewno nie jest czarne ani jasne (orzech).
        let mean: i32 = (0..n).map(|x| px(x, plank / 2)).sum::<i32>() / n as i32 / 3;
        assert!((40..140).contains(&mean), "{mean}");
    }

    #[test]
    fn auto_is_high_only_on_a_discrete_gpu_outside_scripts() {
        assert!(auto_high(Some("DiscreteGpu"), false));
        assert!(!auto_high(Some("DiscreteGpu"), true));
        assert!(!auto_high(Some("IntegratedGpu"), false));
        assert!(!auto_high(Some("Cpu"), false));
        assert!(!auto_high(None, false));
    }

    #[test]
    fn f16_matches_known_values() {
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(0.5), 0x3800);
        assert_eq!(f16_bits(2.0), 0x4000);
        assert_eq!(f16_bits(65504.0), 0x7bff);
        assert_eq!(f16_bits(1e9), 0x7bff);
        // Najmniejsza podnormalna.
        assert_eq!(f16_bits(5.960_464_5e-8), 1);
    }

    #[test]
    fn rgb9e5_round_trips() {
        let dec = |p: u32| {
            let e = (p >> 27) as i32 - 15 - 9;
            let s = 2f32.powi(e);
            Vec3::new(
                (p & 511) as f32 * s,
                ((p >> 9) & 511) as f32 * s,
                ((p >> 18) & 511) as f32 * s,
            )
        };
        assert_eq!(rgb9e5(Vec3::ZERO), 0);
        for c in [
            Vec3::ONE,
            Vec3::new(0.004, 0.006, 0.012),
            Vec3::new(3.5, 0.2, 0.0),
        ] {
            let d = dec(rgb9e5(c));
            assert!(
                (d - c).abs().max_element() <= c.max_element() / 256.0,
                "{c} {d}"
            );
        }
    }

    #[test]
    fn cube_faces_point_along_their_axes() {
        // Środki ścian (wgpu: +X, -X, +Y, -Y, +Z, -Z; Z świata odwrócone).
        let want = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::NEG_Z,
            Vec3::Z,
        ];
        for (f, w) in want.iter().enumerate() {
            assert!(face_dir(f, 0.0, 0.0).distance(*w) < 1e-5, "{f}");
        }
        // Góra obrazu ściany bocznej to góra świata.
        assert!(face_dir(0, 0.0, -0.9).y > 0.5);
    }

    #[test]
    fn mat_texture_has_mips_but_no_grid_and_no_painted_edge() {
        let n = MAT_TEX_MIN;
        let img = bake_mat(None, n);
        assert_eq!(img.texture_descriptor.mip_level_count, 12);
        let data = img.data.as_ref().unwrap();
        // Pełny łańcuch mipmap do 1 x 1.
        assert_eq!(
            data.len(),
            (0..12).map(|l| (n >> l) * (n >> l) * 4).sum::<usize>()
        );
        let at = |x: usize, y: usize| data[(y * n + x) * 4] as u32;
        let mid = n / 2;
        // Bez siatki: kolumny tam, gdzie była linia co 100 mm (środek i +100 mm), średnio tak
        // jasne jak kolumny obok (gwiazdy są losowe, więc średnia z całej kolumny).
        let column =
            |x: usize| (n / 8..n * 7 / 8).map(|y| at(x, y)).sum::<u32>() / (n as u32 * 3 / 4);
        let step = (100.0 * n as f32 / MAT_SIZE_MM) as usize;
        for x in [mid, mid + step] {
            assert!(column(x) <= column(x + 7) + 3, "{x}");
        }
        // Bez jasnego pasa przy krawędzi (UI.7e: krawędź maty to geometria).
        assert!(at(1, mid) < 100, "{}", at(1, mid));
    }

    #[test]
    fn mat_labels_and_choice() {
        assert_eq!(
            mat_label("standard-02-dark-blue-nebula"),
            "Dark Blue Nebula"
        );
        assert_eq!(mat_label("kamino"), "Kamino");
        assert_eq!(
            mat_label("epic-05-star-destroyer"),
            "Star Destroyer (epic, centre)"
        );
        let entry = |n: &str, p: &str| MatEntry {
            name: n.to_string(),
            path: p.to_string(),
            side: None,
        };
        let mats = vec![
            entry("standard-02-dark-blue-nebula", "a"),
            entry("kamino", "b"),
        ];
        assert_eq!(wanted_mat("kamino", &mats).unwrap().name, "kamino");
        // Pusty i nieznany wybór: pierwsza istniejąca domyślna.
        assert_eq!(
            wanted_mat("", &mats).unwrap().name,
            "standard-02-dark-blue-nebula"
        );
        assert_eq!(
            wanted_mat("nope", &mats).unwrap().name,
            "standard-02-dark-blue-nebula"
        );
        assert_eq!(wanted_mat(MAT_STARS, &mats), None);
        assert_eq!(wanted_mat("", &[]), None);
    }

    #[test]
    fn mat_texture_size_follows_the_source() {
        // Mała grafika: co najmniej 2048 (ostra krawędź); duża: 1:1 do 4096, przy `Low` 2048.
        assert_eq!(mat_tex_side(Some(871), true), 2048);
        assert_eq!(mat_tex_side(Some(2583), true), 2583);
        assert_eq!(mat_tex_side(Some(4096), true), 4096);
        assert_eq!(mat_tex_side(Some(7276), true), 4096);
        assert_eq!(mat_tex_side(Some(4096), false), 2048);
        assert_eq!(mat_tex_side(None, true), 2048);
    }

    #[test]
    fn resample_taps_sum_to_one_and_copy_one_to_one() {
        for (src, dst) in [(4, 4), (871, 2048), (3641, 2048), (2583, 2048), (5, 3)] {
            let t = resample_taps(src, dst);
            assert_eq!(t.len(), dst);
            for (i, taps) in t.iter().enumerate() {
                let sum: f32 = taps.iter().map(|(_, w)| w).sum();
                assert!((sum - 1.0).abs() < 1e-4, "{src}->{dst} [{i}]: {sum}");
                assert!(taps.iter().all(|(j, _)| *j < src));
                assert!(taps.windows(2).all(|w| w[1].0 == w[0].0 + 1));
            }
        }
        assert_eq!(
            resample_taps(3, 3),
            vec![vec![(0, 1.0)], vec![(1, 1.0)], vec![(2, 1.0)]]
        );
    }

    #[test]
    fn mat_from_image_is_one_to_one_and_mips_average_in_linear_light() {
        // Obraz 2:1 (mata epicka): środkowy kwadrat 2048 x 2048, w nim szachownica 0/255.
        let (w, h, n) = (4096usize, 2048usize, 2048usize);
        let mut data = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                let o = (y * w + x) * 4;
                data[o..o + 3].fill(v);
                data[o + 3] = 255;
            }
        }
        let img = bake_mat(Some((&data, w, h)), n);
        let d = img.data.as_ref().unwrap();
        let at = |x: usize, y: usize| d[(y * n + x) * 4];
        // 1:1, bez rozmycia (poza krawędzią): sąsiednie teksele skrajnie różne.
        let (x, y) = (n / 2, n / 2);
        assert!(
            at(x, y).abs_diff(at(x + 1, y)) > 200,
            "{} {}",
            at(x, y),
            at(x + 1, y)
        );
        // Pierwsza mipmapa: średnia liniowa 0,5 (+ podniesienie czerni) -> sRGB ok. 188, nie 128.
        let m1 = d[n * n * 4 + ((n / 4) * (n / 2) + n / 4) * 4];
        assert!((180..=196).contains(&m1), "{m1}");
    }
}
