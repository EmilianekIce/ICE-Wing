//! The rack, free pieces and post-move overlay use the very same polygons
//! that the reducer uses for testing crossings.
use super::{BaseSize, COPIES, Game, KINDS, Kit, Measure, Pose, RANGE, Shape, template_shape};
use crate::coords::{core_mm_to_bevy, heading_deg_to_rotation};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::PrimitiveTopology,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use icewing_core::geometry::Move;

#[derive(Component)]
pub(crate) struct Piece(usize);

#[derive(Resource)]
pub(crate) struct Faces(Vec<(f32, Handle<StandardMaterial>)>);

#[derive(Default)]
pub(crate) struct Last {
    trace: Option<(Pose, Move, BaseSize)>,
    entity: Option<Entity>,
}

fn strip_length(shape: &Shape) -> f32 {
    shape
        .parts()
        .iter()
        .map(|q| {
            let p = q.points();
            let dx = (p[2].x + p[3].x - p[0].x - p[1].x) * 0.5;
            let dy = (p[2].y + p[3].y - p[0].y - p[1].y) * 0.5;
            dx.hypot(dy) as f32
        })
        .sum()
}

fn face(kind: usize, length: f32, font: &FontArc) -> Image {
    // Print in millimetres. UVs follow the centre line of the bend.
    const PX: usize = 4;
    const W: usize = 20 * PX;
    let h = (length * PX as f32).round() as usize;
    let accent = match kind {
        0..=4 => [119, 213, 249],
        5..=7 => [255, 170, 61],
        8..=10 => [101, 225, 190],
        _ => [236, 234, 212],
    };
    let digit = match kind {
        0..=4 => kind + 1,
        5..=7 => kind - 4,
        _ => kind - 7,
    };
    let mut data = Vec::with_capacity(W * h * 4);
    for y in 0..h {
        let along = (y as f32 + 0.5) / PX as f32;
        let end = along.min(length - along);
        let label = if kind == RANGE {
            ((along % 100.) - 50.).abs() < 10.
        } else {
            (along - length * 0.5).abs() < 10.
        };
        for x in 0..W {
            let side = (x.min(W - 1 - x) as f32 + 0.5) / PX as f32;
            let tick = ((along + 5.) % 10. - 5.).abs() < 0.55;
            let rgb = if side.min(end) < 0.72 {
                [8, 18, 30]
            } else if (1.0..2.2).contains(&side)
                || end < 3.
                || (kind == RANGE
                    && (((along + 50.) % 100. - 50.).abs() < 1.2 || (tick && side < 4.5)))
            {
                accent
            } else if side > 9.35 && !label {
                [234, 242, 245]
            } else if end < 7. && (3.4..4.6).contains(&side) {
                accent
            } else {
                [21, 40, 58]
            };
            data.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    let mut print = |n: usize, center: usize| {
        let f = font.as_scaled(PxScale::from(20. * PX as f32));
        let mut glyph = f.scaled_glyph(char::from_digit(n as u32, 10).unwrap());
        glyph.position = point(0., 0.);
        let Some(g) = font.outline_glyph(glyph) else {
            return;
        };
        let b = g.px_bounds();
        let ox = (W - b.width() as usize) / 2;
        let oy = center - b.height() as usize / 2;
        g.draw(|x, y, a| {
            let i = ((y as usize + oy) * W + x as usize + ox) * 4;
            for c in &mut data[i..i + 3] {
                *c = (*c as f32 * (1. - a) + 253. * a) as u8;
            }
        });
    };
    if kind == RANGE {
        for i in 1..=3 {
            print(i, h - (i * 100 - 50) * PX);
        }
    } else {
        print(digit, h / 2);
    }
    let mut image = Image::new(
        Extent3d {
            width: W as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    crate::media::add_mipmaps(&mut image);
    image
}

/// Extrude each strip without closing the seams between neighbouring quads.
/// The core winds left curves and straight pieces differently from right curves.
fn body(shape: &Shape) -> Mesh {
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut add = |corners: [Vec3; 4], uv: [[f32; 2]; 4]| {
        for i in [0, 1, 2, 0, 2, 3] {
            positions.push(corners[i].to_array());
            uvs.push(uv[i]);
        }
    };
    let n = shape.parts().len();
    for (i, q) in shape.parts().iter().enumerate() {
        let p = q.points();
        let at = |i: usize| core_mm_to_bevy(p[i].x as f32, p[i].y as f32, 1.35);
        let mut a = at(0);
        let mut b = at(1);
        let mut c = at(2);
        let mut d = at(3);
        if (b - a).cross(d - a).y < 0. {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut c, &mut d);
        }
        let v = 1. - i as f32 / n as f32;
        let w = 1. - (i + 1) as f32 / n as f32;
        let transverse = n == 1 && a.distance(b) > a.distance(d);
        let uv = if transverse {
            [[0., 0.], [0., 1.], [1., 1.], [1., 0.]]
        } else {
            [[0., v], [1., v], [1., w], [0., w]]
        };
        add([a, b, c, d], uv);
        let mut edge = |from: Vec3, to: Vec3| {
            let depth = Vec3::Y * 1.35;
            add([from, from - depth, to - depth, to], [[0., 0.]; 4]);
        };
        edge(b, c);
        edge(d, a);
        if i == 0 {
            edge(a, b);
        }
        if i + 1 == n {
            edge(c, d);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.compute_flat_normals();
    mesh
}

pub(crate) fn spawn(
    mut commands: Commands,
    kit: Res<Kit>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut faces = Vec::new();
    let font = font();
    for (kind, shape) in kit.0.iter().enumerate() {
        let length = strip_length(shape);
        let mesh = meshes.add(body(shape));
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(face(kind, length, &font))),
            unlit: true,
            ..default()
        });
        for slot in (kind..COPIES).step_by(KINDS) {
            commands.spawn((
                Piece(slot),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
        faces.push((length, material));
    }
    commands.insert_resource(Faces(faces));
}

fn font() -> FontArc {
    FontArc::try_from_slice(crate::ui2::theme::INTER_SEMIBOLD).expect("bundled Inter")
}

fn face_index(shape: &Shape, faces: &Faces) -> usize {
    let p = shape.parts()[0].points();
    let length = strip_length(shape).max((p[1].x - p[0].x).hypot(p[1].y - p[0].y) as f32);
    let kinds = match shape.parts().len() {
        1 => 0..5,
        8 => 8..11,
        _ => 5..8,
    };
    kinds
        .min_by(|&a, &b| {
            (faces.0[a].0 - length)
                .abs()
                .total_cmp(&(faces.0[b].0 - length).abs())
        })
        .unwrap()
}

pub(crate) fn sync(
    mut commands: Commands,
    game: Res<Game>,
    measure: Res<Measure>,
    faces: Res<Faces>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut last: Local<Last>,
    mut pieces: Query<(&Piece, &mut Transform, &mut Visibility)>,
) {
    let active = game.state().is_some();
    for (piece, mut transform, mut visibility) in &mut pieces {
        let (at, y) = measure.templates.location(piece.0);
        let tr = Transform::from_translation(core_mm_to_bevy(at.origin.x, at.origin.y, y))
            .with_rotation(heading_deg_to_rotation(at.degrees as f32));
        transform.set_if_neq(tr);
        visibility.set_if_neq(if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
    let shown = game.shown_template();
    if last.trace == shown {
        return;
    }
    last.trace = shown;
    if let Some(entity) = last.entity.take() {
        commands.entity(entity).despawn();
    }
    if let Some((from, movement, size)) = shown
        && let Ok(Some(shape)) = template_shape(from, movement, size)
    {
        let material = faces.0[face_index(&shape, &faces)].1.clone();
        last.entity = Some(
            commands
                .spawn((
                    Mesh3d(meshes.add(body(&shape))),
                    MeshMaterial3d(material),
                    Transform::from_xyz(0., 0.3, 0.),
                    NotShadowCaster,
                ))
                .id(),
        );
    }
}
