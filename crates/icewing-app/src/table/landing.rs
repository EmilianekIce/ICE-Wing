//! Podpory droidów. Zmienia się tylko transformacja modelu względem płytki.
//! Rozstrzygnięcie o otwarciu karty należy do gracza i reducera.
use std::collections::BTreeMap;

use bevy::prelude::*;
use icewing_core::{
    GameState,
    geometry::{
        ObjectId, Pose,
        obstacle::{self, ObstacleKind},
        ship_shape,
    },
    state::{GameId, Ship},
};

use super::{
    ShipAnim, TableClock,
    configuration::{Variant, uses_alternate},
    models, move_ease, pose_transform,
};
use crate::{game::Game, pack::Pack};

#[derive(Clone, Copy, PartialEq)]
struct Seat {
    obstacle: ObjectId,
    xws: &'static str,
    rock: Pose,
    flipped: bool,
    ship: Pose,
}

fn seat(st: &GameState, s: &Ship) -> Option<Seat> {
    let base = ship_shape(s.pose, s.size);
    st.obstacles
        .tokens
        .iter()
        .filter_map(|t| {
            let def = obstacle::lookup(&t.xws)?;
            if !matches!(def.kind, ObstacleKind::Asteroid | ObstacleKind::Debris) {
                return None;
            }
            let rock = t.pose?;
            let shape = def.shape_on(rock, t.flipped());
            // R0 jak w rules::obstacle::at_zero_of. Prowadnice liczą się
            // przy nakładaniu, sam styk mierzymy od krawędzi płytki.
            (shape.overlaps(&base) || shape.ship_distance_um(s.pose, s.size) == 0).then_some(Seat {
                obstacle: t.id,
                xws: def.xws,
                rock,
                flipped: t.flipped(),
                ship: s.pose,
            })
        })
        .min_by_key(|p| {
            let dx = i64::from(p.rock.x) - i64::from(s.pose.x);
            let dy = i64::from(p.rock.y) - i64::from(s.pose.y);
            (dx * dx + dy * dy, p.obstacle)
        })
}

/// Nieruchoma bryła nad nadrukiem. Ten sam układ stosujemy do pomiaru
/// powierzchni i do rysowania, również gdy na skale siedzą dwa droidy.
pub(super) fn surface(pose: Pose) -> Transform {
    let mut tr = pose_transform(pose);
    tr.translation.y = 8.3;
    tr.scale.y = 0.78;
    tr
}

/// Najniższy czubek w każdej ćwiartce rozłożonej siatki. W obu
/// modelach rozstaw i długość przednich i tylnych podpór są różne.
fn feet(mesh: &Mesh, scale: f32) -> Option<[Vec3; 4]> {
    let vertices = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let mut tips = [Vec3::splat(f32::INFINITY); 4];
    for &[x, y, z] in vertices {
        let i = usize::from(x > 0.) + 2 * usize::from(z > 0.);
        if y * scale < tips[i].y {
            tips[i] = vec3(x, y, z) * scale;
        }
    }
    tips.iter().all(|p| p.is_finite()).then_some(tips)
}

impl Seat {
    fn anchor(&self, feet: [Vec3; 4]) -> Vec3 {
        let tr = surface(self.rock);
        let root = pose_transform(self.ship);
        let mut best = f32::NEG_INFINITY;
        let mut shift = Vec3::ZERO;
        let mut peak = 0_f32;
        // Opieramy najbliższą łapę na grzbiecie skały lub krawędzi
        // wraku. Przy skrajnym kontakcie kadłub pozostaje nad swoją bazą.
        for point in models::surface_points(self.xws, self.flipped) {
            let p = root.rotation.inverse() * (tr.transform_point(point) - root.translation);
            peak = peak.max(p.y);
            for tip in feet {
                let d = p - tip;
                let drift = d.xz().length();
                let score = d.y - drift * 0.24 - (drift - 8.).max(0.) * 4.;
                if score > best {
                    best = score;
                    let lateral = d.xz().clamp_length_max(8.);
                    shift = vec3(lateral.x, d.y, lateral.y);
                }
            }
        }
        shift.y = shift.y.max(peak + 6.);
        shift
    }
}

struct Contact {
    seat: Seat,
    anchor: Vec3,
    start: Vec3,
    yaw: f32,
    turn: f32,
    amount: f32,
    exposed: f32,
}

impl Contact {
    fn local(&self) -> Vec3 {
        self.start.lerp(self.anchor, move_ease(self.turn))
    }

    fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw * (1. - move_ease(self.turn)))
    }
}

#[derive(Resource, Default)]
pub(super) struct Landings {
    game: Option<GameId>,
    active: BTreeMap<ObjectId, Contact>,
}

impl Landings {
    pub(super) fn obstacle(&self, id: ObjectId) -> f32 {
        self.active
            .values()
            .filter(|c| c.seat.obstacle == id)
            .map(|c| c.exposed)
            .fold(0., f32::max)
    }

    pub(super) fn mount(&self, id: ObjectId, height: f32) -> Transform {
        let mut tr = Transform::from_xyz(0., height, 0.);
        if let Some(c) = self.active.get(&id) {
            tr.translation = tr.translation.lerp(c.local(), c.amount);
            tr.rotation = c.rotation();
        }
        tr
    }

    pub(super) fn amount(&self, id: ObjectId) -> f32 {
        self.active.get(&id).map_or(0., |c| c.amount)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sync(
    game: Res<Game>,
    clock: TableClock,
    time: Res<Time>,
    pack: Res<Pack>,
    meshes: Res<Assets<Mesh>>,
    variants: Query<&Variant>,
    anims: Query<(&super::Ship, &ShipAnim)>,
    mut landings: ResMut<Landings>,
) {
    let Some(st) = game.state().filter(|_| clock.ui.enabled) else {
        landings.active.clear();
        return;
    };
    if landings.game != Some(st.game_id) {
        landings.active.clear();
        landings.game = Some(st.game_id);
    }
    landings.active.retain(|id, _| st.ship(*id).is_some());
    for v in &variants {
        let id = v.ship;
        let Some(s) = st.ship(id) else { continue };
        if !s.card.as_ref().is_some_and(|c| {
            matches!(
                c.ship.xws.as_str(),
                "hyenaclassdroidbomber" | "vultureclassdroidfighter"
            )
        }) {
            continue;
        }
        let phase = v.phase.unwrap_or_default();
        let open = uses_alternate(s);
        let contact = &mut landings.active;
        if phase <= 0. || !open && clock.instant() {
            contact.remove(&id);
            continue;
        }
        // Na nieruchomej planszy nie rozkładamy obrysów w każdej klatce.
        let target = if open {
            contact
                .get(&id)
                .map(|c| c.seat)
                .filter(|p| {
                    p.ship == s.pose
                        && st.obstacles.token(p.obstacle).is_some_and(|t| {
                            t.pose == Some(p.rock) && t.xws == p.xws && t.flipped() == p.flipped
                        })
                })
                .or_else(|| seat(st, s))
        } else {
            None
        };
        if let Some(target) = target
            && contact.get(&id).is_none_or(|c| c.seat != target)
            && let Some(tips) = meshes
                .get(&v.alternate)
                .and_then(|mesh| feet(mesh, pack.model_scale))
        {
            let anchor = target.anchor(tips);
            let mut start = anchor;
            let mut yaw = 0.;
            // Obrót po pominięciu manewru zmienia sam kurs w stanie gry.
            if let Some(old) = contact
                .get(&id)
                .filter(|c| c.seat.obstacle == target.obstacle)
            {
                let rot = pose_transform(target.ship).rotation.inverse()
                    * pose_transform(old.seat.ship).rotation;
                start = rot * old.local();
                yaw = (rot * old.rotation()).to_euler(EulerRot::YXZ).0;
            }
            contact.insert(
                id,
                Contact {
                    seat: target,
                    anchor,
                    start,
                    yaw,
                    turn: 0.,
                    amount: 0.,
                    exposed: 0.,
                },
            );
        }
        let Some(c) = contact.get_mut(&id) else {
            continue;
        };
        let dt = time.delta_secs();
        c.turn = if clock.instant() {
            1.
        } else {
            (c.turn + dt / 0.43).min(1.)
        };
        if open && target.is_none() {
            // Np. usunięcie asteroidy ładunkiem sejsmicznym bez odwrócenia karty.
            c.amount = (c.amount - dt / 0.32).max(0.);
            c.exposed = 0.;
            if clock.instant() || c.amount == 0. {
                contact.remove(&id);
            }
            continue;
        }
        let mut strength = phase;
        if let Some((_, anim)) = anims.iter().find(|(ship, _)| ship.game == Some(id)) {
            // Przy 2 prosto unieś kadłub zanim rozwinie prędkość.
            strength *= if open {
                move_ease((anim.progress() - 0.77) / 0.23)
            } else {
                1. - move_ease(anim.progress() / 0.38)
            };
        }
        c.amount = move_ease((strength - 0.15) / 0.85);
        c.exposed = move_ease(strength / 0.41);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        Action, PlayerId, geometry::BaseSize, reducer::apply, rules::obstacle::Token,
    };

    #[test]
    fn only_a_rock_or_wreck_at_range_zero_supports_a_droid() {
        let mut st = GameState::new(GameId::default());
        let owner = PlayerId::Host;
        apply(
            &mut st,
            owner,
            &Action::SpawnTestShip {
                owner,
                size: BaseSize::Small,
                pose: Pose::default(),
                name: "test".into(),
            },
        )
        .unwrap();
        st.obstacles.tokens.push(Token {
            id: 10001,
            owner,
            placed_by: Some(owner.into()),
            pose: Some(Pose::default()),
            xws: "gascloud1".into(),
        });
        let at = |st: &GameState| seat(st, st.ship(1).unwrap()).map(|s| s.obstacle);
        assert_eq!(at(&st), None);
        for xws in ["coreasteroid0", "pomdebris1"] {
            st.obstacles.tokens[0].xws = xws.into();
            st.obstacles.tokens[0].pose = Some(Pose::new(0, 0, 35000));
            assert_eq!(at(&st), Some(10001));
            st.obstacles.tokens[0].pose = Some(Pose::new(130_000, 0, 35000));
            assert_eq!(at(&st), None);
        }
        st.obstacles.tokens[0].pose = None;
        assert_eq!(at(&st), None);
    }

    #[test]
    fn reflected_rock_supports_the_opposite_leg() {
        let tips = [
            vec3(-14., -18., -15.),
            vec3(14., -18., -15.),
            vec3(-17., -19., 4.),
            vec3(17., -19., 4.),
        ];
        let seat = Seat {
            obstacle: 10001,
            xws: "coreasteroid0",
            rock: Pose::new(0, 0, 35000),
            flipped: false,
            ship: Pose::new(0, 0, 35000),
        };
        let expected = seat.anchor(tips) * vec3(-1., 1., 1.);
        let mirrored = Seat {
            flipped: true,
            ..seat
        };
        assert!(mirrored.anchor(tips).distance(expected) < 0.001);
    }

    #[test]
    fn a_rotated_landing_stays_over_the_plate_and_lowers_the_weapon_mount() {
        let tips = [
            vec3(-14., -18., -15.),
            vec3(15., -18., -15.),
            vec3(-17., -19., 4.),
            vec3(17., -19., 4.),
        ];
        for xws in ["coreasteroid0", "pomdebris1"] {
            for x in [0, 29_000] {
                let seat = Seat {
                    obstacle: 10001,
                    xws,
                    rock: Pose::new(x, 0, 35000),
                    flipped: false,
                    ship: Pose::new(0, 0, 90000),
                };
                let anchor = seat.anchor(tips);
                assert!(anchor.xz().length() <= 8.001);
                assert!((25.0..55.).contains(&anchor.y));
                let mut ld = Landings::default();
                ld.active.insert(
                    1,
                    Contact {
                        seat,
                        anchor,
                        start: anchor,
                        yaw: std::f32::consts::FRAC_PI_2,
                        turn: 1.,
                        amount: 1.,
                        exposed: 1.,
                    },
                );
                let tr = ld.mount(1, 63.);
                assert!(tr.translation.distance(anchor) < 0.001);
                assert_eq!(tr.rotation, Quat::IDENTITY);
                assert_eq!(ld.obstacle(10001), 1.);
                assert_eq!(ld.obstacle(10002), 0.);
                assert_eq!(ld.mount(2, 63.).translation, Vec3::Y * 63.);
            }
        }
    }
}
