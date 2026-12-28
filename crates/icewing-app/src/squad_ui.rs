//! Stan importu eskadry z linku YASB albo listy XWS (okno w `ui2/import.rs`).
//! Karty statków (pilot, ulepszenia, liczniki, obracanie) są w `ui2\card_dock.rs`.

use bevy::prelude::*;
use bevy_egui::egui;
use icewing_core::squad::Difficulty;
use icewing_core::state::GameId;
use icewing_core::xws::{Resolved, SquadList};
use icewing_data::yasb::links::{LinkIndex, looks_like_link};
use icewing_update::Store;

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
    key: Option<ImportKey>,
    pub links: LinkCache,
    result: Option<Result<(SquadList, Resolved), String>>,
}

#[derive(PartialEq)]
struct ImportKey {
    text: String,
    set: Option<String>,
    data_hash: [u8; 32],
    yasb_sha: [u8; 20],
}

/// Indeks powstaje przy pierwszym linku, również gdy wersję kart narzucił host.
#[derive(Default)]
pub struct LinkCache {
    index: Option<([u8; 20], LinkIndex)>,
}

impl LinkCache {
    pub fn import(
        &mut self,
        text: &str,
        pack: &Pack,
        set: Option<&str>,
    ) -> Result<(SquadList, Resolved), String> {
        let data = pack.data().ok_or(t::NO_DATA_FOR_IMPORT)?;
        if !looks_like_link(text) {
            return icewing_data::squad::import(text, data, set).map_err(|e| e.to_string());
        }
        let sha = pack.active.yasb_sha;
        if let Some((cached, index)) = &self.index
            && *cached == sha
        {
            return index.import(text, data, set);
        }
        let index = Store::yasb_links(data, pack.store_dir.as_deref(), pack.dir.as_deref())?;
        let result = index.import(text, data, set);
        self.index = Some((sha, index));
        result
    }
}

impl ImportState {
    /// Rozwiązuje listę ponownie, gdy zmienił się tekst, zestaw punktów albo dane.
    pub fn refresh(&mut self, pack: &Pack) {
        let key = ImportKey {
            text: self.text.clone(),
            set: self.set.clone(),
            data_hash: pack.active.data_hash,
            yasb_sha: pack.active.yasb_sha,
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.result = if self.text.trim().is_empty() {
            None
        } else {
            Some(self.links.import(&self.text, pack, self.set.as_deref()))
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
