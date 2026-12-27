//! Wskaźniki z paczki. Spawner przypisuje frakcji podstawowy wariant
//! Arc Indicator albo Dual Arc Indicator, niezależnie od rozmiaru statku.

use bevy::prelude::*;
use icewing_core::rules::{self, ArcKind, TurretFacing};

use super::Ship;
use crate::coords::heading_deg_to_rotation;
use crate::game::Game;
use crate::media::{MediaLoads, PendingModel, TrackedTexture};
use crate::pack::Pack;

const DIR: &str = "media/tokens/arcindicators";
const FILES: [&str; 2] = ["SingleArcIndicator.glb", "DualArcIndicator.glb"];
// Dim.lua, ArcIndicatorBase.lua oraz transformacje obiektów w obu zapisach
// Beta.json i TS_Save_110.json. Jednostki OBJ zachowane w GLB.
const IGU_PER_MM: f32 = 0.03637;
const SCALE_IGU: [f32; 2] = [0.325, 0.375];
const MOUNT_Y: f32 = 0.15 / IGU_PER_MM;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Skin {
    Red,
    Green,
    Yellow,
}

impl Skin {
    // Kolejność frakcji z legacyFactionKeys w Spawner.lua, nazwy grafik
    // z pola DiffuseURL odpowiadających obiektów Arc Indicator0..7.
    fn faction(faction: &str) -> Self {
        match faction {
            "galacticempire" | "firstorder" => Self::Green,
            "scumandvillainy" | "separatistalliance" => Self::Yellow,
            _ => Self::Red,
        }
    }

    fn texture(self) -> &'static str {
        match self {
            Self::Red => "indicadorverm.png",
            Self::Green => "indicadorverde.png",
            Self::Yellow => "indicadoramar.png",
        }
    }

    fn rgb(self) -> [u8; 3] {
        match self {
            Self::Red => [245, 76, 65],
            Self::Green => [66, 218, 99],
            Self::Yellow => [237, 185, 71],
        }
    }
}

#[derive(Resource)]
pub(super) struct Indicators {
    models: [Option<Handle<Mesh>>; 2],
    textures: [Handle<StandardMaterial>; 3],
    plain: [Handle<Mesh>; 2],
    paint: [Handle<StandardMaterial>; 3],
}

/// Prosty symbol wyłącznie na wypadek braku modelu w paczce.
fn plain_ring(double: bool) -> Mesh {
    let up = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let mut ring = Mesh::from(Annulus::new(0.6, 1.)).transformed_by(Transform::from_rotation(up));
    for sign in if double { &[1., -1.][..] } else { &[1.][..] } {
        let tip = Triangle2d::new(
            Vec2::new(-0.45, 0.78 * sign),
            Vec2::new(0.45, 0.78 * sign),
            Vec2::new(0., 1.28 * sign),
        );
        ring.merge(&Mesh::from(tip).transformed_by(Transform::from_rotation(up)))
            .expect("płaskie bryły z UV i normalnymi");
    }
    ring
}

pub(super) fn setup(
    mut commands: Commands,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut loads: ResMut<MediaLoads>,
) {
    let skins = [Skin::Red, Skin::Green, Skin::Yellow];
    let paint = skins.map(|skin| {
        let [r, g, b] = skin.rgb();
        materials.add(Color::srgb_u8(r, g, b))
    });
    let textures = skins.map(|skin| {
        let path = format!("{DIR}/{}", skin.texture());
        if !pack.file_exists(&path) {
            return paint[skin as usize].clone();
        }
        let image = server.load(path);
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(image.clone()),
            perceptual_roughness: 0.76,
            reflectance: 0.24,
            ..default()
        });
        let [r, g, b] = skin.rgb();
        loads.textures.push(TrackedTexture {
            image,
            material: material.clone(),
            fallback_color: Color::srgb_u8(r, g, b),
            done: false,
        });
        material
    });
    let models = FILES.map(|name| {
        let path = format!("{DIR}/{name}");
        pack.file_exists(&path).then(|| {
            server.load(
                GltfAssetLabel::Primitive {
                    mesh: 0,
                    primitive: 0,
                }
                .from_asset(path),
            )
        })
    });
    commands.insert_resource(Indicators {
        models,
        textures,
        plain: [false, true].map(|double| meshes.add(plain_ring(double))),
        paint,
    });
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Turret {
    pub double: bool,
    skin: Skin,
}

impl Turret {
    pub(crate) fn rgb(self) -> [u8; 3] {
        self.skin.rgb()
    }

    fn pose(self, rotation: Quat, origin_y: f32) -> Transform {
        let scale = SCALE_IGU[usize::from(self.double)] / IGU_PER_MM;
        Transform::from_xyz(0., origin_y + MOUNT_Y, 0.)
            .with_rotation(rotation)
            .with_scale(Vec3::splat(scale))
    }
}

pub(super) fn direction(facing: TurretFacing) -> Quat {
    heading_deg_to_rotation(match facing {
        TurretFacing::Front => 0.,
        TurretFacing::Right => 90.,
        TurretFacing::Rear => 180.,
        TurretFacing::Left => 270.,
    })
}

fn turret(ship: &icewing_core::state::Ship) -> Option<Turret> {
    let card = ship.card.as_ref()?;
    rules::has_turret(ship).then(|| Turret {
        double: rules::weapons(ship)
            .iter()
            .any(|(_, w)| w.arc == ArcKind::DoubleTurret),
        skin: Skin::faction(&card.faction),
    })
}

/// Kąt sektora pochodzi z gry. Model lufy i wskaźnik na płytce
/// korzystają z tej samej interpolacji po potwierdzonym obrocie.
#[derive(Component)]
pub(super) struct Sweep {
    from: Quat,
    to: Quat,
    elapsed: f32,
}
impl Sweep {
    fn new(to: Quat) -> Self {
        Self {
            from: to,
            to,
            elapsed: 1.,
        }
    }
    fn step(
        &mut self,
        current: Quat,
        target: Quat,
        dt: f32,
        instant: bool,
        still: super::Still,
    ) -> Quat {
        if self.to != target {
            self.from = current;
            self.to = target;
            self.elapsed = 0.;
        }
        self.elapsed = match still {
            super::Still::Turret(t) => t,
            _ if instant => 1.,
            _ => (self.elapsed + dt / 0.39).min(1.),
        };
        if self.elapsed >= 1. {
            self.to
        } else {
            self.from.slerp(self.to, super::move_ease(self.elapsed))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sync(
    mut commands: Commands,
    game: Res<Game>,
    time: Res<Time>,
    clock: super::TableClock,
    assets: Res<Indicators>,
    ships: Query<(Entity, &Ship, &Children, Option<&crate::bases::MountedBase>)>,
    mut pointers: Query<(&Turret, &mut Sweep, &mut Transform)>,
    still: Res<super::Still>,
) {
    let Some(state) = game.state() else { return };
    for (entity, ship, children, base) in &ships {
        let Some(s) = ship.game.and_then(|id| state.ship(id)) else {
            continue;
        };
        let wanted = turret(s);
        let target = direction(s.turret);
        // ArcIndicatorBase dodaje 0,15 IGU do środka podstawki, nie do blatu.
        let origin_y = base.map_or(0., |b| b.origin_y);
        if let Some(e) = children.iter().find(|&c| pointers.contains(c)) {
            let (current, mut sweep, mut pose) = pointers.get_mut(e).unwrap();
            if Some(*current) == wanted {
                if pose.translation.y != origin_y + MOUNT_Y {
                    pose.translation.y = origin_y + MOUNT_Y;
                }
                let next = sweep.step(
                    pose.rotation,
                    target,
                    time.delta_secs(),
                    clock.instant(),
                    *still,
                );
                if pose.rotation != next {
                    pose.rotation = next;
                }
                continue;
            }
            commands.entity(e).despawn();
        }
        let Some(pointer) = wanted else { continue };
        let m = usize::from(pointer.double);
        let color = pointer.skin as usize;
        let pose = pointer.pose(target, origin_y);
        let fallback_mesh = assets.plain[m].clone();
        let fallback_material = assets.paint[color].clone();
        let mut parent = commands.entity(entity);
        if let Some(mesh) = &assets.models[m] {
            parent.with_child((
                pointer,
                Sweep::new(target),
                pose,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(assets.textures[color].clone()),
                PendingModel {
                    mesh: mesh.clone(),
                    fallback_mesh,
                    fallback_material,
                    fallback_transform: pose,
                },
            ));
        } else {
            parent.with_child((
                pointer,
                Sweep::new(target),
                pose,
                Mesh3d(fallback_mesh),
                MeshMaterial3d(fallback_material),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_confirmed_turn_sweeps_between_sectors_and_can_be_interrupted() {
        let front = direction(TurretFacing::Front);
        let right = direction(TurretFacing::Right);
        let rear = direction(TurretFacing::Rear);
        let mut sweep = Sweep::new(front);
        let mid = sweep.step(front, right, 0.195, false, super::super::Still::None);
        assert!((mid.angle_between(front) - std::f32::consts::FRAC_PI_4).abs() < 0.001);
        assert!(
            sweep
                .step(mid, rear, 0., false, super::super::Still::None)
                .abs_diff_eq(mid, 0.0001)
        );
        assert_eq!(
            sweep.step(mid, rear, 0., true, super::super::Still::None),
            rear
        );
    }

    #[test]
    fn textures_follow_the_spawner_factions() {
        for (faction, file) in [
            ("rebelalliance", "indicadorverm.png"),
            ("galacticempire", "indicadorverde.png"),
            ("scumandvillainy", "indicadoramar.png"),
            ("resistance", "indicadorverm.png"),
            ("firstorder", "indicadorverde.png"),
            ("galacticrepublic", "indicadorverm.png"),
            ("separatistalliance", "indicadoramar.png"),
        ] {
            assert_eq!(Skin::faction(faction).texture(), file);
        }
    }

    #[test]
    fn physical_indicator_matches_the_attack_arc_after_rotation() {
        for (facing, axis) in
            TurretFacing::ALL
                .into_iter()
                .zip([Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X])
        {
            assert!((direction(facing) * Vec3::NEG_Z).distance(axis) < 1e-5);
            assert!((direction(facing.opposite()) * Vec3::NEG_Z).distance(-axis) < 1e-5);
        }
        for (double, scale) in [(false, 0.325), (true, 0.375)] {
            let marker = Turret {
                double,
                skin: Skin::Red,
            };
            let t = marker.pose(direction(TurretFacing::Right), 0.);
            let tip = t.transform_point(Vec3::NEG_Z * 1.28);
            assert!((tip.x * IGU_PER_MM - 1.28 * scale).abs() < 1e-5);
            assert!((tip.y * IGU_PER_MM - 0.15).abs() < 1e-5);
            assert!(t.translation.y - 0.05 * t.scale.y > super::super::BASE_HEIGHT);
            let origin = 0.145255 * Pack::default().model_scale;
            let t = marker.pose(direction(TurretFacing::Right), origin);
            assert!(((t.translation.y - origin) * IGU_PER_MM - 0.15).abs() < 1e-5);
            assert!(t.translation.y - 0.05 * t.scale.y > 2. * origin + 0.12);
            // Czubek podczas obrotu mieści się między listwami małej bazy.
            assert!(1.28 * t.scale.x < 16.62);
            assert!(plain_ring(double).count_vertices() > 3);
        }
    }

    #[test]
    fn turret_is_present_only_on_a_ship_with_the_corresponding_arc() {
        use icewing_core::{
            Action, GameState,
            geometry::{BaseSize, Pose},
            reducer::apply,
            state::PlayerId,
        };
        let mut st = GameState::new(Default::default());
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
        let ship = st.ships.get_mut(&1).unwrap();
        assert_eq!(turret(ship), None);
        for (arc, expected) in [
            ("Front Arc", None),
            ("Single Turret Arc", Some(false)),
            ("Double Turret Arc", Some(true)),
        ] {
            ship.card = Some(crate::testships::test_card("Pilot", 3, &[arc]));
            assert_eq!(turret(ship).map(|p| p.double), expected);
        }
    }
}
