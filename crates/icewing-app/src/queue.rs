//! Kolejka inicjatywy na stole (krok 10c.3): otoczki statków z `current` w `rules::live_queue`.
//! Panel kolejki, runda, faza i przyciski `Roll first player`/`Next phase` są od UI.3
//! w `ui2/queue.rs` i `ui2/topbar.rs`.
//!
//! Kolejka tylko pokazuje: żadnych okien "twoja kolej", dźwięków ani automatycznego wyboru
//! statku.
//!
//! Otoczka to obrys bazy (zaokrąglony kwadrat tuż nad matą, linie Gizmos w kolorze gracza),
//! a nie wypełnienie bazy jak przy wyborze (`table.rs`), więc oba znaczniki widać naraz.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;
use icewing_core::geometry::ObjectId;
use icewing_core::rules;
use icewing_core::state::{GameState, Phase, PlayerId};

use crate::game::{Game, GameSet};
use crate::table::{Ship, player_color};
use crate::ui2::anim::UiClock;
use crate::ui2::theme;

/// Otoczka: odstęp obrysu od krawędzi bazy, promień narożnika, wysokość nad matą (mm).
const RING_GAP_MM: f32 = 8.0;
const RING_CORNER_MM: f32 = 13.0;
const RING_Y_MM: f32 = 0.8;
/// Grubość linii otoczki (px): własne statki wyraźnie grubiej.
const OWN_RING_PX: f32 = 4.0;
const OTHER_RING_PX: f32 = 2.0;
/// Najmniejsza nieprzezroczystość pulsującej otoczki (okres pulsu z motywu, `dur.pulse`).
const PULSE_MIN_ALPHA: f32 = 0.45;

pub struct QueuePlugin;

impl Plugin for QueuePlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<OwnRing>()
            .init_gizmo_group::<OtherRing>()
            .add_systems(Startup, configure_rings)
            .add_systems(Update, draw_rings.after(GameSet));
    }
}

/// Linie otoczek własnych statków.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct OwnRing;

/// Linie otoczek statków przeciwnika.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct OtherRing;

fn configure_rings(mut store: ResMut<GizmoConfigStore>) {
    let set = |cfg: &mut GizmoConfig, width: f32| {
        cfg.line.width = width;
        cfg.line.joints = GizmoLineJoint::Round(4);
    };
    set(store.config_mut::<OwnRing>().0, OWN_RING_PX);
    set(store.config_mut::<OtherRing>().0, OTHER_RING_PX);
}

/// Statki z otoczką i ich właściciele: wszystkie z `current` w aktywacji i walce, a w
/// planowaniu tylko własne bez tarczy (tarcze przeciwnika widać po znaczniku `dial set`).
pub fn ringed(state: &GameState, me: PlayerId) -> Vec<(ObjectId, PlayerId)> {
    let planning = state.phase == Phase::Planning;
    rules::live_queue(state)
        .into_iter()
        .filter(|q| q.current && (!planning || q.owner == me))
        .map(|q| (q.ship, q.owner))
        .collect()
}

fn draw_rings(
    game: Res<Game>,
    ships: Query<(&Ship, &GlobalTransform)>,
    time: Res<Time>,
    clock: Res<UiClock>,
    mut own: Gizmos<OwnRing>,
    mut other: Gizmos<OtherRing>,
) {
    let Some(s) = game.session.as_ref() else {
        return;
    };
    let me = s.me();
    let list = ringed(s.state(), me);
    if list.is_empty() {
        return;
    }
    // W trybie zrzutu i przy wyłączonych animacjach bez pulsowania (zrzuty mają być
    // powtarzalne; D7).
    let alpha = if clock.instant() {
        1.0
    } else {
        let period = theme::get().dur.pulse.max(0.1);
        let wave = 0.5 + 0.5 * (time.elapsed_secs() * TAU / period).cos();
        PULSE_MIN_ALPHA + (1.0 - PULSE_MIN_ALPHA) * wave
    };
    for (ship, gt) in &ships {
        let Some(id) = ship.game else { continue };
        let Some(&(_, owner)) = list.iter().find(|(s, _)| *s == id) else {
            continue;
        };
        let (_, rot, pos) = gt.to_scale_rotation_translation();
        // Prostokąt gizmo leży w płaszczyźnie XY: obrót o 90 stopni wokół X kładzie go na macie.
        let iso = Isometry3d::new(
            Vec3::new(pos.x, RING_Y_MM, pos.z),
            rot * Quat::from_rotation_x(FRAC_PI_2),
        );
        let size = Vec2::splat(ship.base_mm + 2.0 * RING_GAP_MM);
        // Kolor gracza bez mnożenia przez poświatę (składowe <= 1,0): bloom nie wybiela linii.
        let color = LinearRgba::from(player_color(owner.index() + 1)).with_alpha(alpha);
        if owner == me {
            own.rounded_rect(iso, size, color)
                .corner_radius(RING_CORNER_MM)
                .arc_resolution(6);
        } else {
            other
                .rounded_rect(iso, size, color)
                .corner_radius(RING_CORNER_MM)
                .arc_resolution(6);
        }
    }
}

#[cfg(test)]
mod tests {
    use icewing_core::action::Action;
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::reducer::apply;
    use icewing_core::state::GameId;

    use super::*;

    fn two_ships(phase: Phase) -> GameState {
        let mut st = GameState::new(GameId([7; 16]));
        for (owner, y) in [(PlayerId::Host, -300_000), (PlayerId::Guest, 300_000)] {
            apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    owner,
                    size: BaseSize::Small,
                    pose: Pose::new(0, y, 0),
                    name: "Kestrel".into(),
                },
            )
            .unwrap();
        }
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SetPhase { phase, round: 1 },
        )
        .unwrap();
        st
    }

    #[test]
    fn planning_rings_only_own_ships_without_a_dial() {
        let st = two_ships(Phase::Planning);
        assert_eq!(ringed(&st, PlayerId::Host), vec![(1, PlayerId::Host)]);
        assert_eq!(ringed(&st, PlayerId::Guest), vec![(2, PlayerId::Guest)]);
    }

    #[test]
    fn activation_rings_every_current_ship() {
        let st = two_ships(Phase::Activation);
        let mut r = ringed(&st, PlayerId::Host);
        r.sort();
        assert_eq!(r, vec![(1, PlayerId::Host), (2, PlayerId::Guest)]);
        assert!(ringed(&two_ships(Phase::System), PlayerId::Host).is_empty());
    }
}
