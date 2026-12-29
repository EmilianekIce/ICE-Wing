use super::*;
use iroh::{EndpointAddr, defaults::prod};
use n0_future::time::sleep;
use pairing::{Route, contact};

fn key(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

async fn local() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0".parse::<std::net::SocketAddr>().unwrap())
        .unwrap()
        .alpns(vec![MATCH_ALPN.to_vec()])
        .bind()
        .await
        .unwrap()
}

fn client<'a>(ep: &'a Endpoint, state: &'a Shared, kind: Kind, name: &str) -> Queue<'a> {
    Queue {
        endpoint: ep,
        state,
        kind,
        name: name.into(),
        data: [1; 32],
        guest: key(7),
    }
}

fn ui(queue: &Queue<'_>) -> Matchmaker {
    Matchmaker {
        state: queue.state.clone(),
        started: Instant::now(),
        _cancel: oneshot::channel().0,
    }
}

async fn dial(a: &Queue<'_>, b: &Queue<'_>) -> (Option<Event>, Option<Event>) {
    let incoming = async {
        let incoming = b.endpoint.accept().await.unwrap();
        contact(b, Route::Incoming(Box::new(incoming))).await
    };
    tokio::join!(contact(a, Route::Dial(b.endpoint.addr())), incoming)
}

fn invitation() -> Ticket {
    Ticket::new(
        EndpointAddr::new(key(6))
            .with_relay_url(prod::default_eu_relay().url)
            .with_ip_addr("127.0.0.1:1234".parse().unwrap()),
    )
}

async fn approve(search: &Matchmaker, name: &str, browse: bool) {
    let mut view = View::default();
    let mut chosen = false;
    loop {
        if let Some(event) = search.poll(&mut view) {
            let Event::Prepare { guest, reply } = event else {
                panic!("unexpected event")
            };
            assert_eq!(guest, key(7));
            reply.send(invitation()).unwrap();
            std::future::pending::<()>().await;
        }
        if browse
            && !chosen
            && let Some(table) = view.tables.first()
        {
            assert_eq!(table.name, name);
            search.choose(&table.id);
            chosen = true;
        }
        if let Stage::Offer {
            name: other,
            accepted: false,
            ..
        } = &view.stage
        {
            assert_eq!(name, other);
            assert_eq!(chosen, browse);
            let mut stale = view.clone();
            stale.generation -= 1;
            search.answer(&stale, false);
            search.answer(&view, true);
        }
        sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn quick_and_public_tables_accept_both_directions_and_strip_ip() {
    timeout(Duration::from_secs(10), async {
        let (ep1, ep2) = tokio::join!(local(), local());
        for (one, two) in [
            (Kind::Quick, Kind::Quick),
            (Kind::Browse, Kind::Host),
            (Kind::Host, Kind::Browse),
        ] {
            let (s1, s2) = (Shared::default(), Shared::default());
            let a = client(&ep1, &s1, one, "Aurora");
            let b = client(&ep2, &s2, two, "Zenith");
            let (u1, u2) = (ui(&a), ui(&b));
            let (left, right) = tokio::select! {
                pair = dial(&a,&b) => pair,
                _ = approve(&u1, "Zenith", one==Kind::Browse) => unreachable!(),
                _ = approve(&u2, "Aurora", two==Kind::Browse) => unreachable!(),
            };
            let first_hosts = one == Kind::Host || (one == Kind::Quick && ep1.id() < ep2.id());
            let (Some(Event::Hosted), Some(Event::Join(ticket))) = (if first_hosts {
                (left, right)
            } else {
                (right, left)
            }) else {
                panic!("handoff failed")
            };
            assert_eq!(ticket.addr.id, key(6));
            assert_eq!(ticket.addr.ip_addrs().count(), 0);
            assert_eq!(ticket.addr.relay_urls().count(), 1);
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn simultaneous_dials_choose_one_shared_stream() {
    timeout(Duration::from_secs(10), async {
        let (ep1, ep2) = tokio::join!(local(), local());
        let (s1, s2) = (Shared::default(), Shared::default());
        let a = client(&ep1, &s1, Kind::Quick, "Aurora");
        let b = client(&ep2, &s2, Kind::Quick, "Zenith");
        let (u1, u2) = (ui(&a), ui(&b));
        let both = async { tokio::join!(dial(&a, &b), dial(&b, &a)) };
        let (ab, ba) = tokio::select! {
            pairs = both => pairs,
            _ = approve(&u1, "Zenith", false) => unreachable!(),
            _ = approve(&u2, "Aurora", false) => unreachable!(),
        };
        let links = [ab, ba].into_iter().filter(|(left, right)| {
            matches!(
                (left, right),
                (Some(Event::Hosted), Some(Event::Join(_)))
                    | (Some(Event::Join(_)), Some(Event::Hosted))
            )
        });
        assert_eq!(links.count(), 1);
        assert_eq!(s1.lock().unwrap().generation, 1);
        assert_eq!(s2.lock().unwrap().generation, 1);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn incompatible_data_or_modes_and_decline_leave_no_reservation() {
    timeout(Duration::from_secs(10), async {
        let (ep1, ep2) = tokio::join!(local(), local());
        let (s1, s2) = (Shared::default(), Shared::default());
        let a = client(&ep1, &s1, Kind::Quick, "Aurora");
        let mut b = client(&ep2, &s2, Kind::Host, "Zenith");
        assert!(matches!(dial(&a, &b).await, (None, None)));
        b.kind = Kind::Quick;
        b.data[0] = 9;
        assert_ne!(a.topic(), b.topic());
        assert!(matches!(dial(&a, &b).await, (None, None)));
        b.data = a.data;
        let decline = async {
            let u = ui(&a);
            let mut view = View::default();
            loop {
                u.poll(&mut view);
                if matches!(view.stage, Stage::Offer { .. }) {
                    u.answer(&view, false);
                    return;
                }
                sleep(Duration::from_millis(5)).await;
            }
        };
        let (outcome, ()) = tokio::join!(dial(&a, &b), decline);
        assert!(matches!(outcome, (None, None)));
        for state in [s1, s2] {
            let state = state.lock().unwrap();
            assert!(state.offer.is_none() && state.contacts.is_empty() && state.event.is_none());
        }
    })
    .await
    .unwrap();
}
