//! Mission markings belong to the table, including replays. A single
//! translucent mesh leaves both the user's mat and the normal range tools intact.
use super::{
    Game, MAT_SIZE_MM, MAT_SURFACE_Y, NotShadowCaster, NotShadowReceiver, RenderAssetUsages,
};
use bevy::prelude::*;
use icewing_core::rules::mission::{
    Scenario,
    campaign::{self, Target},
    trilogy::{Battle, Zone},
    yavin,
};

pub(super) fn mat(game: &Game) -> Option<&'static str> {
    match game.state()?.mission.scenario {
        Scenario::Yavin => Some("standard-15-death-star-surface"),
        Scenario::Coruscant => Some("standard-09-coruscant-night-side"),
        Scenario::Endor => Some("standard-01-death-star-over-endor"),
        Scenario::Trilogy(battle) => {
            use Battle::*;
            Some(match battle {
                Blockade => "standard-13-tatooine-crater-field",
                Dunes | Spaceport | Palace | Carkoon => "ai-made-dunes",
                Detention | Trench => "standard-15-death-star-surface",
                Pursuit | Yavin => "standard-16-death-star-red-moon",
                Probe | Ridge | Evacuation => "ai-made-glacier",
                Asteroids => "ai-made-asteroids",
                FleetHunt => "standard-03-deep-space-starfield",
                CloudCity | Bespin => "standard-06-bespin-sunrise",
                Speeder | Bunker => "ai-made-forest",
                Ambush | Flagship => "standard-01-death-star-over-endor",
                Reactor => "standard-17-death-star-surface-blueprint",
            })
        }
        _ => None,
    }
}

/// Older media packs can play every mission on their original orbital maps.
pub(super) fn fallback(name: &str) -> Option<&'static str> {
    match name {
        "ai-made-dunes" => Some("standard-13-tatooine-crater-field"),
        "ai-made-glacier" => Some("standard-07-hoth-limb"),
        "ai-made-asteroids" => Some("standard-03-deep-space-starfield"),
        "ai-made-forest" => Some("standard-01-death-star-over-endor"),
        _ => None,
    }
}

/// Rebuild the mesh only after an objective changes, including scrubbing
/// backwards in a replay. All coordinates come from the rules engine.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Board {
    Yavin,
    Trilogy(&'static [Zone]),
    Coruscant(Option<(i32, i32)>),
    Endor {
        port: bool,
        starboard: bool,
        bridge: bool,
    },
}

impl Board {
    fn current(game: &Game) -> Option<Self> {
        let st = game.state()?;
        match st.mission.scenario {
            Scenario::Yavin => Some(Self::Yavin),
            Scenario::Trilogy(battle) => Some(Self::Trilogy(battle.zones(st.round))),
            Scenario::Coruscant => Some(Self::Coruscant(
                game.campaign_view(st)
                    .carrier
                    .and_then(|ship| st.ship(ship))
                    .map(|s| (s.pose.x, s.pose.y)),
            )),
            Scenario::Endor => {
                let view = game.campaign_view(st);
                Some(Self::Endor {
                    port: view.port,
                    starboard: view.starboard,
                    bridge: view.bridge,
                })
            }
            _ => None,
        }
    }
}

pub(super) fn sync(
    game: Res<Game>,
    mut shown: Local<Option<(Board, Entity)>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let board = Board::current(&game);
    if shown.as_ref().map(|(key, _)| *key) == board {
        return;
    }
    if let Some((_, entity)) = shown.take() {
        commands.entity(entity).despawn();
    }
    let Some(board) = board else { return };
    let entity = commands
        .spawn((
            Name::new("Campaign objectives"),
            Mesh3d(meshes.add(overlay(board))),
            MeshMaterial3d(materials.add(StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                ..default()
            })),
            Transform::from_xyz(0., MAT_SURFACE_Y + 0.18, 0.),
            NotShadowCaster,
            NotShadowReceiver,
        ))
        .id();
    *shown = Some((board, entity));
}

#[derive(Default)]
struct Markings {
    vertices: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Markings {
    fn quad(&mut self, corners: [Vec2; 4], color: [f32; 4]) {
        for i in [0, 1, 2, 0, 2, 3] {
            let p = corners[i];
            self.vertices.push([p.x, 0., -p.y]);
            self.colors.push(color);
        }
    }

    fn rect(&mut self, x: f32, y: f32, right: f32, top: f32, color: [f32; 4]) {
        self.quad(
            [
                Vec2::new(x, y),
                Vec2::new(right, y),
                Vec2::new(right, top),
                Vec2::new(x, top),
            ],
            color,
        );
    }

    fn ring(&mut self, p: Vec2, r: f32, width: f32, ink: [f32; 4], dashed: bool) {
        const STEPS: usize = 96;
        let radial = |i| Vec2::from_angle(std::f32::consts::TAU * i as f32 / STEPS as f32);
        for i in 0..STEPS {
            if dashed && i % 4 == 3 {
                continue;
            }
            let (a, b) = (radial(i), radial(i + 1));
            self.quad(
                [
                    p + a * (r - width),
                    p + a * r,
                    p + b * r,
                    p + b * (r - width),
                ],
                ink,
            );
        }
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, ink: [f32; 4]) {
        let d = (b - a).normalize().perp() * width * 0.5;
        self.quad([a + d, b + d, b - d, a - d], ink);
    }

    fn target(&mut self, target: Target, done: bool, shielded: bool) {
        let (x, y) = target.center();
        let p = Vec2::new(mm(x), mm(y));
        let r = mm(target.radius());
        let dark = [0.004, 0.008, 0.016, 0.85];
        let ink = if done {
            [0.25, 1., 0.74, 0.85]
        } else if shielded {
            [0.24, 0.57, 0.87, 0.82]
        } else if target == Target::Bridge {
            [1., 0.08, 0.036, 1.]
        } else {
            [1., 0.54, 0.08, 1.]
        };
        self.ring(
            p,
            r,
            r,
            [ink[0], ink[1], ink[2], if done { 0.045 } else { 0.135 }],
            false,
        );
        self.ring(p, r + 2., 6., dark, false);
        self.ring(p, r + 1., 3., ink, shielded || done);
        if done && target == Target::Rescue {
            return;
        }
        self.ring(p, 34., 34., dark, false);
        self.ring(p, 32., 2.8, ink, false);
        if done {
            self.line(p + Vec2::new(-16., 0.), p + Vec2::new(-4., -12.), 5., ink);
            self.line(p + Vec2::new(-4., -12.), p + Vec2::new(17., 13.), 5., ink);
        } else if shielded {
            self.ring(p + Vec2::Y * 7., 11., 4.5, ink, false);
            self.rect(p.x - 15., p.y - 15., p.x + 15., p.y + 5., ink);
            self.rect(p.x - 2., p.y - 10., p.x + 2., p.y, dark);
        } else {
            if target == Target::Rescue {
                self.line(p - Vec2::X * 17., p + Vec2::X * 17., 9., ink);
                self.line(p - Vec2::Y * 17., p + Vec2::Y * 17., 9., ink);
            } else {
                self.ring(p, 13., 4., ink, false);
                self.ring(p, 5., 5., ink, false);
            }
            // One pip per required success.
            let n = f32::from(target.required());
            for i in 0..target.required() {
                let x = (f32::from(i) - (n - 1.) / 2.) * 15.;
                self.ring(p + Vec2::new(x, -45.), 7., 7., dark, false);
                self.ring(p + Vec2::new(x, -45.), 4.5, 4.5, ink, false);
            }
        }
    }
}

fn mm(um: i32) -> f32 {
    um as f32 / 1000.
}

fn overlay(board: Board) -> Mesh {
    let mut m = Markings::default();
    let edge = MAT_SIZE_MM / 2. - 2.;
    match board {
        Board::Yavin => trench(&mut m, edge),
        Board::Trilogy(zones) => {
            let dark = [0.004, 0.008, 0.016, 0.9];
            m.rect(-edge, -edge, edge, edge, [0.006, 0.012, 0.036, 0.43]);
            for z in zones {
                let p = Vec2::new(mm(z.x), mm(z.y));
                let r = mm(z.radius);
                let ink = if z.weight == 2 {
                    [1., 0.54, 0.06, 1.]
                } else {
                    [0.16, 0.85, 1., 1.]
                };
                m.ring(p, r, r, [ink[0], ink[1], ink[2], 0.14], false);
                m.ring(p, r + 2., 6., dark, false);
                m.ring(p, r + 1., 3., ink, false);
                if z.weight == 2 {
                    m.ring(p, r - 6., 2., ink, true);
                }
                m.ring(p, 18., 18., dark, false);
                for i in 0..z.weight {
                    let x = 14. * f32::from(i) - 7. * f32::from(z.weight - 1);
                    m.ring(p + Vec2::X * x, 5., 5., ink, false);
                }
            }
        }
        Board::Coruscant(carrier) => {
            let y = mm(campaign::EXTRACTION_Y);
            let ice = [0.1, 0.71, 1., 1.];
            m.rect(-edge, -edge, edge, edge, [0.009, 0.016, 0.04, 0.39]);
            m.rect(-edge, -edge, edge, y, [0., 0.28, 0.76, 0.28]);
            m.rect(-edge, y - 2., edge, y + 2., ice);
            for x in [-360., -180., 0., 180., 360.] {
                for gap in [0., 13.] {
                    let p = Vec2::new(x, y - 38. - gap);
                    for side in [-1., 1.] {
                        m.line(p, p + Vec2::new(side * 24., 13.), 5., ice);
                    }
                }
            }
            m.target(Target::Rescue, carrier.is_some(), false);
            if let Some((x, y)) = carrier {
                let p = Vec2::new(mm(x), mm(y));
                m.ring(p, 40., 6., [0.01, 0.02, 0.04, 0.9], false);
                m.ring(p, 39., 4., ice, true);
            }
        }
        Board::Endor {
            port,
            starboard,
            bridge,
        } => {
            m.rect(-edge, -edge, edge, edge, [0.01, 0.015, 0.035, 0.54]);
            for (target, down) in [(Target::Port, port), (Target::Starboard, starboard)] {
                m.target(target, down, false);
            }
            m.target(Target::Bridge, bridge, !port || !starboard);
        }
    }
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; m.vertices.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, m.colors)
}

fn trench(m: &mut Markings, edge: f32) {
    let w = mm(yavin::HALF_WIDTH);
    let (near, far) = (mm(yavin::MIN_Y), mm(yavin::MAX_Y));
    let port = Vec2::new(0., mm(yavin::PORT_Y));
    let amber = [1., 0.53, 0.065, 0.98];
    let ice = [0.26, 0.78, 1., 0.94];
    let red = [1., 0.08, 0.026, 0.98];
    let dark = [0.003, 0.009, 0.024, 0.95];
    // Keep silhouettes and base markings legible over the pale surface.
    m.rect(-edge, -edge, edge, edge, [0.008, 0.018, 0.041, 0.65]);
    m.rect(-w, -edge, w, edge, [0.002, 0.013, 0.029, 0.84]);
    m.rect(-w, near, w, far, [0.6, 0.24, 0.01, 0.31]);
    for sign in [-1., 1.] {
        let x = sign * w;
        m.rect(x, -edge, x + sign * 10., edge, dark);
        m.rect(x, -edge, x + sign * 2., edge, ice);
        m.rect(x, near, x + sign * 3., far, amber);
        m.rect(
            x + sign * 10.,
            0.,
            sign * edge,
            edge,
            [0.19, 0.013, 0.009, 0.24],
        );
        m.rect(
            x + sign * 10.,
            -1.,
            sign * edge,
            1.,
            [0.94, 0.12, 0.05, 0.80],
        );
        // Direction of travel remains clear after rotating the camera.
        for y in [-240., -220., -12., 8., near + 18., far - 32.] {
            m.quad(
                [
                    Vec2::new(0., y),
                    Vec2::new(sign * 22., y - 12.),
                    Vec2::new(sign * 22., y - 6.),
                    Vec2::new(0., y + 6.),
                ],
                if y < near { ice } else { amber },
            );
        }
        for y in [near, far] {
            m.rect(-w, y - 1.6, w, y + 1.6, amber);
            m.rect(
                x + sign * 4.,
                y,
                x + sign * 9.,
                y + if y == near { 22. } else { -22. },
                amber,
            );
        }
    }
    for (inner, outer, ink) in [
        (0., 34., dark),
        (29., 32., red),
        (21., 23., amber),
        (0., 9., red),
    ] {
        m.ring(port, outer, outer - inner, ink, false);
    }
}
