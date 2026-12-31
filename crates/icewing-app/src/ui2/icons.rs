//! Symbole i obrazy interfejsu z paczki.
//!
//! Symbole (akcje, manewry, statystyki, żetony) to glify czcionki xwing-miniatures-font
//! z paczki ([`SymbolFont`], [`Sym`]): jednokolorowe jak na kartach, barwione wg trudności.
//! Bez paczki widżet pisze tekst zastępczy.
//!
//! Obrazy (karty): widżet pyta `UiImages::get(ścieżka)` w przebiegu egui; brakujący obraz
//! trafia na listę życzeń, system [`load_ui_images`] w `Update` zleca go `AssetServer`,
//! rejestruje w egui i liczy mipmapy. Obrazy idą do `MediaLoads`, więc zrzut czeka na ich
//! wczytanie.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use bevy::image::{ImageAddressMode, ImageSampler};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiTextureHandle, egui};
use icewing_core::state::Token;

use crate::media::{MediaLoads, add_mipmaps};
use crate::pack::Pack;

/// Obraz gotowy do rysowania: tekstura egui i rozmiar w pikselach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTex {
    pub id: egui::TextureId,
    pub size: egui::Vec2,
}

impl UiTex {
    /// Szerokość / wysokość.
    pub fn aspect(&self) -> f32 {
        if self.size.y > 0.0 {
            self.size.x / self.size.y
        } else {
            1.0
        }
    }
}

struct Slot {
    handle: Handle<Image>,
    id: egui::TextureId,
    /// Rozmiar po wczytaniu i policzeniu mipmap; do tego czasu obraz się nie rysuje.
    size: Option<egui::Vec2>,
    failed: bool,
}

/// Obrazy paczki w egui, wczytywane przy pierwszym użyciu i trzymane do końca pracy.
#[derive(Resource, Default)]
pub struct UiImages {
    slots: BTreeMap<String, Slot>,
    wanted: Mutex<BTreeSet<String>>,
}

impl UiImages {
    /// Obraz spod ścieżki paczki, jeśli już jest gotowy; inaczej zapisuje życzenie.
    pub fn get(&self, path: &str) -> Option<UiTex> {
        match self.slots.get(path) {
            Some(s) => s.size.map(|size| UiTex { id: s.id, size }),
            None => {
                if let Ok(mut w) = self.wanted.lock() {
                    w.insert(path.to_string());
                }
                None
            }
        }
    }

    /// Obrazu nie da się wczytać (widok zastępczy na stałe).
    pub fn failed(&self, path: &str) -> bool {
        self.slots.get(path).is_some_and(|s| s.failed)
    }
}

/// Zleca wczytanie obrazów z listy życzeń i kończy wczytane (mipmapy, próbkowanie przy brzegu).
pub fn load_ui_images(
    mut ui_images: ResMut<UiImages>,
    mut contexts: EguiContexts,
    server: Res<AssetServer>,
    mut assets: ResMut<Assets<Image>>,
    mut loads: ResMut<MediaLoads>,
) {
    let wanted = ui_images
        .wanted
        .get_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    for path in wanted {
        if ui_images.slots.contains_key(&path) {
            continue;
        }
        let handle: Handle<Image> = server.load(path.clone());
        let id = contexts.add_image(EguiTextureHandle::Strong(handle.clone()));
        loads.images.push(handle.clone());
        ui_images.slots.insert(
            path,
            Slot {
                handle,
                id,
                size: None,
                failed: false,
            },
        );
    }
    for slot in ui_images
        .slots
        .values_mut()
        .filter(|s| s.size.is_none() && !s.failed)
    {
        if server.load_state(&slot.handle).is_failed() {
            warn!("obraz interfejsu nie wczytany: {:?}", slot.handle.path());
            slot.failed = true;
            continue;
        }
        let Some(mut img) = assets.get_mut(&slot.handle) else {
            continue;
        };
        premultiply(&mut img);
        if add_mipmaps(&mut img)
            && let ImageSampler::Descriptor(d) = &mut img.sampler
        {
            d.address_mode_u = ImageAddressMode::ClampToEdge;
            d.address_mode_v = ImageAddressMode::ClampToEdge;
        }
        let s = img.size_f32();
        // Obrazy kart pozostają dostępne do rysowania w egui bez drugiej
        // kopii wszystkich pikseli po stronie WebAssembly.
        #[cfg(target_arch = "wasm32")]
        {
            img.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
        }
        slot.size = Some(egui::vec2(s.x, s.y));
    }
}

/// Mnoży kolor przez alfę. Shader bevy_egui 0.43 (`egui.wesl`) nie mnoży koloru tekstury
/// użytkownika przez alfę, a miesza jak dla alfy przemnożonej: przezroczyste piksele z kolorem
/// (ikony manewrów mają tam biel i szarość) dawały jasny kwadrat wokół ikony. Raz na obraz,
/// przed mipmapami; obrazy bez przezroczystości się nie zmieniają.
fn premultiply(img: &mut Image) {
    use bevy::render::render_resource::TextureFormat;
    if !matches!(
        img.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) {
        return;
    }
    let Some(data) = img.data.as_mut() else {
        return;
    };
    for px in data.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

/// Klucz czcionki symboli X-Wing w indeksie paczki (`files`): xwing-miniatures-font z modu,
/// kopiowana przez `icewing-pack build-media` do `media\fonts\` (D2/U4, decyzja użytkownika
/// 2026-12-02: glify jak na kartach, jednokolorowe). Symbole są własnością FFG/AMG/Lucasfilm,
/// dlatego czcionki nie ma w repo; brak paczki = tekst.
pub const SYMBOL_FONT_KEY: &str = "assets/Fonts/XWing Dingbats/xwing-miniatures.ttf";

/// Bajty czcionki symboli z paczki (`None`: bez paczki albo bez pliku).
#[derive(Resource, Default, Clone)]
pub struct SymbolFont(pub Option<std::sync::Arc<Vec<u8>>>);

impl SymbolFont {
    pub fn from_pack(pack: &Pack) -> Self {
        let Some(dir) = &pack.dir else {
            return Self(None);
        };
        let Some(rel) = pack
            .media
            .as_ref()
            .and_then(|m| m.files.get(SYMBOL_FONT_KEY))
        else {
            info!("paczka bez czcionki symboli: symbole tekstem");
            return Self(None);
        };
        match crate::media::read_file(dir.join(rel)) {
            Ok(b) => Self(Some(std::sync::Arc::new(b))),
            Err(e) => {
                warn!("czcionka symboli {rel}: {e}; symbole tekstem");
                Self(None)
            }
        }
    }
}

/// Wczytuje czcionkę symboli po wczytaniu paczki.
pub fn init_symbols(mut commands: Commands, pack: Res<Pack>) {
    commands.insert_resource(SymbolFont::from_pack(&pack));
}

/// Symbol interfejsu (nazwa logiczna): akcja, statystyka, wynik kości, manewr, żeton.
/// Jedna tabela: symbol -> znak czcionki (wg `xwing-miniatures.css`) i tekst zastępczy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sym {
    Dial(char, &'static str, icewing_core::squad::Difficulty),
    // Akcje.
    Focus,
    Evade,
    Lock,
    BarrelRoll,
    Boost,
    Calculate,
    Reinforce,
    Cloak,
    Jam,
    Coordinate,
    Reload,
    Slam,
    RotateArc,
    // Statystyki i kości.
    Attack,
    Arc(icewing_core::rules::ArcKind),
    Agility,
    Hull,
    Shield,
    Charge,
    Force,
    Hit,
    Crit,
    // Manewry (strona w nazwie).
    Stop,
    Straight,
    BankLeft,
    BankRight,
    TurnLeft,
    TurnRight,
    KTurn,
    SloopLeft,
    SloopRight,
    TallonLeft,
    TallonRight,
    ReverseStraight,
    ReverseBankLeft,
    ReverseBankRight,
    // Żetony (kształt żetonu).
    TokenFocus,
    TokenEvade,
    TokenCalculate,
    TokenReinforceFore,
    TokenReinforceAft,
    TokenStress,
    TokenStrain,
    TokenDeplete,
    TokenLock,
    TokenLocked,
    TokenIon,
    TokenJam,
    TokenTractor,
    TokenDisarm,
    TokenCloak,
    TokenCrit,
    Knowledge,
    Supply,
}

impl Sym {
    /// Znak w czcionce xwing-miniatures i tekst zastępczy (bez paczki).
    pub const fn glyph(self) -> (char, &'static str) {
        use Sym::*;
        use icewing_core::rules::ArcKind;
        match self {
            Dial(c, alt, _) => (c, alt),
            Focus => ('f', "Foc"),
            Evade => ('e', "Eva"),
            Lock => ('l', "Lck"),
            BarrelRoll => ('r', "BR"),
            Boost => ('b', "Bst"),
            Calculate => ('a', "Clc"),
            Reinforce => ('i', "Rnf"),
            Cloak => ('k', "Clk"),
            Jam => ('j', "Jam"),
            Coordinate => ('o', "Crd"),
            Reload => ('=', "Rld"),
            Slam => ('s', "SLM"),
            RotateArc => ('R', "Rot"),
            Attack | Arc(ArcKind::Full) => ('%', "A"),
            Arc(ArcKind::Front) => ('{', "\u{2191}"),
            Arc(ArcKind::Rear) => ('|', "\u{2193}"),
            Arc(ArcKind::Left) => ('\u{a3}', "\u{2190}"),
            Arc(ArcKind::Right) => ('\u{a2}', "\u{2192}"),
            Arc(ArcKind::FullFront) => ('~', "180\u{2191}"),
            Arc(ArcKind::FullRear) => ('\u{a1}', "180\u{2193}"),
            Arc(ArcKind::Bullseye) => ('}', "\u{25ce}"),
            Arc(ArcKind::SingleTurret) => ('p', "\u{21bb}"),
            Arc(ArcKind::DoubleTurret) => ('q', "\u{2194}"),
            Agility => ('^', "Ag"),
            Hull => ('&', "H"),
            Shield => ('*', "S"),
            Charge => ('g', "C"),
            Force => ('h', "F"),
            Hit => ('d', "Hit"),
            Crit => ('c', "Crit"),
            Stop => ('5', "\u{25a0}"),
            Straight => ('8', "\u{2191}"),
            BankLeft => ('7', "\u{2196}"),
            BankRight => ('9', "\u{2197}"),
            TurnLeft => ('4', "\u{21b0}"),
            TurnRight => ('6', "\u{21b1}"),
            KTurn => ('2', "K"),
            SloopLeft => ('1', "S\u{2196}"),
            SloopRight => ('3', "S\u{2197}"),
            TallonLeft => (':', "T\u{2190}"),
            TallonRight => (';', "T\u{2192}"),
            ReverseStraight => ('K', "\u{2193}"),
            ReverseBankLeft => ('J', "R\u{2199}"),
            ReverseBankRight => ('L', "R\u{2198}"),
            TokenFocus => ('\u{c4}', "Foc"),
            TokenEvade => ('\u{c5}', "Eva"),
            TokenCalculate => ('\u{ca}', "Clc"),
            TokenReinforceFore => ('\u{dc}', "Fore"),
            TokenReinforceAft => ('\u{dd}', "Aft"),
            TokenStress => ('\u{c9}', "Str"),
            TokenStrain => ('\u{f6}', "Stn"),
            TokenDeplete => ('\u{f8}', "Dpl"),
            TokenLock | TokenLocked => ('\u{e3}', "Lck"),
            TokenIon => ('\u{e4}', "Ion"),
            TokenJam => ('\u{e1}', "Jam"),
            TokenTractor => ('\u{e0}', "Trc"),
            TokenDisarm => ('\u{d6}', "Dis"),
            TokenCloak => ('\u{e5}', "Clk"),
            TokenCrit => ('\u{c7}', "Crit"),
            // Własne znaki misji rysowane geometrycznie przez paint_sym.
            Knowledge => ('◇', "AK"),
            Supply => ('▣', "Tow"),
        }
    }

    /// Symbol żetonu ze stanu gry.
    pub fn token(t: &Token) -> Sym {
        match t {
            Token::Focus => Sym::TokenFocus,
            Token::Evade => Sym::TokenEvade,
            Token::Stress => Sym::TokenStress,
            Token::Strain => Sym::TokenStrain,
            Token::Deplete => Sym::TokenDeplete,
            Token::Calculate => Sym::TokenCalculate,
            Token::Ion => Sym::TokenIon,
            Token::Jam => Sym::TokenJam,
            Token::Tractor => Sym::TokenTractor,
            Token::Disarm => Sym::TokenDisarm,
            Token::Cloak => Sym::TokenCloak,
            Token::ReinforceFore => Sym::TokenReinforceFore,
            Token::ReinforceAft => Sym::TokenReinforceAft,
            Token::Lock { .. } => Sym::TokenLock,
        }
    }

    /// Symbol manewru z tarczy. Ślizg boczny i odmiany Talona rysują się jak ich podstawa.
    pub fn is_maneuver(self) -> bool {
        use Sym::*;
        matches!(
            self,
            Dial(..)
                | Stop
                | Straight
                | BankLeft
                | BankRight
                | TurnLeft
                | TurnRight
                | KTurn
                | SloopLeft
                | SloopRight
                | TallonLeft
                | TallonRight
                | ReverseStraight
                | ReverseBankLeft
                | ReverseBankRight
        )
    }

    pub fn maneuver(m: &icewing_core::geometry::Maneuver) -> Sym {
        use icewing_core::geometry::{Bearing, Direction, ManeuverExtra as X};
        let left = m.direction == Some(Direction::Left);
        let lr = |l: Sym, r: Sym| if left { l } else { r };
        match (m.bearing, m.extra) {
            (Bearing::Straight, X::None) if m.speed == 0 => Sym::Stop,
            (Bearing::Straight, X::Koiogran) => Sym::KTurn,
            (Bearing::Straight, X::Reverse) => Sym::ReverseStraight,
            (Bearing::Straight, _) => Sym::Straight,
            (Bearing::Bank, X::Reverse) => lr(Sym::ReverseBankLeft, Sym::ReverseBankRight),
            (Bearing::Bank, X::Segnor) => lr(Sym::SloopLeft, Sym::SloopRight),
            (Bearing::Bank, _) => lr(Sym::BankLeft, Sym::BankRight),
            (Bearing::Turn, X::Segnor) => lr(Sym::SloopLeft, Sym::SloopRight),
            (Bearing::Turn, X::Talon | X::TalonForward | X::TalonBackward) => {
                lr(Sym::TallonLeft, Sym::TallonRight)
            }
            (Bearing::Turn, _) => lr(Sym::TurnLeft, Sym::TurnRight),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pack_gives_no_symbol_font() {
        assert!(SymbolFont::from_pack(&Pack::default()).0.is_none());
        assert_eq!(Sym::Focus.glyph().0, 'f');
        assert_eq!(Sym::BankLeft.glyph().0, '7');
        assert_eq!(
            Sym::token(&Token::ReinforceFore).glyph(),
            ('\u{dc}', "Fore")
        );
        assert_eq!(Sym::token(&Token::ReinforceAft).glyph(), ('\u{dd}', "Aft"));
    }

    #[test]
    fn turret_symbols() {
        use icewing_core::rules::ArcKind;
        assert_eq!(Sym::Arc(ArcKind::SingleTurret).glyph().0 as u32, 112);
        assert_eq!(Sym::Arc(ArcKind::DoubleTurret).glyph().0 as u32, 113);
    }

    #[test]
    fn maneuver_symbols() {
        use icewing_core::geometry::{Bearing, Direction, Maneuver, ManeuverExtra};
        let m = |bearing, direction, extra| Maneuver {
            bearing,
            speed: 2,
            direction,
            extra,
        };
        assert_eq!(
            Sym::maneuver(&m(
                Bearing::Bank,
                Some(Direction::Left),
                ManeuverExtra::None
            )),
            Sym::BankLeft
        );
        assert_eq!(
            Sym::maneuver(&m(
                Bearing::Turn,
                Some(Direction::Right),
                ManeuverExtra::Talon
            )),
            Sym::TallonRight
        );
        assert_eq!(
            Sym::maneuver(&m(Bearing::Straight, None, ManeuverExtra::Koiogran)),
            Sym::KTurn
        );
    }
}
