//! Adapt only local rendering, never simulation, networking or the saved preset.
use super::GraphicsPreset;

// Each pair gives a quality preset and the maximum equivalent 16:9 height.
// Zero keeps every physical pixel. A fixed preset never traverses this ladder.
type Step = (GraphicsPreset, u32);
use GraphicsPreset::{High, Low, Medium};
const GPU: &[Step] = &[
    (High, 0),
    (Medium, 0),
    (Medium, 900),
    (Low, 900),
    (Low, 720),
    (Low, 540),
];
const TOUCH: &[Step] = &[
    (Low, 600),
    (Low, 540),
    (GraphicsPreset::Potato, 480),
    (GraphicsPreset::Potato, 432),
];
const CPU: &[Step] = &[(Low, 450), (Low, 396), (Low, 360)];

#[derive(Default)]
struct Cadence {
    step: usize,
    elapsed: f32,
    frames: u32,
    slow: u8,
    fast: u8,
    warmup: f32,
    // At most one upwards probe per step to avoid oscillation on vsync.
    tried: [bool; GPU.len()],
}

impl Cadence {
    fn restart(&mut self) {
        *self = Self {
            warmup: 2.,
            ..Self::default()
        };
    }

    fn sample(&mut self, dt: f32, steps: &[Step]) -> Step {
        // Ignore tab suspension, loading stalls and the first pipelines after a switch.
        if dt > 0.5 || dt <= 0. {
            return steps[self.step];
        }
        if self.warmup > 0. {
            self.warmup = (self.warmup - dt).max(0.);
            return steps[self.step];
        }
        self.elapsed += dt;
        self.frames += 1;
        if self.elapsed >= 1.25 {
            let fps = self.frames as f32 / self.elapsed;
            self.elapsed = 0.;
            self.frames = 0;
            self.slow = if fps < 46. {
                self.slow.saturating_add(1)
            } else {
                0
            };
            self.fast = if fps > 57. {
                self.fast.saturating_add(1)
            } else {
                0
            };
            let previous = self.step;
            if self.slow >= 2 && self.step + 1 < steps.len() {
                self.step += 1;
            } else if self.fast >= 10 && self.step > 0 && !self.tried[self.step] {
                self.tried[self.step] = true;
                self.step -= 1;
            }
            if previous != self.step {
                self.slow = 0;
                self.fast = 0;
                self.warmup = 1.;
            }
        }
        steps[self.step]
    }
}

#[cfg(target_arch = "wasm32")]
mod runtime {
    use super::*;
    use crate::{
        data_update::{AppSettings, WebResolution},
        game::Game,
        ui2::game_menu::Overlays,
        web,
    };
    use bevy::prelude::*;

    #[derive(Resource, PartialEq, Eq, Default)]
    pub(crate) struct Current(pub GraphicsPreset);

    #[derive(Default)]
    pub(super) struct State {
        last: Option<(GraphicsPreset, WebResolution, bool)>,
        height: Option<u32>,
        cadence: Cadence,
    }

    pub(super) fn update(
        settings: Res<AppSettings>,
        game: Res<Game>,
        time: Res<Time<Real>>,
        buttons: Res<ButtonInput<MouseButton>>,
        overlays: Option<Res<Overlays>>,
        mut state: Local<State>,
        mut current: ResMut<Current>,
    ) {
        let g = &settings.graphics;
        let lobby = game.session.is_none() && game.observer.is_none();
        let key = (g.preset, g.resolution, lobby);
        if state.last != Some(key) {
            state.last = Some(key);
            state.cadence.restart();
        }
        let software = web::software_renderer();
        let touch = crate::mobile::touch_ui();
        let steps = if software {
            CPU
        } else if touch {
            TOUCH
        } else {
            GPU
        };
        let (preset, limit) = match g.preset {
            GraphicsPreset::Auto => {
                if lobby
                    || buttons.get_pressed().next().is_some()
                    || overlays.is_some_and(|o| o.settings)
                {
                    steps[state.cadence.step]
                } else {
                    state.cadence.sample(time.delta_secs(), steps)
                }
            }
            GraphicsPreset::Potato => (
                g.preset,
                if software {
                    450
                } else if touch {
                    480
                } else {
                    720
                },
            ),
            Low => (
                Low,
                if software {
                    450
                } else if touch {
                    TOUCH[0].1
                } else {
                    1080
                },
            ),
            Medium | High => (g.preset, 0),
        };
        current.set_if_neq(Current(preset));
        let height = match g.resolution {
            WebResolution::Auto if lobby && software => 720,
            WebResolution::Auto => limit,
            WebResolution::P720 => 720,
            WebResolution::P1080 => 1080,
            WebResolution::P1440 => 1440,
            WebResolution::Native => 0,
        };
        if state.height != Some(height) {
            web::set_resolution(height);
            state.height = Some(height);
        }
    }

    pub(crate) fn install(app: &mut App) {
        app.init_resource::<Current>()
            .add_systems(Update, update.before(super::super::resolve_gfx));
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) use runtime::{Current, install};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_quality_ignores_startup_and_single_hitches() {
        let mut c = Cadence::default();
        c.restart();
        for dt in [0.2; 10]
            .into_iter()
            .chain([0.03; 45])
            .chain([0.016; 120])
            .chain([2.; 5])
        {
            assert_eq!(c.sample(dt, GPU), (High, 0));
        }
    }

    #[test]
    fn sustained_load_reduces_cost_and_recovers_without_oscillating() {
        for steps in [GPU, CPU, TOUCH] {
            let mut c = Cadence::default();
            for _ in 0..800 {
                c.sample(0.04, steps);
            }
            assert_eq!(c.step, steps.len() - 1);
            for _ in 0..1200 {
                c.sample(0.016, steps);
            }
            assert_eq!(c.step, steps.len() - 2);
            for _ in 0..200 {
                c.sample(0.04, steps);
            }
            for _ in 0..1200 {
                c.sample(0.016, steps);
            }
            assert_eq!(c.step, steps.len() - 1);
            c.restart();
            assert_eq!(c.step, 0);
        }
    }
}
