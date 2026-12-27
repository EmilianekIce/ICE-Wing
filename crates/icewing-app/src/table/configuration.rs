//! Siatki konfiguracji. Spawner i CompositeBase w modzie pokazują część
//! Config o numerze odpowiadającym Config.States w ShipDb. W paczce
//! model.glb zawiera stan 1, a state1.glb zawiera stan 2.

use bevy::prelude::*;
use icewing_core::{geometry::ObjectId, squad::ShipCard, state::Ship};

use super::{Still, TableClock};
use crate::{game::Game, pack::Pack};

mod joints;

#[derive(Component)]
pub(super) struct Variant {
    pub(super) ship: ObjectId,
    default: Handle<Mesh>,
    pub(super) alternate: Handle<Mesh>,
    pub(super) phase: Option<f32>,
    rig: Option<joints::Rig>,
}

/// (Indeks karty, czy drugi stan modelu odpowiada stronie B).
/// Nazwy stron porównuje docs/scripts/audit-ship-models.py. Przy skrzydłach
/// X/B/U strona A jest zamknięta, a pierwsza siatka ma skrzydła otwarte.
fn configuration(card: &ShipCard) -> Option<(u8, bool)> {
    let (key, second_on_b) = match card.ship.xws.as_str() {
        "t65xwing" => ("servomotorsfoils", false),
        "t70xwing" => ("integratedsfoils", false),
        "asf01bwing" => ("stabilizedsfoils", false),
        "ut60duwing" => ("pivotwing", false),
        "gauntletfighter" => ("swivelwing", true),
        "hmpdroidgunship" => ("repulsorliftstabilizers", true),
        "hyenaclassdroidbomber" => ("landingstruts", true),
        "vultureclassdroidfighter" => ("grapplingstruts", true),
        _ => return None,
    };
    let slot = card
        .upgrades
        .iter()
        .position(|u| u.dual && u.slot == "Configuration" && u.card.xws == key)?;
    Some((u8::try_from(slot).ok()?, second_on_b))
}

pub(super) fn uses_alternate(ship: &Ship) -> bool {
    ship.card
        .as_ref()
        .and_then(configuration)
        .is_some_and(|(slot, on_b)| ship.flipped.contains(&slot) == on_b)
}

pub(super) fn load(
    id: ObjectId,
    ship: &Ship,
    pack: &Pack,
    server: &AssetServer,
    default: &Handle<Mesh>,
) -> Option<Variant> {
    let card = ship.card.as_ref()?;
    configuration(card)?;
    let media = pack.media.as_ref()?;
    let path = media
        .ships
        .get(pack.ship_key(&card.ship.xws))?
        .states
        .first()?;
    if !pack.file_exists(path) {
        return None;
    }
    let alternate = server.load(
        GltfAssetLabel::Primitive {
            mesh: 0,
            primitive: 0,
        }
        .from_asset(path.clone()),
    );
    Some(Variant {
        ship: id,
        default: default.clone(),
        alternate,
        phase: None,
        rig: None,
    })
}

/// Stała prędkość zegara serwomechanizmu. Właściwe przyspieszenie i
/// wyhamowanie liczymy oddzielnie na każdym przegubie. Zmiana kierunku
/// w połowie ruchu (Undo) nie resetuje bieżącego położenia części.
fn phase(previous: Option<f32>, alternate: bool, dt: f32, instant: bool, frame: Still) -> f32 {
    if let Still::Config(t) = frame {
        return t;
    }
    let target = if alternate { 1. } else { 0. };
    match previous {
        Some(t) if !instant => (t + (target - t).clamp(-dt, dt)).clamp(0., 1.),
        _ => target,
    }
}

/// Wybór po potwierdzonym stanie karty, również przy wznawianiu i cofaniu.
/// Siatka robocza jest własnością pojedynczej figurki tylko na czas ruchu.
/// Na końcu zawsze wraca oryginał. Nadruk, malowanie i lot pozostają.
pub(super) fn sync(
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut hulls: Query<(&mut Variant, &mut Mesh3d)>,
    time: Res<Time>,
    clock: TableClock,
    still: Res<Still>,
) {
    let Some(state) = game.state() else { return };
    for (mut variant, mut body) in &mut hulls {
        let Some(ship) = state.ship(variant.ship) else {
            continue;
        };
        let Some(card) = &ship.card else { continue };
        if !meshes.contains(&variant.default) || !meshes.contains(&variant.alternate) {
            continue;
        }
        let xws = card.ship.xws.as_str();
        let seconds = match xws {
            "t65xwing" | "t70xwing" => 0.48,
            "hyenaclassdroidbomber" | "vultureclassdroidfighter" => 0.85,
            _ => 0.7,
        };
        let alternate = uses_alternate(ship);
        let mut t = phase(
            variant.phase,
            alternate,
            time.delta_secs() / seconds,
            clock.instant(),
            *still,
        );
        if variant.phase == Some(t) {
            continue;
        }
        variant.phase = Some(t);
        if t > 0. && t < 1. {
            if variant.rig.is_none() {
                variant.rig =
                    joints::Rig::new(xws, &variant.default, &variant.alternate, &mut meshes);
            }
            if let Some(rig) = &variant.rig {
                rig.pose(t, &mut meshes);
                if body.0 != rig.mesh {
                    body.0 = rig.mesh.clone();
                }
                continue;
            }
            // Obca topologia w innej paczce. Bez ponawiania analizy
            // wszystkich trójkątów w każdej klatce.
            if !matches!(*still, Still::Config(_)) {
                t = if alternate { 1. } else { 0. };
                variant.phase = Some(t);
            }
        }
        variant.rig = None;
        let target = if t >= 0.5 {
            &variant.alternate
        } else {
            &variant.default
        };
        if body.0 != *target {
            body.0 = target.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        Action, GameState,
        geometry::{BaseSize, Pose},
        reducer::apply,
        state::PlayerId,
    };

    fn craft() -> Ship {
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
        st.ships.remove(&1).unwrap()
    }

    fn equipped(ship: &str, upgrade: &str) -> Ship {
        let mut s = craft();
        let mut c = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
        c.ship.xws = ship.into();
        let other: icewing_core::squad::UpgradeCard = ron::from_str(
            r#"(card:(xws:"other",name:"Other"),slot:"Configuration",points:0,charges:0,dual:true)"#
        ).unwrap();
        let mut config = other.clone();
        config.card.xws = upgrade.into();
        c.upgrades = vec![other, config];
        s.card = Some(c);
        s
    }

    #[test]
    fn selected_mesh_tracks_only_the_matching_card_and_restores_after_undo() {
        for (ship, key, initial) in [
            ("t65xwing", "servomotorsfoils", true),
            ("t70xwing", "integratedsfoils", true),
            ("asf01bwing", "stabilizedsfoils", true),
            ("ut60duwing", "pivotwing", true),
            ("gauntletfighter", "swivelwing", false),
            ("hmpdroidgunship", "repulsorliftstabilizers", false),
            ("hyenaclassdroidbomber", "landingstruts", false),
            ("vultureclassdroidfighter", "grapplingstruts", false),
        ] {
            let mut s = equipped(ship, key);
            assert_eq!(uses_alternate(&s), initial);
            s.flipped.insert(0);
            assert_eq!(uses_alternate(&s), initial);
            s.flipped.insert(1);
            assert_eq!(uses_alternate(&s), !initial);
            s.flipped.remove(&1);
            assert_eq!(uses_alternate(&s), initial);
            s.card.as_mut().unwrap().upgrades.clear();
            assert!(!uses_alternate(&s));
        }
    }

    #[test]
    fn other_configurations_do_not_add_hyperspace_rings() {
        for ship in [
            "delta7aethersprite",
            "delta7baethersprite",
            "eta2actis",
            "nimbusclassvwing",
        ] {
            let mut s = equipped(ship, "servomotorsfoils");
            assert!(!uses_alternate(&s));
            s.flipped.insert(1);
            assert!(!uses_alternate(&s));
        }
        assert!(!uses_alternate(&equipped("t65xwing", "integratedsfoils")));
    }

    #[test]
    fn resumed_ship_is_already_set_and_undo_reverses_the_current_motion() {
        let start = phase(None, true, 0.1, false, Still::None);
        assert_eq!(start, 1.);
        let closing = phase(Some(start), false, 0.375, false, Still::None);
        assert_eq!(closing, 0.625);
        assert_eq!(phase(Some(closing), true, 0.125, false, Still::None), 0.75);
        assert_eq!(phase(Some(closing), false, 0., true, Still::None), 0.);
        assert_eq!(
            phase(Some(closing), false, 0., true, Still::Config(0.9)),
            0.9
        );
    }
}
