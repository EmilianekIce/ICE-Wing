//! icewing-core: deterministyczny rdzeń gry (stan, akcje, reducer, log, zapis, geometria).
pub mod ability;
pub mod action;
pub mod fair;
pub mod geometry;
pub mod log;
pub mod manual;
pub mod reducer;
pub mod rules;
pub mod save;
pub mod signal;
pub mod squad;
pub mod state;
pub mod xws;

#[cfg(test)]
mod arcs_tests;
#[cfg(test)]
mod fair_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod xws_tests;

pub use action::{Action, ActionError, Event};
pub use fair::{SECRET_FORMAT, Secrets, SecretsError};
pub use log::{LogEntry, ReplayError, apply_entry, execute, replay};
pub use reducer::apply;
pub use save::{SAVE_FORMAT, SaveError, SaveFile};
pub use state::{GameId, GameState, InvalidState, PlayerId, state_hash};
