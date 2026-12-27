//! Zgodność talii uszkodzeń rdzenia (`icewing_core::state::DamageKind`, krok 12b.1) z danymi
//! paczki: fikstura `tests\fixtures\damage_deck.json` to kopia `pack\data\damage_deck.json`
//! (wynik `icewing-pack build-data`, 2026-12-02). Kolejność, tytuły i liczby kopii muszą się
//! zgadzać, bo rdzeń liczy pulę talii z `DamageKind::copies`, a interfejs bierze tekst karty
//! z paczki po tytule.

use icewing_core::state::DamageKind;
use icewing_data::DamageDeck;
use std::path::PathBuf;

fn fixture() -> DamageDeck {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/damage_deck.json");
    let text = std::fs::read_to_string(&path).expect("fikstura talii");
    serde_json::from_str(&text).expect("talia w formacie paczki")
}

#[test]
fn damage_deck_matches_core_kinds() {
    let deck = fixture();
    assert_eq!(deck.cards.len(), DamageKind::ALL.len());
    for (card, kind) in deck.cards.iter().zip(DamageKind::ALL) {
        assert_eq!(card.title, kind.title(), "{kind:?}");
        assert_eq!(card.amount, u32::from(kind.copies()), "{kind:?}");
    }
    assert_eq!(deck.cards.iter().map(|c| c.amount).sum::<u32>(), 33);
    for (i, kind) in DamageKind::ALL.iter().enumerate() {
        assert_eq!(kind.index(), i);
    }
}
