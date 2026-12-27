//! Wczytanie syntetycznej paczki (`tests\fixtures\pack`, wymyślone nazwy kart).
//! Fikstura powstaje poleceniem `icewing-pack build-data` z `crates\icewing-pack\tests\fixtures`.

use icewing_data::{
    BaseSize, Bearing, Cost, Difficulty, LoadError, PackData, data_files, data_hash,
};
use std::path::{Path, PathBuf};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack")
}

#[test]
fn loads_fixture() {
    let pack = PackData::load(&fixture()).expect("fikstura się wczytuje");
    assert_eq!(pack.manifest.format, icewing_data::PACK_FORMAT);
    assert_eq!(pack.ships.len(), 1);
    assert_eq!(pack.pilots.len(), 4);
    assert_eq!(pack.upgrades.len(), 3);
    assert_eq!(pack.conditions.len(), 1);
    assert_eq!(
        pack.damage_deck.cards.iter().map(|c| c.amount).sum::<u32>(),
        3
    );
    assert_eq!(pack.factions[0].xws, "rebelalliance");

    let ship = pack.ship("testwing").unwrap();
    assert_eq!(ship.size, BaseSize::Small);
    assert_eq!((ship.hull, ship.shields, ship.agility), (3, 1, 3));
    let first = ship.dial[0];
    assert_eq!(
        (first.speed, first.bearing, first.difficulty),
        (1, Bearing::BankLeft, Difficulty::Blue)
    );
    assert!(ship.dial.iter().any(|d| d.bearing == Bearing::Koiogran));

    let ace = pack.pilot("aceone").unwrap();
    assert_eq!(ace.initiative, 5);
    assert_eq!(ace.force.as_ref().unwrap().side, ["light"]);
    assert!(pack.pilot("brak").is_none());
    assert!(pack.upgrade("spinvane").unwrap().dual);
    assert!(pack.condition("markedtarget").is_some());

    assert_eq!(pack.rulesets.default, "XWA");
    let xwa = pack.points_set(None).unwrap();
    assert_eq!(xwa.pilots["aceone"].cost, 6);
    assert_eq!(xwa.pilots["aceone"].loadout, Some(12));
    let amg = pack.points_set(Some("AMG")).unwrap();
    assert_eq!(amg.upgrades["boostcoil"].cost, Cost::Fixed(2));
    let x2po = pack.points_set(Some("X2PO")).unwrap();
    match &x2po.upgrades["boostcoil"].cost {
        Cost::Variable { variable, values } => {
            assert_eq!(variable, "agility");
            assert_eq!(values["3"], 4);
        }
        other => panic!("oczekiwany koszt zmienny: {other:?}"),
    }
}

#[test]
fn data_hash_is_deterministic_and_matches_manifest() {
    let data = fixture().join("data");
    let a = data_hash(&data).unwrap();
    let b = data_hash(&data).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 64);
    let pack = PackData::load(&fixture()).unwrap();
    assert_eq!(pack.manifest.data_hash, a);
    let files = data_files(&data).unwrap();
    assert!(files.contains(&"points/XWA.json".to_string()));
    let mut sorted = files.clone();
    sorted.sort();
    assert_eq!(files, sorted);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}

#[test]
fn changed_data_is_rejected() {
    let tmp = std::env::temp_dir().join(format!("icewing-data-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_dir(&fixture(), &tmp);
    let path = tmp.join("data/conditions.json");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text = text.replace("Invented condition.", "Changed condition.");
    std::fs::write(&path, text).unwrap();
    let err = PackData::load(&tmp).unwrap_err();
    assert!(matches!(err, LoadError::HashMismatch { .. }), "{err}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn media_index_is_optional_and_resolves_textures() {
    use icewing_data::{MediaIndex, ShipMedia};
    use std::collections::BTreeMap;
    assert_eq!(MediaIndex::load(&fixture()).unwrap(), None);
    assert!(PackData::load(&fixture()).unwrap().manifest.media.is_none());

    let mut idx = MediaIndex {
        format: icewing_data::MEDIA_FORMAT,
        ..Default::default()
    };
    idx.ships.insert(
        "testwing".into(),
        ShipMedia {
            model: "media/ships/testwing/model.glb".into(),
            states: vec![],
            textures: BTreeMap::from([
                ("red".into(), "media/ships/testwing/tex/red.jpg".into()),
                (
                    "standard".into(),
                    "media/ships/testwing/tex/standard.jpg".into(),
                ),
            ]),
            default_texture: Some("standard".into()),
        },
    );
    idx.cards.insert(
        "pilots".into(),
        BTreeMap::from([("aceone".into(), "media/cards/pilots/aceone.png".into())]),
    );
    assert_eq!(
        idx.texture_for("testwing", Some("red")),
        Some("media/ships/testwing/tex/red.jpg")
    );
    assert_eq!(
        idx.texture_for("testwing", Some("brak")),
        Some("media/ships/testwing/tex/standard.jpg")
    );
    assert_eq!(idx.texture_for("inny", None), None);
    assert_eq!(
        idx.card("pilots", "aceone"),
        Some("media/cards/pilots/aceone.png")
    );
    assert_eq!(idx.card("upgrades", "aceone"), None);

    // Zapis i odczyt z folderu paczki.
    let tmp = std::env::temp_dir().join(format!("icewing-media-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("media")).unwrap();
    std::fs::write(
        tmp.join(icewing_data::MEDIA_INDEX_FILE),
        serde_json::to_string(&idx).unwrap(),
    )
    .unwrap();
    assert_eq!(MediaIndex::load(&tmp).unwrap(), Some(idx));
    let _ = std::fs::remove_dir_all(&tmp);
}
