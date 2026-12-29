//! Próba sieci bez internetu: dwa endpointy iroh w jednym procesie na 127.0.0.1,
//! bez relay i bez usług n0. 100 ramek w obie strony, puls (RTT), zerwanie po stronie
//! gościa, ponowne połączenie w ciągu 10 s.

use std::time::{Duration, Instant};

use icewing_net::{
    Frame, Hello, NetCommand, NetConfig, NetEvent, NetHandle, RelayChoice, Role, Ticket,
};

const STEP_TIMEOUT: Duration = Duration::from_secs(15);
const FRAMES: usize = 100;

fn start(role: Role, name: &str) -> NetHandle {
    NetHandle::start(NetConfig {
        role,
        reserved_guest: None,
        relay: RelayChoice::Disabled,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        secret_key: None,
        hello: Hello::bare(name),
    })
    .expect("start sieci")
}

/// Czeka na zdarzenie spełniające `pick`; inne zdarzenia odkłada do `log`.
fn wait_for<T>(
    net: &NetHandle,
    who: &str,
    log: &mut Vec<String>,
    mut pick: impl FnMut(&NetEvent) -> Option<T>,
) -> T {
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            !left.is_zero(),
            "{who}: przekroczony czas; zdarzenia: {log:#?}"
        );
        if let Some(ev) = net.recv_timeout(left.min(Duration::from_millis(100))) {
            if let NetEvent::Fatal(e) = &ev {
                panic!("{who}: błąd krytyczny: {e}");
            }
            if let Some(v) = pick(&ev) {
                return v;
            }
            log.push(format!("{who}: {ev:?}"));
        }
    }
}

fn connected(ev: &NetEvent) -> Option<String> {
    match ev {
        NetEvent::Connected { peer, .. } => Some(peer.name.clone()),
        _ => None,
    }
}

fn disconnected(ev: &NetEvent) -> Option<()> {
    matches!(ev, NetEvent::Disconnected { .. }).then_some(())
}

/// Zbiera `n` ramek `Text` w kolejności nadejścia (inne ramki pomija).
fn collect_texts(net: &NetHandle, who: &str, log: &mut Vec<String>, n: usize) -> Vec<String> {
    let mut got = Vec::with_capacity(n);
    while got.len() < n {
        let t = wait_for(net, who, log, |ev| match ev {
            NetEvent::Frame(Frame::Text(t)) => Some(t.clone()),
            _ => None,
        });
        got.push(t);
    }
    got
}

fn exchange(host: &NetHandle, guest: &NetHandle, tag: &str, n: usize, log: &mut Vec<String>) {
    for i in 0..n {
        host.send_frame(Frame::Text(format!("{tag}-h{i}")));
        guest.send_frame(Frame::Text(format!("{tag}-g{i}")));
    }
    let at_guest = collect_texts(guest, "gość", log, n);
    let at_host = collect_texts(host, "host", log, n);
    let want_guest: Vec<String> = (0..n).map(|i| format!("{tag}-h{i}")).collect();
    let want_host: Vec<String> = (0..n).map(|i| format!("{tag}-g{i}")).collect();
    assert_eq!(at_guest, want_guest, "gość: zła treść lub kolejność");
    assert_eq!(at_host, want_host, "host: zła treść lub kolejność");
}

#[test]
fn reserved_host_rejects_an_earlier_connection_from_another_guest() {
    let key = [47; 32];
    let guest_id = iroh::SecretKey::from_bytes(&key).public();
    let start_role = |role, secret_key, reserved_guest, name| {
        NetHandle::start(NetConfig {
            role,
            reserved_guest,
            relay: RelayChoice::Disabled,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            secret_key,
            hello: Hello::bare(name),
        })
        .unwrap()
    };
    let host = start_role(Role::Host, None, Some(guest_id), "host");
    let mut log = vec![];
    let ticket = wait_for(&host, "host", &mut log, |ev| match ev {
        NetEvent::Listening { ticket } => Some(ticket.clone()),
        _ => None,
    });
    let other = start(Role::Join(ticket.clone()), "other");
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        assert!(Instant::now() < deadline, "guest did not receive a refusal");
        match other.recv_timeout(Duration::from_millis(100)) {
            Some(NetEvent::Connected { .. }) => panic!("seat taken by a different guest"),
            Some(NetEvent::Fatal(_)) => break,
            _ => {}
        }
    }
    let guest = start_role(Role::Join(ticket), Some(key), None, "matched");
    assert_eq!(wait_for(&guest, "matched", &mut log, connected), "host");
    assert_eq!(wait_for(&host, "host", &mut log, connected), "matched");
}

#[test]
fn loopback_100_frames_disconnect_reconnect() {
    let mut log = Vec::new();

    let host = start(Role::Host, "host");
    let ticket: Ticket = wait_for(&host, "host", &mut log, |ev| match ev {
        NetEvent::Listening { ticket } => Some(ticket.clone()),
        _ => None,
    });
    assert!(
        ticket.addr.ip_addrs().any(|a| a.ip().is_loopback()),
        "ticket bez adresu 127.0.0.1: {:?}",
        ticket.addr
    );
    assert!(ticket.addr.relay_urls().next().is_none(), "ticket z relay");
    // Gość dostaje ticket tak jak użytkownik: jako tekst.
    let ticket: Ticket = ticket.to_string().parse().expect("ticket z tekstu");

    let guest = start(Role::Join(ticket), "guest");
    assert_eq!(wait_for(&guest, "gość", &mut log, connected), "host");
    assert_eq!(wait_for(&host, "host", &mut log, connected), "guest");

    // 100 ramek w obie strony, kolejność zachowana.
    exchange(&host, &guest, "a", FRAMES, &mut log);

    // Puls: transport sam wysyła Ping co 1 s i mierzy RTT z Pong (ramki nie wychodzą wyżej).
    let rtt = wait_for(&guest, "gość", &mut log, |ev| match ev {
        NetEvent::Rtt(r) => Some(*r),
        NetEvent::Frame(Frame::Ping(_) | Frame::Pong(_)) => panic!("puls poza transportem"),
        _ => None,
    });
    assert!(rtt < Duration::from_secs(1), "RTT {rtt:?}");

    // Zerwanie po stronie gościa i ponowne połączenie w ciągu 10 s.
    let t0 = Instant::now();
    guest.send(NetCommand::Disconnect);
    wait_for(&guest, "gość", &mut log, disconnected);
    wait_for(&host, "host", &mut log, disconnected);
    assert_eq!(wait_for(&guest, "gość", &mut log, connected), "host");
    assert_eq!(wait_for(&host, "host", &mut log, connected), "guest");
    let took = t0.elapsed();
    assert!(
        took < Duration::from_secs(10),
        "ponowne połączenie trwało {took:?}"
    );
    eprintln!("ponowne połączenie po {took:?}");

    // Po powrocie ramki znów przechodzą w obie strony.
    exchange(&host, &guest, "b", FRAMES, &mut log);

    drop(guest);
    drop(host);
}
