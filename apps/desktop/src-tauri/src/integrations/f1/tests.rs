use std::time::Duration;

use tokio::net::UdpSocket;

use super::packets::fake;
use super::*;
use crate::appearance::SystemState;
use crate::locale::{Locale, texts_for};

fn fr() -> &'static Texts {
    texts_for(Locale::Fr)
}

fn text(states: &States, id: &str) -> String {
    match states.get(id) {
        Some(StateValue::Text(s)) => s.clone(),
        other => panic!("{id}: {other:?}"),
    }
}

fn on(states: &States, id: &str) -> bool {
    match states.get(id) {
        Some(StateValue::On(b)) => *b,
        other => panic!("{id}: {other:?}"),
    }
}

fn take(car: &mut Car, bytes: &[u8]) {
    let (h, p) = packets::read(bytes).expect("a packet");
    car.take(h.session, p);
}

#[test]
fn every_declared_state_is_published() {
    let s = Car::default().states(fr());
    for a in DECLARATION.actions {
        assert!(a.display, "{}: the game takes no commands", a.id);
        for id in a.state.iter().chain(a.value.iter()) {
            assert!(s.contains_key(*id), "{id} is never published");
        }
    }
}

#[test]
fn the_buttons_show_the_players_race() {
    let mut car = Car::default();
    let s = car.states(fr());
    assert_eq!(text(&s, "lap"), "—");
    assert_eq!(text(&s, "position"), "—");
    assert_eq!(text(&s, "fuel"), "—");

    take(&mut car, &fake::lap(&packets::FORMAT_2025, 9, 2, 4, 12));
    assert_eq!(text(&car.states(fr()), "lap"), "12");
    take(&mut car, &fake::session(&packets::FORMAT_2025, 9, 58, 2));
    take(
        &mut car,
        &fake::status(&packets::FORMAT_2025, 9, 2, 3, true, 1.24),
    );
    take(
        &mut car,
        &fake::telemetry(&packets::FORMAT_2025, 9, 2, true),
    );
    let s = car.states(fr());
    assert_eq!(text(&s, "lap"), "12/58");
    assert_eq!(text(&s, "position"), "P4");
    assert_eq!(text(&s, "fuel"), "+1,2 tours");
    assert!(on(&s, "yellow_flag") && !on(&s, "blue_flag") && !on(&s, "red_flag"));
    assert!(on(&s, "vsc") && !on(&s, "safety_car"));
    assert!(on(&s, "drs") && on(&s, "drs_allowed"));
    assert_eq!(
        text(&car.states(texts_for(Locale::En)), "fuel"),
        "+1.2 laps"
    );

    take(&mut car, &fake::session(&packets::FORMAT_2025, 9, 58, 3)); // formation lap
    take(
        &mut car,
        &fake::status(&packets::FORMAT_2025, 9, 2, 4, false, -0.42),
    );
    let s = car.states(fr());
    assert!(on(&s, "safety_car") && !on(&s, "vsc"));
    assert!(on(&s, "red_flag") && !on(&s, "yellow_flag"));
    assert_eq!(text(&s, "fuel"), "-0,4 tours");
    take(
        &mut car,
        &fake::status(&packets::FORMAT_2025, 9, 2, 2, false, -0.01),
    );
    let s = car.states(fr());
    assert!(on(&s, "blue_flag"));
    assert_eq!(text(&s, "fuel"), "+0,0 tours");

    // Another session starts from nothing.
    take(
        &mut car,
        &fake::telemetry(&packets::FORMAT_2025, 10, 2, false),
    );
    let s = car.states(fr());
    assert_eq!(text(&s, "lap"), "—");
    assert!(!on(&s, "blue_flag"));
}

#[test]
fn settings_are_checked() {
    let ok = F1Settings {
        enabled: true,
        port: 20777,
        forward: vec![20778, 20779],
        broadcast: false,
    };
    assert_eq!(ok.check(), Ok(()));
    let with = |port, forward: Vec<u16>| F1Settings {
        enabled: true,
        port,
        forward,
        broadcast: false,
    };
    assert_eq!(with(80, vec![]).check(), Err(SettingsError::Port));
    assert_eq!(with(20777, vec![0]).check(), Err(SettingsError::Port));
    assert_eq!(
        with(20777, vec![20777]).check(),
        Err(SettingsError::ForwardLoop)
    );
    assert_eq!(
        with(20777, vec![20778, 20778]).check(),
        Err(SettingsError::ForwardLoop)
    );
    assert_eq!(
        with(20777, (30000..30005).collect()).check(),
        Err(SettingsError::TooManyForwards)
    );
    // Older files and missing fields read as the defaults.
    let read: F1Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(read, F1Settings::default());
    assert!(!read.enabled);
    assert!(!read.broadcast, "broadcast off by default");
}

/// A free local UDP port (taken and given back).
async fn free_port() -> u16 {
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    s.local_addr().unwrap().port()
}

struct Running {
    settings: watch::Sender<F1Settings>,
    status: watch::Receiver<F1Status>,
    state: watch::Receiver<SystemState>,
}

/// Ports « another program » holds, for [`fake_others`].
static OTHERS: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());

fn fake_others(port: u16) -> Option<String> {
    OTHERS
        .lock()
        .unwrap()
        .contains(&port)
        .then(|| "Project Aeternum.exe".to_owned())
}

fn start(settings: F1Settings) -> Running {
    let (settings_tx, settings_rx) = watch::channel(settings);
    let (status_tx, status) = watch::channel(F1Status::Off);
    let (state_tx, state) = watch::channel(SystemState::default());
    tokio::spawn(run(
        settings_rx,
        status_tx,
        StatePublisher::new(ID, state_tx),
        fr(),
        fake_others,
    ));
    Running {
        settings: settings_tx,
        status,
        state,
    }
}

async fn until<T: Clone>(rx: &mut watch::Receiver<T>, what: impl Fn(&T) -> bool) -> T {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let now = rx.borrow_and_update().clone();
            if what(&now) {
                return now;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("in time")
}

fn known(state: &SystemState) -> Option<&States> {
    match state.integrations.get(ID) {
        Some(Observed::Known(s)) => Some(s),
        _ => None,
    }
}

#[tokio::test]
async fn packets_are_relayed_untouched_and_read() {
    let port = free_port().await;
    let overlay = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![overlay.local_addr().unwrap().port()],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;

    let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let lap = fake::lap(&packets::FORMAT_2025, 3, 0, 2, 7);
    game.send_to(&lap, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let mut buf = vec![0; 4096];
    let (len, _) = tokio::time::timeout(Duration::from_secs(5), overlay.recv_from(&mut buf))
        .await
        .expect("relayed")
        .unwrap();
    assert_eq!(&buf[..len], lap.as_slice());

    let state = until(&mut r.state, |s| known(s).is_some()).await;
    assert_eq!(text(known(&state).unwrap(), "position"), "P2");
    assert_eq!(
        *r.status.borrow(),
        F1Status::Receiving {
            format: 2025,
            supported: true
        }
    );

    // Another format: relayed, said, never read.
    let mut old = fake::lap(&packets::FORMAT_2025, 3, 0, 9, 9);
    old[0..2].copy_from_slice(&2024_u16.to_le_bytes());
    game.send_to(&old, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let (len, _) = tokio::time::timeout(Duration::from_secs(5), overlay.recv_from(&mut buf))
        .await
        .expect("relayed")
        .unwrap();
    assert_eq!(&buf[..len], old.as_slice());
    until(&mut r.status, |s| {
        *s == F1Status::Receiving {
            format: 2024,
            supported: false,
        }
    })
    .await;
    assert_eq!(text(known(&r.state.borrow()).unwrap(), "position"), "P2");

    // Turned off: buttons unavailable, port given back.
    r.settings.send_modify(|s| s.enabled = false);
    until(&mut r.status, |s| *s == F1Status::Off).await;
    let state = until(&mut r.state, |s| {
        s.integrations.get(ID) == Some(&Observed::Unavailable)
    })
    .await;
    assert!(known(&state).is_none());
    UdpSocket::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("the port is free again");
}

#[tokio::test]
async fn a_relay_to_a_closed_port_never_stops_the_listener() {
    let port = free_port().await;
    let closed = free_port().await;
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![closed],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    for lap in 1..=3 {
        game.send_to(
            &fake::lap(&packets::FORMAT_2025, 1, 0, 1, lap),
            (Ipv4Addr::LOCALHOST, port),
        )
        .await
        .unwrap();
        let state = until(&mut r.state, |s| {
            known(s).is_some_and(|k| text(k, "lap") == lap.to_string())
        })
        .await;
        assert!(known(&state).is_some());
    }
}

#[tokio::test]
async fn a_port_in_use_is_said_and_tried_again() {
    let taken = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::PortBusy).await;
    drop(taken);
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
}

#[tokio::test]
async fn the_real_games_2026_packets_show_the_race() {
    let port = free_port().await;
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let packets = packets::real_2026();
    // Up to the last yellow Car Status packet.
    for (_, bytes) in &packets[..6] {
        game.send_to(bytes, (Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
    }
    let state = until(&mut r.state, |s| {
        known(s).is_some_and(|k| on(k, "yellow_flag") && text(k, "lap") == "2/5")
    })
    .await;
    let k = known(&state).unwrap();
    assert_eq!(text(k, "position"), "P22");
    assert_eq!(text(k, "fuel"), "+0,6 tours");
    assert!(!on(k, "drs_allowed") && !on(k, "safety_car"));
    assert_eq!(
        *r.status.borrow(),
        F1Status::Receiving {
            format: 2026,
            supported: true
        }
    );
    // The first one after: green.
    game.send_to(&packets[6].1, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    until(&mut r.state, |s| {
        known(s).is_some_and(|k| !on(k, "yellow_flag"))
    })
    .await;
}

#[tokio::test]
async fn another_program_on_the_port_is_never_shared() {
    let port = free_port().await;
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    // Another program comes on the port (Windows: on 0.0.0.0, beside
    // Padboard's 127.0.0.1): Padboard leaves it.
    OTHERS.lock().unwrap().push(port);
    until(&mut r.status, |s| *s == F1Status::PortBusy).await;
    until(&mut r.state, |s| {
        s.integrations.get(ID) == Some(&Observed::Unavailable)
    })
    .await;
    UdpSocket::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("the port is given back");
    // Gone: Padboard listens again.
    OTHERS.lock().unwrap().retain(|&p| p != port);
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
}

#[tokio::test]
async fn a_program_already_on_the_port_is_said_before_binding() {
    let port = free_port().await;
    OTHERS.lock().unwrap().push(port);
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::PortBusy).await;
    // Nothing bound meanwhile.
    UdpSocket::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("never bound");
    OTHERS.lock().unwrap().retain(|&p| p != port);
}

#[tokio::test]
async fn broadcast_listens_on_every_address() {
    let port = free_port().await;
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: true,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    // Bound to 0.0.0.0: the wildcard address is taken.
    assert!(
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
            .await
            .is_err()
    );
    let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    game.send_to(
        &fake::lap(&packets::FORMAT_2026, 1, 0, 3, 1),
        (Ipv4Addr::LOCALHOST, port),
    )
    .await
    .unwrap();
    until(&mut r.state, |s| {
        known(s).is_some_and(|k| text(k, "position") == "P3")
    })
    .await;
    // Back to 127.0.0.1 only.
    r.settings.send_modify(|s| s.broadcast = false);
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
}

#[tokio::test]
async fn silence_greys_the_buttons_while_the_port_is_watched() {
    let port = free_port().await;
    let mut r = start(F1Settings {
        enabled: true,
        port,
        forward: vec![],
        broadcast: false,
    });
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    game.send_to(
        &fake::lap(&packets::FORMAT_2026, 1, 0, 4, 2),
        (Ipv4Addr::LOCALHOST, port),
    )
    .await
    .unwrap();
    until(&mut r.state, |s| known(s).is_some()).await;
    assert!(matches!(*r.status.borrow(), F1Status::Receiving { .. }));
    // The game stops sending (menus, closed). The port is looked at
    // every 3 s meanwhile, which must not put the silence off (rc.3:
    // the buttons never greyed out).
    let started = tokio::time::Instant::now();
    until(&mut r.status, |s| *s == F1Status::Waiting).await;
    let state = until(&mut r.state, |s| {
        s.integrations.get(ID) == Some(&Observed::Unavailable)
    })
    .await;
    assert!(known(&state).is_none());
    let took = started.elapsed();
    assert!(
        took >= SILENCE - Duration::from_millis(500) && took < SILENCE + Duration::from_secs(2),
        "greyed after {took:?}"
    );
}
