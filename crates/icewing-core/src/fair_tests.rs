//! Testy uczciwej losowości (`cargo test -p icewing-core fair`).

use crate::action::{Action, ActionError, Event, MAX_DICE};
use crate::fair::{
    Drawn, RollStream, SECRET_FORMAT, Secrets, SecretsError, contribute, dial_commit, draw,
};
use crate::geometry::{BaseSize, Direction, Maneuver, ObjectId, Pose};
use crate::log::{apply_entry, execute};
use crate::state::{
    DieColor, DieFace, GameId, GameState, PlayerId, RollOutcome, RollSpec, Secret32, state_hash,
};

const GAME: GameId = GameId([0x5E; 16]);
const HOST: PlayerId = PlayerId::Host;
const GUEST: PlayerId = PlayerId::Guest;

/// Deterministyczne "losowe" 32 bajty do testów.
fn secret(i: u64) -> Secret32 {
    *blake3::hash(&i.to_le_bytes()).as_bytes()
}

/// Host i gość: host wykonuje akcje jak sekwencer, gość stosuje wpisy przez `apply_entry`.
struct Pair {
    host: GameState,
    guest: GameState,
}

impl Pair {
    fn new() -> Self {
        Self {
            host: GameState::new(GAME),
            guest: GameState::new(GAME),
        }
    }

    /// Akcja poprawna: zdarzenia u obu stron są te same, hashe równe.
    fn ok(&mut self, actor: PlayerId, action: Action) -> Vec<Event> {
        let (entry, events) = execute(&mut self.host, actor, action).expect("akcja poprawna");
        let guest_events = apply_entry(&mut self.guest, &entry).expect("wpis u gościa");
        assert_eq!(events, guest_events);
        assert_eq!(state_hash(&self.host), state_hash(&self.guest));
        events
    }

    /// Akcja odrzucona z błędem `err`; stan bez zmian.
    fn reject(&mut self, actor: PlayerId, action: Action, err: ActionError) {
        let before = state_hash(&self.host);
        assert_eq!(
            execute(&mut self.host, actor, action.clone()).map(|_| ()),
            Err(err),
            "{action:?}"
        );
        assert_eq!(state_hash(&self.host), before);
    }

    fn spawn(&mut self, owner: PlayerId) -> ObjectId {
        let ev = self.ok(
            owner,
            Action::SpawnTestShip {
                owner,
                size: BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "x".into(),
            },
        );
        match ev[..] {
            [Event::ShipSpawned { ship, .. }] => ship,
            _ => panic!("{ev:?}"),
        }
    }

    /// Rzut przez trzy kroki; zwraca identyfikator i zdarzenia ujawnienia.
    fn roll(
        &mut self,
        who: PlayerId,
        secrets: &mut Secrets,
        spec: RollSpec,
        n: u64,
    ) -> (u32, Vec<Event>) {
        let ev = self.ok(who, secrets.commit_roll(spec, secret(n)));
        let [Event::RollCommitted { roll, .. }] = ev[..] else {
            panic!("{ev:?}")
        };
        self.ok(who.opponent(), contribute(roll, secret(n + 1_000_000)));
        let reveal = secrets.reveal_roll(&self.host, roll).expect("sekret rzutu");
        (roll, self.ok(who, reveal))
    }
}

#[test]
fn fair_chacha_stream_matches_rfc_test_vectors() {
    // RFC 7539, A.1: klucz zerowy, nonce zerowy; blok 0 i blok 1.
    let mut s = RollStream::new([0; 32]);
    let bytes: Vec<u8> = (0..128).map(|_| s.next_byte()).collect();
    assert_eq!(
        bytes[..16],
        [
            0x76, 0xb8, 0xe0, 0xad, 0xa0, 0xf1, 0x3d, 0x90, 0x40, 0x5d, 0x6a, 0xe5, 0x53, 0x86,
            0xbd, 0x28
        ]
    );
    assert_eq!(
        bytes[64..80],
        [
            0x9f, 0x07, 0xe7, 0xbe, 0x55, 0x51, 0x38, 0x7a, 0x98, 0xba, 0x97, 0x7c, 0x73, 0x2d,
            0x08, 0x0d
        ]
    );
    // `next_u32` to kolejne 4 bajty LE tego samego strumienia.
    let mut s = RollStream::new([0; 32]);
    assert_eq!(s.next_byte(), 0x76);
    assert_eq!(s.next_u32(), u32::from_le_bytes([0xb8, 0xe0, 0xad, 0xa0]));
}

#[test]
fn fair_full_protocol_gives_same_faces_on_both_sides() {
    let mut p = Pair::new();
    let mut host_secrets = Secrets::new(GAME);
    let mut guest_secrets = Secrets::new(GAME);
    let hs = p.spawn(HOST);
    let gs = p.spawn(GUEST);

    // Tarcze: commit, zmiana zdania, reveal.
    let bank = Maneuver::bank(Direction::Left, 2);
    p.ok(
        HOST,
        host_secrets.commit_dial(hs, Maneuver::straight(3), secret(1)),
    );
    p.ok(HOST, host_secrets.commit_dial(hs, bank, secret(2)));
    p.ok(
        GUEST,
        guest_secrets.commit_dial(gs, Maneuver::turn(Direction::Right, 1), secret(3)),
    );
    assert_eq!(guest_secrets.reveal_dial(&p.host, hs), None, "cudza tarcza");
    let ev = p.ok(HOST, host_secrets.reveal_dial(&p.host, hs).unwrap());
    assert_eq!(
        ev,
        [Event::DialRevealed {
            ship: hs,
            maneuver: bank
        }]
    );
    assert_eq!(p.guest.dials[&hs].revealed, Some(bank));
    assert_eq!(p.guest.dials[&gs].revealed, None);

    // Rzut ataku gościa, rzut obrony hosta.
    let spec = RollSpec::Dice {
        color: DieColor::Red,
        count: 4,
    };
    let (attack, ev) = p.roll(GUEST, &mut guest_secrets, spec, 10);
    let [Event::DiceRolled { ref faces, .. }] = ev[..] else {
        panic!("{ev:?}")
    };
    assert_eq!(faces.len(), 4);
    assert!(faces.iter().all(|f| DieColor::Red.has_face(*f)));
    let (defense, _) = p.roll(
        HOST,
        &mut host_secrets,
        RollSpec::Dice {
            color: DieColor::Green,
            count: 3,
        },
        20,
    );
    assert_eq!((attack, defense), (1, 2));
    assert_eq!(p.host.next_roll, 3);
    assert!(p.host.rolls.is_empty());

    // Wynik u obu stron jest równy i zgodny z niezależnym wyliczeniem.
    let expected = draw(
        GAME,
        attack,
        &spec_dice(DieColor::Red, 4),
        DieColor::Red,
        &secret(10),
        &secret(1_000_010),
    );
    let Drawn::Faces(expected) = expected else {
        panic!()
    };
    assert_eq!(faces, &expected);
    assert_eq!(p.host.roll_results, p.guest.roll_results);

    // Przerzut kości 1 i 3 ataku: zmieniają się tylko one.
    let before = dice_of(&p.host, attack);
    let (_, ev) = p.roll(
        GUEST,
        &mut guest_secrets,
        RollSpec::Reroll {
            of: attack,
            dice: vec![1, 3],
        },
        30,
    );
    let [Event::DiceRerolled { ref faces, of, .. }] = ev[..] else {
        panic!("{ev:?}")
    };
    assert_eq!(of, attack);
    let after = dice_of(&p.host, attack);
    assert_eq!((after[0], after[2]), (before[0], before[2]));
    assert_eq!((after[1], after[3]), (faces[0], faces[1]));

    // Ręczna zmiana ścianki (dowolny gracz).
    p.ok(
        HOST,
        Action::SetDieFace {
            roll: attack,
            die: 0,
            face: DieFace::Crit,
        },
    );
    assert_eq!(dice_of(&p.guest, attack)[0], DieFace::Crit);

    // Losowanie indeksu (pod talię uszkodzeń).
    let (_, ev) = p.roll(HOST, &mut host_secrets, RollSpec::Index { n: 33 }, 40);
    let [Event::IndexDrawn { n: 33, value, .. }] = ev[..] else {
        panic!("{ev:?}")
    };
    assert!(value < 33);

    // Sekrety po ujawnieniu można wyczyścić; tarcza gościa jest jeszcze zakryta. Sekret
    // odsłoniętej tarczy hosta zostaje, dopóki ona leży (cofnięcie odsłonięcia), a sekret
    // zastąpionej zakrytej znika.
    guest_secrets.prune(&p.host);
    assert!(guest_secrets.rolls.is_empty());
    assert_eq!(guest_secrets.dials.len(), 1);
    host_secrets.prune(&p.host);
    assert!(host_secrets.rolls.is_empty());
    assert_eq!(host_secrets.dials.len(), 1);
    assert_eq!(
        host_secrets.dials.values().next().map(|s| s.maneuver),
        Some(bank)
    );
}

fn spec_dice(color: DieColor, count: u8) -> RollSpec {
    RollSpec::Dice { color, count }
}

fn dice_of(s: &GameState, roll: u32) -> Vec<DieFace> {
    match &s.roll_results[&roll].outcome {
        RollOutcome::Dice { faces, .. } => faces.clone(),
        o => panic!("{o:?}"),
    }
}

#[test]
fn fair_dial_reveal_must_match_commit() {
    let mut p = Pair::new();
    let mut sec = Secrets::new(GAME);
    let ship = p.spawn(HOST);
    let m = Maneuver::turn(Direction::Right, 2);
    let nonce = secret(7);

    // Odsłonięcie bez commitu, commit cudzego statku.
    p.reject(
        HOST,
        Action::DialReveal {
            ship,
            maneuver: m,
            nonce,
        },
        ActionError::NoDial(ship),
    );
    p.reject(
        GUEST,
        Action::DialCommit {
            ship,
            commit: dial_commit(&m, &nonce),
        },
        ActionError::NotOwner(ship),
    );
    p.reject(
        HOST,
        Action::DialCommit {
            ship: 99,
            commit: [0; 32],
        },
        ActionError::UnknownObject(99),
    );

    p.ok(HOST, sec.commit_dial(ship, m, nonce));
    // Inny manewr, inny nonce, lustrzany manewr: odrzucone.
    for (maneuver, nonce) in [
        (Maneuver::straight(2), nonce),
        (m, secret(8)),
        (m.mirrored(), nonce),
    ] {
        p.reject(
            HOST,
            Action::DialReveal {
                ship,
                maneuver,
                nonce,
            },
            ActionError::DialMismatch(ship),
        );
    }
    // Poprawna tarcza, ale odsłania przeciwnik.
    p.reject(
        GUEST,
        Action::DialReveal {
            ship,
            maneuver: m,
            nonce,
        },
        ActionError::NotOwner(ship),
    );
    let reveal = sec.reveal_dial(&p.host, ship).unwrap();
    p.ok(HOST, reveal.clone());
    p.reject(HOST, reveal, ActionError::DialAlreadyRevealed(ship));
    assert_eq!(sec.reveal_dial(&p.host, ship), None);
    // Nowy commit znów zakrywa tarczę.
    p.ok(
        HOST,
        sec.commit_dial(ship, Maneuver::straight(1), secret(9)),
    );
    assert_eq!(p.host.dials[&ship].revealed, None);
}

#[test]
fn fair_roll_reveal_must_match_commit() {
    let mut p = Pair::new();
    let mut sec = Secrets::new(GAME);
    p.ok(
        HOST,
        sec.commit_roll(spec_dice(DieColor::Red, 3), secret(1)),
    );
    p.ok(GUEST, contribute(1, secret(2)));
    for seed_a in [secret(2), secret(3), [0; 32]] {
        p.reject(
            HOST,
            Action::RollReveal { roll: 1, seed_a },
            ActionError::RollMismatch(1),
        );
    }
    p.ok(HOST, sec.reveal_roll(&p.host, 1).unwrap());
}

#[test]
fn fair_second_roll_commit_is_blocked_until_reveal() {
    let mut p = Pair::new();
    let mut host = Secrets::new(GAME);
    let mut guest = Secrets::new(GAME);
    let spec = spec_dice(DieColor::Green, 2);
    p.ok(HOST, host.commit_roll(spec.clone(), secret(1)));
    p.reject(
        HOST,
        host.commit_roll(spec.clone(), secret(2)),
        ActionError::RollPending(1),
    );
    // Przeciwnik może rzucać równolegle.
    p.ok(GUEST, guest.commit_roll(spec.clone(), secret(3)));
    // Po wkładzie, ale przed ujawnieniem, nadal zablokowany.
    p.ok(GUEST, contribute(1, secret(4)));
    p.reject(
        HOST,
        host.commit_roll(spec.clone(), secret(5)),
        ActionError::RollPending(1),
    );
    p.ok(HOST, host.reveal_roll(&p.host, 1).unwrap());
    p.ok(HOST, host.commit_roll(spec, secret(6)));
    assert_eq!(p.host.rolls.keys().copied().collect::<Vec<_>>(), [2, 3]);
}

#[test]
fn fair_steps_out_of_order_or_from_wrong_player_are_rejected() {
    let mut p = Pair::new();
    let mut sec = Secrets::new(GAME);
    let seed_a = secret(1);
    p.reject(GUEST, contribute(1, secret(2)), ActionError::UnknownRoll(1));
    p.ok(GUEST, sec.commit_roll(spec_dice(DieColor::Red, 2), seed_a));
    // Ujawnienie przed wkładem przeciwnika.
    p.reject(
        GUEST,
        Action::RollReveal { roll: 1, seed_a },
        ActionError::RollOutOfOrder(1),
    );
    // Wkład od samego rzucającego.
    p.reject(
        GUEST,
        contribute(1, secret(2)),
        ActionError::WrongRollPlayer(1),
    );
    // Zmiana ścianki rzutu w toku.
    p.reject(
        HOST,
        Action::SetDieFace {
            roll: 1,
            die: 0,
            face: DieFace::Hit,
        },
        ActionError::RollOutOfOrder(1),
    );
    p.ok(HOST, contribute(1, secret(2)));
    p.reject(
        HOST,
        contribute(1, secret(3)),
        ActionError::RollOutOfOrder(1),
    );
    // Ujawnienie przez przeciwnika (nawet z dobrym ziarnem).
    p.reject(
        HOST,
        Action::RollReveal { roll: 1, seed_a },
        ActionError::WrongRollPlayer(1),
    );
    p.ok(GUEST, Action::RollReveal { roll: 1, seed_a });
    // Po ujawnieniu: kolejne kroki tego rzutu są w złej kolejności.
    p.reject(
        GUEST,
        Action::RollReveal { roll: 1, seed_a },
        ActionError::RollOutOfOrder(1),
    );
    p.reject(
        HOST,
        contribute(1, secret(3)),
        ActionError::RollOutOfOrder(1),
    );

    // Przerzut cudzego rzutu, złe indeksy, przerzut nieistniejącego rzutu.
    let reroll = |of, dice: Vec<u8>| Action::RollCommit {
        spec: RollSpec::Reroll { of, dice },
        commit: [1; 32],
    };
    p.reject(HOST, reroll(1, vec![0]), ActionError::WrongRollPlayer(1));
    for dice in [vec![], vec![2], vec![1, 0], vec![0, 0]] {
        p.reject(GUEST, reroll(1, dice), ActionError::InvalidRollSpec);
    }
    p.reject(GUEST, reroll(5, vec![0]), ActionError::UnknownRoll(5));
    // Złe opisy rzutu.
    for spec in [
        spec_dice(DieColor::Red, 0),
        spec_dice(DieColor::Green, MAX_DICE + 1),
        RollSpec::Index { n: 0 },
    ] {
        p.reject(
            HOST,
            Action::RollCommit {
                spec,
                commit: [0; 32],
            },
            ActionError::InvalidRollSpec,
        );
    }
    // SetDieFace: ścianka spoza kości, kość spoza rzutu, nieznany rzut.
    let set = |roll, die, face| Action::SetDieFace { roll, die, face };
    p.reject(
        HOST,
        set(1, 0, DieFace::Evade),
        ActionError::FaceNotOnDie {
            roll: 1,
            face: DieFace::Evade,
        },
    );
    p.reject(
        HOST,
        set(1, 2, DieFace::Hit),
        ActionError::InvalidDie { roll: 1, die: 2 },
    );
    p.reject(HOST, set(9, 0, DieFace::Hit), ActionError::UnknownRoll(9));
    // Indeks nie ma kości.
    p.ok(HOST, sec.commit_roll(RollSpec::Index { n: 5 }, secret(10)));
    p.ok(GUEST, contribute(2, secret(11)));
    p.ok(HOST, sec.reveal_roll(&p.host, 2).unwrap());
    p.reject(
        HOST,
        set(2, 0, DieFace::Hit),
        ActionError::InvalidDie { roll: 2, die: 0 },
    );
    p.reject(GUEST, reroll(2, vec![0]), ActionError::WrongRollPlayer(2));
    p.reject(HOST, reroll(2, vec![0]), ActionError::InvalidRollSpec);
}

#[test]
fn fair_face_distribution_is_uniform() {
    // 10 000 rzutów po 8 kości = 80 000 ścianek z pełnej ścieżki (klucz z ziaren i roll_id).
    let mut counts = [0u32; 8];
    let mut red = [0u32; 5];
    let spec = spec_dice(DieColor::Red, 8);
    for i in 0..10_000u32 {
        let (a, b) = (secret(u64::from(i)), secret((u64::from(i) + 1) << 40));
        let mut s = RollStream::for_roll(GAME, i + 1, &a, &b);
        for _ in 0..8 {
            counts[usize::from(s.next_byte() & 7)] += 1;
        }
        let Drawn::Faces(faces) = draw(GAME, i + 1, &spec, DieColor::Red, &a, &b) else {
            panic!()
        };
        for f in faces {
            red[f as usize] += 1;
        }
    }
    let total = 80_000.0;
    let expected = total / 8.0;
    let mut chi2 = 0.0;
    for c in counts {
        let p = f64::from(c) / total;
        assert!((p - 0.125).abs() <= 0.01, "{counts:?}");
        chi2 += (f64::from(c) - expected).powi(2) / expected;
    }
    // 7 stopni swobody, p = 0,001.
    assert!(chi2 < 24.32, "chi2 = {chi2}, {counts:?}");
    // Czerwona: 3/8 trafień, 1/8 krytyków, 2/8 skupień, 2/8 pustych, bez uników.
    let share = |f: DieFace| f64::from(red[f as usize]) / total;
    assert!((share(DieFace::Hit) - 0.375).abs() < 0.01);
    assert!((share(DieFace::Crit) - 0.125).abs() < 0.01);
    assert!((share(DieFace::Focus) - 0.25).abs() < 0.01);
    assert!((share(DieFace::Blank) - 0.25).abs() < 0.01);
    assert_eq!(red[DieFace::Evade as usize], 0);
}

#[test]
fn fair_die_tables() {
    use DieFace::*;
    let count = |c: DieColor, f| c.faces().iter().filter(|x| **x == f).count();
    let red = DieColor::Red;
    let green = DieColor::Green;
    assert_eq!(
        [
            count(red, Hit),
            count(red, Crit),
            count(red, Focus),
            count(red, Blank)
        ],
        [3, 1, 2, 2]
    );
    assert_eq!(
        [
            count(green, Evade),
            count(green, Focus),
            count(green, Blank)
        ],
        [3, 2, 3]
    );
    assert!(!green.has_face(Hit) && !red.has_face(Evade));
}

#[test]
fn fair_index_is_in_range_and_uniform() {
    for n in [1u32, 2, 3, 7, 33, 1 << 31, u32::MAX] {
        let mut s = RollStream::new(secret(u64::from(n)));
        for _ in 0..200 {
            assert!(s.next_index(n) < n);
        }
    }
    let mut counts = [0u32; 3];
    let mut s = RollStream::new(secret(99));
    for _ in 0..30_000 {
        counts[s.next_index(3) as usize] += 1;
    }
    assert!(
        counts.iter().all(|c| c.abs_diff(10_000) < 400),
        "{counts:?}"
    );
}

#[test]
fn fair_key_depends_on_every_input() {
    let draw8 = |g: GameId, roll, a: u64, b: u64| {
        draw(
            g,
            roll,
            &spec_dice(DieColor::Red, 16),
            DieColor::Red,
            &secret(a),
            &secret(b),
        )
    };
    let base = draw8(GAME, 1, 1, 2);
    assert_ne!(base, draw8(GameId([1; 16]), 1, 1, 2));
    assert_ne!(base, draw8(GAME, 2, 1, 2));
    assert_ne!(base, draw8(GAME, 1, 3, 2));
    assert_ne!(base, draw8(GAME, 1, 1, 3));
    assert_eq!(base, draw8(GAME, 1, 1, 2));
}

#[test]
fn fair_secrets_roundtrip_and_bad_input() {
    let mut s = Secrets::new(GAME);
    s.commit_dial(3, Maneuver::straight(2), secret(1));
    s.commit_roll(RollSpec::Index { n: 4 }, secret(2));
    let old = postcard::to_allocvec(&(1u16, GAME, &s.dials, &s.rolls)).unwrap();
    assert_eq!(Secrets::from_bytes(&old), Ok(s.clone()));
    s.conditions
        .insert(secret(3), ("youshouldthankme".into(), secret(4)));
    let bytes = s.to_bytes();
    assert_eq!(Secrets::from_bytes(&bytes), Ok(s.clone()));
    assert_eq!(s.format, SECRET_FORMAT);

    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(
        Secrets::from_bytes(&longer),
        Err(SecretsError::TrailingBytes)
    );
    let other = Secrets {
        format: SECRET_FORMAT + 1,
        ..s.clone()
    };
    assert_eq!(
        Secrets::from_bytes(&other.to_bytes()),
        Err(SecretsError::UnsupportedFormat(SECRET_FORMAT + 1))
    );
    assert!(matches!(
        Secrets::from_bytes(&bytes[..bytes.len() - 1]),
        Err(SecretsError::Decode(_))
    ));
}

#[test]
fn restored_condition_requires_matching_player_game_and_commitment() {
    let key = "youshouldthankme";
    let nonce = secret(42);
    let digest = crate::rules::cards::secret_commit(key, &nonce);
    let mut secrets = Secrets::new(GAME);
    secrets.conditions.insert(digest, (key.into(), nonce));
    let c = crate::state::ShipCondition {
        id: 1,
        xws: String::new(),
        from: HOST,
        secret: Some(digest),
        pilot_damage: None,
        mission_points: 0,
    };
    let mut restored = Secrets::from_bytes(&secrets.to_bytes()).unwrap();
    assert_eq!(restored.condition(GAME, HOST, &c), Some((key, nonce)));
    assert_eq!(restored.condition(GAME, GUEST, &c), None);
    assert_eq!(restored.condition(GameId([1; 16]), HOST, &c), None);
    restored.conditions.insert(digest, (key.into(), secret(43)));
    assert_eq!(restored.condition(GAME, HOST, &c), None);
}
