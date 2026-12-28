//! Podgląd przeciwnika jest ulotny. Nie zmienia lokalnego wyboru ani listy celów.
use super::*;
use icewing_core::signal::ArcPreview;
use icewing_net::Session;

fn local_preview(st: &GameState, cs: &ConsoleState, m: &Measure) -> Option<ArcPreview> {
    if st.attack.is_some()
        || st.mission.finished()
        || st.devices.choice.is_some()
        || cs.ability.active
    {
        return None;
    }
    match cs.pick {
        Some(Pick::Attack(ship)) => Some(ArcPreview::Attack {
            ship,
            weapon: cs.weapon.filter(|w| matches!(w, Weapon::Primary { .. })),
        }),
        Some(Pick::CardAttack { ship, card }) => Some(ArcPreview::Attack {
            ship,
            weapon: Some(Weapon::Card { card }),
        }),
        None if free_measure(st) => {
            let (ship, arc) = m.arc?;
            (arc != ArcKind::Full).then_some(ArcPreview::Setup { ship, arc })
        }
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Broadcast {
    sent: Option<(u64, ArcPreview)>,
    at: std::time::Duration,
}

impl Broadcast {
    fn update(
        &mut self,
        now: std::time::Duration,
        seq: u64,
        preview: Option<ArcPreview>,
    ) -> Option<Signal> {
        let next = preview.map(|p| (seq, p));
        if self.sent == next && (next.is_none() || now.saturating_sub(self.at).as_secs() < 1) {
            return None;
        }
        self.sent = next;
        self.at = now;
        Some(Signal::AttackArc { seq, preview })
    }
}

/// Wysyłamy zmianę od razu. Odświeżenie raz na sekundę obsługuje limit
/// sygnałów i wznowienie połączenia bez transmisji na każdej klatce.
pub(super) fn publish(
    mut game: ResMut<Game>,
    cs: Res<ConsoleState>,
    m: Res<Measure>,
    time: Res<Time<Real>>,
    mut broadcast: Local<Broadcast>,
) {
    let Some(s) = game.session.as_ref().filter(|s| s.is_live()) else {
        broadcast.sent = None;
        return;
    };
    let st = s.state();
    let preview = local_preview(st, &cs, &m)
        .filter(|_| !s.is_live_game() || cs.pick.is_none_or(|pick| pick_window(st, s.me(), pick)));
    if let Some(signal) = broadcast.update(time.elapsed(), st.seq, preview)
        && let Some(s) = game.session.as_mut()
    {
        s.signal(signal);
    }
}

fn received(
    st: &GameState,
    from: PlayerId,
    live_game: bool,
    signal: Signal,
) -> Option<AutoOverlay> {
    let Signal::AttackArc {
        seq,
        preview: Some(preview),
    } = signal
    else {
        return None;
    };
    if st.seq != seq || st.mission.finished() || st.attack.is_some() || st.devices.choice.is_some()
    {
        return None;
    }
    match preview {
        ArcPreview::Attack { ship, weapon } => {
            let pick = match weapon {
                Some(Weapon::Card { card }) => Pick::CardAttack { ship, card },
                _ => Pick::Attack(ship),
            };
            if st.unit_owner(ship) != Some(from) || (live_game && !pick_window(st, from, pick)) {
                return None;
            }
            attack_bands(st, ship, weapon, false)
        }
        ArcPreview::Setup { ship, arc } => {
            let s = st.ship(ship)?;
            (free_measure(st) && arc != ArcKind::Full && ship_arcs(s).contains(&arc)).then(|| {
                AutoOverlay::Bands {
                    ship,
                    sectors: arc.sectors(s.turret),
                    range: (1, 3),
                }
            })
        }
    }
}

pub(crate) fn display_overlay(
    s: &Session,
    cs: &ConsoleState,
    m: &Measure,
    pointers: &Pointers,
) -> Option<AutoOverlay> {
    session_overlay(s, cs).or_else(|| {
        if !s.is_live()
            || cs.ability.active
            || (free_measure(s.state()) && (!m.is_empty() || m.captures_clicks()))
        {
            return None;
        }
        pointers
            .live
            .iter()
            .filter(|p| p.from != s.me())
            .find_map(|p| received(s.state(), p.from, s.is_live_game(), p.signal))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        GameId, apply,
        state::{ActionKind, Phase},
    };
    use std::time::Duration;

    fn setup() -> GameState {
        let mut st = GameState::new(GameId([7; 16]));
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: BaseSize::Medium,
                pose: Pose::default(),
                name: "Test".into(),
            },
        )
        .unwrap();
        let mut card = crate::testships::test_card("Pilot", 4, &["Front Arc", "Rear Arc"]);
        card.upgrades.push(ron::from_str(r#"(card:(xws:"dorsalturret", name:"Dorsal Turret"),
            slot:"Turret", points:0, charges:0, dual:false,
            attack:Some((arc:"Single Turret Arc", value:2, min_range:1, max_range:2, ordnance:false)))"#).unwrap());
        let ship = st.ships.get_mut(&1).unwrap();
        ship.card = Some(card);
        ship.turret = TurretFacing::Left;
        st
    }

    #[test]
    fn both_players_see_the_same_weapon_but_only_during_the_pick() {
        let mut st = setup();
        let host = PlayerId::Host;
        st.phase = Phase::Engagement;
        st.round = 1;
        st.first_player = Some(host);
        let mut cs = ConsoleState::default();
        let mut sender = Broadcast::default();
        let mut pointers = Pointers::default();
        let m = Measure::default();
        let mut now = Duration::ZERO;
        for (pick, weapon, sector, max) in [
            (Pick::Attack(1), None, Sector::Front, 3),
            (
                Pick::Attack(1),
                Some(Weapon::Primary { arc: 1 }),
                Sector::Rear,
                3,
            ),
            (Pick::CardAttack { ship: 1, card: 0 }, None, Sector::Left, 2),
        ] {
            cs.pick = Some(pick);
            cs.weapon = weapon;
            let preview = local_preview(&st, &cs, &m);
            let signal = sender.update(now, st.seq, preview).unwrap();
            pointers.add(&st, host, signal);
            assert_eq!(pointers.live.len(), 1);
            let remote = received(&st, host, true, pointers.live[0].signal);
            assert_eq!(remote, auto_overlay(&st, &cs));
            assert_eq!(
                remote,
                Some(AutoOverlay::Bands {
                    ship: 1,
                    sectors: vec![sector],
                    range: (1, max)
                })
            );
            assert_eq!(received(&st, host.opponent(), true, signal), None);
            assert_eq!(sender.update(now, st.seq, preview), None);
            now += Duration::from_secs(1);
            assert_eq!(sender.update(now, st.seq, preview), Some(signal));
        }
        let old = pointers.live[0].signal;
        cs.pick = None;
        let close = sender
            .update(now, st.seq, local_preview(&st, &cs, &m))
            .unwrap();
        pointers.add(&st, host, close);
        assert!(pointers.live.is_empty());
        assert_eq!(sender.update(now, st.seq, None), None);
        st.seq += 1;
        assert_eq!(received(&st, host, true, old), None);
        pointers.add(&st, host, old);
        assert!(pointers.live.is_empty());
    }

    #[test]
    fn setup_shares_only_arcs_and_never_action_or_ability_ranges() {
        let mut st = setup();
        let mut cs = ConsoleState::default();
        let mut m = Measure::default();
        m.toggle_arc(1, ArcKind::Rear);
        let signal = Signal::AttackArc {
            seq: st.seq,
            preview: local_preview(&st, &cs, &m),
        };
        assert!(received(&st, PlayerId::Guest, true, signal).is_some());
        m.toggle_arc(1, ArcKind::Full);
        assert_eq!(local_preview(&st, &cs, &m), None);
        st.phase = Phase::Activation;
        assert_eq!(received(&st, PlayerId::Guest, true, signal), None);
        cs.pick = Some(Pick::Action {
            ship: 1,
            kind: ActionKind::Lock,
            difficulty: icewing_core::squad::Difficulty::White,
        });
        assert_eq!(local_preview(&st, &cs, &m), None);
        cs.pick = Some(Pick::Attack(1));
        cs.ability.active = true;
        assert_eq!(local_preview(&st, &cs, &m), None);
    }
}
