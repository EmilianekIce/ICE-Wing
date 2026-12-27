//! Przycięcie szarego panelu bocznego kart ulepszeń (etap UI.0).
//!
//! Klasyczna karta ulepszenia ma po jednej stronie szary panel (ikona slotu i ramka
//! ograniczeń, ok. 40% szerokości). Wszystkie karty mają go prawie tak samo, więc paczka nie
//! analizuje obrazów: domyślnie panel jest po LEWEJ, a wyjątki (panel po prawej, karty nowego
//! układu bez panelu) to stała lista w `overrides\card-crops.json`, wyznaczona jednorazowo
//! pomiarem pikseli i sprawdzona ręcznie. Aplikacja przycina prostokątem UV ze stałych (P-D6,
//! `ui2::widgets::crop_uv`: bez panelu, ramki i górnej grafiki).

use icewing_data::CardCrop;
use serde::Deserialize;
use std::collections::BTreeSet;

/// Wyjątki od domyślnego "panel po lewej".
pub const BUILTIN: &str = include_str!("../../overrides/card-crops.json");

#[derive(Debug, Default, Deserialize)]
pub struct Exceptions {
    /// Panel po prawej.
    #[serde(default)]
    pub right: BTreeSet<String>,
    /// Bez panelu (bez przycinania).
    #[serde(default)]
    pub none: BTreeSet<String>,
}

impl Exceptions {
    pub fn parse(s: &str) -> Result<Exceptions, String> {
        let e: Exceptions = serde_json::from_str(s).map_err(|e| format!("card-crops.json: {e}"))?;
        if let Some(k) = e.right.intersection(&e.none).next() {
            return Err(format!("card-crops.json: '{k}' jest w right i w none"));
        }
        Ok(e)
    }

    /// Przycięcie karty o danym kluczu (`xws`, strona B jako `<xws>-sideb`).
    pub fn crop(&self, key: &str) -> Option<CardCrop> {
        if self.none.contains(key) {
            None
        } else if self.right.contains(key) {
            Some(CardCrop::Right)
        } else {
            Some(CardCrop::Left)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_left_with_exceptions() {
        let e = Exceptions::parse(r#"{"_comment":"x","right":["a"],"none":["b"]}"#).unwrap();
        assert_eq!(e.crop("a"), Some(CardCrop::Right));
        assert_eq!(e.crop("b"), None);
        assert_eq!(e.crop("c"), Some(CardCrop::Left));
        assert!(Exceptions::parse(r#"{"right":["a"],"none":["a"]}"#).is_err());
    }

    #[test]
    fn builtin_parses_and_has_known_entries() {
        let e = Exceptions::parse(BUILTIN).unwrap();
        assert_eq!(e.crop("servomotorsfoils"), Some(CardCrop::Right));
        assert_eq!(e.crop("ioncannonbattery"), Some(CardCrop::Right));
        assert_eq!(e.crop("wedgeantilles-legendsandrelics"), None);
        assert_eq!(e.crop("r2d2"), Some(CardCrop::Left));
        assert_eq!(e.crop("blackone"), Some(CardCrop::Left));
    }
}
