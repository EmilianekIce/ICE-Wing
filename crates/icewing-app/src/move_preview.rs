//! Podgląd wyrównania ruchu z akcji: jedyny podgląd pozycji przed ruchem w programie.
//!
//! Decyzja użytkownika (2026-11-29, PLAN.md krok 10b.4 i pytanie otwarte 22): "tylko przy
//! wyrównaniu, to aby był podgląd". Podgląd dostają ruchy, w których po wyborze kierunku gracz
//! wybiera wyrównanie przód / środek / tył: beczka, odsłonięcie bokiem, beczki StarVipera
//! i odsłonięcie Echo bokiem. Pozostałe ruchy z akcji i wszystko z tarczy są bez podglądu
//! i bez żadnego liczenia pozycji przed wykonaniem.
//!
//! Granicę pilnuje typ: [`AlignedMove`] powstaje wyłącznie z wariantów `ActionMove` z polem
//! `offset: RollOffset` ([`AlignedMove::from_action`]); innych ruchów nie da się w niego
//! zamienić, więc nie da się ich tu pokazać. Pozycja liczy się tym samym `resolve_move`
//! i tymi samymi przeszkodami (pozostałe statki) co reducer. Podgląd jest lokalny: przeciwnik
//! go nie widzi, nie trafia do logu ani do sieci.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig, GizmoLineJoint};
use bevy::prelude::*;
use icewing_core::geometry::{
    ActionMove, Direction, MoveKind, MoveResult, ObjectId, Pose, RollOffset, Slant, resolve_move,
};
use icewing_core::state::{GameId, GameState};

use crate::coords::pose_to_transform;
use crate::game::{Game, GameSet};
use crate::table::player_color;

/// Wysokość rysunku nad matą (mm): nad siatką maty, poniżej modeli statków.
const PREVIEW_Y: f32 = 3.4;
/// Kolor podglądu ruchu, który byłby zablokowany.
const BLOCKED: Color = Color::srgb(1.0, 0.12, 0.08);

/// Ruch z akcji z wyborem wyrównania, bez samego wyrównania (to jest osobno, w
/// [`AlignPreview`]). Budowany tylko z wariantów `ActionMove` mających pole `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AlignedMove {
    BarrelRoll {
        direction: Direction,
        length: u8,
    },
    Decloak {
        direction: Direction,
    },
    ViperRoll {
        direction: Direction,
        slant: Slant,
        length: u8,
    },
    ViperTurnRoll {
        direction: Direction,
        slant: Slant,
    },
    EchoDecloak {
        direction: Direction,
        slant: Slant,
    },
}

impl AlignedMove {
    /// Ruch z wyrównaniem i jego bieżące wyrównanie; `None` dla ruchu bez wyrównania.
    pub fn from_action(m: ActionMove) -> Option<(AlignedMove, RollOffset)> {
        use ActionMove as A;
        match m {
            A::BarrelRoll {
                direction,
                length,
                offset,
            } => Some((AlignedMove::BarrelRoll { direction, length }, offset)),
            A::Decloak { direction, offset } => Some((AlignedMove::Decloak { direction }, offset)),
            A::ViperRoll {
                direction,
                slant,
                length,
                offset,
            } => Some((
                AlignedMove::ViperRoll {
                    direction,
                    slant,
                    length,
                },
                offset,
            )),
            A::ViperTurnRoll {
                direction,
                slant,
                offset,
            } => Some((AlignedMove::ViperTurnRoll { direction, slant }, offset)),
            A::EchoDecloak {
                direction,
                slant,
                offset,
            } => Some((AlignedMove::EchoDecloak { direction, slant }, offset)),
            _ => None,
        }
    }

    /// Pełny ruch z akcji z wybranym wyrównaniem.
    pub fn with_offset(self, offset: RollOffset) -> ActionMove {
        use ActionMove as A;
        match self {
            AlignedMove::BarrelRoll { direction, length } => A::BarrelRoll {
                direction,
                length,
                offset,
            },
            AlignedMove::Decloak { direction } => A::Decloak { direction, offset },
            AlignedMove::ViperRoll {
                direction,
                slant,
                length,
            } => A::ViperRoll {
                direction,
                slant,
                length,
                offset,
            },
            AlignedMove::ViperTurnRoll { direction, slant } => A::ViperTurnRoll {
                direction,
                slant,
                offset,
            },
            AlignedMove::EchoDecloak { direction, slant } => A::EchoDecloak {
                direction,
                slant,
                offset,
            },
        }
    }
}

/// Podgląd wyrównania: statek, ruch i wybrane wyrównanie. Gaśnie po `Cancel`, zamknięciu
/// menu, wyborze innego statku albo zmianie `seq` (system `clear_stale_preview`).
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignPreview(pub Option<(ObjectId, AlignedMove, RollOffset)>);

/// Wynik ruchu z podglądu tak, jak policzyłby go reducer (`execute_move`): kolizje
/// ze statkami i przeszkodami. `None`: statku nie ma albo ruchu nie ma dla tej bazy.
pub fn preview_result(
    state: &GameState,
    ship: ObjectId,
    m: AlignedMove,
    offset: RollOffset,
) -> Option<MoveResult> {
    icewing_core::rules::resolve_ship_move(state, ship, m.with_offset(offset)).ok()
}

/// Poza rysowana w podglądzie i czy ruch byłby zablokowany. Zablokowany ruch zostawia statek
/// w miejscu, więc rysujemy pozycję, do której ruch prowadziłby bez przeszkody (tę, którą
/// reducer sprawdzi i odrzuci).
pub fn preview_pose(
    state: &GameState,
    ship: ObjectId,
    m: AlignedMove,
    offset: RollOffset,
) -> Option<(Pose, bool)> {
    let r = preview_result(state, ship, m, offset)?;
    if r.kind != MoveKind::Blocked {
        return Some((r.pose, false));
    }
    let s = state.ship(ship)?;
    let free = resolve_move(s.pose, m.with_offset(offset), s.size, &[]).ok()?;
    Some((free.pose, true))
}

/// Grupa linii podglądu: grubsza linia, zawsze nad matą i bazami.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct AlignGizmos;

/// Półprzezroczysta płytka bazy w pozycji z podglądu.
#[derive(Component)]
struct PreviewPlate;

#[derive(Resource)]
struct PlateMaterial(Handle<StandardMaterial>);

pub struct MovePreviewPlugin;

impl Plugin for MovePreviewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AlignPreview>()
            .insert_gizmo_config(
                AlignGizmos,
                GizmoConfig {
                    line: GizmoLineConfig {
                        width: 3.5,
                        joints: GizmoLineJoint::Miter,
                        ..default()
                    },
                    depth_bias: -0.5,
                    ..default()
                },
            )
            .add_systems(Startup, spawn_plate)
            .add_systems(
                Update,
                (clear_stale_preview, draw_preview).chain().after(GameSet),
            );
    }
}

fn spawn_plate(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.3),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    commands.insert_resource(PlateMaterial(material.clone()));
    // Płytka 1 x 1 mm skalowana do boku bazy.
    commands.spawn((
        Name::new("Podgląd wyrównania"),
        PreviewPlate,
        Mesh3d(meshes.add(Cuboid::new(1.0, 0.4, 1.0))),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
    ));
}

/// Stan gry (partia, `seq`) i podgląd widziane w poprzedniej klatce.
type SeenPreview = (Option<(GameId, u64)>, AlignPreview);

/// Podgląd gaśnie, gdy zmienił się stół (akcja poza czatem, inna partia) albo statku już nie
/// ma. Zdjęcie wyboru i wybór innego statku czyści go konsola statku (`ui2::console`).
///
/// Liczy się zmiana stanu po ustawieniu podglądu: podgląd ustawiony w tej samej klatce co nowy
/// wpis logu (kilka kroków skryptu w jednej klatce) przyjmuje bieżący stan stołu.
fn clear_stale_preview(
    game: Res<Game>,
    mut preview: ResMut<AlignPreview>,
    mut last: Local<Option<SeenPreview>>,
) {
    let key = game
        .state()
        .map(|s| (s.game_id, crate::game::table_revision(s)));
    let current = *preview;
    if current.0.is_some()
        && let Some((seen_key, seen)) = *last
        && seen == current
        && seen_key != key
    {
        preview.0 = None;
    }
    if let (Some((ship, ..)), Some(st)) = (preview.0, game.state())
        && st.ship(ship).is_none()
    {
        preview.0 = None;
    }
    if game.state().is_none() && preview.0.is_some() {
        preview.0 = None;
    }
    *last = Some((key, *preview));
}

/// Rysuje jeden obrys bazy w pozycji dla bieżącego wyrównania: kolor gracza, a dla ruchu
/// zablokowanego czerwony z krzyżykiem. Bez szablonu i bez pozostałych wyrównań.
fn draw_preview(
    game: Res<Game>,
    preview: Res<AlignPreview>,
    material: Res<PlateMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut plate: Query<(&mut Transform, &mut Visibility), With<PreviewPlate>>,
    mut gizmos: Gizmos<AlignGizmos>,
) {
    let Ok((mut transform, mut vis)) = plate.single_mut() else {
        return;
    };
    let shown = preview.0.and_then(|(ship, m, offset)| {
        let st = game.state()?;
        let s = st.ship(ship)?;
        let (pose, blocked) = preview_pose(st, ship, m, offset)?;
        Some((s.owner, s.size.mm() as f32, pose, blocked))
    });
    let Some((owner, side, pose, blocked)) = shown else {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let color = if blocked {
        BLOCKED
    } else {
        player_color(owner.index() + 1).lighter(0.25)
    };
    let base = plate_transform(pose, side);
    *transform = base;
    if *vis != Visibility::Visible {
        *vis = Visibility::Visible;
    }
    if let Some(mut mat) = materials.get_mut(&material.0) {
        let want = color.with_alpha(0.28);
        if mat.base_color != want {
            mat.base_color = want;
        }
    }
    draw_outline(&mut gizmos, pose, side, color, blocked);
}

/// Płytka bazy: środek w pozie, wysokość nad matą, skala do boku bazy.
fn plate_transform(pose: Pose, side: f32) -> Transform {
    let t = pose_to_transform(pose.x, pose.y, pose.heading);
    Transform {
        translation: t.translation + Vec3::Y * (PREVIEW_Y - 0.2),
        rotation: t.rotation,
        scale: Vec3::new(side, 1.0, side),
    }
}

/// Obrys bazy, znacznik przodu i (dla ruchu zablokowanego) krzyżyk.
fn draw_outline(
    gizmos: &mut Gizmos<AlignGizmos>,
    pose: Pose,
    side: f32,
    color: Color,
    blocked: bool,
) {
    let t = pose_to_transform(pose.x, pose.y, pose.heading);
    let half = side / 2.0;
    let at = |x: f32, z: f32| t.translation + t.rotation * Vec3::new(x, PREVIEW_Y, z);
    let corners = [
        at(-half, -half),
        at(half, -half),
        at(half, half),
        at(-half, half),
    ];
    gizmos.linestrip(
        [corners[0], corners[1], corners[2], corners[3], corners[0]],
        color,
    );
    // Przód bazy (lokalne -Z): krótsza linia równoległa do przedniej krawędzi.
    let inset = (side * 0.12).min(6.0);
    gizmos.line(
        at(-half * 0.6, -half + inset),
        at(half * 0.6, -half + inset),
        color,
    );
    if blocked {
        gizmos.line(corners[0], corners[2], color);
        gizmos.line(corners[1], corners[3], color);
    }
}

#[cfg(test)]
mod tests {
    use icewing_core::action::Action;
    use icewing_core::geometry::{BaseSize, Move, parse_code};
    use icewing_core::reducer::apply;
    use icewing_core::state::{GameId, PlayerId};

    use super::*;

    fn state_with(ships: &[(PlayerId, Pose)]) -> GameState {
        let mut st = GameState::new(GameId([3; 16]));
        for (owner, pose) in ships {
            apply(
                &mut st,
                *owner,
                &Action::SpawnTestShip {
                    owner: *owner,
                    size: BaseSize::Small,
                    pose: *pose,
                    name: "Kestrel".into(),
                },
            )
            .unwrap();
        }
        st
    }

    fn aligned(code: &str) -> (AlignedMove, RollOffset) {
        match parse_code(code) {
            Ok(Move::Action(a)) => AlignedMove::from_action(a).unwrap_or_else(|| panic!("{code}")),
            other => panic!("{code}: {other:?}"),
        }
    }

    /// Dla każdej z 6 beczek (lewo/prawo x przód/środek/tył) poza z podglądu równa się pozie
    /// statku po wykonaniu tego samego ruchu przez reducer.
    #[test]
    fn preview_pose_equals_executed_roll_for_all_six_variants() {
        for code in ["rl1", "rl2", "rl3", "rr1", "rr2", "rr3"] {
            let mut st = state_with(&[(PlayerId::Host, Pose::new(0, 0, 30_000))]);
            let (m, offset) = aligned(code);
            let preview = preview_result(&st, 1, m, offset).unwrap();
            assert_eq!(preview.kind, MoveKind::Full, "{code}");
            apply(
                &mut st,
                PlayerId::Host,
                &Action::ExecuteActionMove {
                    ship: 1,
                    action_move: m.with_offset(offset),
                },
            )
            .unwrap();
            assert_eq!(st.ships[&1].pose, preview.pose, "{code}");
            assert_ne!(preview.pose, Pose::new(0, 0, 30_000), "{code}");
        }
    }

    #[test]
    fn neighbour_blocks_the_preview_like_the_reducer() {
        // Sąsiad 45 mm w prawo: beczka w prawo na niego wjeżdża.
        let mut st = state_with(&[
            (PlayerId::Host, Pose::new(0, 0, 0)),
            (PlayerId::Guest, Pose::new(85_000, 0, 0)),
        ]);
        let (m, offset) = aligned("rr2");
        let preview = preview_result(&st, 1, m, offset).unwrap();
        assert_eq!(preview.kind, MoveKind::Blocked);
        apply(
            &mut st,
            PlayerId::Host,
            &Action::ExecuteActionMove {
                ship: 1,
                action_move: m.with_offset(offset),
            },
        )
        .unwrap();
        assert_eq!(st.ships[&1].pose, preview.pose);
        // W lewo wolne.
        let (m, offset) = aligned("rl2");
        assert_eq!(
            preview_result(&st, 1, m, offset).unwrap().kind,
            MoveKind::Full
        );
    }

    #[test]
    fn only_moves_with_alignment_convert() {
        for code in ["rl1", "r2r3", "cl2", "vlf1", "vtrb3", "elf2"] {
            let (m, offset) = aligned(code);
            let Ok(Move::Action(a)) = parse_code(code) else {
                panic!("{code}");
            };
            assert_eq!(m.with_offset(offset), a, "{code}");
        }
        for code in ["s1b", "bl1b", "tr1b", "a1", "cs", "esl", "s2", "k4", "bl3s"] {
            match parse_code(code) {
                Ok(Move::Action(a)) => {
                    assert!(AlignedMove::from_action(a).is_none(), "{code}");
                }
                Ok(_) => {}
                Err(e) => panic!("{code}: {e:?}"),
            }
        }
    }
}
