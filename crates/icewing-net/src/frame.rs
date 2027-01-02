//! Ramki protokołu `icewing/45`: postcard z prefiksem długości `u32` (big-endian).

use std::io;
use std::time::Duration;

use icewing_core::action::{Action, ActionError};
use icewing_core::log::LogEntry;
use icewing_core::rules::mission::Scenario;
use icewing_core::signal::Signal;
use icewing_core::squad::Squad;
use icewing_core::state::{Digest, GameId, Secret32};
use n0_future::time::{Instant, timeout};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Wersja protokołu w ramce `Hello`. Zmiana niezgodna wstecz podnosi też ALPN.
///
/// 2 (etap 6): `Hello` z polami gry, ramki sesji (`Propose` .. `SyncRequest`).
/// 3 (krok 8b.4): `Hello` z `base_hash` i `yasb_sha`; różny `data_hash` nie zamyka połączenia.
/// 4 (krok 10b.2): ramka `Signal` (wskazanie poza logiem); `Action::Undo` bez pól (10b.1).
/// 5 (krok 10c.1): przebieg rundy w stanie i akcjach (`NextPhase`, `Engage`, `Pass`,
/// `RuleError` w `Reject`).
/// 6 (krok 10c.1b): `GameState::pending`, `UndoOp::Pending`, `UndoOp::ShipRound` z `Option`,
/// `RuleError::Pending`.
/// 7 (krok 10c.2): akcje `ExecuteManeuverAs` i `UseAbility`, pola odnawiania w kartach,
/// `UndoOp::TokensCleared`/`Ability`, `ActionError::CannotPay`/`InvalidAbility` (`SAVE_FORMAT` 8).
/// 8 (krok 10c.4): ładunki i odnawianie strony B w `UpgradeCard` (`charges_b`,
/// `charge_recover_b`; `SAVE_FORMAT` 9).
/// 9 (etap 11): pole `weapon` w `Engage`, akcja `RotateTurret`, `Ship::turret`,
/// `UpgradeCard::attack`, `UndoOp::Turret`, nowe `RuleError`; krok 12a w tym samym
/// podniesieniu: akcje `PerformAction` i `ResolveJam`, `Ship::actions`/`ion_maneuver`,
/// `PendingKind::Choice`, nowe `UndoOp`, `RuleError` i `ActionError` (`SAVE_FORMAT` 10).
/// 10 (etap 12b, jedno podniesienie dla całego etapu): obrażenia i talia uszkodzeń
/// (`RollSpec::Damage`/`ExposeDamage`, `Ship::damage`, `RepairDamage`), dalej stan ataku
/// (`SAVE_FORMAT` 11).
/// 11: silnik zdolności w gałęziach P.13 (różne warianty stanu).
/// 12: wspólny format walki, kart specjalnych i uszkodzeń (`SAVE_FORMAT` 13).
/// 13: P.13.4 zmienia kolejkę walki i rozliczanie akcji na tych samych danych.
/// 14: pasek akcji w kartach eskadry (SAVE_FORMAT 14).
/// 15: reguły celu i kości, odrzucenie CloserTargetRequired. Format zapisu bez zmian.
/// 16: inicjatywa i trudność manewrów z kart.
/// 17: ruchy z paska i reguły akcji warunkowych.
/// 18: okna po neutralizacji.
/// 19: punktacja XWA i okno przed neutralizacją (SAVE_FORMAT 16).
/// 20: przeszkody, ich geometria i skutki (SAVE_FORMAT 17).
/// 21: urządzenia i obowiązki po detonacji (SAVE_FORMAT 18).
/// 22: kolejność detonacji, nazwy zdolności i liczniki kości (SAVE_FORMAT 19).
/// 23: obiekty zdalne i wybór naprawy (SAVE_FORMAT 20).
/// 24: komandos, rozliczenia ataków i decyzje z kart (SAVE_FORMAT 21).
/// 25: rezerwa, dokowanie i rozszerzone programy kart (SAVE_FORMAT 22).
/// 26: dodatkowe akcje kart i wymiana informacji o tarczach (SAVE_FORMAT 23).
/// 27: orientacja celów misji i ścisła kontrola akcji w grze (SAVE_FORMAT 24).
/// 28: wspólne przejście fazy, zegar, kolejność i wybór kości (SAVE_FORMAT 25).
/// 29: prywatny import list, wybór misji, pauza, automatyczny rzut przy zmianie fazy,
/// SkipAction i ResolveObstacle (SAVE_FORMAT 26).
/// 30: wspólna mata hosta poza logiem. Format zapisu bez zmian.
/// 31: wybór strony przeszkody przy rozstawianiu i relokacji (SAVE_FORMAT 27).
/// 32: wspólny wybór ruchu za traktor, nowe źródło CardSlot::Tractor.
/// 33: podgląd łuku ataku i nieudana koordynacja bez celu.
/// 34: wybór ustawienia po Tallon Roll.
/// 35: zmiany rozliczania kart i akcji łączonych w stanie obu graczy.
/// 36: wspólny szkic, zatwierdzenie i cofanie ręcznych zmian oraz cykl zgód na fazę.
/// 37: dodatkowy rzut z karty w oknie modyfikacji bieżącej puli.
/// 38: wybór kampanii 1v1 podczas wymiany Hello.
/// 39: wspólny wybór wsparcia po ujawnieniu obu eskadr.
/// 40: symetryczne misje trylogii w wyborze kampanii i historii gry.
/// 41: różne eskadry Rebelii i Imperium w nowych rozgrywkach trylogii.
/// 42: wspólna opcja pomijania pustych okien modyfikacji kości.
/// 45: Blitzwing and its shared Planning clock.
pub const PROTO_VERSION: u32 = 45;

/// Największa dozwolona długość ładunku ramki (bez prefiksu). Zapas na `Snapshot`.
pub const MAX_FRAME_LEN: u32 = 16 * 1024 * 1024;

/// Pierwsza ramka w każdą stronę po otwarciu strumienia.
///
/// Transport sprawdza protokół i wybór kampanii. Wersję danych i stan gry porównuje sesja.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub proto: u32,
    pub app_version: String,
    /// `data_hash` danych efektywnych (blake3, 32 B); zera = bez paczki (statki testowe).
    /// W grze obowiązuje wersja hosta; gość z inną dostaje `SessionEvent::DataNeeded`.
    pub data_hash: Digest,
    /// `data_hash` warstwy bazowej paczki (bez YASB); zera = brak.
    pub base_hash: Digest,
    /// Commit YASB (SHA-1, 20 B), z którego powstały dane efektywne; zera = brak.
    pub yasb_sha: [u8; 20],
    pub game_id: GameId,
    /// `GameState::seq` nadawcy w chwili połączenia.
    pub seq: u64,
    /// `state_hash` nadawcy w chwili połączenia.
    pub state_hash: Digest,
    /// Losowy numer instancji sesji (nowy przy każdym starcie programu). Host po nim
    /// rozpoznaje, czy numery propozycji gościa (`pid`) zaczynają się od nowa.
    pub instance: u64,
    pub name: String,
    /// Host podaje wybraną bitwę, gość oczekiwaną. None to zwykła gra.
    pub campaign: Option<Scenario>,
    /// Gość bez wybranej bitwy może dołączyć kodem także do kampanii.
    pub accept_host_campaign: bool,
}

impl Hello {
    /// `Hello` bieżącej wersji bez stanu gry (zerowe pola gry; próby samego transportu).
    pub fn bare(name: impl Into<String>) -> Self {
        Hello {
            proto: PROTO_VERSION,
            app_version: crate::APP_VERSION.to_string(),
            data_hash: [0; 32],
            base_hash: [0; 32],
            yasb_sha: [0; 20],
            game_id: GameId::default(),
            seq: 0,
            state_hash: [0; 32],
            instance: 0,
            name: name.into(),
            campaign: None,
            accept_host_campaign: false,
        }
    }
}

/// Ramka protokołu. Nowe warianty dopisywać wyłącznie na końcu (postcard koduje indeks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frame {
    Hello(Hello),
    /// Puls; warstwa transportu sama odsyła `Pong` z tą samą wartością.
    Ping(u64),
    Pong(u64),
    /// Linia tekstu (próba sieci; czat gry to akcja `Chat`).
    Text(String),
    /// Gość -> host: propozycja akcji. `pid` rośnie o 1 w obrębie instancji gościa.
    Propose {
        pid: u64,
        action: Action,
    },
    /// Host -> gość: wpis logu. `ack` = `pid` propozycji gościa, z której powstał wpis.
    Commit {
        entry: LogEntry,
        ack: Option<u64>,
    },
    /// Host -> gość: propozycja `pid` błędna formalnie (nie trafiła do logu).
    Reject {
        pid: u64,
        error: ActionError,
    },
    /// Host -> gość: odpowiedź na resync, gdy gość ma zgodny początek logu. Wpisy od
    /// `from_seq` do bieżącego `seq` hosta (pusta lista = stan zgodny). `last_pid` to
    /// ostatnia propozycja gościa obsłużona przez hosta (0 = żadna).
    LogTail {
        from_seq: u64,
        entries: Vec<LogEntry>,
        last_pid: u64,
    },
    /// Host -> gość: odpowiedź na resync, gdy stan gościa jest inny albo z przodu.
    /// `save` = `SaveFile::to_bytes()` hosta (migawka i log od migawki).
    Snapshot {
        save: Vec<u8>,
        last_pid: u64,
    },
    /// Gość -> host: prośba o resync (po wykryciu rozjazdu albo po decyzji o migawce).
    SyncRequest {
        game_id: GameId,
        seq: u64,
        state_hash: Digest,
    },
    /// W obie strony: wskazanie przeciwnikowi (ulotne). Poza sekwencerem i logiem: nie
    /// zmienia stanu, nie jest ponawiane ani buforowane. Limity: `session.rs`.
    Signal(Signal),
    /// Zgoda na przejście fazy dla bieżącej pozycji. Nie trafia do kolejki po rozłączeniu.
    PhaseReady {
        seq: u64,
        cycle: [u8; 16],
    },
    /// Host nie mógł wykonać wspólnie potwierdzonego przejścia.
    PhaseRejected(ActionError),
    /// Zegar gospodarza, poza historią akcji.
    MatchClock {
        elapsed_ms: u32,
        planning_start: Option<(u16, u32)>,
        paused: bool,
    },
    /// Host podaje wyłącznie zobowiązanie do zweryfikowanej listy.
    SquadReady {
        commitment: Digest,
    },
    /// Gość wysyła zatwierdzoną listę po otrzymaniu zobowiązania.
    SubmitSquad {
        commitment: Digest,
        squad: Box<Squad>,
    },
    /// Jedno odkrycie dla obu graczy, w logu dwie zwykłe akcje SpawnSquad.
    Squads {
        nonce: Secret32,
        entries: Box<[LogEntry; 2]>,
    },
    SquadRejected(ActionError),
    /// Gość prosi hosta o konkretny stan zegara. Dwa kliknięcia pauzy nie wznawiają gry.
    PauseClock {
        paused: bool,
    },
    /// Host -> gość: nazwa maty z lokalnego katalogu, poza stanem gry.
    HostMat(String),
    /// Tymczasowy szkic, głosy i jawna pozycja przeciąganego statku.
    Manual(Box<crate::ManualMessage>),
    /// Projekty i dwie zgody dotyczą tylko bieżących instancji klientów.
    Support(Box<crate::SupportMessage>),
}

/// Koduje ramkę razem z prefiksem długości.
pub fn encode(frame: &Frame) -> io::Result<Vec<u8>> {
    let payload = postcard::to_stdvec(frame).map_err(io::Error::other)?;
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|len| *len <= MAX_FRAME_LEN)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("ramka za duża: {} B", payload.len()),
            )
        })?;
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Zapisuje jedną ramkę (jednym `write_all`).
pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, frame: &Frame) -> io::Result<()> {
    let bytes = encode(frame)?;
    w.write_all(&bytes).await
}

/// Czyta jedną ramkę. `Ok(None)` oznacza czysty koniec strumienia na granicy ramki.
pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<Option<Frame>> {
    read_frame_until(r, None).await
}

/// Puls i migawki dzielą strumień. Limit ciszy liczymy od ostatnich bajtów,
/// a osobny termin dla całej ramki nie pozwala podtrzymywać jej bez końca.
pub(crate) async fn read_frame_until<R: AsyncRead + Unpin>(
    r: &mut R,
    limits: Option<(Duration, Instant)>,
) -> io::Result<Option<Frame>> {
    let read = async |r: &mut R, buf: &mut [u8]| {
        let next = r.read(buf);
        let Some((idle, deadline)) = limits else {
            return next.await;
        };
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "przekroczony czas odbioru ramki",
            ));
        };
        // Dla danych już zbuforowanych nie zakładaj kolejnego timera JavaScript.
        let mut next = std::pin::pin!(next);
        if let Some(result) = n0_future::future::poll_once(next.as_mut()).await {
            return result;
        }
        timeout(idle.min(left), next).await.map_err(|_| {
            let message = if left <= idle {
                "przekroczony czas odbioru ramki".to_owned()
            } else {
                format!("brak odpowiedzi peera przez {} ms", idle.as_millis())
            };
            io::Error::new(io::ErrorKind::TimedOut, message)
        })?
    };
    let mut len_buf = [0u8; 4];
    let mut got = 0;
    while got < len_buf.len() {
        let n = read(r, &mut len_buf[got..]).await?;
        if n == 0 {
            if got == 0 {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "strumień urwany w prefiksie ramki",
            ));
        }
        got += n;
    }
    let len = u32::from_be_bytes(len_buf);
    if len > MAX_FRAME_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("ramka za duża: {len} B"),
        ));
    }
    let mut payload = vec![0u8; len as usize];
    let mut got = 0;
    while got < payload.len() {
        let n = read(r, &mut payload[got..]).await?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        got += n;
    }
    let frame = postcard::from_bytes(&payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::signal::CardSlot;

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn alpn_matches_hello_protocol() {
        assert_eq!(crate::ALPN, format!("icewing/{PROTO_VERSION}").as_bytes());
    }

    #[test]
    fn roundtrip_over_duplex() {
        rt().block_on(async {
            let (mut a, mut b) = tokio::io::duplex(64);
            let frames = vec![
                Frame::Hello(Hello {
                    proto: PROTO_VERSION,
                    app_version: "0.1.0".into(),
                    data_hash: [3; 32],
                    base_hash: [6; 32],
                    yasb_sha: [7; 20],
                    game_id: GameId([9; 16]),
                    seq: 17,
                    state_hash: [4; 32],
                    instance: u64::MAX,
                    name: "Wedge".into(),
                    campaign: Some(Scenario::Yavin),
                    accept_host_campaign: false,
                }),
                Frame::Ping(u64::MAX),
                Frame::Pong(0),
                Frame::Text("zażółć gęślą jaźń".into()),
                Frame::Text(String::new()),
                Frame::Propose {
                    pid: 1,
                    action: Action::Chat { text: "hej".into() },
                },
                Frame::Propose {
                    pid: 2,
                    action: Action::PlaceObstacleFlipped {
                        id: 10_001,
                        pose: icewing_core::geometry::Pose::new(-200_000, 120_000, 37_500),
                    },
                },
                Frame::Commit {
                    entry: LogEntry {
                        seq: 1,
                        actor: icewing_core::PlayerId::Guest,
                        action: Action::Chat { text: "hej".into() },
                        hash_after: [5; 32],
                    },
                    ack: Some(1),
                },
                Frame::Reject {
                    pid: 2,
                    error: ActionError::EmptyText,
                },
                Frame::LogTail {
                    from_seq: 2,
                    entries: Vec::new(),
                    last_pid: 2,
                },
                Frame::Snapshot {
                    save: vec![1, 2, 3],
                    last_pid: 0,
                },
                Frame::SyncRequest {
                    game_id: GameId([1; 16]),
                    seq: 0,
                    state_hash: [0; 32],
                },
                Frame::Signal(Signal::Spot { x: -1, y: i32::MAX }),
                Frame::Signal(Signal::Ship { ship: 7 }),
                Frame::Signal(Signal::Arrow { from: 1, to: 2 }),
                Frame::Signal(Signal::Card {
                    ship: 3,
                    card: CardSlot::Pilot,
                }),
                Frame::Signal(Signal::Card {
                    ship: 3,
                    card: CardSlot::Upgrade(255),
                }),
                Frame::Signal(Signal::Segment {
                    ax: i32::MIN,
                    ay: 0,
                    bx: 5,
                    by: -5,
                }),
            ];
            let to_send = frames.clone();
            let writer = tokio::spawn(async move {
                for f in &to_send {
                    write_frame(&mut a, f).await.unwrap();
                }
                // `a` zamknięte przy wyjściu -> czysty EOF po drugiej stronie.
            });
            let mut got = Vec::new();
            while let Some(f) = read_frame(&mut b).await.unwrap() {
                got.push(f);
            }
            writer.await.unwrap();
            assert_eq!(got, frames);
        });
    }

    #[test]
    fn wire_format_is_stable() {
        // Prefiks big-endian + postcard: indeks wariantu jako varint, potem pola.
        assert_eq!(encode(&Frame::Ping(1)).unwrap(), vec![0, 0, 0, 2, 1, 1]);
        assert_eq!(
            encode(&Frame::Text("hi".into())).unwrap(),
            vec![0, 0, 0, 4, 3, 2, b'h', b'i']
        );
        // Propose{pid 1, Chat{"a"}}: wariant 4, pid 1, Action::Chat = 0, tekst.
        assert_eq!(
            encode(&Frame::Propose {
                pid: 1,
                action: Action::Chat { text: "a".into() }
            })
            .unwrap(),
            vec![0, 0, 0, 5, 4, 1, 0, 1, b'a']
        );
        // Signal(Spot{x: 1, y: -1}) (protokół 4): wariant 10, Spot = 0, i32 jako zigzag varint.
        assert_eq!(
            encode(&Frame::Signal(Signal::Spot { x: 1, y: -1 })).unwrap(),
            vec![0, 0, 0, 4, 10, 0, 2, 1]
        );
        // Signal(Card{ship 3, Upgrade(2)}): wariant 10, Card = 3, ship 3, Upgrade = 1, 2.
        assert_eq!(
            encode(&Frame::Signal(Signal::Card {
                ship: 3,
                card: CardSlot::Upgrade(2)
            }))
            .unwrap(),
            vec![0, 0, 0, 5, 10, 3, 3, 1, 2]
        );
        // Indeksy wszystkich wariantów (pierwszy bajt ładunku): 0-9 bez zmian od protokołu 2,
        // 10 (`Signal`) od protokołu 4.
        let entry = LogEntry {
            seq: 1,
            actor: icewing_core::PlayerId::Host,
            action: Action::Chat { text: "a".into() },
            hash_after: [0; 32],
        };
        let all = [
            (Frame::Hello(Hello::bare("a")), 0u8),
            (Frame::Ping(0), 1),
            (Frame::Pong(0), 2),
            (Frame::Text(String::new()), 3),
            (
                Frame::Propose {
                    pid: 0,
                    action: Action::Chat { text: "a".into() },
                },
                4,
            ),
            (
                Frame::Commit {
                    entry: entry.clone(),
                    ack: None,
                },
                5,
            ),
            (
                Frame::Reject {
                    pid: 0,
                    error: ActionError::EmptyText,
                },
                6,
            ),
            (
                Frame::LogTail {
                    from_seq: 0,
                    entries: Vec::new(),
                    last_pid: 0,
                },
                7,
            ),
            (
                Frame::Snapshot {
                    save: Vec::new(),
                    last_pid: 0,
                },
                8,
            ),
            (
                Frame::SyncRequest {
                    game_id: GameId::default(),
                    seq: 0,
                    state_hash: [0; 32],
                },
                9,
            ),
            (Frame::Signal(Signal::Ship { ship: 0 }), 10),
            (
                Frame::PhaseReady {
                    seq: 42,
                    cycle: [7; 16],
                },
                11,
            ),
            (Frame::PhaseRejected(ActionError::EmptyText), 12),
            (
                Frame::MatchClock {
                    elapsed_ms: 1,
                    planning_start: None,
                    paused: true,
                },
                13,
            ),
            (
                Frame::SquadReady {
                    commitment: [5; 32],
                },
                14,
            ),
            (
                Frame::SubmitSquad {
                    commitment: [5; 32],
                    squad: Box::new(Squad {
                        name: "test".into(),
                        faction: "rebelalliance".into(),
                        points_set: "XWA".into(),
                        points: 0,
                        ships: vec![],
                        extras: vec![],
                    }),
                },
                15,
            ),
            (
                Frame::Squads {
                    nonce: [4; 32],
                    entries: Box::new([entry.clone(), entry]),
                },
                16,
            ),
            (Frame::SquadRejected(ActionError::InvalidSquad), 17),
            (Frame::PauseClock { paused: true }, 18),
            (Frame::HostMat("kamino".into()), 19),
        ];
        for (f, idx) in &all {
            let bytes = encode(f).unwrap();
            assert_eq!(bytes[4], *idx, "{f:?}");
            assert_eq!(postcard::from_bytes::<Frame>(&bytes[4..]).unwrap(), *f);
        }
        // W protokole 38 po nazwie dochodzi wybór bitwy i zgoda na wybór hosta.
        let h = Hello {
            proto: 39,
            app_version: "v".into(),
            data_hash: [1; 32],
            base_hash: [2; 32],
            yasb_sha: [3; 20],
            game_id: GameId([4; 16]),
            seq: 5,
            state_hash: [6; 32],
            instance: 7,
            name: "n".into(),
            campaign: Some(Scenario::Endor),
            accept_host_campaign: false,
        };
        let mut want = vec![0u8, 39, 1, b'v'];
        want.extend([1; 32]);
        want.extend([2; 32]);
        want.extend([3; 20]);
        want.extend([4; 16]);
        want.push(5);
        want.extend([6; 32]);
        want.extend([7, 1, b'n', 1, 8, 0]);
        let got = encode(&Frame::Hello(h)).unwrap();
        assert_eq!(&got[4..], &want[..]);
    }

    #[test]
    fn frame_deadline_still_bounds_an_active_transfer() {
        rt().block_on(async {
            let (mut a, mut b) = tokio::io::duplex(64);
            a.write_all(&[0, 0, 0, 8, 3]).await.unwrap();
            let limits = (
                Duration::from_secs(2),
                Instant::now() + Duration::from_millis(100),
            );
            let err = read_frame_until(&mut b, Some(limits)).await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::TimedOut);
            assert!(err.to_string().contains("czas odbioru ramki"));
        });
    }

    #[test]
    fn rejects_oversized_prefix() {
        rt().block_on(async {
            let mut data: &[u8] = &(MAX_FRAME_LEN + 1).to_be_bytes();
            let err = read_frame(&mut data).await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        });
    }

    #[test]
    fn truncated_prefix_is_error() {
        rt().block_on(async {
            let mut data: &[u8] = &[0, 0];
            let err = read_frame(&mut data).await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
        });
    }
}
