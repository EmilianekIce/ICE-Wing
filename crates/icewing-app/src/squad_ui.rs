//! Eskadry: stan importu listy XWS (okno: `ui2\import.rs`, krok UI.6).
//! Karty statków (pilot, ulepszenia, liczniki, obracanie) są w `ui2\card_dock.rs`.

use bevy::prelude::*;
use bevy_egui::egui;
use icewing_core::squad::Difficulty;
use icewing_core::state::GameId;
use icewing_core::xws::{Resolved, SquadList};

use crate::pack::Pack;
use crate::text as t;

pub struct SquadUiPlugin;

impl Plugin for SquadUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ImportState>();
    }
}

/// Okno importu: tekst listy i wynik ostatniego rozwiązania (liczony po zmianie tekstu,
/// zestawu punktów albo danych).
#[derive(Resource, Default)]
pub struct ImportState {
    pub open: bool,
    pub text: String,
    /// Zestaw punktów (`None` = domyślny z danych).
    pub set: Option<String>,
    /// Ostatnia wystawiona lista gracza w tej partii, do potwierdzenia w Obstacles.
    pub obstacles: Option<(GameId, Vec<String>)>,
    key: Option<(String, Option<String>, [u8; 32])>,
    result: Option<Result<(SquadList, Resolved), String>>,
}

impl ImportState {
    /// Rozwiązuje listę ponownie, gdy zmienił się tekst, zestaw punktów albo dane.
    pub fn refresh(&mut self, pack: &Pack) {
        let key = (self.text.clone(), self.set.clone(), pack.active.data_hash);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.result = if self.text.trim().is_empty() {
            None
        } else {
            Some(match pack.data() {
                Some(d) => icewing_data::squad::import(&self.text, d, self.set.as_deref())
                    .map_err(|e| e.to_string()),
                None => Err(t::NO_DATA_FOR_IMPORT.into()),
            })
        };
    }

    /// Wynik ostatniego [`ImportState::refresh`] (`None` = pusty tekst).
    pub fn result(&self) -> Option<&Result<(SquadList, Resolved), String>> {
        self.result.as_ref()
    }
}

pub fn difficulty_color(d: Difficulty) -> egui::Color32 {
    match d {
        Difficulty::Blue => egui::Color32::from_rgb(90, 170, 255),
        Difficulty::White => egui::Color32::from_rgb(235, 235, 235),
        Difficulty::Red => egui::Color32::from_rgb(255, 90, 80),
        Difficulty::Purple => egui::Color32::from_rgb(200, 120, 255),
    }
}
