//! The session against a fake Discord (frames over an in-memory pipe) and
//! a fake token endpoint.

use std::sync::Mutex;

use super::*;
use crate::appearance::SystemState;
use crate::integrations::StateValue;

const CLIENT: &str = "1447000000000000000";

/// What the fake Discord holds, shared with the test.
#[derive(Default)]
struct Fake {
    voice: Voice,
    /// Access tokens Discord accepts.
    valid: Vec<String>,
    /// Ignores every change (to check the answer is verified).
    stubborn: bool,
    authorizations: usize,
    /// Sends this event at the next frame it reads.
    push: Option<Voice>,
    /// Discord starting (Windows test plan 40.4, rc.2): it closes this
    /// many connections with « User logged out »…
    logged_out: usize,
    /// … then ignores the handshake of this many, and serves one
    /// connection at a time: the next waits until the ignored one is
    /// closed by Padboard.
    ignored: usize,
    /// Never answers the authorization dialog.
    silent_dialog: bool,
    connections: usize,
    gate: Option<Arc<tokio::sync::Semaphore>>,
}

fn voice_json(v: Voice) -> Value {
    json!({ "mute": v.mute, "deaf": v.deaf, "input": {}, "output": {} })
}

/// Discord's own rules, as the trial saw them: the microphone cannot be
/// turned off while the sound is, turning it on turns the sound on.
fn set(v: &mut Voice, args: &Value) {
    if let Some(deaf) = args["deaf"].as_bool() {
        v.deaf = deaf;
    }
    match args["mute"].as_bool() {
        Some(false) => {
            v.mute = false;
            v.deaf = false;
        }
        Some(true) if !v.deaf => v.mute = true,
        _ => {}
    }
}

async fn serve(pipe: tokio::io::DuplexStream, fake: Arc<Mutex<Fake>>) {
    use tokio::io::AsyncWriteExt as _;
    let (mut read, mut write) = tokio::io::split(pipe);
    let Ok((op, hello)) = ipc::read_frame(&mut read).await else {
        return;
    };
    assert_eq!(op, OP_HANDSHAKE);
    assert_eq!(hello["client_id"], CLIENT);
    let (logged_out, ignored, gate) = {
        let mut f = fake.lock().unwrap();
        f.connections += 1;
        let n = f.connections;
        (
            n <= f.logged_out,
            n > f.logged_out && n <= f.logged_out + f.ignored,
            f.gate.clone(),
        )
    };
    if logged_out {
        let close = json!({ "code": 1000, "message": "User logged out" });
        let _ = write.write_all(&ipc::frame(ipc::OP_CLOSE, &close)).await;
        return;
    }
    let _permit = match gate {
        Some(gate) => Some(gate.acquire_owned().await.unwrap()),
        None => None,
    };
    if ignored {
        // Holds its turn until Padboard closes the connection.
        while ipc::read_frame(&mut read).await.is_ok() {}
        return;
    }
    let ready = json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } });
    let _ = write.write_all(&ipc::frame(ipc::OP_FRAME, &ready)).await;
    while let Ok((_, msg)) = ipc::read_frame(&mut read).await {
        let (event, answer) = {
            let mut f = fake.lock().unwrap();
            let event = f.push.take().map(|v| {
                f.voice = v;
                json!({ "cmd": "DISPATCH", "evt": "VOICE_SETTINGS_UPDATE", "data": voice_json(v) })
            });
            let ok =
                |data: Value| json!({ "cmd": msg["cmd"], "nonce": msg["nonce"], "data": data });
            let err = |code: i64| {
                json!({ "cmd": msg["cmd"], "evt": "ERROR", "nonce": msg["nonce"],
                        "data": { "code": code, "message": "nope" } })
            };
            let answer = match msg["cmd"].as_str().unwrap_or("") {
                "AUTHORIZE" if f.silent_dialog => continue,
                "AUTHORIZE" => {
                    f.authorizations += 1;
                    ok(json!({ "code": "code1" }))
                }
                "AUTHENTICATE" => {
                    let token = msg["args"]["access_token"].as_str().unwrap_or("");
                    if f.valid.iter().any(|t| t == token) {
                        ok(json!({ "user": { "username": "hugo" } }))
                    } else {
                        err(4009)
                    }
                }
                "GET_VOICE_SETTINGS" => ok(voice_json(f.voice)),
                "SUBSCRIBE" => ok(json!({ "evt": msg["evt"] })),
                "SET_VOICE_SETTINGS" => {
                    if !f.stubborn {
                        let mut v = f.voice;
                        set(&mut v, &msg["args"]);
                        f.voice = v;
                    }
                    ok(voice_json(f.voice))
                }
                other => panic!("unexpected command {other}"),
            };
            (event, answer)
        };
        for v in event.iter().chain([&answer]) {
            if write
                .write_all(&ipc::frame(ipc::OP_FRAME, v))
                .await
                .is_err()
            {
                return;
            }
        }
    }
}

struct Endpoint {
    calls: Mutex<Vec<Grant>>,
}

impl TokenEndpoint for Endpoint {
    fn exchange<'a>(
        &'a self,
        client_id: &'a str,
        secret: &'a str,
        grant: &'a Grant,
    ) -> BoxFuture<'a, Result<Tokens, ExchangeError>> {
        Box::pin(async move {
            assert_eq!(client_id, CLIENT);
            self.calls.lock().unwrap().push(grant.clone());
            if secret != "s3cret" {
                return Err(ExchangeError::Refused("invalid_client".into()));
            }
            let access = match grant {
                Grant::Code(c) if c == "code1" => "a1",
                Grant::Refresh(r) if r == "r1" => "a2",
                _ => return Err(ExchangeError::Refused("invalid_grant".into())),
            };
            Ok(Tokens {
                access: access.into(),
                refresh: Some("r1".into()),
                expires_at: oauth::now() + 3600,
            })
        })
    }
}

struct Rig {
    discord: Arc<Discord>,
    fake: Arc<Mutex<Fake>>,
    state: watch::Receiver<SystemState>,
    saved: Arc<Mutex<Vec<DiscordSettings>>>,
    endpoint: Arc<Endpoint>,
    /// Discord is running (else connecting fails).
    running: Arc<std::sync::atomic::AtomicBool>,
    /// The fake Discord's side of the current connection.
    server: Arc<Mutex<Option<tauri::async_runtime::JoinHandle<()>>>>,
}

fn rig(settings: DiscordSettings, fake: Fake) -> Rig {
    let fake = Arc::new(Mutex::new(fake));
    let (tx, state) = watch::channel(SystemState::default());
    let saved = Arc::new(Mutex::new(Vec::new()));
    let endpoint = Arc::new(Endpoint {
        calls: Mutex::default(),
    });
    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let server = Arc::new(Mutex::new(None));
    let connect: Connect = {
        let fake = Arc::clone(&fake);
        let running = Arc::clone(&running);
        let server = Arc::clone(&server);
        Arc::new(move || {
            let fake = Arc::clone(&fake);
            let running = running.load(std::sync::atomic::Ordering::SeqCst);
            let server = Arc::clone(&server);
            Box::pin(async move {
                if !running {
                    return Err("no socket".into());
                }
                let (ours, theirs) = tokio::io::duplex(64 * 1024);
                *server.lock().unwrap() = Some(tauri::async_runtime::spawn(serve(theirs, fake)));
                Ok((Box::new(ours) as Box<dyn Pipe>, "fake".into()))
            })
        })
    };
    let save: Save = {
        let saved = Arc::clone(&saved);
        Box::new(move |s| saved.lock().unwrap().push(s.clone()))
    };
    let discord = Discord::start(
        settings,
        StatePublisher::new(ID, tx),
        Arc::clone(&endpoint) as Arc<dyn TokenEndpoint>,
        Some(connect),
        save,
    );
    Rig {
        discord,
        fake,
        state,
        saved,
        endpoint,
        running,
        server,
    }
}

fn configured(tokens: Option<Tokens>) -> DiscordSettings {
    DiscordSettings {
        client_id: CLIENT.into(),
        secret: Some("s3cret".into()),
        tokens,
    }
}

async fn status_is(rig: &Rig, want: impl Fn(&DiscordStatus) -> bool) {
    let mut status = rig.discord.status();
    tokio::time::timeout(Duration::from_secs(10), status.wait_for(|s| want(s)))
        .await
        .unwrap_or_else(|_| panic!("status stayed {:?}", rig.discord.view().status))
        .unwrap();
}

async fn states_are(rig: &mut Rig, muted: bool, deafened: bool) {
    let want = Observed::Known(states(Voice {
        mute: muted,
        deaf: deafened,
    }));
    let got = tokio::time::timeout(
        Duration::from_secs(5),
        rig.state
            .wait_for(|s| s.integrations.get(ID) == Some(&want)),
    )
    .await
    .is_ok();
    assert!(
        got,
        "states {:?}, wanted {want:?}",
        rig.state.borrow().integrations.get(ID)
    );
}

fn on(s: &States, id: &str) -> bool {
    s.get(id) == Some(&StateValue::On(true))
}

#[test]
fn the_microphone_follows_the_sound_like_discord() {
    let s = states(Voice {
        mute: false,
        deaf: true,
    });
    assert!(on(&s, "muted") && on(&s, "deafened"));
    // The microphone while the sound is off: both back on.
    let (args, want) = change(
        Voice {
            mute: false,
            deaf: true,
        },
        Toggle::Mute,
    );
    assert_eq!(args, json!({ "mute": false, "deaf": false }));
    assert_eq!(want, Voice::default());
    let (args, _) = change(Voice::default(), Toggle::Mute);
    assert_eq!(args, json!({ "mute": true }));
    let (args, want) = change(
        Voice {
            mute: true,
            deaf: false,
        },
        Toggle::Deafen,
    );
    assert_eq!(args, json!({ "deaf": true }));
    assert!(want.mute && want.deaf);
}

#[test]
fn settings_never_print_their_secrets() {
    let s = configured(Some(Tokens {
        access: "acc-xyz".into(),
        refresh: Some("ref-xyz".into()),
        expires_at: 1,
    }));
    let printed = format!("{s:?}");
    assert!(
        !printed.contains("s3cret") && !printed.contains("xyz"),
        "{printed}"
    );
    assert!(valid_client_id(CLIENT));
    assert!(!valid_client_id("12ab"));
    assert!(!valid_client_id(""));
}

#[tokio::test]
async fn not_set_up_refuses_presses() {
    let r = rig(DiscordSettings::default(), Fake::default());
    status_is(&r, |s| *s == DiscordStatus::NotSetUp).await;
    assert!(matches!(
        r.discord.perform("mute").await,
        Err(ActionError::Unavailable(_))
    ));
    assert!(r.discord.set("12", None).is_err());
}

#[tokio::test]
async fn authorized_once_then_buttons_follow_discord() {
    let mut r = rig(configured(None), Fake::default());
    status_is(&r, |s| {
        matches!(s, DiscordStatus::NeedsAuthorization { problem: None })
    })
    .await;
    assert!(matches!(
        r.discord.perform("mute").await,
        Err(ActionError::Unavailable(_))
    ));
    r.fake.lock().unwrap().valid.push("a1".into());
    r.discord.authorize();
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    states_are(&mut r, false, false).await;
    // The tokens are kept.
    let saved = r.saved.lock().unwrap().last().cloned().unwrap();
    assert_eq!(saved.tokens.unwrap().access, "a1");
    assert!(r.discord.view().authorized);

    r.discord.perform("mute").await.unwrap();
    states_are(&mut r, true, false).await;
    r.discord.perform("deafen").await.unwrap();
    states_are(&mut r, true, true).await;
    r.discord.perform("deafen").await.unwrap();
    states_are(&mut r, true, false).await;
    // Sound off, then the microphone: both back on (Discord refuses
    // `mute: true` then, the trial's first run).
    r.discord.perform("mute").await.unwrap();
    r.discord.perform("deafen").await.unwrap();
    states_are(&mut r, true, true).await;
    r.discord.perform("mute").await.unwrap();
    states_are(&mut r, false, false).await;
    assert_eq!(r.fake.lock().unwrap().voice, Voice::default());

    // Discord's own button: an event.
    r.fake.lock().unwrap().push = Some(Voice {
        mute: true,
        deaf: false,
    });
    r.discord.perform("deafen").await.unwrap();
    states_are(&mut r, true, true).await;
    assert_eq!(r.fake.lock().unwrap().authorizations, 1);
}

#[tokio::test]
async fn a_change_discord_did_not_make_is_an_error() {
    let mut r = rig(
        configured(Some(Tokens {
            access: "a1".into(),
            refresh: Some("r1".into()),
            expires_at: oauth::now() + 3600,
        })),
        Fake {
            valid: vec!["a1".into()],
            stubborn: true,
            ..Fake::default()
        },
    );
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    let err = r.discord.perform("mute").await.unwrap_err();
    assert!(matches!(err, ActionError::Failed(_)), "{err:?}");
    states_are(&mut r, false, false).await;
    // Never Discord's dialog: the saved authorization was enough.
    assert_eq!(r.fake.lock().unwrap().authorizations, 0);
}

#[tokio::test]
async fn an_expired_token_is_renewed_without_the_dialog() {
    let r = rig(
        configured(Some(Tokens {
            access: "old".into(),
            refresh: Some("r1".into()),
            expires_at: 0,
        })),
        Fake {
            valid: vec!["a2".into()],
            ..Fake::default()
        },
    );
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    assert_eq!(
        *r.endpoint.calls.lock().unwrap(),
        [Grant::Refresh("r1".into())]
    );
    assert_eq!(
        r.saved
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .tokens
            .as_ref()
            .unwrap()
            .access,
        "a2"
    );
    assert_eq!(r.fake.lock().unwrap().authorizations, 0);
}

#[tokio::test]
async fn a_revoked_authorization_is_asked_again() {
    let r = rig(
        configured(Some(Tokens {
            access: "a1".into(),
            refresh: Some("gone".into()),
            expires_at: oauth::now() + 3600,
        })),
        Fake::default(),
    );
    status_is(&r, |s| {
        matches!(
            s,
            DiscordStatus::NeedsAuthorization {
                problem: Some(AuthProblem::Expired)
            }
        )
    })
    .await;
    assert!(!r.discord.view().authorized);
}

#[tokio::test]
async fn a_wrong_secret_is_said() {
    let r = rig(
        DiscordSettings {
            secret: Some("wrong".into()),
            ..configured(None)
        },
        Fake::default(),
    );
    status_is(&r, |s| {
        matches!(s, DiscordStatus::NeedsAuthorization { .. })
    })
    .await;
    r.discord.authorize();
    status_is(&r, |s| {
        matches!(
            s,
            DiscordStatus::NeedsAuthorization {
                problem: Some(AuthProblem::Secret)
            }
        )
    })
    .await;
}

#[tokio::test]
async fn a_dialog_left_unanswered_is_said_apart_from_a_refusal() {
    let r = rig(
        configured(None),
        Fake {
            silent_dialog: true,
            ..Fake::default()
        },
    );
    status_is(&r, |s| {
        matches!(s, DiscordStatus::NeedsAuthorization { .. })
    })
    .await;
    r.discord.authorize();
    status_is(&r, |s| {
        matches!(
            s,
            DiscordStatus::NeedsAuthorization {
                problem: Some(AuthProblem::TimedOut)
            }
        )
    })
    .await;
}

/// Windows test plan 40.4 (rc.2): Discord restarted closed the first
/// connections with « User logged out », then never answered that
/// Padboard's handshakes until it was restarted. Each unanswered
/// connection stayed open; every attempt must start afresh.
#[tokio::test]
async fn discord_starting_then_answering_a_new_connection() {
    let mut r = rig(
        configured(Some(Tokens {
            access: "a1".into(),
            refresh: None,
            expires_at: oauth::now() + 3600,
        })),
        Fake {
            valid: vec!["a1".into()],
            logged_out: 3,
            ignored: 1,
            gate: Some(Arc::new(tokio::sync::Semaphore::new(1))),
            ..Fake::default()
        },
    );
    // 3 closes, one ignored handshake (ANSWER), each followed by AGAIN.
    let mut status = r.discord.status();
    tokio::time::timeout(
        AGAIN * 5 + ANSWER * 2,
        status.wait_for(|s| *s == DiscordStatus::Connected),
    )
    .await
    .unwrap_or_else(|_| {
        panic!(
            "status stayed {:?} after {} connections",
            r.discord.view().status,
            r.fake.lock().unwrap().connections
        )
    })
    .unwrap();
    states_are(&mut r, false, false).await;
    assert_eq!(r.fake.lock().unwrap().authorizations, 0);
}

#[test]
fn new_settings_never_show_discord_closed() {
    let r = tauri::async_runtime::block_on(async {
        let r = rig(configured(None), Fake::default());
        status_is(&r, |s| {
            matches!(s, DiscordStatus::NeedsAuthorization { .. })
        })
        .await;
        r
    });
    let mut status = r.discord.status();
    status.borrow_and_update();
    r.discord.set(CLIENT, Some("other")).unwrap();
    tauri::async_runtime::block_on(async {
        let seen = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if status.changed().await.is_err() {
                    return None;
                }
                let s = status.borrow_and_update().clone();
                if s == DiscordStatus::Closed {
                    return Some(s);
                }
            }
        })
        .await;
        assert!(
            !matches!(seen, Ok(Some(_))),
            "« not running » shown after new settings"
        );
    });
}

#[tokio::test]
async fn discord_closed_then_back() {
    let mut r = rig(
        configured(Some(Tokens {
            access: "a1".into(),
            refresh: None,
            expires_at: oauth::now() + 3600,
        })),
        Fake {
            valid: vec!["a1".into()],
            ..Fake::default()
        },
    );
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    states_are(&mut r, false, false).await;
    // Discord quits: the buttons are unavailable, looked for again.
    r.running.store(false, std::sync::atomic::Ordering::SeqCst);
    r.server.lock().unwrap().take().unwrap().abort();
    status_is(&r, |s| *s == DiscordStatus::Closed).await;
    tokio::time::timeout(
        Duration::from_secs(5),
        r.state
            .wait_for(|s| s.integrations.get(ID) == Some(&Observed::Unavailable)),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(
        r.discord.perform("mute").await,
        Err(ActionError::Unavailable(_))
    ));
    // Back: connected again within the retry delay, no dialog.
    r.running.store(true, std::sync::atomic::Ordering::SeqCst);
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    states_are(&mut r, false, false).await;
    assert_eq!(r.fake.lock().unwrap().authorizations, 0);
}

#[tokio::test]
async fn the_secret_stays_and_a_new_application_forgets_the_authorization() {
    let r = rig(
        configured(Some(Tokens {
            access: "a1".into(),
            refresh: None,
            expires_at: oauth::now() + 3600,
        })),
        Fake {
            valid: vec!["a1".into()],
            ..Fake::default()
        },
    );
    status_is(&r, |s| *s == DiscordStatus::Connected).await;
    r.discord.set(CLIENT, None).unwrap();
    let view = r.discord.view();
    assert!(view.has_secret && view.authorized);
    r.discord.set("1447000000000000001", None).unwrap();
    let view = r.discord.view();
    assert!(!view.has_secret && !view.authorized);
    status_is(&r, |s| *s == DiscordStatus::NotSetUp).await;
    r.discord.forget();
    assert_eq!(r.discord.view().client_id, "");
}
