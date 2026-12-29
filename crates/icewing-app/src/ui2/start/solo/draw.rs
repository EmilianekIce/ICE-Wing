//! Pick a list locally, before creating either session. Never draw again on
//! subsequent frames or when resuming the game.
use super::{Kind, Mode, button, egui, t, w};
use crate::game::solo::{lists, tournaments};
use crate::ui2::game_menu::COPIED_SECS;
use egui::Ui;
use icewing_core::xws::MAX_LIST_BYTES;
use icewing_data::{PackData, squad::import};
use std::collections::BTreeSet;

const MAX_SQUADS: usize = 128;

struct Entry {
    name: String,
    faction: String,
    xws: String,
}

pub(super) struct Draw {
    entries: Vec<Entry>,
    skipped: usize,
    faction: Option<String>,
    selected: usize,
    copied: Option<(usize, f64)>,
}

impl Draw {
    pub(super) fn new(data: &PackData, mode: Mode, text: &str) -> Result<Self, String> {
        let mut entries = Vec::new();
        let mut skipped = 0;
        let mut add = |xws: &str, built_in_faction: Option<&str>| {
            let Ok((list, resolved)) = import(xws, data, None) else {
                skipped += 1;
                return;
            };
            // An updated pack can change a practice list. For personal
            // lists, warnings have the same meaning as in the Import window.
            if let Some(expected) = built_in_faction
                && (list.faction != expected
                    || resolved.squad.points != 50
                    || !resolved.warnings.is_empty())
            {
                skipped += 1;
                return;
            }
            let name = if list.name.is_empty() {
                format!("Squad {}", entries.len() + 1)
            } else {
                list.name
            };
            entries.push(Entry {
                name,
                faction: list.faction,
                xws: xws.into(),
            });
        };
        if mode == Mode::Import {
            if text.len() > MAX_LIST_BYTES {
                return Err("The XWS collection exceeds 256 KiB.".into());
            }
            let items = serde_json::from_str::<Vec<serde_json::Value>>(text)
                .map_err(|e| format!("Invalid XWS collection · {e}"))?;
            if items.is_empty() || items.len() > MAX_SQUADS {
                return Err(format!("Use an array of 1–{MAX_SQUADS} XWS squads."));
            }
            for item in items {
                add(&item.to_string(), None);
            }
        } else {
            let pool = if mode == Mode::Tournament {
                tournaments()
            } else {
                lists()
            };
            for &(faction, xws) in pool {
                add(xws, Some(faction));
            }
        }
        if entries.is_empty() {
            return Err(
                "No squads in this collection are compatible with the active cards.".into(),
            );
        }
        let selected = index(entries.len());
        Ok(Self {
            entries,
            skipped,
            faction: None,
            selected,
            copied: None,
        })
    }

    fn choices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, s)| self.faction.as_ref().is_none_or(|f| f == &s.faction))
            .map(|(i, _)| i)
            .collect()
    }

    fn redraw(&mut self, choices: &[usize]) {
        // Avoid immediate repeats whenever the pool offers an alternative.
        let mut eligible = choices.to_vec();
        if eligible.len() > 1 {
            eligible.retain(|&i| i != self.selected);
        }
        self.selected = eligible[index(eligible.len())];
    }

    pub(super) fn show(&mut self, ui: &mut Ui) -> &str {
        let previous = self.faction.clone();
        let choices = ui
            .horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("bot_faction")
                    .width(182.)
                    .truncate()
                    .selected_text(self.faction.as_deref().map_or("Any faction", t::faction))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.faction, None, "Any faction");
                        let factions = self
                            .entries
                            .iter()
                            .map(|s| &s.faction)
                            .collect::<BTreeSet<_>>();
                        for f in factions {
                            ui.selectable_value(&mut self.faction, Some(f.clone()), t::faction(f));
                        }
                    });
                let choices = self.choices();
                let reason = (choices.len() == 1).then_some("Only one squad matches this faction.");
                let again = ui
                    .add(
                        button(Kind::Secondary, "Draw again")
                            .small()
                            .disabled(reason),
                    )
                    .clicked();
                if again || self.faction != previous {
                    self.redraw(&choices);
                }
                w::muted(ui, &format!("{} available", choices.len()));
                choices
            })
            .inner;
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 92. - ui.spacing().item_spacing.x).max(145.);
            egui::ComboBox::from_id_salt("bot_draw")
                .width(width)
                .truncate()
                .selected_text(&self.entries[self.selected].name)
                .show_ui(ui, |ui| {
                    for i in choices {
                        ui.selectable_value(&mut self.selected, i, &self.entries[i].name);
                    }
                });
            let now = ui.input(|i| i.time);
            let copied = self
                .copied
                .is_some_and(|(i, until)| i == self.selected && now < until);
            let label = if copied { t::INVITE_COPIED } else { "Copy XWS" };
            if ui
                .add(button(Kind::Secondary, label).small().min_width(92.))
                .on_hover_text("Paste this squad into Import squad to fly it yourself.")
                .clicked()
            {
                ui.ctx().copy_text(self.entries[self.selected].xws.clone());
                self.copied = Some((self.selected, now + COPIED_SECS));
            }
        });
        if self.skipped != 0 {
            w::muted(
                ui,
                &format!(
                    "{} skipped due to incompatible cards or points.",
                    self.skipped
                ),
            );
        }
        &self.entries[self.selected].xws
    }
}

// Uniform selection with independent system randomness, outside match RNG.
fn index(n: usize) -> usize {
    let limit = u32::MAX - u32::MAX % n as u32;
    loop {
        let value = u32::from_le_bytes(icewing_net::random_bytes());
        if value < limit {
            return value as usize % n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn custom_collection_filters_and_redraws_without_repeating() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        let data = PackData::load(&path).unwrap();
        let text = r#"[
            {"faction":"rebelalliance","name":"One","pilots":[{"id":"aceone"}]},
            {"faction":"rebelalliance","name":"Two","pilots":[{"id":"novapilot-xwa"}]},
            {"faction":"resistance","name":"Three","pilots":[{"id":"aceone"}]},
            {"faction":"resistance","pilots":[{"id":"invalid"}]}
        ]"#;
        let mut draw = Draw::new(&data, Mode::Import, text).unwrap();
        assert_eq!(draw.skipped, 1);
        assert_eq!(draw.choices(), [0, 1, 2]);
        draw.faction = Some("rebelalliance".into());
        let two = draw.choices();
        assert_eq!(two, [0, 1]);
        for _ in 0..10 {
            let before = draw.selected;
            draw.redraw(&two);
            assert_ne!(before, draw.selected);
            assert_eq!(draw.entries[draw.selected].faction, "rebelalliance");
        }
        draw.faction = Some("resistance".into());
        draw.redraw(&draw.choices());
        assert_eq!(draw.selected, 2);
        assert!(Draw::new(&data, Mode::Import, "[]").is_err());
        assert!(Draw::new(&data, Mode::Import, "[null]").is_err());
    }
}
