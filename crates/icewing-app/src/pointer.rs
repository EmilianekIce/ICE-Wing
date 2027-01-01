//! Wskazywanie przeciwnikowi (krok 10b.5): znaczniki na stole i ramki kart z ramki `Signal`.
//!
//! Wskazanie jest ulotne i nie jest akcją: idzie ramką `Signal` poza logiem (`Session::signal`),
//! nie zmienia stanu, `seq`, `state_hash` ani zapisu i nie trafia do dziennika. Nadawca rysuje
//! je od razu (echo lokalne), odbiorca po `SessionEvent::Signal`; kolor to kolor gracza, który
//! wskazuje. Gesty (lewy przycisk z wciśniętym `Alt`) czyta `table.rs` (stół) i `cards.rs`
//! (karty); tutaj jest zamiana gestu na sygnał, czas życia znaczników i rysowanie.
//!
//! W trybie `--script`/`--screenshot` znaczniki nie wygasają i mają stałą fazę pulsu, żeby
//! zrzut był powtarzalny.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig, GizmoLineJoint};
use bevy::prelude::*;
use bevy_egui::egui;
use icewing_core::geometry::ObjectId;
use icewing_core::signal::{CardSlot, Signal};
use icewing_core::state::{GameState, PlayerId};

use crate::coords::core_mm_to_bevy;
use crate::game::{Game, GameSet};
use crate::hud::player_egui;
use crate::table::{Ship, player_color};
use crate::ui2::card_dock::CardsUi;
use crate::ui2::card_view::{CardKey, CardSlotLocal};

/// Najwięcej żywych znaczników jednego gracza (najstarszy odpada).
pub const MAX_PER_PLAYER: usize = 8;
/// Okres pulsu (s).
const PULSE_PERIOD: f32 = 1.0;
/// Wysokość rysunku nad matą (mm): nad siatką; linie i tak rysują się przed geometrią
/// (`depth_bias`), więc nie migoczą z matą ani z bazą.
const MARK_Y: f32 = 3.6;
/// Pierścień `Spot`: promień od-do (mm).
const SPOT_MIN_MM: f32 = 15.0;
const SPOT_MAX_MM: f32 = 30.0;
/// Odstęp obrysu `Ship` od krawędzi bazy (mm): stały plus pulsujący.
const SHIP_GAP_MM: f32 = 3.0;
const SHIP_PULSE_MM: f32 = 5.0;
/// Grot strzałki: długość i połowa szerokości (mm).
const HEAD_LEN_MM: f32 = 26.0;
const HEAD_HALF_MM: f32 = 13.0;

/// Linie znaczników: grube, zawsze przed geometrią stołu i statków.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PointerGizmos;

/// Znacznik na ekranie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LivePointer {
    /// Kto wskazuje (kolor).
    pub from: PlayerId,
    pub signal: Signal,
    /// Wiek (s).
    pub age: f32,
}

impl LivePointer {
    /// Czas życia znacznika (s).
    pub fn lifetime(&self) -> f32 {
        match self.signal {
            Signal::Cursor {
                deployment: Some(_),
                ..
            } => 1.25,
            Signal::Cursor { .. } => 0.65,
            Signal::Arrow { .. } | Signal::Segment { .. } => 5.0,
            Signal::Spot { .. } | Signal::Ship { .. } | Signal::Card { .. } => 4.0,
            // Odświeżane co sekundę. Zgaśnie też po utracie zamknięcia przez limit wskazań.
            Signal::AttackArc { .. } => 3.0,
        }
    }
}

/// Żywe znaczniki (lokalne, nie wchodzą do gry).
#[derive(Resource, Debug, Default)]
pub struct Pointers {
    pub live: Vec<LivePointer>,
    /// Tryb skryptu i zrzutu: bez wygasania, stała faza pulsu.
    pub frozen: bool,
}

impl Pointers {
    /// Dodaje znacznik, jeśli wskazuje coś, co istnieje w stanie gry; przy więcej niż
    /// [`MAX_PER_PLAYER`] znacznikach tego gracza najstarszy odpada.
    pub fn add(&mut self, state: &GameState, from: PlayerId, signal: Signal) {
        if let Signal::Cursor { deployment, .. } = signal {
            // Keep one live preview per ship, but only the latest mouse pointer.
            self.live.retain_mut(|p| {
                if p.from == from
                    && let Signal::Cursor {
                        point,
                        deployment: old,
                    } = &mut p.signal
                {
                    *point = None;
                    return old.is_some() && old.map(|v| v.0) != deployment.map(|v| v.0);
                }
                true
            });
            if deployment.is_some_and(|(id, _)| !icewing_core::rules::setup_window(state, from, id))
            {
                return;
            }
        }
        if let Signal::AttackArc { seq, preview } = signal {
            if seq != state.seq {
                return;
            }
            self.live
                .retain(|p| p.from != from || !matches!(p.signal, Signal::AttackArc { .. }));
            if preview.is_none() {
                return;
            }
        }
        if !signal_valid(state, &signal) {
            debug!("signal from {from:?} skipped (unknown ship or card): {signal:?}");
            return;
        }
        self.live.push(LivePointer {
            from,
            signal,
            age: 0.0,
        });
        let mine = self.live.iter().filter(|p| p.from == from).count();
        if mine > MAX_PER_PLAYER
            && let Some(i) = self.live.iter().position(|p| p.from == from)
        {
            self.live.remove(i);
        }
    }
}

/// Sygnał wskazuje istniejący statek i kartę (współrzędne przycina już sieć).
pub fn signal_valid(state: &GameState, signal: &Signal) -> bool {
    match *signal {
        Signal::Spot { .. } | Signal::Cursor { .. } => true,
        Signal::Segment { .. } => crate::measure::free_measure(state),
        Signal::AttackArc { seq, preview } => {
            seq == state.seq && state.attack.is_none() && preview.is_some()
        }
        Signal::Ship { ship } => state.ship(ship).is_some(),
        Signal::Arrow { from, to } => {
            from != to && state.ship(from).is_some() && state.ship(to).is_some()
        }
        Signal::Card { ship, card } => match (state.ship(ship), card) {
            (None, _) => false,
            (Some(_), CardSlot::Pilot) => true,
            (Some(s), CardSlot::Upgrade(i)) => s
                .card
                .as_ref()
                .is_some_and(|c| usize::from(i) < c.upgrades.len()),
            (Some(s), CardSlot::Condition(id)) => s
                .conditions
                .iter()
                .any(|c| c.id == id && c.secret.is_none()),
            (
                Some(_),
                CardSlot::ShipAbility
                | CardSlot::Damage(_)
                | CardSlot::Obstacle(_)
                | CardSlot::Device(_)
                | CardSlot::Tractor,
            ) => false,
        },
    }
}

/// Gest `Alt` + lewy przycisk na stole, w trakcie (zapisuje go `table.rs`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gesture {
    /// Kursor przy wciśnięciu (px), do progu przeciągnięcia.
    pub start_cursor: Vec2,
    /// Punkt stołu przy wciśnięciu (Bevy).
    pub start: Vec3,
    /// Statek gry pod kursorem przy wciśnięciu.
    pub from: Option<ObjectId>,
    /// Kursor przeszedł próg przeciągnięcia.
    pub moved: bool,
    /// Punkt stołu pod kursorem teraz (gumka strzałki).
    pub current: Option<Vec3>,
}

#[derive(Resource, Debug, Default)]
pub struct PointerGesture(pub Option<Gesture>);

/// Zamiana gestu na sygnał. `start_um`: punkt wciśnięcia w mikrometrach rdzenia;
/// `from` / `to`: statek gry pod kursorem przy wciśnięciu i przy puszczeniu.
/// - klik (bez przeciągnięcia) w stół: `Spot`, w statek: `Ship`;
/// - przeciągnięcie ze statku na inny statek: `Arrow`; puszczone na tym samym statku: `Ship`;
/// - przeciągnięcie puszczone poza statkiem albo zaczęte poza statkiem: nic.
pub fn gesture_signal(
    start_um: (i32, i32),
    from: Option<ObjectId>,
    to: Option<ObjectId>,
    moved: bool,
) -> Option<Signal> {
    match (from, moved) {
        (None, false) => Some(Signal::Spot {
            x: start_um.0,
            y: start_um.1,
        }),
        (Some(ship), false) => Some(Signal::Ship { ship }),
        (None, true) => None,
        (Some(a), true) => match to {
            Some(b) if b != a => Some(Signal::Arrow { from: a, to: b }),
            Some(_) => Some(Signal::Ship { ship: a }),
            None => None,
        },
    }
}

/// Karta z nakładki -> sygnał `Card`.
pub fn card_signal(key: CardKey) -> Signal {
    Signal::Card {
        ship: key.ship,
        card: match key.slot {
            CardSlotLocal::Pilot => CardSlot::Pilot,
            CardSlotLocal::Upgrade(i) => CardSlot::Upgrade(i),
            CardSlotLocal::Condition(id) => CardSlot::Condition(id),
        },
    }
}

fn card_key(ship: ObjectId, card: CardSlot) -> CardKey {
    CardKey {
        ship,
        slot: match card {
            CardSlot::Pilot
            | CardSlot::ShipAbility
            | CardSlot::Obstacle(_)
            | CardSlot::Device(_)
            | CardSlot::Tractor
            | CardSlot::Damage(_) => CardSlotLocal::Pilot,
            CardSlot::Upgrade(i) => CardSlotLocal::Upgrade(i),
            CardSlot::Condition(id) => CardSlotLocal::Condition(id),
        },
    }
}

/// Faza pulsu 0..=1 (1 = najmocniej). W trybie zamrożonym zawsze 1.
fn pulse(frozen: bool, age: f32) -> f32 {
    if frozen {
        return 1.0;
    }
    0.5 + 0.5 * (age * std::f32::consts::TAU / PULSE_PERIOD).cos()
}

pub struct PointerPlugin {
    /// Tryb skryptu i zrzutu (znaczniki nie wygasają, puls stoi).
    pub frozen: bool,
}

impl Plugin for PointerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Pointers {
            live: Vec::new(),
            frozen: self.frozen,
        })
        .init_resource::<PointerGesture>()
        .insert_gizmo_config(
            PointerGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 5.0,
                    joints: GizmoLineJoint::Round(4),
                    ..default()
                },
                depth_bias: -1.0,
                ..default()
            },
        )
        .add_systems(
            Update,
            (tick_pointers, draw_pointers).chain().after(GameSet),
        );
    }
}

/// Wiek i wygasanie znaczników; znaczniki statków, których już nie ma, odpadają. Ramki kart
/// idą do nakładki kart (`CardsUi::pulse`) z kolorem gracza i jasnością pulsu.
fn tick_pointers(
    time: Res<Time>,
    game: Res<Game>,
    mut pointers: ResMut<Pointers>,
    mut cards: ResMut<CardsUi>,
) {
    let Some(state) = game.state() else {
        pointers.live.clear();
        if !cards.pulse.is_empty() {
            cards.pulse.clear();
        }
        return;
    };
    let frozen = pointers.frozen;
    let dt = time.delta_secs();
    pointers.live.retain_mut(|p| {
        if !frozen {
            p.age += dt;
        }
        p.age < p.lifetime() && signal_valid(state, &p.signal)
    });
    let pulse_list: Vec<(CardKey, egui::Color32)> = pointers
        .live
        .iter()
        .filter_map(|p| match p.signal {
            Signal::Card { ship, card } => {
                let k = 0.55 + 0.45 * pulse(frozen || crate::mobile::touch_ui(), p.age);
                Some((card_key(ship, card), player_egui(p.from).gamma_multiply(k)))
            }
            _ => None,
        })
        .collect();
    if cards.pulse != pulse_list {
        cards.pulse = pulse_list;
    }
}

/// Kolor znacznika: kolor gracza rozjaśniony (mata jest ciemna), jasność z fazy pulsu.
fn mark_color(from: PlayerId, k: f32) -> Color {
    player_color(from.index() + 1).lighter(0.1 + 0.12 * k)
}

/// Punkt stołu nad matą (Bevy) z punktu rdzenia w mikrometrach.
fn table_point(x_um: i32, y_um: i32) -> Vec3 {
    core_mm_to_bevy(x_um as f32 / 1000.0, y_um as f32 / 1000.0, MARK_Y)
}

fn ring(gizmos: &mut Gizmos<PointerGizmos>, center: Vec3, radius: f32, color: Color) {
    const N: usize = 48;
    let points = (0..=N).map(|i| {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        center + Vec3::new(radius * a.cos(), 0.0, radius * a.sin())
    });
    gizmos.linestrip(points, color);
}

/// Obrys kwadratu (bok `side`) w pozie statku, na wysokości znaczników.
fn square(gizmos: &mut Gizmos<PointerGizmos>, t: &Transform, side: f32, color: Color) {
    let h = side / 2.0;
    let at = |x: f32, z: f32| {
        let mut p = t.translation + t.rotation * Vec3::new(x, 0.0, z);
        p.y = MARK_Y;
        p
    };
    let c = [at(-h, -h), at(h, -h), at(h, h), at(-h, h)];
    gizmos.linestrip([c[0], c[1], c[2], c[3], c[0]], color);
}

/// Strzałka na stole z wypełnionym grotem (wachlarz linii), grot kończy się w `to`.
fn arrow(gizmos: &mut Gizmos<PointerGizmos>, from: Vec3, to: Vec3, color: Color) {
    let d = to - from;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let dir = d / len;
    let side = Vec3::new(-dir.z, 0.0, dir.x);
    let head = HEAD_LEN_MM.min(len * 0.6);
    let half = HEAD_HALF_MM * head / HEAD_LEN_MM;
    let base = to - dir * head;
    gizmos.line(from, base, color);
    let (l, r) = (base + side * half, base - side * half);
    gizmos.linestrip([l, to, r, l], color);
    // Wypełnienie grotu: linie od czubka do punktów podstawy.
    const FILL: usize = 10;
    for i in 1..FILL {
        let p = l.lerp(r, i as f32 / FILL as f32);
        gizmos.line(p, to, color);
    }
}

/// Odległość od środka bazy (bok `side`, obrót z `t`) do jej krawędzi w kierunku `dir`,
/// plus mały odstęp.
fn to_edge(t: &Transform, side: f32, dir: Vec3) -> f32 {
    let local = t.rotation.inverse() * dir.normalize_or_zero();
    let m = local.x.abs().max(local.z.abs());
    if m < 1e-4 {
        return 0.0;
    }
    side / 2.0 / m + 3.0
}

fn draw_pointers(
    pointers: Res<Pointers>,
    gesture: Res<PointerGesture>,
    game: Res<Game>,
    ships: Query<(&Ship, &Transform)>,
    mut gizmos: Gizmos<PointerGizmos>,
) {
    let ship_at = |id: ObjectId| {
        ships
            .iter()
            .find(|(s, _)| s.game == Some(id))
            .map(|(s, t)| (s.base_mm, *t))
    };
    let flat = |mut p: Vec3| {
        p.y = MARK_Y;
        p
    };
    for p in &pointers.live {
        let k = pulse(pointers.frozen || crate::mobile::touch_ui(), p.age);
        let color = mark_color(p.from, k);
        match p.signal {
            Signal::Cursor { point, .. } => {
                if let Some((x, y)) = point {
                    let tip = table_point(x, y);
                    let left = tip + Vec3::new(4., 0., 18.);
                    let right = tip + Vec3::new(16., 0., 10.);
                    gizmos.linestrip([tip, left, right, tip], color);
                    ring(&mut gizmos, tip, 2., color);
                }
            }
            Signal::Spot { x, y } => {
                let c = table_point(x, y);
                ring(&mut gizmos, c, SPOT_MIN_MM, color);
                let r = SPOT_MIN_MM + (SPOT_MAX_MM - SPOT_MIN_MM) * k;
                ring(&mut gizmos, c, r, color.with_alpha(0.35 + 0.65 * k));
                let s = SPOT_MIN_MM * 0.35;
                gizmos.line(c - Vec3::X * s, c + Vec3::X * s, color);
                gizmos.line(c - Vec3::Z * s, c + Vec3::Z * s, color);
            }
            Signal::Ship { ship } => {
                if let Some((side, t)) = ship_at(ship) {
                    square(&mut gizmos, &t, side + 2.0 * SHIP_GAP_MM, color);
                    let outer = side + 2.0 * (SHIP_GAP_MM + SHIP_PULSE_MM * k);
                    square(&mut gizmos, &t, outer, color.with_alpha(0.35 + 0.65 * k));
                }
            }
            Signal::Arrow { from, to } => {
                if let (Some((sa, a)), Some((sb, b))) = (ship_at(from), ship_at(to)) {
                    // Na osi środek-środek, przycięta do krawędzi baz (grot nie ginie pod
                    // modelem statku).
                    let (pa, pb) = (flat(a.translation), flat(b.translation));
                    let ea = pa + (pb - pa).normalize_or_zero() * to_edge(&a, sa, pb - pa);
                    let eb = pb + (pa - pb).normalize_or_zero() * to_edge(&b, sb, pa - pb);
                    if (eb - ea).dot(pb - pa) > 0.0 {
                        arrow(&mut gizmos, ea, eb, color);
                    } else {
                        arrow(&mut gizmos, pa, pb, color);
                    }
                }
            }
            Signal::Segment { ax, ay, bx, by } => {
                gizmos.line(table_point(ax, ay), table_point(bx, by), color);
            }
            // Ramka karty i pasma broni mają własne nakładki.
            Signal::Card { .. } | Signal::AttackArc { .. } => {}
        }
    }
    // Gumka w trakcie przeciągania ze statku (tylko u wskazującego).
    if let Some(g) = gesture.0
        && g.moved
        && let (Some(from), Some(cur)) = (g.from, g.current)
        && let Some((_, t)) = ship_at(from)
        && let Some(me) = game.session.as_ref().map(|s| s.me())
    {
        let color = mark_color(me, 0.0).with_alpha(0.6);
        gizmos.line(flat(t.translation), flat(cur), color);
    }
}

#[cfg(test)]
mod tests {
    use icewing_core::action::Action;
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::reducer::apply;
    use icewing_core::state::GameId;

    use super::*;

    #[test]
    fn gestures_map_to_signals() {
        // Alt + klik w stół.
        assert_eq!(
            gesture_signal((12_000, -5_000), None, None, false),
            Some(Signal::Spot {
                x: 12_000,
                y: -5_000
            })
        );
        // Alt + klik w statek (puszczony bez przeciągnięcia, także nad innym statkiem).
        assert_eq!(
            gesture_signal((0, 0), Some(3), Some(3), false),
            Some(Signal::Ship { ship: 3 })
        );
        assert_eq!(
            gesture_signal((0, 0), Some(3), None, false),
            Some(Signal::Ship { ship: 3 })
        );
        // Alt + przeciągnięcie ze statku na inny statek.
        assert_eq!(
            gesture_signal((0, 0), Some(3), Some(7), true),
            Some(Signal::Arrow { from: 3, to: 7 })
        );
        // Puszczone poza statkiem albo zaczęte poza statkiem: nic.
        assert_eq!(gesture_signal((0, 0), Some(3), None, true), None);
        assert_eq!(gesture_signal((0, 0), None, Some(7), true), None);
        // Powrót na ten sam statek: wskazanie statku.
        assert_eq!(
            gesture_signal((0, 0), Some(3), Some(3), true),
            Some(Signal::Ship { ship: 3 })
        );
        // Alt + klik w kartę w nakładce.
        let key = CardKey {
            ship: 2,
            slot: CardSlotLocal::Upgrade(1),
        };
        assert_eq!(
            card_signal(key),
            Signal::Card {
                ship: 2,
                card: CardSlot::Upgrade(1)
            }
        );
        assert_eq!(
            card_signal(CardKey {
                ship: 2,
                slot: CardSlotLocal::Pilot
            }),
            Signal::Card {
                ship: 2,
                card: CardSlot::Pilot
            }
        );
        assert_eq!(card_key(2, CardSlot::Upgrade(1)), key);
    }

    fn state_with_test_ship() -> GameState {
        let mut st = GameState::new(GameId([3; 16]));
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "Kestrel".into(),
            },
        )
        .unwrap();
        st
    }

    #[test]
    fn unknown_ships_and_cards_are_skipped_and_oldest_drops() {
        let st = state_with_test_ship();
        let mut p = Pointers::default();
        p.add(&st, PlayerId::Guest, Signal::Ship { ship: 9 });
        p.add(&st, PlayerId::Guest, Signal::Arrow { from: 1, to: 9 });
        // Statek testowy nie ma ulepszeń.
        p.add(
            &st,
            PlayerId::Guest,
            Signal::Card {
                ship: 1,
                card: CardSlot::Upgrade(0),
            },
        );
        assert!(p.live.is_empty());
        p.add(
            &st,
            PlayerId::Guest,
            Signal::Card {
                ship: 1,
                card: CardSlot::Pilot,
            },
        );
        p.add(&st, PlayerId::Host, Signal::Ship { ship: 1 });
        assert_eq!(p.live.len(), 2);
        for i in 0..MAX_PER_PLAYER as i32 {
            p.add(&st, PlayerId::Guest, Signal::Spot { x: i, y: 0 });
        }
        let guest: Vec<_> = p
            .live
            .iter()
            .filter(|x| x.from == PlayerId::Guest)
            .collect();
        assert_eq!(guest.len(), MAX_PER_PLAYER);
        // Najstarszy znacznik gościa (karta) odpadł, znacznik hosta został.
        assert!(
            guest
                .iter()
                .all(|x| matches!(x.signal, Signal::Spot { .. }))
        );
        assert_eq!(
            p.live.iter().filter(|x| x.from == PlayerId::Host).count(),
            1
        );
    }

    #[test]
    fn pulse_is_fixed_when_frozen() {
        assert_eq!(pulse(true, 0.3), 1.0);
        assert!((pulse(false, 0.0) - 1.0).abs() < 1e-6);
        assert!(pulse(false, PULSE_PERIOD / 2.0) < 1e-6);
    }
}
