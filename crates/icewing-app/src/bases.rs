//! Nadruk podstawki statku (krok UI.7c), jak w modzie TTS: płyta podstawki z grafiką frakcji
//! i łukami ostrzału, na niej inicjatywa, sylwetka statku i nazwa pilota.
//!
//! Mod (`Spawner.lua`, `CompositeBase.xml`): siatka `bases\<rozmiar>\base.obj` z teksturą
//! `bases\<rozmiar>\<arcs.fixed.type[1]>\<frakcja>.png` (grafika frakcji z wydrukowanymi łukami)
//! i nakładka interfejsu z obrazkiem inicjatywy (z lewej), ikoną statku (z prawej) i nazwą
//! pilota z kropkami unikalności (na dole). Trzpień i podstawka mają wspólną teksturę.
//! Kolor gracza i podświetlenie wyboru trafiają tylko na listwy `ColorId`. Nakładkę
//! z napisami liczymy tutaj (Inter, sylwetka z `xwing-miniatures-ships` lub PNG z paczki).
//! W starszej paczce bez modeli podstawki używamy płaskiego wycinka tej samej tekstury.
//!
//! Rodzaj nadruku łuków wynika z łuków ataku z karty statku (te same dane, z których liczy
//! cele etap 11), nie z osobnej tabeli. Bez paczki albo bez tekstury dla danej pary (rozmiar,
//! łuki) płyta jest liczona tutaj: ciemne tło i łuki z geometrii rdzenia (`arc_degrees`,
//! `BULLSEYE_WIDTH_MM`).

use std::collections::BTreeMap;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use icewing_core::geometry::BaseSize;
use icewing_core::rules::{ArcKind, BULLSEYE_WIDTH_MM, arc_degrees};
use icewing_core::squad::ShipCard;

use crate::media::{MediaLoads, TrackedTexture, add_mipmaps};
use crate::pack::Pack;

/// Klucz czcionki sylwetek statków w indeksie paczki (`files`).
pub const SHIP_FONT_KEY: &str = "assets/Fonts/XWing Dingbats/xwing-miniatures-ships.ttf";

/// Wysokość płyty i nakładki nad wierzchem podstawki (mm).
const PLATE_LIFT_MM: f32 = 0.06;
const OVERLAY_LIFT_MM: f32 = 0.12;
/// Gęstość nakładki i płyty liczonej tutaj (px na mm).
const PX_PER_MM: f32 = 12.0;
/// Nakładka zajmuje tylną część płyty: od tego ułamka połowy długości do tylnej krawędzi.
const OVERLAY_FROM: f32 = 0.12;
/// Kolor inicjatywy (pomarańcz jak obrazki `bases\init\<n>.png` modu).
const INIT_RGB: [u8; 3] = [247, 148, 29];
const NAME_RGB: [u8; 3] = [242, 242, 242];
const ICON_RGB: [u8; 3] = [235, 235, 235];
/// Kropka unikalności przed nazwą (jak `LIMITED_PILOT_BULLET` w modzie).
const LIMITED_BULLET: char = '\u{2022}';

/// Co jest na nadruku podstawki.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlateSpec {
    /// Frakcja (`rebelalliance` ...); `None` = nadruk liczony tutaj.
    pub faction: Option<String>,
    pub initiative: Option<u8>,
    /// Liczba kropek unikalności.
    pub limited: u8,
    /// Nazwa pilota.
    pub name: String,
    /// `xws` statku (sylwetka).
    pub ship: Option<String>,
    /// Pilot może mieć całkowicie inny obrys niż pozostali na tym samym podwoziu.
    variant_icon: Option<&'static str>,
    /// Łuki ataku statku (broń główna z karty).
    pub arcs: Vec<ArcKind>,
}

impl PlateSpec {
    /// Statek gry z kartą pilota (eskadra).
    pub fn from_card(c: &ShipCard) -> Self {
        PlateSpec {
            faction: Some(c.faction.clone()),
            initiative: Some(c.initiative),
            limited: c.limited,
            name: c.pilot.name.clone(),
            ship: Some(c.ship.xws.clone()),
            variant_icon: crate::table::racer_folder(&c.ship.xws, Some(&c.pilot.xws)),
            arcs: attack_arcs(c.attacks.iter().map(|a| a.arc.as_str())),
        }
    }

    /// Statek lokalny (skrypt): pilot i statek z danych kart, jeśli są.
    pub fn from_data(pack: &Pack, ship: &str, pilot: Option<&str>, fallback: &str) -> Self {
        let s = pack.data().and_then(|d| d.ship(ship));
        let p = pilot.and_then(|p| pack.pilot(p));
        PlateSpec {
            faction: p
                .map(|p| p.faction.clone())
                .or_else(|| s.and_then(|s| s.factions.first().cloned())),
            initiative: p.map(|p| p.initiative.clamp(0, 9) as u8),
            limited: p.map_or(0, |p| p.limited.clamp(0, 3) as u8),
            name: p.map_or_else(|| fallback.to_string(), |p| p.name.clone()),
            ship: Some(ship.to_string()),
            variant_icon: crate::table::racer_folder(ship, pilot.map(|p| pack.pilot_key(p))),
            arcs: s.map_or_else(
                || vec![ArcKind::Front],
                |s| {
                    attack_arcs(
                        s.stats
                            .iter()
                            .filter(|st| st.kind == "attack")
                            .filter_map(|st| st.arc.as_deref()),
                    )
                },
            ),
        }
    }

    /// Statek testowy bez karty: nazwa, inicjatywa (jeśli znana) i łuk przedni.
    pub fn plain(name: &str, initiative: Option<u8>) -> Self {
        PlateSpec {
            name: name.to_string(),
            initiative,
            arcs: vec![ArcKind::Front],
            ..default()
        }
    }
}

/// Łuki z nazw w danych (`Front Arc` ...), bez powtórzeń i nieznanych.
fn attack_arcs<'a>(names: impl Iterator<Item = &'a str>) -> Vec<ArcKind> {
    let mut out = Vec::new();
    for k in names.filter_map(ArcKind::parse) {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// Rodzaj nadruku łuków jak foldery tekstur modu (`arcs.fixed.type[1]`): pełny przedni,
/// przedni z tylnym, przedni, bullseye, bez łuku stałego (wieżyczki).
pub fn print_kind(arcs: &[ArcKind]) -> &'static str {
    let has = |k| arcs.contains(&k);
    if has(ArcKind::FullFront) {
        "fullfront"
    } else if has(ArcKind::Front) && has(ArcKind::Rear) {
        "frontback"
    } else if has(ArcKind::Front) {
        "front"
    } else if has(ArcKind::Bullseye) {
        "bullseye"
    } else {
        "none"
    }
}

/// Nazwa frakcji w ścieżce tekstury modu (`factionnames` w `Spawner.lua`).
pub fn faction_file(faction: &str) -> Option<&'static str> {
    Some(match faction {
        "rebelalliance" => "rebel",
        "galacticempire" => "empire",
        "scumandvillainy" => "scum",
        "resistance" => "resistance",
        "firstorder" => "first-order",
        "galacticrepublic" => "republic",
        "separatistalliance" => "separatists",
        _ => return None,
    })
}

/// Rozmiar bazy z boku w mm (rdzeń zna 40/60/80).
fn base_size(base_mm: f32) -> BaseSize {
    if base_mm < 50.0 {
        BaseSize::Small
    } else if base_mm < 70.0 {
        BaseSize::Medium
    } else {
        BaseSize::Large
    }
}

fn size_dir(size: BaseSize) -> &'static str {
    match size {
        BaseSize::Small => "small",
        BaseSize::Medium => "medium",
        BaseSize::Large => "large",
    }
}

/// Płyta podstawki w `base.obj` modu (ściany na wysokości 0,1453): stosunek szerokości do
/// długości (płyta jest węższa od bazy o listwy boczne) i współrzędne tekstury na brzegach
/// (`u` przy lewej i prawej krawędzi, `v` obrazu przy przedniej i tylnej). Policzone
/// dopasowaniem liniowym do wierzchołków płyty (błąd < 0,0002); w dużej bazie `u` biegnie
/// odwrotnie, tak jak w modzie.
struct Geom {
    ratio: f32,
    u: [f32; 2],
    v: [f32; 2],
}

fn geom(size: BaseSize) -> Geom {
    match size {
        BaseSize::Small => Geom {
            ratio: 0.8316,
            u: [0.0091, 0.8212],
            v: [0.0122, 0.9887],
        },
        BaseSize::Medium => Geom {
            ratio: 0.8780,
            u: [0.0431, 0.8497],
            v: [0.0394, 0.9582],
        },
        BaseSize::Large => Geom {
            ratio: 0.8780,
            u: [0.8586, 0.0238],
            v: [0.0229, 0.9736],
        },
    }
}

/// Znaki sylwetek statków w `xwing-miniatures-ships.ttf` wg `dist/xwing-miniatures.css`
/// (geordanr/xwing-miniatures-font, MIT; klasy `xwing-miniatures-ship-<xws>`). Zestaw znaków
/// sprawdzony z tablicą znaków czcionki z modu (80 z 80).
const SHIP_GLYPHS: &[(&str, char)] = &[
    ("aggressorassaultfighter", 'i'),
    ("alphaclassstarwing", '&'),
    ("arc170starfighter", 'c'),
    ("asf01bwing", 'b'),
    ("attackshuttle", 'g'),
    ("auzituckgunship", '@'),
    ("belbullab22starfighter", '['),
    ("btla4ywing", 'y'),
    ("btlbywing", ':'),
    ("btls8kwing", 'k'),
    ("cr90corvette", '2'),
    ("croccruiser", '5'),
    ("customizedyt1300lightfreighter", 'W'),
    ("droidtrifighter", '+'),
    ("delta7aethersprite", '\\'),
    ("escapecraft", 'X'),
    ("eta2actis", '-'),
    ("ewing", 'e'),
    ("fangfighter", 'M'),
    ("fireball", '0'),
    ("firesprayclasspatrolcraft", 'f'),
    ("g1astarfighter", 'n'),
    ("gozanticlasscruiser", '4'),
    ("gr75mediumtransport", '1'),
    ("hmpdroidgunship", '.'),
    ("hwk290lightfreighter", 'h'),
    ("hyenaclassdroidbomber", '='),
    ("jumpmaster5000", 'p'),
    ("kihraxzfighter", 'r'),
    ("laatigunship", '/'),
    ("lambdaclasst4ashuttle", 'l'),
    ("lancerclasspursuitcraft", 'L'),
    ("m12lkimogilafighter", 'K'),
    ("m3ainterceptor", 's'),
    ("mg100starfortress", 'Z'),
    ("modifiedtielnfighter", 'C'),
    ("modifiedyt1300lightfreighter", 'm'),
    ("nabooroyaln1starfighter", '<'),
    ("nantexclassstarfighter", ';'),
    ("nimbusclassvwing", ','),
    ("quadrijettransferspacetug", 'q'),
    ("raiderclasscorvette", '3'),
    ("resistancetransport", '>'),
    ("resistancetransportpod", '?'),
    ("rz1awing", 'a'),
    ("rz2awing", 'E'),
    ("scavengedyt1300", 'Y'),
    ("scurrgh6bomber", 'H'),
    ("sheathipedeclassshuttle", '%'),
    ("sithinfiltrator", ']'),
    ("starviperclassattackplatform", 'v'),
    ("syliureclasshyperspacering", '*'),
    ("t65xwing", 'x'),
    ("t70xwing", 'w'),
    ("tieadvancedv1", 'R'),
    ("tieadvancedx1", 'A'),
    ("tieagaggressor", '`'),
    ("tiebainterceptor", 'j'),
    ("tiecapunisher", 'N'),
    ("tieddefender", 'D'),
    ("tiefofighter", 'O'),
    ("tieinterceptor", 'I'),
    ("tielnfighter", 'F'),
    ("tiephphantom", 'P'),
    ("tierbheavy", 'J'),
    ("tiereaper", 'V'),
    ("tiesabomber", 'B'),
    ("tiesffighter", 'S'),
    ("tieskstriker", 'T'),
    ("tievnsilencer", '$'),
    ("upsilonclasscommandshuttle", 'U'),
    ("ut60duwing", 'u'),
    ("v19torrentstarfighter", '^'),
    ("vcx100lightfreighter", 'G'),
    ("vt49decimator", 'd'),
    ("vultureclassdroidfighter", '_'),
    ("xiclasslightshuttle", 'Q'),
    ("yt2400lightfreighter", 'o'),
    ("yv666lightfreighter", 't'),
    ("z95af4headhunter", 'z'),
];

/// Statki z danych pod inną nazwą niż w czcionce (ta sama sylwetka).
const SHIP_GLYPH_ALIASES: &[(&str, &str)] = &[
    ("delta7baethersprite", "delta7aethersprite"),
    ("tieininterceptor", "tieinterceptor"),
    ("upsilonclassshuttle", "upsilonclasscommandshuttle"),
];

/// Znak sylwetki statku (`None`: czcionka nie ma tego statku).
pub fn ship_glyph(xws: &str) -> Option<char> {
    let key = SHIP_GLYPH_ALIASES
        .iter()
        .find(|(a, _)| *a == xws)
        .map_or(xws, |(_, b)| b);
    SHIP_GLYPHS.iter().find(|(s, _)| *s == key).map(|(_, c)| *c)
}

/// Katalogi modeli ships-v2 o nazwach innych niż XWS. Obie wersje
/// BTA-NR2 mają tę samą sylwetkę i osobne karty.
const SHIP_ICON_ALIASES: &[(&str, &str)] = &[
    ("btanr2ywing-wartime", "btanr2ywing"),
    ("delta7baethersprite", "delta7aethersprite"),
    ("scavengedyt1300", "scavengedyt1300lightfreighter"),
    ("tieddefender", "tiededefender"),
    ("tiereaper", "tierereaper"),
    ("upsilonclassshuttle", "upsilonclasscommandshuttle"),
];

pub(crate) fn icon_key(xws: &str) -> Option<&str> {
    let key = SHIP_ICON_ALIASES
        .iter()
        .find(|(name, _)| *name == xws)
        .map_or(xws, |(_, k)| *k);
    (!key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    .then_some(key)
}

pub(crate) fn load_icon(pack: &Pack, key: &str) -> Option<Image> {
    let path = pack
        .dir
        .as_ref()?
        .join(format!("media/ships/{key}/icon.png"));
    let image = Image::from_buffer(
        &crate::media::read_file(path).ok()?,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::default(),
        RenderAssetUsages::MAIN_WORLD,
    )
    .ok()?;
    (image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb).then_some(image)
}

/// Stan nadruków: czcionki, siatki płyt i materiały płyt (wspólne dla statków z tym samym
/// nadrukiem).
#[derive(Resource)]
pub struct Plates {
    text: FontArc,
    ships: Option<FontArc>,
    icons: BTreeMap<String, Option<Image>>,
    meshes: BTreeMap<(u8, bool), Handle<Mesh>>,
    materials: BTreeMap<String, Handle<StandardMaterial>>,
}

impl Plates {
    pub fn new(pack: &Pack) -> Self {
        let text = FontArc::try_from_slice(crate::ui2::theme::INTER_SEMIBOLD)
            .expect("Inter-SemiBold.ttf w repo");
        let ships = pack
            .dir
            .as_ref()
            .zip(pack.media.as_ref().and_then(|m| m.files.get(SHIP_FONT_KEY)))
            .and_then(|(dir, rel)| crate::media::read_file(dir.join(rel)).ok())
            .and_then(|b| FontArc::try_from_vec(b).ok());
        if ships.is_none() {
            info!("nadruk podstawek: bez czcionki sylwetek (paczka bez fonts)");
        }
        Plates {
            text,
            ships,
            icons: BTreeMap::new(),
            meshes: BTreeMap::new(),
            materials: BTreeMap::new(),
        }
    }
}

/// Wszystko, czego trzeba do postawienia nadruku.
pub struct PlateCtx<'a> {
    pub plates: &'a mut Plates,
    pub meshes: &'a mut Assets<Mesh>,
    pub materials: &'a mut Assets<StandardMaterial>,
    pub images: &'a mut Assets<Image>,
    pub loads: &'a mut MediaLoads,
    pub server: &'a AssetServer,
    pub pack: &'a Pack,
}

/// Początek układu podstawki w modzie jest w połowie grubości płyty.
/// Dolne i górne wierzchołki płyt trzech rozmiarów leżą na ±0,145255 j. OBJ.
const HALF_PLATE: f32 = 0.145255;
const COLOR_ID_SCALE: f32 = 0.99;

#[derive(Component)]
pub struct MountedBase {
    pub origin_y: f32,
}

impl MountedBase {
    /// Najwyższy punkt listew ColorId (duża podstawka) i mały
    /// odstęp obrysu od powierzchni. Nie zmienia prostokąta kolizji.
    pub fn outline_y(&self) -> f32 {
        self.origin_y * (1. + 0.288998 * COLOR_ID_SCALE / HALF_PLATE) + 0.12
    }
}

/// Powierzchnie przyjmujące wskazanie kursorem, także gdy wystają
/// poza logiczny kwadrat po rzucie na ekran.
#[derive(Component)]
pub struct StandPart;

pub struct Stand {
    pub ship: Entity,
    pub marker: Entity,
    pub peg: Entity,
}

/// W razie braku któregokolwiek modelu lub błędu dekodowania zostaje
/// kompletna podstawka zastępcza z płaskim nadrukiem.
#[derive(Component)]
pub struct PendingStand {
    parts: Stand,
    plate: Entity,
    overlay: Entity,
    overlay_z: f32,
    meshes: [Handle<Mesh>; 3],
    diffuse: Option<Handle<StandardMaterial>>,
}

fn stand_files(size: BaseSize, ship: Option<&str>) -> [String; 3] {
    let dir = size_dir(size);
    // ShipDb.lua zawiera tylko jedno odstępstwo od pegtype = size.
    let peg = match (size, ship) {
        (BaseSize::Small, Some("asf01bwing")) => "bwing",
        _ => dir,
    };
    [
        format!("media/bases/{dir}/base.glb"),
        format!("media/bases/{dir}/id.glb"),
        format!("media/bases/pegs/{peg}.glb"),
    ]
}

fn stand_transform(scale: f32) -> Transform {
    Transform::from_xyz(0., HALF_PLATE * scale, 0.).with_scale(Vec3::splat(scale))
}

/// Podmiana wszystkich części razem. Zostają encje i materiał znacznika,
/// więc wybranie statku w trakcie ładowania nie gubi podświetlenia.
pub fn finish_stands(
    mut commands: Commands,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    meshes: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stands: Query<&PendingStand>,
) {
    for pending in &stands {
        let parts = &pending.parts;
        if let Some(bad) = pending
            .meshes
            .iter()
            .find(|m| matches!(server.load_state(m.id()), bevy::asset::LoadState::Failed(_)))
        {
            warn!("model podstawki nie wczytany: {:?}", bad.path());
            commands.entity(parts.ship).remove::<PendingStand>();
            continue;
        }
        if !pending.meshes.iter().all(|m| meshes.contains(m)) {
            continue;
        }
        let pose = stand_transform(pack.model_scale);
        let origin_y = pose.translation.y;
        let top = 2. * origin_y;
        let [base, marker, peg] = &pending.meshes;
        let mut ship = commands.entity(parts.ship);
        ship.remove::<PendingStand>()
            .insert(MountedBase { origin_y });
        if let Some(material) = &pending.diffuse {
            // Nadruk jest w UV oryginalnego modelu. Nie nakładamy drugiej płyty.
            commands
                .entity(pending.plate)
                .remove::<NotShadowCaster>()
                .insert((Mesh3d(base.clone()), pose));
            commands
                .entity(parts.peg)
                .insert(MeshMaterial3d(material.clone()));
        } else {
            // Brak grafiki frakcji (np. statek testowy). Nadruk liczony tutaj
            // zajmuje pełną teksturę, dlatego zachowujemy oddzielną płaszczyznę.
            let plastic = materials.add(Color::srgb(0.10, 0.12, 0.15));
            ship.with_child((
                StandPart,
                Mesh3d(base.clone()),
                MeshMaterial3d(plastic),
                pose,
            ));
            commands
                .entity(pending.plate)
                .insert(Transform::from_xyz(0., top + PLATE_LIFT_MM, 0.));
        }
        commands.entity(parts.marker).insert((
            Mesh3d(marker.clone()),
            pose.with_scale(pose.scale * COLOR_ID_SCALE),
        ));
        commands
            .entity(parts.peg)
            .insert((Mesh3d(peg.clone()), pose));
        commands.entity(pending.overlay).insert(Transform::from_xyz(
            0.,
            top + OVERLAY_LIFT_MM,
            pending.overlay_z,
        ));
    }
}

/// Płyta i nakładka nadruku dla bazy o boku `base_mm`, której wierzch
/// przed wczytaniem modelu leży na `top_y`.
pub fn spawn_plate(
    commands: &mut Commands,
    ctx: &mut PlateCtx,
    parts: Stand,
    spec: &PlateSpec,
    base_mm: f32,
    top_y: f32,
) {
    let size = base_size(base_mm);
    let g = geom(size);
    let hz = base_mm / 2.0;
    let hx = hz * g.ratio;

    // Płyta: tekstura modu (wspólna) albo nadruk liczony tutaj.
    let kind = print_kind(&spec.arcs);
    let tex_key = spec
        .faction
        .as_deref()
        .and_then(faction_file)
        .map(|f| format!("assets/ships-v2/bases/{}/{kind}/{f}.png", size_dir(size)));
    let tex_path = tex_key.as_ref().and_then(|k| {
        ctx.pack
            .media
            .as_ref()?
            .files
            .get(k)
            .filter(|p| ctx.pack.file_exists(p))
            .cloned()
    });
    let textured = tex_path.is_some();
    let (mesh, material) = match tex_path {
        Some(path) => {
            let mesh = plate_mesh(ctx, size, true, hx, hz, &g);
            let material = ctx
                .plates
                .materials
                .entry(path.clone())
                .or_insert_with(|| {
                    let image: Handle<Image> = ctx.server.load(path);
                    let m = ctx.materials.add(plate_material(Some(image.clone())));
                    ctx.loads.textures.push(TrackedTexture {
                        image,
                        material: m.clone(),
                        fallback_color: Color::srgb(0.06, 0.07, 0.09),
                    });
                    m
                })
                .clone();
            (mesh, material)
        }
        None => {
            let mesh = plate_mesh(ctx, size, false, hx, hz, &g);
            let key = format!("generated/{}/{kind}", size_dir(size));
            let material = match ctx.plates.materials.get(&key) {
                Some(m) => m.clone(),
                None => {
                    let img = ctx.images.add(generated_plate(size, hx, hz, &spec.arcs));
                    let m = ctx.materials.add(plate_material(Some(img)));
                    ctx.plates.materials.insert(key, m.clone());
                    m
                }
            };
            (mesh, material)
        }
    };
    let plate = commands
        .spawn((
            Name::new("Nadruk podstawki"),
            StandPart,
            Mesh3d(mesh),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(0.0, top_y + PLATE_LIFT_MM, 0.0),
            NotShadowCaster,
        ))
        .id();

    // Nakładka: inicjatywa, sylwetka, nazwa.
    let z0 = OVERLAY_FROM * hz;
    let len = hz - z0;
    if let Some(ship) = spec.ship.as_deref()
        && (ctx.plates.ships.is_none() || ship_glyph(ship).is_none())
        && let Some(key) = icon_key(ship)
    {
        let variant = spec.variant_icon.unwrap_or(key);
        ctx.plates
            .icons
            .entry(variant.to_string())
            .or_insert_with(|| {
                load_icon(ctx.pack, variant)
                    .or_else(|| (variant != key).then(|| load_icon(ctx.pack, key)).flatten())
            });
    }
    let overlay_img = overlay_image(ctx.plates, spec, hx, hz, z0, textured);
    let img = ctx.images.add(overlay_img);
    let overlay_mat = ctx.materials.add(StandardMaterial {
        base_color_texture: Some(img),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.6,
        reflectance: 0.3,
        ..default()
    });
    let mut mesh = Plane3d::default().mesh().size(2.0 * hx, len).build();
    set_uvs(&mut mesh, |p| {
        [(p[0] + hx) / (2.0 * hx), (p[2] + len / 2.0) / len]
    });
    let overlay = commands
        .spawn((
            Name::new("Nadruk podstawki - napisy"),
            Mesh3d(ctx.meshes.add(mesh)),
            MeshMaterial3d(overlay_mat),
            Transform::from_xyz(0.0, top_y + OVERLAY_LIFT_MM, z0 + len / 2.0),
            NotShadowCaster,
        ))
        .id();
    let mut ship = commands.entity(parts.ship);
    ship.add_children(&[plate, overlay]);
    let files = stand_files(size, spec.ship.as_deref().map(|s| ctx.pack.ship_key(s)));
    if files.iter().all(|path| ctx.pack.file_exists(path)) {
        ship.insert(PendingStand {
            parts,
            plate,
            overlay,
            overlay_z: z0 + len / 2.,
            meshes: files.map(|path| {
                ctx.server.load(
                    GltfAssetLabel::Primitive {
                        mesh: 0,
                        primitive: 0,
                    }
                    .from_asset(path),
                )
            }),
            diffuse: textured.then_some(material),
        });
    }
}

fn plate_material(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: texture,
        perceptual_roughness: 0.55,
        reflectance: 0.35,
        ..default()
    }
}

/// Siatka płyty (wspólna dla rozmiaru): z UV wycinka tekstury modu albo całego obrazu.
fn plate_mesh(
    ctx: &mut PlateCtx,
    size: BaseSize,
    textured: bool,
    hx: f32,
    hz: f32,
    g: &Geom,
) -> Handle<Mesh> {
    let key = (size as u8, textured);
    if let Some(m) = ctx.plates.meshes.get(&key) {
        return m.clone();
    }
    let mut mesh = Plane3d::default().mesh().size(2.0 * hx, 2.0 * hz).build();
    let (u, v) = if textured {
        (g.u, g.v)
    } else {
        ([0.0, 1.0], [0.0, 1.0])
    };
    // Przód bazy to lokalne -Z (góra obrazu), lewa strona patrząc od tyłu to -X.
    set_uvs(&mut mesh, |p| {
        let tx = (p[0] + hx) / (2.0 * hx);
        let tz = (p[2] + hz) / (2.0 * hz);
        [u[0] + (u[1] - u[0]) * tx, v[0] + (v[1] - v[0]) * tz]
    });
    let h = ctx.meshes.add(mesh);
    ctx.plates.meshes.insert(key, h.clone());
    h
}

fn set_uvs(mesh: &mut Mesh, f: impl Fn([f32; 3]) -> [f32; 2]) {
    let uvs: Option<Vec<[f32; 2]>> = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|a| a.as_float3())
        .map(|ps| ps.iter().map(|p| f(*p)).collect());
    if let Some(uvs) = uvs {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    }
}

// --- Rysowanie na obrazie RGBA ----------------------------------------------------------------

/// Obraz RGBA (sRGB, alfa prosta) do rysowania.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize, fill: [f32; 4]) -> Self {
        Canvas {
            w,
            h,
            px: vec![fill; w * h],
        }
    }

    /// Kolor `rgb` (0..1) z kryciem `a` na wierzch.
    fn blend(&mut self, x: usize, y: usize, rgb: [f32; 3], a: f32) {
        if x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let d = &mut self.px[y * self.w + x];
        let a = a.min(1.0);
        let out_a = a + d[3] * (1.0 - a);
        if out_a <= 0.0 {
            return;
        }
        for i in 0..3 {
            d[i] = (rgb[i] * a + d[i] * d[3] * (1.0 - a)) / out_a;
        }
        d[3] = out_a;
    }

    /// Maska z kanału alfa ikony modu. Jak w CompositeBase.xml zachowujemy
    /// proporcje, również dla szerokich sylwetek i bardzo małych plików PNG.
    fn silhouette(&mut self, icon: &Image, center: Vec2, room: Vec2) {
        let Some(pixels) = &icon.data else { return };
        let width = icon.texture_descriptor.size.width as usize;
        let height = icon.texture_descriptor.size.height as usize;
        if width == 0 || height == 0 || pixels.len() < width * height * 4 {
            return;
        }
        let native = Vec2::new(width as f32, height as f32);
        let scale = (room / native).min_element();
        let size = (native * scale).round();
        let start = (center - size * 0.5).round();
        let rgb = ICON_RGB.map(|c| f32::from(c) / 255.);
        let sample = |x: usize, y: usize| {
            f32::from(pixels[(y.min(height - 1) * width + x.min(width - 1)) * 4 + 3]) / 255.
        };
        for y in 0..size.y as usize {
            for x in 0..size.x as usize {
                let at = Vec2::new(x as f32, y as f32);
                let uv = ((at + 0.5) * native / size - 0.5).max(Vec2::ZERO);
                let (u, v) = (uv.x as usize, uv.y as usize);
                let row = |j| sample(u, j).lerp(sample(u + 1, j), uv.x.fract());
                let alpha = row(v).lerp(row(v + 1), uv.y.fract());
                let dst = start + at;
                self.blend(dst.x as usize, dst.y as usize, rgb, alpha);
            }
        }
    }

    /// Tekst wyśrodkowany w (`cx`, `cy`) px; `em` = rozmiar czcionki w px, zmniejszany, gdy
    /// tekst jest szerszy niż `max_w`.
    fn text(
        &mut self,
        font: &FontArc,
        s: &str,
        em: f32,
        center: (f32, f32),
        limits: Vec2,
        rgb: [u8; 3],
    ) {
        let (cx, cy) = center;
        let max_w = limits.x;
        let width = |em: f32| {
            let f = font.as_scaled(PxScale::from(em));
            let mut w = 0.0;
            let mut prev = None;
            for c in s.chars() {
                let id = f.glyph_id(c);
                if let Some(p) = prev {
                    w += f.kern(p, id);
                }
                w += f.h_advance(id);
                prev = Some(id);
            }
            w
        };
        let mut em = em;
        let w0 = width(em);
        if w0 > max_w && w0 > 0.0 {
            em *= max_w / w0;
        }
        // W wąskim polu pilota wyśrodkuj rzeczywisty obrys (np. cyfry
        // w 0-66 i dolne wydłużenia w Aurra Sing mają różne środki).
        let mut baseline_offset = None;
        {
            let max_h = limits.y;
            let f = font.as_scaled(PxScale::from(em));
            let (top, bottom) = s
                .chars()
                .filter_map(|ch| font.outline_glyph(f.scaled_glyph(ch)))
                .map(|glyph| glyph.px_bounds())
                .fold(
                    (f32::INFINITY, f32::NEG_INFINITY),
                    |(top, bottom), bounds| (top.min(bounds.min.y), bottom.max(bounds.max.y)),
                );
            if bottom > top {
                let scale = (max_h / (bottom - top)).min(1.0);
                em *= scale;
                baseline_offset = Some(-0.5 * (top + bottom) * scale);
            }
        }
        let f = font.as_scaled(PxScale::from(em));
        let w = width(em);
        let baseline = cy + baseline_offset.unwrap_or_else(|| (f.ascent() + f.descent()) / 2.0);
        let mut x = cx - w / 2.0;
        let mut prev = None;
        let col = rgb.map(|c| c as f32 / 255.0);
        for c in s.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                x += f.kern(p, id);
            }
            let glyph = id.with_scale_and_position(em, point(x, baseline));
            x += f.h_advance(id);
            prev = Some(id);
            if let Some(og) = font.outline_glyph(glyph) {
                let b = og.px_bounds();
                og.draw(|gx, gy, cov| {
                    let px = b.min.x as i64 + gx as i64;
                    let py = b.min.y as i64 + gy as i64;
                    if px >= 0 && py >= 0 {
                        self.blend(px as usize, py as usize, col, cov);
                    }
                });
            }
        }
    }

    fn into_image(self) -> Image {
        let mut data = Vec::with_capacity(self.w * self.h * 4);
        for p in &self.px {
            for c in &p[..3] {
                data.push((c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
            data.push((p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
        let mut img = Image::new(
            Extent3d {
                width: self.w as u32,
                height: self.h as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        add_mipmaps(&mut img);
        img
    }
}

/// Nakładka z napisami: tylna część płyty od `z0` (mm od środka) do tylnej krawędzi `hz`.
/// Układ jak `CompositeBase.xml` modu: inicjatywa z lewej, sylwetka z prawej (obie w polach
/// grafiki podstawki), nazwa z kropkami unikalności w ciemnym pasku przy tylnej krawędzi.
fn overlay_image(
    plates: &Plates,
    spec: &PlateSpec,
    hx: f32,
    hz: f32,
    z0: f32,
    textured: bool,
) -> Image {
    let w = (2.0 * hx * PX_PER_MM).round() as usize;
    let h = ((hz - z0) * PX_PER_MM).round() as usize;
    let mut c = Canvas::new(w, h, [0.0; 4]);
    // Współrzędne płyty (mm, x w prawo, z do tyłu) -> piksele nakładki.
    let at = |x: f32, z: f32| ((x + hx) * PX_PER_MM, (z - z0) * PX_PER_MM);
    let s = hz / 20.0;
    // Boczne pola inicjatywy i sylwetki są bliżej tylnego brzegu na
    // średnich i dużych podstawkach. Wymiary z tekstury po rzutowaniu UV.
    let (side_x, side_z, side_w, side_em) = if textured {
        match base_size(hz * 2.) {
            BaseSize::Small => (13.0, 8.45, 6.0, 7.0),
            BaseSize::Medium => (22.4, 18.95, 7.0, 9.5),
            BaseSize::Large => (30.4, 26.9, 8.0, 11.6),
        }
    } else {
        (0.78 * hx, 0.41 * hz, 0.36 * hx, 7.0 * s)
    };
    if let Some(i) = spec.initiative {
        let (x, y) = at(-side_x, side_z);
        c.text(
            &plates.text,
            &i.to_string(),
            side_em * PX_PER_MM,
            (x, y),
            Vec2::splat(side_w * PX_PER_MM),
            INIT_RGB,
        );
    }
    if let (Some(font), Some(g)) = (
        plates.ships.as_ref(),
        spec.ship.as_deref().and_then(ship_glyph),
    ) {
        let (x, y) = at(side_x, side_z);
        c.text(
            font,
            &g.to_string(),
            side_em * PX_PER_MM,
            (x, y),
            Vec2::splat(side_w * PX_PER_MM),
            ICON_RGB,
        );
    } else if let Some(icon) = spec
        .ship
        .as_deref()
        .and_then(icon_key)
        .and_then(|key| plates.icons.get(spec.variant_icon.unwrap_or(key)))
        .and_then(Option::as_ref)
    {
        let (x, y) = at(side_x, side_z);
        c.silhouette(icon, Vec2::new(x, y), Vec2::splat(side_w) * PX_PER_MM);
    }
    let mut name = String::new();
    for _ in 0..spec.limited {
        name.push(LIMITED_BULLET);
    }
    if spec.limited > 0 {
        name.push(' ');
    }
    name.push_str(&spec.name);
    // Środek pola za podziałką, szerokość pomiędzy skosami i rozmiar
    // czcionki w mm, zmierzone na UV poszczególnych płyt. Wygenerowana
    // płytka ma odrębny, proporcjonalny pas od 0,7 do 0,9 połowy boku.
    let (z, width, em, height) = if textured {
        match base_size(hz * 2.) {
            BaseSize::Small => (14.96, 27., 4.3, 4.0),
            BaseSize::Medium => (25.40, 31., 4.5, 4.0),
            BaseSize::Large => (34.75, 43., 5.6, 4.3),
        }
    } else {
        (0.80 * hz, 1.62 * hx, 3.4 * s, 0.16 * hz)
    };
    let (x, y) = at(0.0, z);
    c.text(
        &plates.text,
        &name,
        em * PX_PER_MM,
        (x, y),
        Vec2::new(width, height) * PX_PER_MM,
        NAME_RGB,
    );
    c.into_image()
}

/// Płyta bez tekstury z paczki: ciemne tło, łuki z geometrii rdzenia, pasek na nazwę.
fn generated_plate(size: BaseSize, hx: f32, hz: f32, arcs: &[ArcKind]) -> Image {
    let w = (2.0 * hx * PX_PER_MM).round() as usize;
    let h = (2.0 * hz * PX_PER_MM).round() as usize;
    let bg = [0.035, 0.04, 0.05, 1.0];
    let mut c = Canvas::new(w, h, bg);
    let half = (arc_degrees(size) as f32 / 2.0).to_radians();
    let tan = half.tan();
    let bull = BULLSEYE_WIDTH_MM as f32 / 2.0;
    let has = |k| arcs.contains(&k);
    let fill = [0.55, 0.72, 0.95];
    let line = [0.85, 0.9, 1.0];
    // Obszary łuków (rdzeń: x w prawo, y do przodu; tu z = -y).
    let in_arc = |x: f32, y: f32| -> bool {
        (has(ArcKind::Front) && y > 0.0 && x.abs() <= tan * y)
            || (has(ArcKind::Rear) && y < 0.0 && x.abs() <= -tan * y)
            || (has(ArcKind::FullFront) && y > 0.0)
            || (has(ArcKind::FullRear) && y < 0.0)
            || (has(ArcKind::Bullseye) && y > 0.0 && x.abs() <= bull)
            || (has(ArcKind::Left) && x < 0.0 && y.abs() <= -x / tan)
            || (has(ArcKind::Right) && x > 0.0 && y.abs() <= x / tan)
    };
    // Linie łuków: odcinki od środka (mm, układ rdzenia).
    let mut segs: Vec<([f32; 2], [f32; 2])> = Vec::new();
    let far = 2.0 * hz;
    let mut ray = |dx: f32, dy: f32| segs.push(([0.0, 0.0], [dx * far, dy * far]));
    if has(ArcKind::Front) || has(ArcKind::Left) || has(ArcKind::Right) {
        ray(-half.sin(), half.cos());
        ray(half.sin(), half.cos());
    }
    if has(ArcKind::Rear) || has(ArcKind::Left) || has(ArcKind::Right) {
        ray(-half.sin(), -half.cos());
        ray(half.sin(), -half.cos());
    }
    if has(ArcKind::FullFront) || has(ArcKind::FullRear) {
        ray(-1.0, 0.0);
        ray(1.0, 0.0);
    }
    // Pas bullseye: na każdej podstawce z łukiem przednim (jak na żetonach statków).
    if has(ArcKind::Front) || has(ArcKind::Bullseye) || has(ArcKind::FullFront) {
        segs.push(([-bull, 0.0], [-bull, far]));
        segs.push(([bull, 0.0], [bull, far]));
    }
    let lw = 0.35;
    for py in 0..h {
        for px in 0..w {
            let x = (px as f32 + 0.5) / PX_PER_MM - hx;
            let z = (py as f32 + 0.5) / PX_PER_MM - hz;
            let y = -z;
            if in_arc(x, y) {
                c.blend(px, py, fill, 0.22);
            }
            let d = segs
                .iter()
                .map(|(a, b)| seg_dist([x, y], *a, *b))
                .fold(f32::MAX, f32::min);
            let cov = (lw / 2.0 + 0.5 / PX_PER_MM - d) * PX_PER_MM;
            if cov > 0.0 {
                c.blend(px, py, line, cov.min(1.0) * 0.9);
            }
            // Pasek na nazwę przy tylnej krawędzi.
            if z > 0.70 * hz && z < 0.90 * hz {
                c.blend(px, py, [0.0, 0.0, 0.0], 0.75);
            }
        }
    }
    c.into_image()
}

fn seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a[0] + dx * t - p[0], a[1] + dy * t - p[1]);
    (qx * qx + qy * qy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stand_models_follow_size_and_bwing_peg_override() {
        for (size, folder) in [
            (BaseSize::Small, "small"),
            (BaseSize::Medium, "medium"),
            (BaseSize::Large, "large"),
        ] {
            assert_eq!(
                stand_files(size, None),
                [
                    format!("media/bases/{folder}/base.glb"),
                    format!("media/bases/{folder}/id.glb"),
                    format!("media/bases/pegs/{folder}.glb"),
                ]
            );
        }
        let bwing = stand_files(BaseSize::Small, Some("asf01bwing"));
        let xwing = stand_files(BaseSize::Small, Some("t65xwing"));
        assert_eq!(&bwing[..2], &xwing[..2]);
        assert_eq!(bwing[2], "media/bases/pegs/bwing.glb");
        assert_eq!(xwing[2], "media/bases/pegs/small.glb");
    }

    #[test]
    fn plate_lies_on_mat_and_peg_aligns_with_hull() {
        let pack = Pack::default();
        let pose = stand_transform(pack.model_scale);
        let height = |y| pose.transform_point(Vec3::Y * y).y;
        assert!(height(-0.145255).abs() < 0.001);
        assert!((height(0.145255) - 5.024).abs() < 0.001);
        assert!((height(0.) + 2.2 / 0.03637 - pack.ship_height_mm).abs() < 0.05);
        // Wierzchołki trzpieni z GLB. B-Wing ma wygięte, wyższe mocowanie.
        assert!((height(3.434304) - pack.ship_height_mm).abs() < 1.2);
        assert!((height(3.493484) - pack.ship_height_mm).abs() < 0.1);
        assert!(height(3.721491) > pack.ship_height_mm);
        for (width, size) in [(2.311874, 40.), (3.494686, 60.), (4.65958, 80.)] {
            let actual = width * pose.scale.x;
            assert!((actual - size).abs() < size * 0.008);
            assert!(actual * COLOR_ID_SCALE < actual);
        }
    }

    #[test]
    fn print_kind_follows_attack_arcs() {
        let k = |v: &[&str]| print_kind(&attack_arcs(v.iter().copied()));
        assert_eq!(k(&["Front Arc"]), "front");
        assert_eq!(k(&["Front Arc", "Rear Arc"]), "frontback");
        assert_eq!(k(&["Full Front Arc"]), "fullfront");
        assert_eq!(k(&["Bullseye Arc"]), "bullseye");
        assert_eq!(k(&["Single Turret Arc"]), "none");
        assert_eq!(k(&["Double Turret Arc"]), "none");
        assert_eq!(k(&[]), "none");
    }

    #[test]
    fn faction_names_match_mod_textures() {
        for f in [
            "rebelalliance",
            "galacticempire",
            "scumandvillainy",
            "resistance",
            "firstorder",
            "galacticrepublic",
            "separatistalliance",
        ] {
            assert!(faction_file(f).is_some(), "{f}");
        }
        assert_eq!(faction_file("firstorder"), Some("first-order"));
        assert_eq!(faction_file("x"), None);
    }

    #[test]
    fn ship_glyphs_are_unique_and_aliases_resolve() {
        let mut chars: Vec<char> = SHIP_GLYPHS.iter().map(|(_, c)| *c).collect();
        chars.sort_unstable();
        chars.dedup();
        assert_eq!(chars.len(), SHIP_GLYPHS.len());
        assert_eq!(ship_glyph("t65xwing"), Some('x'));
        assert_eq!(ship_glyph("delta7baethersprite"), Some('\\'));
        assert_eq!(ship_glyph("nope"), None);
    }

    #[test]
    fn png_fallback_uses_the_model_directory_and_preserves_aspect() {
        assert_eq!(icon_key("btanr2ywing-wartime"), Some("btanr2ywing"));
        assert_eq!(icon_key("gauntletfighter"), Some("gauntletfighter"));
        assert_eq!(icon_key("../bad"), None);
        assert_eq!(ship_glyph("clonez95headhunter"), None);
        let mask = Canvas::new(8, 4, [1.; 4]).into_image();
        let mut dst = Canvas::new(40, 40, [0.; 4]);
        dst.silhouette(&mask, Vec2::splat(20.), Vec2::splat(24.));
        assert_eq!(dst.px.iter().filter(|p| p[3] > 0.5).count(), 24 * 12);
        assert_eq!(dst.px[20 * 40 + 20][3], 1.);
        assert_eq!(dst.px[13 * 40 + 20][3], 0.);
    }

    #[test]
    fn plate_uvs_stay_inside_the_texture_and_front_is_image_top() {
        for s in BaseSize::ALL {
            let g = geom(s);
            for v in g.u.iter().chain(&g.v) {
                assert!((0.0..=1.0).contains(v));
            }
            // Przód (-Z) to góra obrazu modu (łuk przedni u góry tekstury).
            assert!(g.v[0] < g.v[1]);
            assert!(g.ratio < 1.0 && g.ratio > 0.8);
        }
    }

    #[test]
    fn generated_plate_marks_the_front_arc_in_front() {
        let size = BaseSize::Small;
        let (hz, hx) = (20.0, 20.0 * geom(size).ratio);
        let img = generated_plate(size, hx, hz, &[ArcKind::Front]);
        let data = img.data.as_ref().unwrap();
        let w = img.texture_descriptor.size.width as usize;
        let h = img.texture_descriptor.size.height as usize;
        // Jasność kanału czerwonego w punkcie (mm od środka, z do tyłu); mipmapy dalej w danych.
        let at = |x: f32, z: f32| {
            let px = ((x + hx) * PX_PER_MM) as usize;
            let py = ((z + hz) * PX_PER_MM) as usize;
            data[(py.min(h - 1) * w + px.min(w - 1)) * 4] as u32
        };
        // Środek łuku przedniego jaśniejszy niż to samo miejsce z tyłu.
        assert!(at(3.0, -12.0) > at(3.0, 12.0) + 10);
    }

    #[test]
    fn pilot_names_stay_in_the_strip_below_the_ruler() {
        let plates = Plates::new(&Pack::default());
        // Granice pola w pikselach tekstury oraz mapowanie v(z) zmierzone na GLB.
        for (size, hz, start, end, rows, origin, slope) in [
            (
                BaseSize::Small,
                20.,
                826.,
                947.,
                1024.,
                0.500463,
                0.02442426,
            ),
            (
                BaseSize::Medium,
                30.,
                868.,
                944.,
                1024.,
                0.4987776,
                0.01520286,
            ),
            (BaseSize::Large, 40., 577., 619., 659., 0.498245, 0.01179816),
        ] {
            for name in [
                "0-66",
                "Aurra Sing",
                "Stalgasin Hive Guard",
                "Élite Squadron",
            ] {
                let spec = PlateSpec {
                    name: name.into(),
                    limited: 1,
                    ..default()
                };
                let z0 = OVERLAY_FROM * hz;
                let image = overlay_image(&plates, &spec, geom(size).ratio * hz, hz, z0, true);
                let width = image.texture_descriptor.size.width as usize;
                let height = image.texture_descriptor.size.height as usize;
                let mut ink = 0;
                for (i, pixel) in image
                    .data
                    .as_ref()
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .take(width * height)
                    .enumerate()
                {
                    if pixel[3] < 64 {
                        continue;
                    }
                    let z = z0 + ((i / width) as f32 + 0.5) / PX_PER_MM;
                    let row = (origin + slope * z) * rows;
                    assert!((start..end).contains(&row), "{size:?} {name} row={row}");
                    ink += 1;
                }
                assert!(ink > 100);
            }
        }
    }

    #[test]
    fn overlay_draws_text_inside_the_image() {
        let pack = Pack::default();
        let plates = Plates::new(&pack);
        let spec = PlateSpec {
            initiative: Some(5),
            limited: 1,
            name: "Luke Skywalker".into(),
            ..default()
        };
        let img = overlay_image(&plates, &spec, 16.6, 20.0, OVERLAY_FROM * 20.0, false);
        let data = img.data.as_ref().unwrap();
        let n = (img.texture_descriptor.size.width * img.texture_descriptor.size.height) as usize;
        let opaque = data[..n * 4].chunks(4).filter(|p| p[3] > 128).count();
        assert!(opaque > 200, "{opaque}");
    }
}
