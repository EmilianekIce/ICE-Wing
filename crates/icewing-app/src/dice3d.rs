//! Kości 3D w tackach (krok 12b.7, decyzja R12 planu ze zmianą użytkownika z 2026-12-02:
//! kości nie lądują na macie, tylko w tackach, czerwone w tacce ataku, zielone w tacce obrony,
//! "żeby się nie mieszało"; do tego tacka okna kości zdolności, [`AbilityDice`]).
//!
//! Tacki stoją w osobnej scenie (warstwa renderu `TRAY_LAYER`, daleko pod stołem); każdą
//! renderuje własna kamera do własnej tekstury ([`TrayViews`]), a obrazy pokazuje interfejs
//! (`ui2::combat` i okno kości zdolności `ui2::dice`). Kamery tacek biorą
//! tonemapping i mapę otoczenia (IBL) sceny stołu wg ustawień grafiki: przy włączonych
//! odbiciach kości mają lakier i odbijają otoczenie, przy `Low` tylko światło kierunkowe.
//!
//! Wynik zna stan (`RollOutcome::Dice`) przed animacją: kości tylko go pokazują. Każdy klient
//! animuje u siebie po zdarzeniu `DiceRolled` / `DiceAdded` / `DiceRerolled` / `DieFaceSet` (kolejka
//! `Game::dice_events`), więc rzut widzą obaj gracze; ruch jest poza stanem i nie musi być
//! identyczny u obu. Ruch liczy prosta fizyka brył sztywnych (`dice_sim`, z góry, w chwili
//! wyniku): kości lecą z ręki nad bliższym rantem, odbijają się od wyściółki, rantów i od siebie,
//! każdy rzut inaczej (ziarno z numeru rzutu, więc zrzuty są powtarzalne). Wylosowana ścianka
//! wypada na górze dzięki obrotowi własnemu ośmiościanu (`body_turn`): bryła się nie zmienia,
//! więc tor z fizyki pasuje, a na końcu nie ma przeskoku. Kamera tacki obejmuje całą tackę
//! z rantami i całą przestrzeń lotu (kości nie wylatują ponad tackę, `dice_sim::MAX_HEIGHT`).
//!
//! Modele kości z modu TTS (paczka, `media\dice\`): `InfiniteDice.glb` (zaokrąglony ośmiościan
//! "D8_smoothed", w modzie model woreczków z kośćmi) z teksturami `*Infinite.jpg` typów kości
//! ([`DiceSkin`]) i `GlitterDice.glb` (przezroczysta kość ataku z brokatem i wypukłymi
//! symbolami, typ `Crystal`). Ścianki modelu są mapowane na wyniki przy wczytaniu:
//! `InfiniteDice` z UV płaskiego trójkąta każdej ścianki (cztery pola tekstury: skupienie,
//! trafienie/unik, pusta, kryt/pusta; [`INFINITE_REGIONS`]), `GlitterDice` z liczby trójkątów
//! symbolu na ściance ([`crystal_face`]); rozkład musi się zgadzać z `DieColor::faces()`,
//! inaczej zapas. Zapas (bez paczki albo bez modelu): ośmiościan rysowany w kodzie
//! z teksturą `RedDice.jpg`/`GreenDice.jpg` (`PACK_SLOTS`) albo atlasem liczonym w kodzie.
//!
//! W tacce leży najnowszy rzut (nowy rzut do tej samej tacki zdmuchuje poprzedni).
//! Dorzut wpada między nieruchome kości pierwotnego rzutu, a przerzut
//! podrzuca te same kości z miejsc, w których leżą (między pozostałymi); zmiana ścianki to krótki
//! obrót w miejscu; rzut cofnięty znika. Zmiana
//! typu kości w ustawieniach działa od razu, także na leżących kościach.
//! Tryb zrzutu (`--screenshot`, `--exit-after`) pokazuje stan końcowy od pierwszej klatki;
//! zmienna `ICEWING_DICE_T=<sekundy>` w tym trybie zamraża ruch w danej chwili.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, EnvironmentMapLight, GeneratedEnvironmentMapLight};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy_egui::{EguiTextureHandle, EguiUserTextures, PrimaryEguiContext, egui};
use icewing_core::action::Event;
use icewing_core::state::{DieColor, DieFace, GameState, PlayerId, RollId, RollOutcome, RollSpec};

use crate::data_update::{AppSettings, DiceSkin};
use crate::dice_sim::{self, Impact, Track};
use crate::game::{Game, GameSet};
use crate::media::{MediaLoads, TrackedTexture, add_mipmaps};
use crate::pack::Pack;
use crate::scene::{ENV_INTENSITY, Gfx, SceneEnv, WEBGL2};
use crate::sound::{self, Cue};

// --- Stałe do strojenia na bramce (czas, wysokość, rozmiar) --------------------------------

/// Odległość wierzchołka od środka kości w mm (38 mm od wierzchołka do wierzchołka; tacka
/// jest osobną sceną, więc liczy się tylko proporcja kości do tacki).
pub const DIE_RADIUS: f32 = 19.0;
/// Wnętrze tacki (mm): szerokość (X) i głębokość (od gracza w głąb).
const TRAY_W: f32 = 170.0;
const TRAY_D: f32 = 116.0;
/// Rant: grubość i wysokość nad wyściółką (mm).
const RIM_T: f32 = 9.0;
const RIM_H: f32 = 14.0;
/// Zmiana ścianki w miejscu (`SetDieFace`): czas i podskok (mm).
const TURN_SECONDS: f32 = 0.35;
const TURN_HOP: f32 = 14.0;
/// Znikanie kości zdmuchniętych nowym rzutem albo cofniętych (s).
const FADE_SECONDS: f32 = 0.35;
/// Scena tacek: warstwa renderu i położenie (daleko pod stołem); tacki co `TRAY_STRIDE` mm,
/// tak daleko, że kamera jednej nie widzi sąsiedniej.
const TRAY_LAYER: usize = 1;
const TRAY_ORIGIN: Vec3 = Vec3::new(0.0, -3000.0, 0.0);
const TRAY_STRIDE: f32 = 700.0;
/// Obraz jednej tacki: rozmiar w interfejsie (punkty egui), nadpróbkowanie tekstury, kąt
/// kamery nad poziomem i pole widzenia (pionowe).
pub const VIEW_W: f32 = 224.0;
pub const VIEW_H: f32 = 150.0;
const VIEW_SUPERSAMPLE: f32 = 2.0;
const VIEW_PITCH_DEG: f32 = 78.0;
const VIEW_FOV_DEG: f32 = 24.0;
/// Zapas kadru wokół tacki (ułamek połowy kadru).
const VIEW_MARGIN: f32 = 0.95;

/// Punkty, które muszą być w kadrze (układ tacki): cała tacka z rantami i przestrzeń, w której
/// lecą kości (wnętrze tacki do najwyższego punktu kości w locie).
fn view_points() -> Vec<Vec3> {
    let (ow, od) = (TRAY_W / 2.0 + RIM_T, TRAY_D / 2.0 + RIM_T);
    let (iw, id) = (TRAY_W / 2.0, TRAY_D / 2.0);
    let fly = dice_sim::MAX_HEIGHT + DIE_RADIUS;
    let mut out = Vec::new();
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            out.push(Vec3::new(sx * ow, -8.0, sz * od));
            out.push(Vec3::new(sx * ow, RIM_H, sz * od));
            out.push(Vec3::new(sx * iw, fly, sz * id));
        }
    }
    out
}

/// Czy punkty `pts` (względem środka tacki) mieszczą się w kadrze kamery `cam`.
fn in_view(cam: &Transform, pts: &[Vec3]) -> bool {
    let tan_v = (VIEW_FOV_DEG.to_radians() / 2.0).tan() * VIEW_MARGIN;
    let tan_h = tan_v * VIEW_W / VIEW_H;
    let (f, r, u) = (cam.forward(), cam.right(), cam.up());
    pts.iter().all(|p| {
        let v = *p - cam.translation;
        let z = v.dot(*f);
        z > 0.0 && (v.dot(*r) / z).abs() <= tan_h && (v.dot(*u) / z).abs() <= tan_v
    })
}

/// Kamera tacki względem jej środka: najbliższa, przy której cała tacka z rantami i lecące kości
/// są w kadrze (cel przesuwany wzdłuż tacki, żeby kadr był równo wypełniony).
fn tray_view() -> Transform {
    let pts = view_points();
    let pitch = VIEW_PITCH_DEG.to_radians();
    let dir = Vec3::new(0.0, pitch.sin(), pitch.cos());
    let mut best: Option<(f32, Transform)> = None;
    for shift in -12..=12 {
        let target = Vec3::new(0.0, 0.0, shift as f32 * 2.0);
        for step in 0..600 {
            let dist = 150.0 + step as f32 * 2.0;
            let cam = Transform::from_translation(target + dir * dist).looking_at(target, Vec3::Y);
            if in_view(&cam, &pts) {
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, cam));
                }
                break;
            }
        }
    }
    best.map_or(
        Transform::from_translation(dir * 600.0).looking_at(Vec3::ZERO, Vec3::Y),
        |b| b.1,
    )
}

/// Położenie kamery tacki.
fn tray_camera_transform(tray: TrayId) -> Transform {
    let mut t = tray_view();
    t.translation += tray.centre();
    t
}

/// Lakier kości przy włączonych odbiciach (siła, chropowatość) i chropowatość bez niego.
const DIE_CLEARCOAT: f32 = 0.9;
const DIE_CLEARCOAT_ROUGHNESS: f32 = 0.06;
const DIE_ROUGHNESS: f32 = 0.2;
/// Mapa otoczenia w tackach: ułamek jasności ze stołu (pełna rozjaśnia i odbarwia kości) i
/// światło otoczenia kamer tacek bez niej i z nią.
const TRAY_ENV_SHARE: f32 = 0.4;
const TRAY_AMBIENT_PLAIN: f32 = 260.0;
const TRAY_AMBIENT_WITH_ENV: f32 = 80.0;

// --- Tacki --------------------------------------------------------------------------------

/// Tacka kości: atak (czerwone), obrona (zielone) i okno kości zdolności.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrayId {
    Attack,
    Defense,
    Ability,
}

impl TrayId {
    pub const ALL: [TrayId; 3] = [TrayId::Attack, TrayId::Defense, TrayId::Ability];

    /// Tacka koloru kości (czerwone = atak).
    pub fn for_color(color: DieColor) -> TrayId {
        match color {
            DieColor::Red => TrayId::Attack,
            DieColor::Green => TrayId::Defense,
        }
    }

    /// Tacka rzutu z tacy rzutów (rzuty bez kości: bez znaczenia).
    pub fn for_spec(spec: &RollSpec) -> TrayId {
        match spec {
            RollSpec::Defense { .. } => TrayId::Defense,
            RollSpec::Dice { color, .. } => TrayId::for_color(*color),
            _ => TrayId::Attack,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Środek tacki w scenie tacek (wierzch wyściółki).
    fn centre(self) -> Vec3 {
        TRAY_ORIGIN + Vec3::X * (self.index() as f32 - 1.0) * TRAY_STRIDE
    }

    /// Rant (lakierowane drewno): czerwona = atak, zielona = obrona, grafit = zdolność.
    fn rim_color(self) -> Color {
        match self {
            TrayId::Attack => Color::srgb(0.30, 0.055, 0.045),
            TrayId::Defense => Color::srgb(0.035, 0.19, 0.095),
            TrayId::Ability => Color::srgb(0.10, 0.11, 0.14),
        }
    }
}

// --- Model kości --------------------------------------------------------------------------

/// Znaki osi ścianek ośmiościanu; ścianka (`slot`) `i` modelu leży w oktancie `FACE_SIGNS[i]`.
const FACE_SIGNS: [[f32; 3]; 8] = [
    [1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0],
    [-1.0, 1.0, 1.0],
    [-1.0, 1.0, -1.0],
    [1.0, -1.0, 1.0],
    [1.0, -1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [-1.0, -1.0, -1.0],
];

/// Ścianka ośmiościanu w oktancie wskazanym znakami `v` (zero liczy się jak plus).
fn octant_slot(v: Vec3) -> usize {
    usize::from(v.x < 0.0) * 2 + usize::from(v.y < 0.0) * 4 + usize::from(v.z < 0.0)
}

/// Normalna ścianki `slot` ośmiościanu.
fn octant_normal(slot: usize) -> Vec3 {
    Vec3::from(FACE_SIGNS[slot]).normalize()
}

/// "Góra" symbolu ośmiościanu zastępczego: od wierzchołka na osi Y przez środek ścianki.
fn octahedron_up(slot: usize) -> Vec3 {
    let s = Vec3::from(FACE_SIGNS[slot]);
    let apex = Vec3::new(0.0, s.y, 0.0);
    (s / 3.0 - apex).normalize()
}

/// Rodzaj modelu kości.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    /// Ośmiościan rysowany w kodzie (zapas).
    Octahedron,
    /// `InfiniteDice.glb` z modu z teksturą typu kości.
    Infinite,
    /// `GlitterDice.glb` z modu (typ `Crystal`).
    Crystal,
}

/// Geometria kości potrzebna do ruchu: ścianki, ich wyniki i bryła.
#[derive(Debug, Clone)]
pub struct DieModel {
    /// Normalna ścianki `slot` (układ kości, na zewnątrz).
    normals: [Vec3; 8],
    /// Kierunek "góry" symbolu na ściance (w jej płaszczyźnie).
    ups: [Vec3; 8],
    /// Wynik ścianki: `[czerwona, zielona]`.
    faces: [[DieFace; 8]; 2],
    /// Punkty bryły (mm): wysokość najniższego nad wyściółką.
    hull: Vec<Vec3>,
}

fn color_index(color: DieColor) -> usize {
    match color {
        DieColor::Red => 0,
        DieColor::Green => 1,
    }
}

impl DieModel {
    /// Ośmiościan zastępczy: ścianka `i` pokazuje `DieColor::faces()[i]`.
    pub fn octahedron() -> Self {
        let r = DieColor::Red.faces();
        let g = DieColor::Green.faces();
        DieModel {
            normals: std::array::from_fn(octant_normal),
            ups: std::array::from_fn(octahedron_up),
            faces: [std::array::from_fn(|i| r[i]), std::array::from_fn(|i| g[i])],
            hull: [
                Vec3::X,
                Vec3::NEG_X,
                Vec3::Y,
                Vec3::NEG_Y,
                Vec3::Z,
                Vec3::NEG_Z,
            ]
            .map(|v| v * DIE_RADIUS)
            .to_vec(),
        }
    }

    pub fn face(&self, color: DieColor, slot: usize) -> DieFace {
        self.faces[color_index(color)][slot]
    }

    #[cfg(test)]
    fn normal(&self, slot: usize) -> Vec3 {
        self.normals[slot]
    }

    /// Orientacja kości leżącej ścianką `slot` do góry, obróconej o `yaw` wokół pionu.
    pub fn rest_rotation(&self, slot: usize, yaw: f32) -> Quat {
        Quat::from_rotation_y(yaw) * Quat::from_rotation_arc(self.normals[slot], Vec3::Y)
    }

    /// Obrót wokół pionu, przy którym symbol ścianki `slot` stoi prosto dla gracza `viewer`
    /// (gospodarz patrzy w stronę +Y maty, czyli -Z Bevy; gość odwrotnie).
    #[cfg(test)]
    fn upright_yaw(&self, slot: usize, viewer: PlayerId) -> f32 {
        let up = Quat::from_rotation_arc(self.normals[slot], Vec3::Y) * self.ups[slot];
        let want = match viewer {
            PlayerId::Host => Vec3::NEG_Z,
            PlayerId::Guest => Vec3::Z,
        };
        want.x.atan2(want.z) - up.x.atan2(up.z)
    }

    /// Ścianka modelu pokazująca `face` (przy kilku równych wybiera `pick`).
    pub fn slot_for(&self, color: DieColor, face: DieFace, pick: u64) -> usize {
        let slots: Vec<usize> = (0..8).filter(|&i| self.face(color, i) == face).collect();
        match slots.len() {
            0 => 0,
            n => slots[(pick % n as u64) as usize],
        }
    }

    /// Wysokość środka kości leżącej na ściance.
    fn rest_height(&self) -> f32 {
        self.lowest_extent(self.rest_rotation(0, 0.0))
    }

    /// O ile środek kości musi być nad wyściółką, żeby najniższy punkt bryły jej nie przebił.
    fn lowest_extent(&self, rot: Quat) -> f32 {
        self.hull.iter().fold(0.0f32, |m, p| m.max(-(rot * *p).y))
    }

    /// Czy rozkład wyników ścianek obu kolorów jest taki jak na kościach gry.
    fn faces_match_game(&self) -> bool {
        [DieColor::Red, DieColor::Green].iter().all(|c| {
            let mut want = c.faces().to_vec();
            let mut have = self.faces[color_index(*c)].to_vec();
            want.sort();
            have.sort();
            want == have
        })
    }
}

// --- Modele z paczki (GLB z `build-media`) --------------------------------------------------

/// Siatka z pliku GLB (pierwszy prymityw pierwszej siatki).
#[derive(Debug, Default, Clone)]
pub struct GlbMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl GlbMesh {
    fn triangles(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| i as usize))
    }

    fn pos(&self, i: usize) -> Vec3 {
        Vec3::from(self.positions[i])
    }

    fn max_extent(&self) -> f32 {
        self.positions
            .iter()
            .flat_map(|p| p.iter().map(|c| c.abs()))
            .fold(0.0, f32::max)
    }

    /// Siatka Bevy z wybranych trójkątów, przeskalowana o `scale`.
    fn to_mesh(&self, tris: &[[usize; 3]], scale: f32) -> Mesh {
        let mut pos = Vec::with_capacity(tris.len() * 3);
        let mut nor = Vec::with_capacity(tris.len() * 3);
        let mut uv = Vec::with_capacity(tris.len() * 3);
        for t in tris {
            for &i in t {
                pos.push((self.pos(i) * scale).to_array());
                nor.push(self.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]));
                uv.push(self.uvs.get(i).copied().unwrap_or([0.0, 0.0]));
            }
        }
        let n = pos.len() as u32;
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32((0..n).collect()))
    }

    /// Punkty bryły bez powtórzeń (mm).
    fn hull(&self, scale: f32) -> Vec<Vec3> {
        let mut pts: Vec<[i32; 3]> = self
            .positions
            .iter()
            .map(|p| p.map(|c| (c * scale * 100.0).round() as i32))
            .collect();
        pts.sort_unstable();
        pts.dedup();
        pts.into_iter()
            .map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 100.0)
            .collect()
    }
}

/// Czyta GLB z jedną siatką (format `icewing-pack build-media`, `media\obj.rs`): pozycje,
/// normalne, UV (początek w lewym górnym rogu) i indeksy `u32`.
pub fn read_glb(bytes: &[u8]) -> Result<GlbMesh, String> {
    let u32_at = |o: usize| -> Result<usize, String> {
        bytes
            .get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| "GLB: plik za krótki".to_string())
    };
    if bytes.get(0..4) != Some(b"glTF") {
        return Err("GLB: brak nagłówka glTF".into());
    }
    let jlen = u32_at(12)?;
    if bytes.get(16..20) != Some(b"JSON") {
        return Err("GLB: brak części JSON".into());
    }
    let json: serde_json::Value = serde_json::from_slice(
        bytes
            .get(20..20 + jlen)
            .ok_or("GLB: część JSON za krótka")?,
    )
    .map_err(|e| format!("GLB: {e}"))?;
    let bstart = 20 + jlen;
    let blen = u32_at(bstart)?;
    let bin = bytes
        .get(bstart + 8..bstart + 8 + blen)
        .ok_or("GLB: część BIN za krótka")?;
    let prim = &json["meshes"][0]["primitives"][0];
    let accessor = |i: &serde_json::Value| -> Result<(&[u8], usize, usize), String> {
        let i = i.as_u64().ok_or("GLB: brak akcesora")? as usize;
        let a = &json["accessors"][i];
        let v = &json["bufferViews"][a["bufferView"].as_u64().ok_or("GLB: brak widoku")? as usize];
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = a["count"].as_u64().ok_or("GLB: brak liczby")? as usize;
        let comps = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            t => return Err(format!("GLB: typ {t:?}")),
        };
        let data = bin
            .get(off..off + count * comps * 4)
            .ok_or("GLB: akcesor poza buforem")?;
        Ok((data, count, comps))
    };
    let floats = |d: &[u8]| -> Vec<f32> {
        d.as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    };
    let attr = &prim["attributes"];
    let (p, _, _) = accessor(&attr["POSITION"])?;
    let positions: Vec<[f32; 3]> = floats(p).as_chunks::<3>().0.to_vec();
    let normals = match accessor(&attr["NORMAL"]) {
        Ok((d, _, _)) => floats(d).as_chunks::<3>().0.to_vec(),
        Err(_) => Vec::new(),
    };
    let uvs = match accessor(&attr["TEXCOORD_0"]) {
        Ok((d, _, _)) => floats(d).as_chunks::<2>().0.to_vec(),
        Err(_) => Vec::new(),
    };
    let (ix, _, _) = accessor(&prim["indices"])?;
    let indices: Vec<u32> = ix
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    if indices.iter().any(|&i| i as usize >= positions.len()) || !indices.len().is_multiple_of(3) {
        return Err("GLB: złe indeksy".into());
    }
    Ok(GlbMesh {
        positions,
        normals,
        uvs,
        indices,
    })
}

/// Pola tekstur `*Infinite.jpg` (środek w UV z początkiem w lewym górnym rogu) i wynik ścianki
/// leżącej w polu `[czerwona, zielona]`; odczytane z obrazów 2026-12-03 (pole A: oko, B: gwiazda
/// trafienia / strzałka uniku, C: puste, D: kryt na czerwonej, puste na zielonej). Na modelu
/// pole A mają 2 ścianki, B 3, C 2, D 1: rozkład kości gry.
pub const INFINITE_REGIONS: [([f32; 2], [DieFace; 2]); 4] = [
    ([0.178, 0.265], [DieFace::Focus, DieFace::Focus]),
    ([0.429, 0.265], [DieFace::Hit, DieFace::Evade]),
    ([0.681, 0.267], [DieFace::Blank, DieFace::Blank]),
    ([0.711, 0.496], [DieFace::Crit, DieFace::Blank]),
];
/// Największa odległość środka UV ścianki od środka pola.
const REGION_TOLERANCE: f32 = 0.06;

/// Model `InfiniteDice`: każda ścianka ośmiościanu ma jeden duży płaski trójkąt (reszta to
/// zaokrąglone krawędzie); jego UV wskazuje pole tekstury (wynik), a kierunek malejącego `v`
/// na nim to "góra" symbolu.
pub fn infinite_model(m: &GlbMesh) -> Result<(DieModel, Mesh), String> {
    let ext = m.max_extent();
    if ext <= 0.0 || m.uvs.len() != m.positions.len() {
        return Err("InfiniteDice: pusta siatka albo brak UV".into());
    }
    let scale = DIE_RADIUS / ext;
    let s3 = 1.0 / 3f32.sqrt();
    // Największy płaski trójkąt w każdym oktancie.
    let mut best: [Option<([usize; 3], f32)>; 8] = [None; 8];
    for t in m.triangles() {
        let [a, b, c] = t.map(|i| m.pos(i));
        let n2 = (b - a).cross(c - a);
        let area = n2.length() / 2.0;
        let n = n2.normalize_or_zero();
        if n.to_array().iter().any(|x| (x.abs() - s3).abs() > 0.02) || n.dot(a) <= 0.0 {
            continue;
        }
        let slot = octant_slot(n);
        if best[slot].is_none_or(|(_, ar)| area > ar) {
            best[slot] = Some((t, area));
        }
    }
    let mut normals = [Vec3::Y; 8];
    let mut ups = [Vec3::Z; 8];
    let mut faces = [[DieFace::Blank; 8]; 2];
    for slot in 0..8 {
        let (t, _) = best[slot].ok_or(format!("InfiniteDice: brak płaskiej ścianki {slot}"))?;
        let [p0, p1, p2] = t.map(|i| m.pos(i));
        let [u0, u1, u2] = t.map(|i| Vec2::from(m.uvs[i]));
        let n = (p1 - p0).cross(p2 - p0).normalize();
        // Pochodne położenia po u i v (układ trójkąta).
        let (e1, e2, d1, d2) = (p1 - p0, p2 - p0, u1 - u0, u2 - u0);
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-9 {
            return Err(format!("InfiniteDice: zdegenerowane UV ścianki {slot}"));
        }
        let dpdu = (e1 * d2.y - e2 * d1.y) / det;
        let dpdv = (e2 * d1.x - e1 * d2.x) / det;
        // Obraz niezmieniony (nie lustro) patrząc z zewnątrz: u w prawo, v w dół, więc
        // dP/du x dP/dv wskazuje do wnętrza.
        if dpdu.cross(dpdv).dot(n) >= 0.0 {
            return Err(format!("InfiniteDice: odbite UV ścianki {slot}"));
        }
        let up = -dpdv;
        normals[slot] = n;
        ups[slot] = (up - n * up.dot(n)).normalize();
        let c = (u0 + u1 + u2) / 3.0;
        let (centre, f) = INFINITE_REGIONS
            .iter()
            .min_by(|a, b| {
                c.distance(Vec2::from(a.0))
                    .total_cmp(&c.distance(Vec2::from(b.0)))
            })
            .copied()
            .expect("pola");
        if c.distance(Vec2::from(centre)) > REGION_TOLERANCE {
            return Err(format!(
                "InfiniteDice: ścianka {slot} poza polami tekstury ({c})"
            ));
        }
        faces[0][slot] = f[0];
        faces[1][slot] = f[1];
    }
    let model = DieModel {
        normals,
        ups,
        faces,
        hull: m.hull(scale),
    };
    if !model.faces_match_game() {
        return Err("InfiniteDice: rozkład ścianek inny niż na kościach gry".into());
    }
    let all: Vec<[usize; 3]> = m.triangles().collect();
    Ok((model, m.to_mesh(&all, scale)))
}

/// Wynik ścianki modelu `GlitterDice` z liczby trójkątów symbolu na niej (trafienie 16,
/// skupienie 48, kryt 36, pusta 0; z OBJ modu, obiekty `hit*`, `eye*`, `crit`).
pub fn crystal_face(triangles: usize) -> Option<DieFace> {
    match triangles {
        0 => Some(DieFace::Blank),
        16 => Some(DieFace::Hit),
        48 => Some(DieFace::Focus),
        36 => Some(DieFace::Crit),
        _ => None,
    }
}

/// Części modelu `Crystal`: bryła, brokat, symbole.
pub struct CrystalMeshes {
    pub body: Mesh,
    pub glitter: Mesh,
    pub symbols: Mesh,
}

/// Model `GlitterDice`: pierwsze 8 trójkątów to ośmiościan (promień 1), potem drobinki brokatu
/// we wnętrzu, na końcu symbole na ściankach (płasko pod powierzchnią). Granica brokat/symbole
/// = ostatni trójkąt wyraźnie we wnętrzu (środek w normie L1 < 0,95).
pub fn crystal_model(m: &GlbMesh) -> Result<(DieModel, CrystalMeshes), String> {
    let tris: Vec<[usize; 3]> = m.triangles().collect();
    if tris.len() < 16 {
        return Err("GlitterDice: za mało trójkątów".into());
    }
    let centre = |t: &[usize; 3]| t.iter().map(|&i| m.pos(i)).sum::<Vec3>() / 3.0;
    let l1 = |v: Vec3| v.x.abs() + v.y.abs() + v.z.abs();
    for t in &tris[..8] {
        let [a, b, c] = t.map(|i| m.pos(i));
        if (l1(a) - 1.0).abs() > 0.02 || (b - a).cross(c - a).length() < 1.0 {
            return Err("GlitterDice: pierwsze 8 trójkątów to nie ośmiościan".into());
        }
    }
    let split = tris
        .iter()
        .rposition(|t| l1(centre(t)) < 0.95)
        .map_or(8, |k| k + 1)
        .max(8);
    let symbols = &tris[split..];
    let mut count = [0usize; 8];
    let mut pts: [Vec<Vec3>; 8] = Default::default();
    for t in symbols {
        let slot = octant_slot(centre(t));
        count[slot] += 1;
        pts[slot].extend(t.iter().map(|&i| m.pos(i)));
    }
    let mut faces = [[DieFace::Blank; 8]; 2];
    let mut ups = [Vec3::Z; 8];
    for slot in 0..8 {
        let f = crystal_face(count[slot]).ok_or(format!(
            "GlitterDice: nieznany symbol ({} trójkątów)",
            count[slot]
        ))?;
        faces[0][slot] = f;
        faces[1][slot] = match f {
            DieFace::Hit => DieFace::Evade,
            DieFace::Crit => DieFace::Blank,
            other => other,
        };
        // Pusta ścianka: "góra" ku wierzchołkowi na osi Y, jak na `InfiniteDice` (kość leży
        // wierzchołkiem górnej ścianki od gracza).
        ups[slot] =
            symbol_up(&pts[slot], octant_normal(slot)).unwrap_or_else(|| -octahedron_up(slot));
    }
    let model = DieModel {
        normals: std::array::from_fn(octant_normal),
        ups,
        faces,
        hull: [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ]
        .map(|v| v * DIE_RADIUS)
        .to_vec(),
    };
    // Kość ataku: rozkład czerwonej musi się zgadzać (zielonej model w modzie nie ma).
    let mut want = DieColor::Red.faces().to_vec();
    let mut have = faces[0].to_vec();
    want.sort();
    have.sort();
    if want != have {
        return Err("GlitterDice: rozkład ścianek inny niż na kości ataku".into());
    }
    let scale = DIE_RADIUS / m.max_extent().max(1e-6);
    Ok((
        model,
        CrystalMeshes {
            body: m.to_mesh(&tris[..8], scale),
            glitter: m.to_mesh(&tris[8..split], scale),
            symbols: m.to_mesh(symbols, scale),
        },
    ))
}

/// "Góra" symbolu z jego punktów: prostopadle do najdłuższej osi symbolu w płaszczyźnie
/// ścianki (oko leży poziomo), zwrot ku wierzchołkowi ośmiościanu na osi Y (jak na
/// `InfiniteDice`: góra symbolu przy wierzchołku).
fn symbol_up(pts: &[Vec3], n: Vec3) -> Option<Vec3> {
    if pts.len() < 3 {
        return None;
    }
    let c = pts.iter().sum::<Vec3>() / pts.len() as f32;
    let a = n.any_orthonormal_vector();
    let b = n.cross(a);
    let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
    for p in pts {
        let d = *p - c;
        let (x, y) = (d.dot(a), d.dot(b));
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let major = a * angle.cos() + b * angle.sin();
    let up = n.cross(major).normalize();
    let toward = Vec3::new(0.0, n.y.signum(), 0.0);
    Some(if up.dot(toward) < 0.0 { -up } else { up })
}

/// Wierzchołki ścianki ośmiościanu zastępczego (w jednostkach promienia): wierzchołek na osi Y
/// (dół symbolu), prawy górny i lewy górny róg patrząc na ściankę z zewnątrz z symbolem prosto;
/// kolejność przeciwna do ruchu wskazówek zegara, przednia strona trójkąta na zewnątrz.
fn face_corners(slot: usize) -> [Vec3; 3] {
    let s = FACE_SIGNS[slot];
    let apex = Vec3::new(0.0, s[1], 0.0);
    let a = Vec3::new(s[0], 0.0, 0.0);
    let b = Vec3::new(0.0, 0.0, s[2]);
    let right = octahedron_up(slot).cross(octant_normal(slot));
    if a.dot(right) > b.dot(right) {
        [apex, a, b]
    } else {
        [apex, b, a]
    }
}

/// Siatka ośmiościanu zastępczego o promieniu `DIE_RADIUS`: 8 trójkątów z osobnymi wierzchołkami.
fn octahedron_mesh(uv: impl Fn(usize) -> [[f32; 2]; 3]) -> Mesh {
    let mut pos = Vec::with_capacity(24);
    let mut nor = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    for slot in 0..8 {
        let n = octant_normal(slot);
        for (c, t) in face_corners(slot).iter().zip(uv(slot)) {
            pos.push((*c * DIE_RADIUS).to_array());
            nor.push(n.to_array());
            uvs.push(t);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32((0..24).collect()))
}

/// Tekstura `*Infinite.jpg` typu kości (klucz indeksu paczki).
pub fn skin_texture_key(skin: DiceSkin, color: DieColor) -> &'static str {
    use DiceSkin::*;
    match (color, skin.for_color(color == DieColor::Red)) {
        (DieColor::Red, Standard) => {
            "assets/textures/Dice/Attack Dice/Base Red/RedDiceInfinite.jpg"
        }
        (DieColor::Red, Black) => {
            "assets/textures/Dice/Attack Dice/Black Attack/BlackAtkInfinite.jpg"
        }
        (DieColor::Red, White) => {
            "assets/textures/Dice/Attack Dice/White Attack/WhiteAtkInfinite.jpg"
        }
        (DieColor::Red, Metal) => {
            "assets/textures/Dice/Attack Dice/Gold Attack/GoldAtkInfinite.jpg"
        }
        (DieColor::Red, Marbled) => {
            "assets/textures/Dice/Attack Dice/Marbled Attack/MarbledAtkInfinite.jpg"
        }
        (DieColor::Red, Glitter | Crystal) => {
            "assets/textures/Dice/Attack Dice/Glitter Attack/RedGliterAtkInfinite.jpg"
        }
        (DieColor::Green, Standard) => {
            "assets/textures/Dice/Defence Dice/Base Green/GreenDiceInfinite.jpg"
        }
        (DieColor::Green, Black) => {
            "assets/textures/Dice/Defence Dice/Black Defence/BlackDefInfinite.jpg"
        }
        (DieColor::Green, White) => {
            "assets/textures/Dice/Defence Dice/White Defence/WhiteDefInfinite.jpg"
        }
        (DieColor::Green, Metal) => {
            "assets/textures/Dice/Defence Dice/Silver Defence/SilverDefInfinite.jpg"
        }
        (DieColor::Green, Marbled) => {
            "assets/textures/Dice/Defence Dice/Marbled Defence/MarbledDefInfinite.jpg"
        }
        (DieColor::Green, Glitter | Crystal) => {
            "assets/textures/Dice/Defence Dice/Glitter Defence/GreenGlitterDefInfinite.jpg"
        }
    }
}

// --- Tekstury i UV ------------------------------------------------------------------------

/// Trójkąt UV ścianki: środek okręgu wpisanego i jego promień w pikselach tekstury.
#[derive(Debug, Clone, Copy)]
struct UvSlot {
    centre: Vec2,
    r: f32,
}

impl UvSlot {
    /// UV wierzchołków w kolejności `face_corners`: trójkąt odwrócony (wierzchołek u dołu,
    /// potem prawy górny i lewy górny róg; v w dół).
    fn uvs(self, size: f32) -> [[f32; 2]; 3] {
        let c = self.centre;
        let s3 = 3f32.sqrt() * self.r;
        [
            [c.x / size, (c.y + 2.0 * self.r) / size],
            [(c.x + s3) / size, (c.y - self.r) / size],
            [(c.x - s3) / size, (c.y - self.r) / size],
        ]
    }
}

/// Bok tekstur kości z modu (px).
const PACK_TEXTURE_PX: f32 = 2048.0;
/// Promień okręgu wpisanego w trójkąt ścianki na teksturze modu (px).
const PACK_SLOT_R: f32 = 175.0;
/// Środki symboli na `RedDice.jpg` / `GreenDice.jpg` (px, odczytane z obrazów 2026-12-02,
/// białe plamy progiem 170), w kolejności `DieColor::faces()`; środek symbolu = środek
/// okręgu wpisanego w trójkąt ścianki. Puste ścianki biorą gładki fragment z górnej połowy
/// obrazu. Trójkąt krytu wystaje dołem poza obraz (v do 1,06): próbkowanie trafia tam
/// w gładkie tło (zawijanie na górę obrazu albo dolny wiersz), bez symboli.
pub const PACK_SLOTS: [[(f32, f32); 8]; 2] = [
    // Czerwona: 3x trafienie, kryt, 2x skupienie, 2x pusta.
    [
        (766.0, 796.0),
        (382.0, 1084.0),
        (1668.0, 1572.0),
        (1238.0, 1804.0),
        (1164.0, 1106.0),
        (802.0, 1556.0),
        (1024.0, 380.0),
        (1024.0, 380.0),
    ],
    // Zielona: 3x unik, 2x skupienie, 3x pusta.
    [
        (766.0, 826.0),
        (378.0, 1082.0),
        (1662.0, 1602.0),
        (1164.0, 1110.0),
        (796.0, 1554.0),
        (1024.0, 380.0),
        (1024.0, 380.0),
        (1024.0, 380.0),
    ],
];

fn pack_slot(color: DieColor, slot: usize) -> UvSlot {
    let (x, y) = PACK_SLOTS[color_index(color)][slot];
    UvSlot {
        centre: Vec2::new(x, y),
        r: PACK_SLOT_R,
    }
}

/// Atlas zastępczy: 4 x 2 komórki po `CELL_PX`, komórka `i` = ścianka `i`.
const CELL_PX: usize = 128;
const ATLAS_W: usize = CELL_PX * 4;
const ATLAS_H: usize = CELL_PX * 2;
const CELL_R: f32 = 36.0;

fn fallback_slot(slot: usize) -> UvSlot {
    let (col, row) = (slot % 4, slot / 4);
    let top = (CELL_PX as f32 - 3.0 * CELL_R) / 2.0;
    UvSlot {
        centre: Vec2::new(
            col as f32 * CELL_PX as f32 + CELL_PX as f32 / 2.0,
            row as f32 * CELL_PX as f32 + top + CELL_R,
        ),
        r: CELL_R,
    }
}

fn in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn star(points: usize, outer: f32, inner: f32) -> Vec<Vec2> {
    (0..points * 2)
        .map(|k| {
            let a = FRAC_PI_2 + k as f32 * TAU / (points * 2) as f32;
            let r = if k % 2 == 0 { outer } else { inner };
            Vec2::new(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Soczewka (kształt oka) o połowie szerokości `hw` i połowie wysokości `hh`.
fn in_lens(p: Vec2, hw: f32, hh: f32) -> bool {
    let rho = (hw * hw + hh * hh) / (2.0 * hh);
    let c = rho - hh;
    p.distance(Vec2::new(0.0, -c)) < rho && p.distance(Vec2::new(0.0, c)) < rho
}

/// Kształty symboli atlasu zastępczego (współrzędne w promieniach trójkąta, y w górę).
struct Symbols {
    hit: Vec<Vec2>,
    crit_out: Vec<Vec2>,
    crit_in: Vec<Vec2>,
    arrow_head: Vec<Vec2>,
    arrow_stem: Vec<Vec2>,
}

impl Symbols {
    fn new() -> Self {
        let stem = (0..=24)
            .map(|k| {
                let t = k as f32 / 24.0;
                let (p0, p1, p2) = (
                    Vec2::new(0.02, -0.78),
                    Vec2::new(0.34, -0.25),
                    Vec2::new(0.13, 0.32),
                );
                p0 * (1.0 - t) * (1.0 - t) + p1 * 2.0 * t * (1.0 - t) + p2 * t * t
            })
            .collect();
        Symbols {
            hit: star(8, 0.68, 0.28),
            crit_out: star(8, 0.70, 0.30),
            crit_in: star(8, 0.36, 0.16),
            arrow_head: vec![
                Vec2::new(0.2, 0.78),
                Vec2::new(-0.08, 0.3),
                Vec2::new(0.42, 0.34),
            ],
            arrow_stem: stem,
        }
    }

    fn covers(&self, face: DieFace, p: Vec2) -> bool {
        match face {
            DieFace::Hit => in_polygon(p, &self.hit),
            DieFace::Crit => in_polygon(p, &self.crit_out) && !in_polygon(p, &self.crit_in),
            DieFace::Focus => {
                let ring = in_lens(p, 0.9, 0.42) && !in_lens(p, 0.72, 0.27);
                let iris = p.length() < 0.3 && p.distance(Vec2::new(0.06, 0.1)) > 0.09;
                ring || iris
            }
            DieFace::Evade => {
                let dot = p.distance(Vec2::new(-0.32, -0.05)) < 0.13;
                let stem = self
                    .arrow_stem
                    .windows(2)
                    .any(|w| segment_distance(p, w[0], w[1]) < 0.085);
                dot || stem || in_polygon(p, &self.arrow_head)
            }
            DieFace::Blank => false,
        }
    }
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Kolor tła kości zastępczych (sRGB).
fn base_rgb(color: DieColor) -> [u8; 3] {
    match color {
        DieColor::Red => [226, 16, 28],
        DieColor::Green => [0, 138, 56],
    }
}

/// Atlas zastępczy RGBA8 (sRGB): symbole białe na tle koloru kości, wygładzone 4x4.
fn fallback_atlas(color: DieColor) -> Vec<u8> {
    let symbols = Symbols::new();
    let base = base_rgb(color);
    let mut data = vec![0u8; ATLAS_W * ATLAS_H * 4];
    for (i, face) in color.faces().iter().enumerate() {
        let slot = fallback_slot(i);
        let sym = slot.centre;
        let (x0, y0) = ((i % 4) * CELL_PX, (i / 4) * CELL_PX);
        for y in y0..y0 + CELL_PX {
            for x in x0..x0 + CELL_PX {
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                        let p = Vec2::new(px - sym.x, sym.y - py) / CELL_R;
                        if symbols.covers(*face, p) {
                            hits += 1;
                        }
                    }
                }
                let k = hits as f32 / 16.0;
                let o = (y * ATLAS_W + x) * 4;
                for c in 0..3 {
                    data[o + c] = (base[c] as f32 * (1.0 - k) + 250.0 * k).round() as u8;
                }
                data[o + 3] = 255;
            }
        }
    }
    data
}

// --- Ruch ---------------------------------------------------------------------------------

/// Prosty generator z ziarna (splitmix64); ruch nie jest częścią stanu gry.
struct Rng(u64);

impl Rng {
    fn new(roll: RollId, die: usize, salt: u64) -> Self {
        Rng((u64::from(roll) << 20) ^ ((die as u64) << 4) ^ salt ^ 0x1CE_D1CE)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * ((self.next() >> 40) as f32 / (1u64 << 24) as f32)
    }
}

/// Jedna kość w tacce: tor z symulacji (`dice_sim`) i obrót własny bryły, który kładzie
/// wylosowaną ściankę tam, gdzie w symulacji wypadła górna.
#[derive(Debug)]
struct Die {
    face: DieFace,
    /// Model, na którym liczone są `slot` i `body`.
    kind: ModelKind,
    slot: usize,
    track: Track,
    /// Obrót siatki w układzie bryły symulacji (obrót własny ośmiościanu).
    body: Quat,
    /// Zmiana ścianki w miejscu (`SetDieFace`, zmiana wyniku przy cofnięciu): obrót startowy.
    turn: Option<Quat>,
    started: f32,
    /// Ruch skończony (albo tryb zamrożony).
    done: bool,
    entity: Entity,
}

impl Die {
    fn duration(&self) -> f32 {
        if self.turn.is_some() {
            TURN_SECONDS
        } else {
            self.track.duration()
        }
    }

    fn final_rotation(&self) -> Quat {
        self.track.end().1 * self.body
    }

    /// Środek kości (układ tacki: x w prawo, wysokość, z do gracza) i orientacja w chwili `t`
    /// od początku ruchu; `None` przed wylotem z ręki.
    fn pose(&self, model: &DieModel, t: f32) -> Option<(Vec3, Quat)> {
        // Model leży niżej albo wyżej niż ostry ośmiościan symulacji (zaokrąglenia).
        let lift = Vec3::Y * (model.rest_height() - dice_sim::rest_height());
        match self.turn {
            Some(from) => {
                let u = (t / TURN_SECONDS).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                let hop = Vec3::Y * 4.0 * TURN_HOP * u * (1.0 - u);
                Some((
                    self.track.end().0 + lift + hop,
                    from.slerp(self.final_rotation(), s),
                ))
            }
            None if t < self.track.launch => None,
            None => {
                let (p, q) = self.track.sample(t);
                Some((p + lift, q * self.body))
            }
        }
    }
}

/// Obrót własny bryły dla ścianki `slot`: ścianka trafia tam, gdzie po torze `end` wypadła
/// górna; z trzech możliwych ten, przy którym symbol stoi najprościej dla gracza.
fn body_turn(model: &DieModel, slot: usize, end: Quat) -> Quat {
    let sim_top = -dice_sim::down_face(end);
    dice_sim::face_turns(octant_normal(slot), sim_top)
        .into_iter()
        .max_by(|a, b| {
            let score = |q: &Quat| -(end * *q * model.ups[slot]).z;
            score(a).total_cmp(&score(b))
        })
        .unwrap_or(Quat::IDENTITY)
}

/// Ziarno ruchu z numeru rzutu (zrzuty ekranu powtarzalne, każdy rzut inny).
fn sim_rng(roll: RollId, salt: u64) -> dice_sim::SimRng {
    let mut r = Rng::new(roll, 0, salt);
    dice_sim::SimRng(r.next())
}

/// Rzut leżący w tacce.
#[derive(Debug)]
struct TrayRoll {
    roll: RollId,
    tray: TrayId,
    owner: PlayerId,
    color: DieColor,
    dice: Vec<Die>,
    /// Późniejsze odbicia tylko do zniknięcia lub przerzucenia tej puli.
    taps: Vec<Impact>,
    /// Chwila początku znikania.
    fade: Option<f32>,
}

/// Kości w tackach i API dla interfejsu (`ui2::dice`) i panelu walki (krok 12b.8).
#[derive(Resource, Default)]
pub struct DiceTable {
    rolls: Vec<TrayRoll>,
    combat_rolls: [Option<RollId>; 2],
    /// Czas (s od startu aplikacji) bieżącej klatki.
    now: f32,
    /// Tryb zrzutu: kości stoją w chwili `t` ruchu (duże `t` = stan końcowy).
    freeze_at: Option<f32>,
    /// Klucz okna kości zdolności, do którego należy tacka `Ability`.
    ability_key: Option<u64>,
    /// Domieszka ziarna ruchu: w grze losowa na uruchomienie (pierwszy rzut każdej partii
    /// wygląda inaczej), w trybie zrzutu 0 (zrzuty powtarzalne).
    seed: u64,
}

impl DiceTable {
    /// Czy kości rzutu `roll` stoją (rzutu bez kości w tacce też: nie ma na co czekać).
    pub fn settled(&self, roll: RollId) -> bool {
        self.rolls
            .iter()
            .filter(|r| r.roll == roll)
            .all(|r| r.dice.iter().all(|d| d.done))
    }

    /// Czy żadna kość się nie rusza.
    pub fn all_settled(&self) -> bool {
        self.rolls.iter().all(|r| r.dice.iter().all(|d| d.done))
    }

    /// Czy w tacce leżą (albo jeszcze gasną) kości.
    pub fn has_dice(&self, tray: TrayId) -> bool {
        self.rolls.iter().any(|r| r.tray == tray)
    }

    pub fn current_roll(&self, tray: TrayId) -> Option<RollId> {
        self.rolls
            .iter()
            .rev()
            .find(|r| r.tray == tray && r.fade.is_none())
            .map(|r| r.roll)
    }

    /// Kto rzucił kości leżące w tacce (najnowszy rzut, który nie gaśnie).
    pub fn owner(&self, tray: TrayId) -> Option<PlayerId> {
        self.rolls
            .iter()
            .rev()
            .find(|r| r.tray == tray && r.fade.is_none())
            .map(|r| r.owner)
    }

    /// Ścianki kości leżących w tacce (najnowszy rzut, który nie gaśnie).
    pub fn faces(&self, tray: TrayId) -> Option<Vec<DieFace>> {
        self.rolls
            .iter()
            .rev()
            .find(|r| r.tray == tray && r.fade.is_none())
            .map(|r| r.dice.iter().map(|d| d.face).collect())
    }

    /// Kości rzutu `roll` znikają z tacki.
    pub fn clear(&mut self, roll: RollId) {
        let now = self.now;
        for r in self.rolls.iter_mut().filter(|r| r.roll == roll) {
            r.fade.get_or_insert(now);
        }
    }

    /// Wszystkie kości tacki znikają.
    fn clear_tray(&mut self, tray: TrayId) {
        let now = self.now;
        for r in self.rolls.iter_mut().filter(|r| r.tray == tray) {
            r.fade.get_or_insert(now);
        }
    }

    fn start_roll(&mut self, roll: RollId, tray: TrayId, owner: PlayerId, color: DieColor) {
        self.clear_tray(tray);
        self.rolls.push(TrayRoll {
            roll,
            tray,
            owner,
            color,
            dice: Vec::new(),
            taps: Vec::new(),
            fade: None,
        });
    }

    /// Czas ruchu kości w tej klatce.
    fn clock(&self, die: &Die) -> f32 {
        self.freeze_at.unwrap_or(self.now - die.started)
    }
}

/// Okno kości zdolności (np. karta "rzuć 1 kością ataku"): jedna pula w kolorze kości, własny
/// `Roll`, kości lądują w osobnej tacce (`TrayId::Ability`), więc nie zdmuchują kości ataku
/// ani obrony. Otwiera je kod (12b.9: klik w zdolność), zamyka kod, gdy zdolność zostanie
/// rozpatrzona (po wyborze gracza); gracz może je też zamknąć sam. Na raz jedno okno: nowe
/// `open` zastępuje poprzednie.
#[derive(Resource, Default, Debug)]
pub struct AbilityDice {
    window: Option<AbilityDiceWindow>,
}

/// Stan okna kości zdolności.
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityDiceWindow {
    /// Klucz wybrany przez wołającego (np. numer statku i karty); `close` z innym kluczem
    /// niczego nie zamyka.
    pub key: u64,
    pub title: String,
    pub color: DieColor,
    /// Liczba kości określona przez zdarzenie.
    pub count: u8,
    /// Rzut z tego okna, gdy kości już są w stanie gry.
    pub roll: Option<RollId>,
}

impl AbilityDice {
    /// Keep a manually opened window's title. An independent card roll gets
    /// its own window, including on the opponent's client.
    fn receive(&mut self, roll: RollId, color: DieColor, count: usize) {
        if self.current().is_none_or(|w| w.roll.is_some()) {
            self.open(u64::from(roll), crate::text::CARD_ROLL, color, count as u8);
        }
        if let Some(win) = self.current_mut() {
            win.roll = Some(roll);
        }
    }

    /// Otwiera okno (zastępuje otwarte).
    pub fn open(&mut self, key: u64, title: impl Into<String>, color: DieColor, count: u8) {
        self.window = Some(AbilityDiceWindow {
            key,
            title: title.into(),
            color,
            count: count.max(1),
            roll: None,
        });
    }

    /// Zamyka okno o kluczu `key`; `false`, gdy takiego nie ma.
    pub fn close(&mut self, key: u64) -> bool {
        if self.window.as_ref().is_some_and(|w| w.key == key) {
            self.window = None;
            true
        } else {
            false
        }
    }

    /// Zamyka okno bez względu na klucz (krzyżyk w oknie).
    pub fn close_any(&mut self) {
        self.window = None;
    }

    pub fn current(&self) -> Option<&AbilityDiceWindow> {
        self.window.as_ref()
    }

    pub fn current_mut(&mut self) -> Option<&mut AbilityDiceWindow> {
        self.window.as_mut()
    }

    /// Ścianki kości rzuconych z okna (aktualne, po przerzutach i zmianach), gdy są w stanie.
    pub fn result<'a>(&self, state: &'a GameState) -> Option<&'a [DieFace]> {
        let roll = self.window.as_ref()?.roll?;
        match &state.roll_results.get(&roll)?.outcome {
            RollOutcome::Dice { faces, .. } => Some(faces),
            _ => None,
        }
    }
}

// --- Bevy: wygląd kości -------------------------------------------------------------------

/// Wygląd kości jednego koloru: model i części (siatka z materiałem).
#[derive(Clone, Debug)]
struct Look {
    kind: ModelKind,
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>)>,
}

/// Materiał kości i jego rodzaj (do lakieru wg ustawienia odbić).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Finish {
    /// Plastik z nadrukiem (tekstura typu kości).
    Plastic,
    /// Metaliczny (złota i srebrna).
    Metal,
    /// Szkło `Crystal` (przezroczyste).
    Glass,
    /// Brokat `Crystal`.
    Sparkle,
    /// Symbole `Crystal`.
    Paint,
}

#[derive(Resource)]
struct DiceAssets {
    octahedron: DieModel,
    infinite: Option<(DieModel, Handle<Mesh>)>,
    crystal: Option<(DieModel, [Handle<Mesh>; 3])>,
    /// Ośmiościan zastępczy obu kolorów.
    fallback: [Look; 2],
    /// Wyglądy z paczki już utworzone: (kolor, typ, wygląd).
    looks: Vec<(DieColor, DiceSkin, Look)>,
    /// Wygląd w użyciu: kolor -> (typ, wygląd).
    current: [Option<(DiceSkin, Look)>; 2],
    /// Materiały kości z rodzajem (lakier wg ustawienia odbić).
    finishes: Vec<(Handle<StandardMaterial>, Finish)>,
}

impl DiceAssets {
    fn model(&self, kind: ModelKind) -> &DieModel {
        match (kind, &self.infinite, &self.crystal) {
            (ModelKind::Infinite, Some((m, _)), _) => m,
            (ModelKind::Crystal, _, Some((m, _))) => m,
            _ => &self.octahedron,
        }
    }

    fn look(&self, color: DieColor) -> &Look {
        let i = color_index(color);
        self.current[i]
            .as_ref()
            .map_or(&self.fallback[i], |(_, l)| l)
    }
}

/// Parametry materiału wg rodzaju i ustawienia odbić.
fn apply_finish(m: &mut StandardMaterial, finish: Finish, reflections: bool) {
    let (coat, rough, metal) = match (finish, reflections) {
        (Finish::Plastic, true) => (DIE_CLEARCOAT, DIE_ROUGHNESS, 0.0),
        (Finish::Plastic, false) => (0.0, 0.45, 0.0),
        (Finish::Metal, true) => (DIE_CLEARCOAT, 0.28, 0.45),
        (Finish::Metal, false) => (0.0, 0.4, 0.0),
        (Finish::Glass, true) => (1.0, 0.05, 0.0),
        (Finish::Glass, false) => (0.0, 0.18, 0.0),
        (Finish::Sparkle, true) => (0.0, 0.22, 0.85),
        (Finish::Sparkle, false) => (0.0, 0.35, 0.0),
        (Finish::Paint, _) => (0.0, 0.5, 0.0),
    };
    m.clearcoat = coat;
    m.clearcoat_perceptual_roughness = DIE_CLEARCOAT_ROUGHNESS;
    m.perceptual_roughness = rough;
    m.metallic = metal;
}

// --- Bevy: tacki i systemy ---------------------------------------------------------------

/// Obrazy tacek: tekstura kamery każdej tacki i jej identyfikator w egui.
#[derive(Resource)]
pub struct TrayViews {
    images: [Handle<Image>; 3],
    textures: [egui::TextureId; 3],
    cameras: [Option<Entity>; 3],
}

impl TrayViews {
    /// Tekstura egui z obrazem tacki (rozmiar [`VIEW_W`] x [`VIEW_H`]).
    pub fn texture(&self, tray: TrayId) -> egui::TextureId {
        self.textures[tray.index()]
    }
}

pub struct DicePlugin {
    /// Tryb zrzutu: kości w chwili `t` ruchu od pierwszej klatki (`f32::MAX` = stan końcowy).
    pub freeze_at: Option<f32>,
}

impl Plugin for DicePlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        use std::time::SystemTime;
        #[cfg(target_arch = "wasm32")]
        use web_time::SystemTime;

        if crate::mobile::touch_ui() {
            install_instant_dice(app);
            return;
        }

        app.insert_resource(DiceTable {
            freeze_at: self.freeze_at,
            seed: if self.freeze_at.is_some() {
                0
            } else {
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos() as u64)
            },
            ..default()
        })
        .init_resource::<AbilityDice>()
        .add_systems(Startup, (setup_dice, setup_trays))
        .add_systems(
            Update,
            (
                select_looks,
                ingest_dice,
                drive_dice,
                tray_cameras,
                apply_dice_gloss,
            )
                .chain()
                .after(GameSet),
        );
    }
}

// An empty table is always settled. The UI reads the public roll results
// directly, including face changes, undo and reconnects.
fn install_instant_dice(app: &mut App) {
    app.init_resource::<DiceTable>()
        .init_resource::<AbilityDice>()
        .add_systems(Update, instant_dice.after(GameSet));
}

/// Consume the same event queue without creating render targets, models,
/// cameras, entities or physics tracks. Keep the normal manual roll windows.
fn instant_dice(mut game: ResMut<Game>, mut ability: ResMut<AbilityDice>) {
    if game.dice_events.is_empty() {
        return;
    }
    let game = &mut *game;
    for event in game.dice_events.drain(..) {
        match event {
            Event::DiceRolled {
                roll, color, faces, ..
            } => {
                if game.roll_routes.remove(&roll) == Some(TrayId::Ability) {
                    ability.receive(roll, color, faces.len());
                }
                if !faces.is_empty() {
                    game.sounds.push(sound::dice(faces.len(), 0.));
                }
            }
            Event::DiceAdded { roll, faces, .. } | Event::DiceRerolled { roll, faces, .. } => {
                game.roll_routes.remove(&roll);
                if !faces.is_empty() {
                    game.sounds.push(sound::dice(faces.len(), 0.));
                }
            }
            Event::DieFaceSet { from, to, .. } if from != to => {
                game.sounds.push(sound::die_tap(0., 0.4));
            }
            _ => {}
        }
    }
}

/// UV trzech wierzchołków ścianki o danym numerze.
type FaceUvs = dyn Fn(usize) -> [[f32; 2]; 3];

/// Plik paczki do odczytu wprost (modele kości są potrzebne od pierwszej klatki).
fn read_pack_file(pack: &Pack, key: &str) -> Option<Vec<u8>> {
    let rel = pack.media_file(key)?;
    crate::media::read_file(pack.dir.as_ref()?.join(rel)).ok()
}

fn load_model<T>(
    pack: &Pack,
    key: &str,
    build: impl FnOnce(&GlbMesh) -> Result<T, String>,
) -> Option<T> {
    let bytes = read_pack_file(pack, key)?;
    match read_glb(&bytes).and_then(|m| build(&m)) {
        Ok(v) => Some(v),
        Err(e) => {
            warn!("kości: {key}: {e}; zapas");
            None
        }
    }
}

fn setup_dice(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut loads: ResMut<MediaLoads>,
    server: Res<AssetServer>,
    pack: Res<Pack>,
) {
    let mut finishes = Vec::new();
    // Ośmiościan zastępczy: tekstura z paczki (`RedDice.jpg` / `GreenDice.jpg`) albo atlas.
    let mut fallback = Vec::new();
    for color in [DieColor::Red, DieColor::Green] {
        let tex = pack.dice_texture(color == DieColor::Red);
        let base = base_rgb(color);
        let fallback_color = Color::srgb_u8(base[0], base[1], base[2]);
        let (image, uv): (Handle<Image>, Box<FaceUvs>) = match tex {
            Some(path) => (
                server.load(path),
                Box::new(move |s| pack_slot(color, s).uvs(PACK_TEXTURE_PX)),
            ),
            None => {
                let mut img = Image::new(
                    Extent3d {
                        width: ATLAS_W as u32,
                        height: ATLAS_H as u32,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    fallback_atlas(color),
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::default(),
                );
                add_mipmaps(&mut img);
                // UV atlasu: komórki są w pikselach, atlas jest prostokątem 2:1.
                let to_uv = |s: usize| {
                    let t = fallback_slot(s).uvs(1.0);
                    t.map(|[u, v]| [u / ATLAS_W as f32, v / ATLAS_H as f32])
                };
                (images.add(img), Box::new(to_uv))
            }
        };
        let mut m = StandardMaterial {
            base_color_texture: Some(image.clone()),
            reflectance: 0.5,
            ..default()
        };
        apply_finish(&mut m, Finish::Plastic, false);
        let mat = materials.add(m);
        finishes.push((mat.clone(), Finish::Plastic));
        if image.path().is_some() {
            loads.textures.push(TrackedTexture {
                image,
                material: mat.clone(),
                fallback_color,
            });
        }
        fallback.push(Look {
            kind: ModelKind::Octahedron,
            parts: vec![(meshes.add(octahedron_mesh(uv)), mat)],
        });
    }
    let infinite = load_model(&pack, "assets/Items/InfiniteDice.obj", infinite_model)
        .map(|(model, mesh)| (model, meshes.add(mesh)));
    let crystal =
        load_model(&pack, "assets/Items/GlitterDice.obj", crystal_model).map(|(model, m)| {
            (
                model,
                [
                    meshes.add(m.body),
                    meshes.add(m.glitter),
                    meshes.add(m.symbols),
                ],
            )
        });
    info!(
        "kości: model z modu {}, Crystal {}",
        if infinite.is_some() { "tak" } else { "nie" },
        if crystal.is_some() { "tak" } else { "nie" }
    );
    commands.insert_resource(DiceAssets {
        octahedron: DieModel::octahedron(),
        infinite,
        crystal,
        fallback: [fallback[0].clone(), fallback[1].clone()],
        looks: Vec::new(),
        current: [None, None],
        finishes,
    });
}

/// Wygląd typu `skin` dla koloru (tworzony przy pierwszym użyciu); `None` = zapas.
#[allow(clippy::too_many_arguments)]
fn make_look(
    assets: &mut DiceAssets,
    color: DieColor,
    skin: DiceSkin,
    reflections: bool,
    pack: &Pack,
    server: &AssetServer,
    materials: &mut Assets<StandardMaterial>,
    loads: &mut MediaLoads,
) -> Option<Look> {
    if let Some((_, _, l)) = assets
        .looks
        .iter()
        .find(|(c, s, _)| *c == color && *s == skin)
    {
        return Some(l.clone());
    }
    let mut add = |m: StandardMaterial, f: Finish, assets: &mut DiceAssets| {
        let mut m = m;
        apply_finish(&mut m, f, reflections);
        let h = materials.add(m);
        assets.finishes.push((h.clone(), f));
        h
    };
    let look = if skin == DiceSkin::Crystal && color == DieColor::Red && assets.crystal.is_some() {
        let [body, glitter, symbols] = assets.crystal.as_ref().expect("crystal").1.clone();
        // Kolor szkła z modu (`ColorDiffuse` kości "Glitter Dice": czerwień, krycie 0,38).
        let glass = add(
            StandardMaterial {
                base_color: Color::srgba(1.0, 0.16, 0.16, 0.5),
                alpha_mode: AlphaMode::Blend,
                reflectance: 0.6,
                ..default()
            },
            Finish::Glass,
            assets,
        );
        let sparkle = add(
            StandardMaterial {
                base_color: Color::srgb(1.0, 0.45, 0.4),
                emissive: LinearRgba::rgb(0.35, 0.04, 0.03),
                ..default()
            },
            Finish::Sparkle,
            assets,
        );
        let paint = add(
            StandardMaterial {
                base_color: Color::srgb(0.97, 0.95, 0.92),
                emissive: LinearRgba::gray(0.12),
                ..default()
            },
            Finish::Paint,
            assets,
        );
        Look {
            kind: ModelKind::Crystal,
            parts: vec![(symbols, paint), (glitter, sparkle), (body, glass)],
        }
    } else {
        let mesh = assets.infinite.as_ref()?.1.clone();
        let path = pack.media_file(skin_texture_key(skin, color))?;
        let image: Handle<Image> = server.load(path);
        let finish = if skin.for_color(color == DieColor::Red) == DiceSkin::Metal {
            Finish::Metal
        } else {
            Finish::Plastic
        };
        let mat = add(
            StandardMaterial {
                base_color_texture: Some(image.clone()),
                reflectance: 0.5,
                ..default()
            },
            finish,
            assets,
        );
        let base = base_rgb(color);
        loads.textures.push(TrackedTexture {
            image,
            material: mat.clone(),
            fallback_color: Color::srgb_u8(base[0], base[1], base[2]),
        });
        Look {
            kind: ModelKind::Infinite,
            parts: vec![(mesh, mat)],
        }
    };
    assets.looks.push((color, skin, look.clone()));
    Some(look)
}

/// Części kości (dzieci encji kości) wg wyglądu.
fn spawn_parts(commands: &mut Commands, die: Entity, look: &Look) {
    commands.entity(die).with_children(|p| {
        for (mesh, mat) in &look.parts {
            p.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::IDENTITY,
                RenderLayers::layer(TRAY_LAYER),
            ));
        }
    });
}

/// Typ kości z ustawień: tworzy wygląd i przebiera leżące kości (bez restartu).
#[allow(clippy::too_many_arguments)]
fn select_looks(
    mut commands: Commands,
    settings: Res<AppSettings>,
    gfx: Res<Gfx>,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    assets: Option<ResMut<DiceAssets>>,
    mut table: ResMut<DiceTable>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut loads: ResMut<MediaLoads>,
) {
    let Some(mut assets) = assets else { return };
    let assets = &mut *assets;
    for color in [DieColor::Red, DieColor::Green] {
        let i = color_index(color);
        let want = match color {
            DieColor::Red => settings.dice.attack,
            DieColor::Green => settings.dice.defense,
        }
        .for_color(color == DieColor::Red);
        if assets.current[i].as_ref().is_some_and(|(s, _)| *s == want) {
            continue;
        }
        let look = make_look(
            assets,
            color,
            want,
            gfx.reflections,
            &pack,
            &server,
            &mut materials,
            &mut loads,
        )
        .unwrap_or_else(|| assets.fallback[i].clone());
        info!("kości {color:?}: {} ({:?})", want.name(), look.kind);
        let changed =
            assets.look(color).kind != look.kind || assets.look(color).parts != look.parts;
        assets.current[i] = Some((want, look.clone()));
        if !changed {
            continue;
        }
        // Leżące kości tego koloru: nowe części; ścianka wg nowego modelu.
        let model = assets.model(look.kind).clone();
        for r in table.rolls.iter_mut().filter(|r| r.color == color) {
            for (k, d) in r.dice.iter_mut().enumerate() {
                commands.entity(d.entity).despawn_children();
                spawn_parts(&mut commands, d.entity, &look);
                if d.kind != look.kind {
                    let mut rng = Rng::new(r.roll, k, 0x5C1);
                    d.kind = look.kind;
                    d.slot = model.slot_for(color, d.face, rng.next());
                    d.body = body_turn(&model, d.slot, d.track.end().1);
                }
            }
        }
    }
}

/// Lakier i metal kości wg przełącznika odbić (bez restartu).
fn apply_dice_gloss(
    gfx: Res<Gfx>,
    assets: Option<Res<DiceAssets>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(assets) = assets else { return };
    if !gfx.is_changed() {
        return;
    }
    for (h, f) in &assets.finishes {
        if let Some(mut m) = materials.get_mut(h) {
            apply_finish(&mut m, *f, gfx.reflections);
        }
    }
}

/// Tekstura filcu: drobny szum jasności wokół koloru `rgb` (sRGB), 256 x 256, powtarzalna.
fn felt_texture(rgb: [u8; 3]) -> Image {
    const N: usize = 256;
    let mut rng = Rng(0xF317);
    let mut data = Vec::with_capacity(N * N * 4);
    for _ in 0..N * N {
        let k = 1.0 + rng.range(-0.09, 0.09);
        for c in rgb {
            data.push((c as f32 * k).clamp(0.0, 255.0) as u8);
        }
        data.push(255);
    }
    let mut img = Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    add_mipmaps(&mut img);
    img
}

/// Scena tacek: trzy skrzynki z rantem i wyściółką z filcu, blat pod nimi, światło z cieniami
/// i obrazy, do których renderują kamery tacek (spawnowane później, patrz `tray_cameras`).
fn setup_trays(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut egui_textures: ResMut<EguiUserTextures>,
) {
    let layer = RenderLayers::layer(TRAY_LAYER);
    let felt_img = images.add(felt_texture([22, 24, 30]));
    let felt = materials.add(StandardMaterial {
        base_color_texture: Some(felt_img),
        perceptual_roughness: 1.0,
        reflectance: 0.15,
        ..default()
    });
    let table = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.075, 0.055),
        perceptual_roughness: 0.85,
        ..default()
    });
    commands.spawn((
        Name::new("Blat tacek"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(4000.0, 3000.0))),
        MeshMaterial3d(table),
        Transform::from_translation(TRAY_ORIGIN + Vec3::new(0.0, -8.0, 0.0)),
        layer.clone(),
    ));
    let (ow, od) = (TRAY_W + 2.0 * RIM_T, TRAY_D + 2.0 * RIM_T);
    for tray in TrayId::ALL {
        let c = tray.centre();
        let rim = materials.add(StandardMaterial {
            base_color: tray.rim_color(),
            perceptual_roughness: 0.42,
            reflectance: 0.4,
            ..default()
        });
        let mut part = |name: &str, size: Vec3, at: Vec3, mat: &Handle<StandardMaterial>| {
            commands.spawn((
                Name::new(name.to_string()),
                Mesh3d(meshes.add(Cuboid::from_size(size))),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(c + at),
                layer.clone(),
            ));
        };
        // Dno pod filcem i filc (wierzch filcu na wysokości 0).
        part(
            "Dno tacki",
            Vec3::new(ow, 6.0, od),
            Vec3::new(0.0, -5.0, 0.0),
            &rim,
        );
        part(
            "Filc",
            Vec3::new(TRAY_W, 2.0, TRAY_D),
            Vec3::new(0.0, -1.0, 0.0),
            &felt,
        );
        // Ranty: przód i tył na całą szerokość, boki między nimi.
        let wall_h = RIM_H + 8.0;
        let wy = RIM_H - wall_h / 2.0;
        for z in [-1.0, 1.0] {
            let at = Vec3::new(0.0, wy, z * (TRAY_D + RIM_T) / 2.0);
            part("Rant", Vec3::new(ow, wall_h, RIM_T), at, &rim);
        }
        for x in [-1.0, 1.0] {
            let at = Vec3::new(x * (TRAY_W + RIM_T) / 2.0, wy, 0.0);
            part("Rant", Vec3::new(RIM_T, wall_h, TRAY_D), at, &rim);
        }
    }
    commands.spawn((
        Name::new("Światło tacek"),
        DirectionalLight {
            illuminance: 4500.0,
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.4,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            minimum_distance: 1.0,
            maximum_distance: 2500.0,
            first_cascade_far_bound: 2500.0,
            overlap_proportion: 0.2,
        }
        .build(),
        // Prawie z góry: górna ścianka kości jest najjaśniejsza, boczne ciemniejsze, więc
        // symbol na wierzchu dominuje nad symbolami na bokach.
        Transform::from_translation(TRAY_ORIGIN + Vec3::new(-160.0, 900.0, 200.0))
            .looking_at(TRAY_ORIGIN, Vec3::Y),
        layer.clone(),
    ));
    // Odblask: słabe, niskie światło od strony gracza; jego odbicie w zaokrąglonych krawędziach
    // kości idzie do kamery (połysk widać też bez mapy otoczenia).
    if !WEBGL2 {
        commands.spawn((
            Name::new("Odblask tacek"),
            DirectionalLight {
                illuminance: 4000.0,
                color: Color::srgb(0.9, 0.95, 1.0),
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(TRAY_ORIGIN + Vec3::new(-200.0, 260.0, 800.0))
                .looking_at(TRAY_ORIGIN, Vec3::Y),
            layer.clone(),
        ));
    }
    let supersample = VIEW_SUPERSAMPLE;
    #[cfg(target_arch = "wasm32")]
    let supersample = if crate::web::software_renderer() {
        1.0
    } else {
        supersample
    };
    let mut make = || {
        let mut image = Image::new_target_texture(
            (VIEW_W * supersample) as u32,
            (VIEW_H * supersample) as u32,
            if WEBGL2 {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Bgra8UnormSrgb
            },
            None,
        );
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let image = images.add(image);
        let texture = egui_textures.add_image(EguiTextureHandle::Strong(image.clone()));
        (image, texture)
    };
    let views: [(Handle<Image>, egui::TextureId); 3] = [make(), make(), make()];
    commands.insert_resource(TrayViews {
        images: views.clone().map(|v| v.0),
        textures: views.map(|v| v.1),
        cameras: [None; 3],
    });
}

/// Kamery tacek powstają dopiero wtedy, gdy kamera stołu ma już kontekst egui (bevy_egui
/// dokłada kontekst pierwszej nowej kamerze, a kolejność systemów `Startup` jest dowolna).
/// Kamera renderuje tylko, gdy w jej tacce coś leży. Tonemapping i mapa otoczenia jak na
/// stole (wg ustawienia odbić).
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // parametry systemu Bevy
fn tray_cameras(
    mut commands: Commands,
    mut views: ResMut<TrayViews>,
    table: Res<DiceTable>,
    gfx: Res<Gfx>,
    env: Option<Res<SceneEnv>>,
    primary: Query<(), With<PrimaryEguiContext>>,
    mut cameras: Query<&mut Camera>,
    mut applied: Local<Option<bool>>,
) {
    if primary.is_empty() {
        return;
    }
    for tray in TrayId::ALL {
        let active = table.has_dice(tray);
        match views.cameras[tray.index()] {
            Some(e) => {
                if let Ok(mut cam) = cameras.get_mut(e)
                    && cam.is_active != active
                {
                    cam.is_active = active;
                }
            }
            None => {
                let e = commands
                    .spawn((
                        Name::new("Kamera tacki"),
                        Camera3d::default(),
                        // Przeglądarka nie potrzebuje dodatkowego MSAA na tackach.
                        #[cfg(target_arch = "wasm32")]
                        Msaa::Off,
                        Camera {
                            order: -1 - tray.index() as isize,
                            is_active: active,
                            clear_color: ClearColorConfig::Custom(Color::srgb(0.05, 0.04, 0.035)),
                            ..default()
                        },
                        Projection::Perspective(PerspectiveProjection {
                            fov: VIEW_FOV_DEG.to_radians(),
                            near: 10.0,
                            far: 3000.0,
                            ..default()
                        }),
                        RenderTarget::Image(views.images[tray.index()].clone().into()),
                        Tonemapping::TonyMcMapface,
                        tray_camera_transform(tray),
                        RenderLayers::layer(TRAY_LAYER),
                    ))
                    .id();
                views.cameras[tray.index()] = Some(e);
                *applied = None;
            }
        }
    }
    // Odbicia: mapa otoczenia sceny stołu (IBL) na kamerach tacek.
    let want = gfx.reflections && env.is_some();
    if *applied == Some(want) {
        return;
    }
    *applied = Some(want);
    for e in views.cameras.iter().flatten() {
        let mut c = commands.entity(*e);
        c.insert(AmbientLight {
            color: Color::WHITE,
            brightness: if want {
                TRAY_AMBIENT_WITH_ENV
            } else {
                TRAY_AMBIENT_PLAIN
            },
            ..default()
        });
        match (&env, want) {
            (Some(env), true) => {
                c.remove::<EnvironmentMapLight>()
                    .insert(GeneratedEnvironmentMapLight {
                        environment_map: env.0.clone(),
                        intensity: ENV_INTENSITY * TRAY_ENV_SHARE,
                        ..default()
                    });
            }
            _ => {
                c.remove::<(GeneratedEnvironmentMapLight, EnvironmentMapLight)>();
            }
        }
    }
}

fn spawn_die(commands: &mut Commands, look: &Look) -> Entity {
    let e = commands
        .spawn((
            Name::new("Kość"),
            Transform::from_translation(TRAY_ORIGIN - Vec3::Y * 100.0),
            Visibility::default(),
            RenderLayers::layer(TRAY_LAYER),
        ))
        .id();
    spawn_parts(commands, e, look);
    e
}

/// Rzut lub dorzut do tej samej puli. Numer `roll` zmienia tor nowych kości,
/// a `of` pozostaje identyfikatorem całej puli do modyfikacji i cofania.
fn throw_dice(
    table: &mut DiceTable,
    sounds: Option<&mut Vec<Cue>>,
    commands: &mut Commands,
    assets: &DiceAssets,
    of: RollId,
    roll: RollId,
    faces: &[DieFace],
) {
    let Some(pool) = table
        .rolls
        .iter_mut()
        .find(|r| r.roll == of && r.fade.is_none())
    else {
        return;
    };
    let look = assets.look(pool.color);
    let model = assets.model(look.kind);
    // Przy kilku wpisach w jednej klatce lub po wznowieniu poprzednie
    // kości od razu zajmują położenia końcowe i blokują miejsce na tacce.
    let fixed: Vec<_> = pool
        .dice
        .iter_mut()
        .map(|d| {
            let end = d.track.end();
            if !d.done || table.freeze_at.is_some() {
                d.track = Track {
                    frames: vec![end],
                    ..default()
                };
                d.turn = None;
                d.done = true;
            }
            end.0
        })
        .collect();
    let plan = plan_throw(model, pool.color, faces, roll, table.seed, &fixed);
    if let Some(sounds) = sounds {
        pool.taps = roll_sounds(sounds, table.now, plan.iter().map(|(_, _, track)| track));
    }
    pool.dice.extend(
        plan.into_iter()
            .zip(faces)
            .map(|((slot, body, track), face)| Die {
                face: *face,
                kind: look.kind,
                slot,
                body,
                track,
                turn: None,
                started: table.now,
                done: table.freeze_at.is_some(),
                entity: spawn_die(commands, look),
            }),
    );
}

/// Rzut z fizyki: tor każdej kości, ścianka modelu z wynikiem i obrót własny bryły, który
/// kładzie ją na górze.
fn plan_throw(
    model: &DieModel,
    color: DieColor,
    faces: &[DieFace],
    roll: RollId,
    seed: u64,
    fixed: &[Vec3],
) -> Vec<(usize, Quat, Track)> {
    let mut rng = sim_rng(roll, seed);
    let tracks = dice_sim::simulate(&dice_sim::throw(faces.len(), &mut rng), fixed);
    faces
        .iter()
        .zip(tracks)
        .map(|(face, track)| {
            let slot = model.slot_for(color, *face, rng.next());
            (slot, body_turn(model, slot, track.end().1), track)
        })
        .collect()
}

/// Pierwszy kontakt całej garści rozpoczyna nagranie rzutu. Po nim zostają
/// maksymalnie trzy silne, rozdzielone w czasie uderzenia z symulacji.
fn roll_sounds<'a>(
    sounds: &mut Vec<Cue>,
    now: f32,
    tracks: impl ExactSizeIterator<Item = &'a Track>,
) -> Vec<Impact> {
    let count = tracks.len();
    if count == 0 {
        return Vec::new();
    }
    let mut hits: Vec<_> = tracks
        .flat_map(|track| track.impacts.iter().copied())
        .collect();
    let first = hits
        .iter()
        .map(|hit| hit.time)
        .min_by(f32::total_cmp)
        .unwrap_or(0.);
    sounds.push(sound::dice(count, first));
    hits.sort_unstable_by(|a, b| b.speed.total_cmp(&a.speed));
    let mut taps = Vec::<Impact>::new();
    for mut hit in hits {
        if hit.time < first + 0.32 || hit.speed < 200. {
            continue;
        }
        hit.time += now;
        if taps
            .iter()
            .all(|other| (hit.time - other.time).abs() >= 0.17)
        {
            taps.push(hit);
            if taps.len() == 3 {
                break;
            }
        }
    }
    taps
}

/// Przerzut kości `dice` rzutu `of` (zdarzenie `DiceRerolled` rzutu `roll`): podskakują
/// i toczą się od nowa między leżącymi.
fn reroll(
    table: &mut DiceTable,
    sounds: &mut Vec<Cue>,
    assets: &DiceAssets,
    of: RollId,
    roll: RollId,
    dice: &[u8],
    faces: &[DieFace],
) {
    let seed = table.seed;
    let now = table.now;
    let freeze = table.freeze_at;
    let Some(r) = table
        .rolls
        .iter_mut()
        .find(|r| r.roll == of && r.fade.is_none())
    else {
        // Po wznowieniu z migawki nie ma torów poprzedniego rzutu. Słychać
        // tylko nowy, potwierdzony przerzut (pusty oznacza utracony cel).
        if !faces.is_empty() {
            sounds.push(sound::dice(faces.len(), 0.));
        }
        return;
    };
    let picked: Vec<usize> = dice
        .iter()
        .map(|d| usize::from(*d))
        .filter(|d| *d < r.dice.len())
        .collect();
    let fixed: Vec<Vec3> = r
        .dice
        .iter()
        .enumerate()
        .filter(|(i, _)| !picked.contains(i))
        .map(|(_, d)| d.track.end().0)
        .collect();
    let from: Vec<Vec3> = picked.iter().map(|i| r.dice[*i].track.end().0).collect();
    let mut rng = sim_rng(roll, seed ^ 0x5EED);
    let tracks = dice_sim::simulate(&dice_sim::rethrow(&from, &mut rng), &fixed);
    r.taps = roll_sounds(sounds, now, tracks.iter());
    for ((i, face), track) in picked.iter().zip(faces).zip(tracks) {
        let d = &mut r.dice[*i];
        let model = assets.model(d.kind);
        d.face = *face;
        d.slot = model.slot_for(r.color, *face, rng.next());
        d.body = body_turn(model, d.slot, track.end().1);
        d.track = track;
        d.turn = None;
        d.started = now;
        d.done = freeze.is_some();
    }
}

/// Nowa ścianka kości w miejscu (`SetDieFace` albo stan po cofnięciu): krótki obrót.
fn change_face(table: &mut DiceTable, assets: &DiceAssets, of: RollId, die: usize, face: DieFace) {
    let now = table.now;
    let freeze = table.freeze_at;
    let Some(r) = table
        .rolls
        .iter_mut()
        .find(|r| r.roll == of && r.fade.is_none())
    else {
        return;
    };
    let color = r.color;
    let Some(d) = r.dice.get_mut(die) else {
        return;
    };
    let model = assets.model(d.kind);
    let current = d
        .pose(model, freeze.unwrap_or(now - d.started))
        .map_or(d.final_rotation(), |(_, q)| q);
    let mut rng = Rng::new(of, die, 0x7E2);
    d.face = face;
    d.slot = model.slot_for(color, face, rng.next());
    d.body = body_turn(model, d.slot, d.track.end().1);
    d.turn = Some(current);
    d.started = now;
    d.done = freeze.is_some();
}

#[allow(clippy::too_many_arguments)]
fn ingest_dice(
    mut commands: Commands,
    time: Res<Time>,
    mut game: ResMut<Game>,
    mut table: ResMut<DiceTable>,
    mut ability: ResMut<AbilityDice>,
    assets: Option<Res<DiceAssets>>,
) {
    table.now = time.elapsed_secs();
    let events = std::mem::take(&mut game.dice_events);
    let Some(assets) = assets else {
        return;
    };
    // Okno kości zdolności zamknięte albo zastąpione: jego kości znikają.
    let key = ability.current().map(|w| w.key);
    if table.ability_key != key {
        table.ability_key = key;
        table.clear_tray(TrayId::Ability);
    }
    let game = &mut *game;
    let Some(session) = game.session.as_ref() else {
        for r in table.rolls.drain(..) {
            for d in r.dice {
                commands.entity(d.entity).despawn();
            }
        }
        return;
    };
    let state = session.state();
    let current = state
        .attack
        .as_ref()
        .map_or([None; 2], |a| [a.attack_roll, a.defense_roll]);
    for id in table.combat_rolls.into_iter().flatten() {
        if !current.contains(&Some(id)) {
            table.clear(id);
        }
    }
    table.combat_rolls = current;
    for e in events {
        match e {
            Event::DiceRolled {
                roll,
                owner,
                color,
                faces,
            } => {
                let tray = game
                    .roll_routes
                    .remove(&roll)
                    .unwrap_or(TrayId::for_color(color));
                if tray == TrayId::Ability {
                    ability.receive(roll, color, faces.len());
                    table.ability_key = ability.current().map(|w| w.key);
                }
                if table.rolls.iter().any(|r| r.roll == roll) {
                    continue;
                }
                info!("kości: rzut {roll} ({color:?}, {tray:?}): {faces:?}");
                table.start_roll(roll, tray, owner, color);
                throw_dice(
                    &mut table,
                    Some(&mut game.sounds),
                    &mut commands,
                    &assets,
                    roll,
                    roll,
                    &faces,
                );
            }
            Event::DiceAdded {
                roll,
                of,
                owner,
                color,
                faces,
            } => {
                game.roll_routes.remove(&roll);
                if !table.rolls.iter().any(|r| r.roll == of && r.fade.is_none()) {
                    // Migawka zawiera wyniki, bez torów ruchu. Odtwórz
                    // starsze kości w ciszy, zanim wpadną dorzucone.
                    let Some(RollOutcome::Dice { faces: all, .. }) =
                        state.roll_results.get(&of).map(|r| &r.outcome)
                    else {
                        continue;
                    };
                    let old = &all[..all.len().saturating_sub(faces.len())];
                    table.start_roll(of, TrayId::for_color(color), owner, color);
                    throw_dice(&mut table, None, &mut commands, &assets, of, of, old);
                }
                throw_dice(
                    &mut table,
                    Some(&mut game.sounds),
                    &mut commands,
                    &assets,
                    of,
                    roll,
                    &faces,
                );
            }
            Event::DiceRerolled {
                roll,
                of,
                dice,
                faces,
                ..
            } => {
                game.roll_routes.remove(&roll);
                reroll(
                    &mut table,
                    &mut game.sounds,
                    &assets,
                    of,
                    roll,
                    &dice,
                    &faces,
                );
            }
            Event::DieFaceSet {
                roll,
                die,
                from,
                to,
            } => {
                change_face(&mut table, &assets, roll, usize::from(die), to);
                if from != to {
                    game.sounds.push(sound::die_tap(TURN_SECONDS, 0.4));
                }
            }
            _ => {}
        }
    }
    sync_rolls(&mut commands, &mut table, &assets, state, &mut game.sounds);
}

/// Stan jest źródłem prawdy: cofnięty rzut znika, cofnięta zmiana ścianki wraca obrotem.
fn sync_rolls(
    commands: &mut Commands,
    table: &mut DiceTable,
    assets: &DiceAssets,
    state: &GameState,
    sounds: &mut Vec<Cue>,
) {
    let now = table.now;
    let mut turns = Vec::new();
    for r in table.rolls.iter_mut().filter(|r| r.fade.is_none()) {
        match state.roll_results.get(&r.roll).map(|x| &x.outcome) {
            Some(
                RollOutcome::Dice { faces, .. }
                | RollOutcome::ProtonShot { faces, .. }
                | RollOutcome::MissionStrike { faces, .. },
            ) if faces.len() == r.dice.len()
                || (!faces.is_empty()
                    && faces.len() < r.dice.len()
                    && r.dice.iter().zip(faces).all(|(d, face)| d.face == *face)) =>
            {
                if faces.len() < r.dice.len() {
                    // Cofnięcie dorzutu usuwa tylko końcówkę. Zachowaj
                    // encje i położenia pozostałych kości.
                    r.taps.clear();
                    for d in r.dice.drain(faces.len()..) {
                        commands.entity(d.entity).despawn();
                    }
                }
                r.taps.retain(|tap| {
                    if tap.time > now {
                        return true;
                    }
                    sounds.push(sound::die_tap(0., (tap.speed / 900.).min(1.)));
                    false
                });
                for (i, (d, f)) in r.dice.iter().zip(faces).enumerate() {
                    if d.face != *f {
                        turns.push((r.roll, i, *f));
                    }
                }
            }
            _ => r.fade = Some(now),
        }
    }
    for (roll, die, face) in turns {
        change_face(table, assets, roll, die, face);
    }
}

fn drive_dice(
    mut commands: Commands,
    mut table: ResMut<DiceTable>,
    assets: Option<Res<DiceAssets>>,
    mut transforms: Query<&mut Transform>,
) {
    let Some(assets) = assets else { return };
    let now = table.now;
    let frozen = table.freeze_at.is_some();
    let mut gone = Vec::new();
    let table = &mut *table;
    for (k, r) in table.rolls.iter().enumerate() {
        let fade = r.fade.map(|f| {
            if frozen {
                0.0
            } else {
                1.0 - (now - f) / FADE_SECONDS
            }
        });
        if fade.is_some_and(|f| f <= 0.0) {
            gone.push(k);
            continue;
        }
        let scale = fade.unwrap_or(1.0);
        let base = r.tray.centre();
        for d in &r.dice {
            let t = table.clock(d);
            // Przed wylotem z ręki kość czeka pod blatem.
            let (centre, rot) = d
                .pose(assets.model(d.kind), t)
                .unwrap_or((Vec3::Y * -500.0, Quat::IDENTITY));
            if let Ok(mut tr) = transforms.get_mut(d.entity) {
                *tr = Transform {
                    translation: base + centre,
                    rotation: rot,
                    scale: Vec3::splat(scale),
                };
            }
        }
    }
    for k in gone.into_iter().rev() {
        let r = table.rolls.remove(k);
        for d in r.dice {
            commands.entity(d.entity).despawn();
        }
    }
    let freeze = table.freeze_at;
    for r in &mut table.rolls {
        for d in &mut r.dice {
            let t = freeze.unwrap_or(now - d.started);
            if !d.done && t >= d.duration() {
                d.done = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const COLORS: [DieColor; 2] = [DieColor::Red, DieColor::Green];

    #[test]
    fn instant_dice_consume_every_event_and_keep_manual_windows_without_rendering() {
        let mut app = App::new();
        app.init_resource::<Game>();
        install_instant_dice(&mut app);
        app.world_mut()
            .resource_mut::<AbilityDice>()
            .open(88, "Card", DieColor::Red, 1);
        let roll = |id| Event::DiceRolled {
            roll: id,
            owner: PlayerId::Guest,
            color: DieColor::Red,
            faces: vec![DieFace::Blank],
        };
        let game = app.world_mut().resource_mut::<Game>().into_inner();
        game.roll_routes.extend([
            (1, TrayId::Attack),
            (2, TrayId::Ability),
            (3, TrayId::Attack),
            (5, TrayId::Attack),
        ]);
        game.dice_events.extend([
            roll(1),
            roll(2),
            Event::DiceAdded {
                owner: PlayerId::Guest,
                roll: 5,
                of: 1,
                color: DieColor::Red,
                faces: vec![DieFace::Focus],
            },
            Event::DiceRerolled {
                owner: PlayerId::Guest,
                roll: 3,
                of: 1,
                dice: vec![0],
                faces: vec![DieFace::Hit],
            },
            Event::DieFaceSet {
                roll: 1,
                die: 0,
                from: DieFace::Hit,
                to: DieFace::Crit,
            },
        ]);
        app.update();
        assert!(!app.world().contains_resource::<DiceAssets>());
        assert!(!app.world().contains_resource::<TrayViews>());
        let game = app.world().resource::<Game>();
        assert!(game.dice_events.is_empty() && game.roll_routes.is_empty());
        assert_eq!(game.sounds.len(), 5);
        let ability = app.world().resource::<AbilityDice>().current().unwrap();
        assert_eq!((ability.key, ability.roll), (88, Some(2)));
        let table = app.world().resource::<DiceTable>();
        assert!(table.settled(1) && table.settled(2) && table.all_settled());
        assert!(table.rolls.is_empty());
        let game = app.world_mut().resource_mut::<Game>().into_inner();
        game.roll_routes.insert(4, TrayId::Ability);
        game.dice_events.push(roll(4));
        app.update();
        let ability = app.world().resource::<AbilityDice>().current().unwrap();
        assert_eq!((ability.key, ability.roll), (4, Some(4)));
        assert_eq!(app.world().resource::<Game>().sounds.len(), 6);
    }

    /// Plik z paczki obok repo (`<przodek>\pack\media\dice\<name>`), jeśli jest; testy modeli
    /// z modu bez paczki się pomijają (paczka jest poza gitem).
    fn pack_file(name: &str) -> Option<Vec<u8>> {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        here.ancestors()
            .map(|a| a.join("pack").join("media").join("dice").join(name))
            .find(|p| p.is_file())
            .and_then(|p| std::fs::read(p).ok())
    }

    /// Każda ścianka każdego wyniku: obrót końcowy kładzie jej normalną na +Y, kość leży na
    /// wyściółce, symbol stoi prosto dla gracza.
    fn check_model(model: &DieModel, colors: &[DieColor]) {
        for &color in colors {
            for face in color.faces() {
                for pick in 0..3 {
                    let slot = model.slot_for(color, face, pick);
                    assert_eq!(model.face(color, slot), face);
                    for yaw in [0.0, 1.0, -2.5, 3.1] {
                        let q = model.rest_rotation(slot, yaw);
                        let up = q * model.normal(slot);
                        assert!(up.distance(Vec3::Y) < 1e-5, "{color:?} {slot} {up}");
                        // Kość leży na płaskiej ściance: co najmniej 3 punkty bryły na dole.
                        let h = model.lowest_extent(q);
                        let flat = model
                            .hull
                            .iter()
                            .filter(|p| ((q * **p).y + h).abs() < 0.05)
                            .count();
                        assert!(flat >= 3, "{color:?} {slot}: {flat}");
                    }
                }
            }
        }
        for slot in 0..8 {
            assert!(model.ups[slot].dot(model.normals[slot]).abs() < 1e-4);
            for viewer in [PlayerId::Host, PlayerId::Guest] {
                let q = model.rest_rotation(slot, model.upright_yaw(slot, viewer));
                let want = if viewer == PlayerId::Host {
                    Vec3::NEG_Z
                } else {
                    Vec3::Z
                };
                assert!(
                    (q * model.ups[slot]).distance(want) < 1e-3,
                    "{slot} {viewer:?}"
                );
            }
        }
    }

    #[test]
    fn octahedron_puts_each_face_up() {
        let m = DieModel::octahedron();
        check_model(&m, &COLORS);
        assert!(m.faces_match_game());
        for (slot, signs) in FACE_SIGNS.into_iter().enumerate() {
            assert_eq!(octant_slot(Vec3::from(signs)), slot);
            let q = m.rest_rotation(slot, 0.3);
            assert!((m.lowest_extent(q) - DIE_RADIUS / 3f32.sqrt()).abs() < 1e-3);
        }
    }

    #[test]
    fn mesh_faces_point_out_and_uvs_are_not_mirrored() {
        for slot in 0..8 {
            let [a, r, l] = face_corners(slot);
            let n = (r - a).cross(l - a);
            assert!(n.dot(octant_normal(slot)) > 0.0, "winding {slot}");
            // Krawędź prawy-lewy górny róg jest prostopadła do "góry" symbolu.
            assert!((r - l).dot(octahedron_up(slot)).abs() < 1e-5);
            for uv in [
                pack_slot(DieColor::Red, slot).uvs(PACK_TEXTURE_PX),
                fallback_slot(slot).uvs(1.0),
            ] {
                let [ua, utr, utl] = uv.map(Vec2::from);
                // Obraz ma v w dół: wierzchołek pod górną krawędzią, prawy róg po prawej.
                assert!(ua.y > utr.y && utl.x < utr.x && (utl.y - utr.y).abs() < 1e-4);
            }
        }
    }

    /// GLB z ośmiościanu w układzie `InfiniteDice`: jeden płaski trójkąt na ściankę, UV środka
    /// w polu tekstury wg `fields[slot]`, v rośnie w dół obrazu ku wierzchołkowi na osi Y.
    fn synthetic_infinite(fields: [usize; 8]) -> GlbMesh {
        let mut m = GlbMesh::default();
        for slot in 0..8 {
            let [a, r, l] = face_corners(slot);
            let c = Vec2::from(INFINITE_REGIONS[fields[slot]].0);
            let uv = [
                c + Vec2::new(0.0, 0.05),
                c + Vec2::new(0.04, -0.03),
                c + Vec2::new(-0.04, -0.03),
            ];
            for (p, t) in [a, r, l].iter().zip(uv) {
                m.indices.push(m.positions.len() as u32);
                m.positions.push((*p * 0.42).to_array());
                m.normals.push(octant_normal(slot).to_array());
                m.uvs.push(t.to_array());
            }
        }
        m
    }

    #[test]
    fn infinite_model_maps_texture_fields_to_faces() {
        // Pola jak w modelu z modu: A x2, B x3, C x2, D x1.
        let fields = [2, 1, 1, 0, 0, 2, 3, 1];
        let (model, _) = infinite_model(&synthetic_infinite(fields)).expect("model");
        for slot in 0..8 {
            assert_eq!(
                model.face(DieColor::Red, slot),
                INFINITE_REGIONS[fields[slot]].1[0]
            );
            assert_eq!(
                model.face(DieColor::Green, slot),
                INFINITE_REGIONS[fields[slot]].1[1]
            );
            // "Góra" symbolu z UV: od wierzchołka na osi Y przez środek ścianki.
            assert!(
                model.ups[slot].distance(octahedron_up(slot)) < 1e-3,
                "{slot}"
            );
        }
        check_model(&model, &COLORS);
        // Zły rozkład (dwa kryty) i odbite UV są odrzucane.
        assert!(infinite_model(&synthetic_infinite([3, 1, 1, 0, 0, 2, 3, 1])).is_err());
        let mut mirrored = synthetic_infinite(fields);
        let (triangles, remainder) = mirrored.uvs.as_chunks_mut::<3>();
        assert!(remainder.is_empty());
        for t in triangles {
            t.swap(1, 2);
        }
        assert!(infinite_model(&mirrored).is_err());
    }

    #[test]
    fn crystal_faces_from_symbol_sizes() {
        assert_eq!(crystal_face(16), Some(DieFace::Hit));
        assert_eq!(crystal_face(48), Some(DieFace::Focus));
        assert_eq!(crystal_face(36), Some(DieFace::Crit));
        assert_eq!(crystal_face(0), Some(DieFace::Blank));
        assert_eq!(crystal_face(17), None);
    }

    /// Modele z paczki (gdy jest): mapowanie ścianek z modu, rozkład wyników i pozycja
    /// spoczynku dla każdej ścianki obu kolorów.
    #[test]
    fn mod_models_from_pack_map_all_faces() {
        if let Some(bytes) = pack_file("InfiniteDice.glb") {
            let m = read_glb(&bytes).expect("glb");
            let (model, _) = infinite_model(&m).expect("InfiniteDice");
            check_model(&model, &COLORS);
            // Mapowanie odczytane z modelu i tekstur 2026-12-03 (oktant -> wynik).
            let red = [
                ([1.0, -1.0, 1.0], DieFace::Focus),
                ([-1.0, 1.0, -1.0], DieFace::Focus),
                ([-1.0, 1.0, 1.0], DieFace::Hit),
                ([-1.0, -1.0, -1.0], DieFace::Hit),
                ([1.0, 1.0, -1.0], DieFace::Hit),
                ([1.0, 1.0, 1.0], DieFace::Blank),
                ([1.0, -1.0, -1.0], DieFace::Blank),
                ([-1.0, -1.0, 1.0], DieFace::Crit),
            ];
            for (s, f) in red {
                let slot = octant_slot(Vec3::from(s));
                assert_eq!(model.face(DieColor::Red, slot), f, "{s:?}");
                let g = match f {
                    DieFace::Hit => DieFace::Evade,
                    DieFace::Crit => DieFace::Blank,
                    o => o,
                };
                assert_eq!(model.face(DieColor::Green, slot), g, "{s:?}");
            }
        }
        if let Some(bytes) = pack_file("GlitterDice.glb") {
            let m = read_glb(&bytes).expect("glb");
            let (model, parts) = crystal_model(&m).expect("GlitterDice");
            check_model(&model, &[DieColor::Red]);
            assert_eq!(parts.body.count_vertices(), 24);
            assert_eq!(parts.symbols.count_vertices(), 180 * 3);
            assert_eq!(
                model.face(DieColor::Red, octant_slot(Vec3::new(-1.0, -1.0, 1.0))),
                DieFace::Crit
            );
        }
    }

    #[test]
    fn glb_reader_rejects_garbage() {
        assert!(read_glb(b"nope").is_err());
        assert!(read_glb(b"glTF\x02\0\0\0\x10\0\0\0").is_err());
    }

    /// Po animacji górna ścianka modelu to wynik z rdzenia: wiele ziaren, losowe wyniki,
    /// 1-16 kości, wszystkie modele (z paczki, gdy jest).
    #[test]
    fn landed_dice_show_the_rolled_faces() {
        let mut models = vec![(DieModel::octahedron(), COLORS.to_vec())];
        if let Some(b) = pack_file("InfiniteDice.glb") {
            models.push((
                infinite_model(&read_glb(&b).unwrap()).unwrap().0,
                COLORS.to_vec(),
            ));
        }
        if let Some(b) = pack_file("GlitterDice.glb") {
            models.push((
                crystal_model(&read_glb(&b).unwrap()).unwrap().0,
                vec![DieColor::Red],
            ));
        }
        let mut pick = Rng(42);
        for (model, colors) in &models {
            for roll in 1..=60u32 {
                for &color in colors {
                    let n = 1 + (pick.next() % 16) as usize;
                    let all = color.faces();
                    let faces: Vec<DieFace> =
                        (0..n).map(|_| all[(pick.next() % 8) as usize]).collect();
                    let plan = plan_throw(model, color, &faces, roll, 0, &[]);
                    for ((slot, body, track), face) in plan.iter().zip(&faces) {
                        assert_eq!(model.face(color, *slot), *face);
                        let (_, q) = track.end();
                        let up = q * *body * model.normal(*slot);
                        assert!(up.y > 0.999, "{roll} {color:?} {face:?}: {up}");
                        // Bez przeskoku: ostatnie klatki toru prawie się nie różnią.
                        let k = track.frames.len();
                        let (a, b) = (track.frames[k - 2], track.frames[k - 1]);
                        assert!(a.1.angle_between(b.1) < 0.12 && a.0.distance(b.0) < 3.0);
                    }
                }
            }
        }
    }

    #[test]
    fn one_throw_has_one_main_sound_and_only_strong_distinct_bounces() {
        let mut sounds = Vec::new();
        let mut track = Track::default();
        let quiet = roll_sounds(&mut sounds, 0., std::iter::empty());
        assert!(quiet.is_empty() && sounds.is_empty());
        for (time, speed) in [
            (0.10, 450.),
            (0.30, 800.),
            (0.51, 350.),
            (0.53, 400.),
            (0.76, 195.),
            (1.01, 500.),
            (1.26, 350.),
            (1.60, 300.),
        ] {
            track.impacts.push(Impact { time, speed });
        }
        let now = 23.;
        let taps = roll_sounds(&mut sounds, now, [&track, &track].into_iter());
        assert_eq!(sounds.len(), 1);
        assert_eq!(taps.len(), 3);
        for time in [0.53, 1.01, 1.26] {
            assert!(taps.iter().any(|tap| tap.time == now + time));
        }
    }

    fn test_assets() -> DiceAssets {
        DiceAssets {
            octahedron: DieModel::octahedron(),
            infinite: None,
            crystal: None,
            fallback: COLORS.map(|_| Look {
                kind: ModelKind::Octahedron,
                parts: Vec::new(),
            }),
            looks: Vec::new(),
            current: [None, None],
            finishes: Vec::new(),
        }
    }

    #[test]
    fn adding_dice_keeps_the_old_roll_and_undo_removes_only_the_new_die() {
        use icewing_core::{GameId, state::RollResult};

        let assets = test_assets();
        let mut world = World::new();
        let mut table = DiceTable::default();
        let mut sounds = Vec::new();
        let mut state = GameState::new(GameId([1; 16]));
        for (color, of, extra) in [
            (DieColor::Red, 1, DieFace::Hit),
            (DieColor::Green, 3, DieFace::Evade),
        ] {
            let tray = TrayId::for_color(color);
            let owner = PlayerId::Guest;
            let old = [DieFace::Focus, DieFace::Blank];
            table.start_roll(of, tray, owner, color);
            // Tak samo jak przy wznowieniu z samymi wynikami.
            throw_dice(
                &mut table,
                None,
                &mut world.commands(),
                &assets,
                of,
                of,
                &old,
            );
            let snapshot = |d: &Die| (d.entity, d.track.end(), d.final_rotation());
            let before: Vec<_> = table
                .rolls
                .last()
                .unwrap()
                .dice
                .iter()
                .map(snapshot)
                .collect();
            throw_dice(
                &mut table,
                Some(&mut sounds),
                &mut world.commands(),
                &assets,
                of,
                of + 1,
                &[extra],
            );
            world.flush();
            assert_eq!(sounds.len(), 1);
            assert_eq!(table.current_roll(tray), Some(of));
            assert_eq!(table.owner(tray), Some(owner));
            assert_eq!(table.faces(tray).unwrap(), [old[0], old[1], extra]);
            assert!(!table.settled(of));
            let dice = &table.rolls.last().unwrap().dice;
            assert_eq!(dice[..2].iter().map(snapshot).collect::<Vec<_>>(), before);
            assert!(dice[0].done && dice[1].done && !dice[2].done);
            assert!(dice[2].track.frames.len() > 1);
            let added = dice[2].entity;
            state.roll_results.insert(
                of,
                RollResult {
                    owner,
                    outcome: RollOutcome::Dice {
                        color,
                        faces: old.to_vec(),
                    },
                },
            );
            sync_rolls(
                &mut world.commands(),
                &mut table,
                &assets,
                &state,
                &mut sounds,
            );
            world.flush();
            assert!(world.get_entity(added).is_err());
            assert_eq!(table.faces(tray).unwrap(), old);
            assert!(table.settled(of));
            assert_eq!(sounds.len(), 1);
            sounds.clear();
        }
    }

    #[test]
    fn reroll_after_resuming_without_a_tray_plays_once_unless_empty() {
        let mut table = DiceTable::default();
        let mut sounds = Vec::new();
        let assets = test_assets();
        reroll(&mut table, &mut sounds, &assets, 1, 2, &[], &[]);
        assert!(sounds.is_empty());
        reroll(
            &mut table,
            &mut sounds,
            &assets,
            1,
            3,
            &[0],
            &[DieFace::Hit],
        );
        assert_eq!(sounds.len(), 1);
        assert!(table.rolls.is_empty());
    }

    #[test]
    fn two_throws_of_the_same_pool_differ() {
        let m = DieModel::octahedron();
        let faces = [DieFace::Hit; 4];
        let a = plan_throw(&m, DieColor::Red, &faces, 3, 0, &[]);
        let b = plan_throw(&m, DieColor::Red, &faces, 4, 0, &[]);
        let moved = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x.2.end().0.distance(y.2.end().0) > 8.0)
            .count();
        assert!(moved >= 2);
        // Ten sam rzut: ten sam tor (zrzuty powtarzalne).
        let c = plan_throw(&m, DieColor::Red, &faces, 3, 0, &[]);
        assert_eq!(a[0].2.end(), c[0].2.end());
    }

    #[test]
    fn trays_are_far_apart_and_routed_by_color() {
        for a in TrayId::ALL {
            for b in TrayId::ALL {
                if a != b {
                    assert!(a.centre().distance(b.centre()) >= TRAY_STRIDE);
                }
            }
        }
        // Cała tacka z rantami i lecące kości w kadrze; tacka wypełnia kadr (nie jest drobna).
        let cam = tray_view();
        assert!(in_view(&cam, &view_points()));
        let d = cam.translation.length();
        let closer = Transform::from_translation(cam.translation * 0.9)
            .looking_at(cam.translation * 0.9 - *cam.forward() * d, Vec3::Y);
        assert!(!in_view(&closer, &view_points()));
        // Fizyka liczy w tej samej tacce i na tej samej bryle, co scena.
        assert_eq!(TRAY_W / 2.0, dice_sim::HALF_W);
        assert_eq!(TRAY_D / 2.0, dice_sim::HALF_D);
        assert_eq!(DIE_RADIUS, dice_sim::SIM_RADIUS);
        assert_eq!(TrayId::for_color(DieColor::Red), TrayId::Attack);
        assert_eq!(
            TrayId::for_spec(&RollSpec::Dice {
                color: DieColor::Green,
                count: 2
            }),
            TrayId::Defense
        );
    }

    #[test]
    fn ability_window_opens_replaces_and_closes_by_key() {
        let mut a = AbilityDice::default();
        a.open(7, "Test", DieColor::Red, 0);
        assert_eq!(a.current().map(|w| (w.key, w.count)), Some((7, 1)));
        a.open(8, "Other", DieColor::Green, 2);
        assert!(!a.close(7));
        assert!(a.close(8));
        assert!(a.current().is_none());
    }

    #[test]
    fn every_skin_has_a_texture_for_both_colors() {
        for red in [true, false] {
            for skin in DiceSkin::options(red) {
                let color = if red { DieColor::Red } else { DieColor::Green };
                let key = skin_texture_key(*skin, color);
                assert!(key.ends_with("Infinite.jpg"), "{key}");
                let want = if red { "Attack Dice" } else { "Defence Dice" };
                assert!(key.contains(want), "{key}");
            }
        }
    }

    #[test]
    fn fallback_atlas_draws_symbols_only_on_symbol_faces() {
        for color in COLORS {
            let data = fallback_atlas(color);
            for (i, face) in color.faces().iter().enumerate() {
                let (x0, y0) = ((i % 4) * CELL_PX, (i / 4) * CELL_PX);
                let white = (y0..y0 + CELL_PX)
                    .flat_map(|y| (x0..x0 + CELL_PX).map(move |x| (y * ATLAS_W + x) * 4))
                    .filter(|o| data[*o..*o + 3].iter().all(|c| *c > 200))
                    .count();
                if *face == DieFace::Blank {
                    assert_eq!(white, 0, "{color:?} {i}");
                } else {
                    assert!(white > 300, "{color:?} {i}: {white}");
                }
            }
        }
    }
}
