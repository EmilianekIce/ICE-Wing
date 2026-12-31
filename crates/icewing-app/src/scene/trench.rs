//! Mission markings belong to the table, including replays. A single
//! translucent mesh leaves both the user's mat and the normal range tools intact.
use super::{
    Game, MAT_SIZE_MM, MAT_SURFACE_Y, NotShadowCaster, NotShadowReceiver, RenderAssetUsages,
};
use bevy::prelude::*;
use icewing_core::rules::mission::{Scenario, yavin};

pub(super) fn active(game: &Game) -> bool {
    game.state()
        .is_some_and(|s| s.mission.scenario == Scenario::Yavin)
}

pub(super) fn sync(
    game: Res<Game>,
    mut shown: Local<Option<Entity>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !active(&game) {
        if let Some(entity) = shown.take() {
            commands.entity(entity).despawn();
        }
    } else if shown.is_none() {
        *shown = Some(
            commands
                .spawn((
                    Name::new("Yavin · trench and exhaust port"),
                    Mesh3d(meshes.add(overlay())),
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
                .id(),
        );
    }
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
}

fn overlay() -> Mesh {
    let mut m = Markings::default();
    let mm = |um: i32| um as f32 / 1000.;
    let edge = MAT_SIZE_MM / 2. - 2.;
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
        for i in 0..64 {
            let radial = |i| Vec2::from_angle(std::f32::consts::TAU * i as f32 / 64.);
            let (a, b) = (radial(i), radial(i + 1));
            m.quad(
                [
                    port + a * inner,
                    port + a * outer,
                    port + b * outer,
                    port + b * inner,
                ],
                ink,
            );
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
