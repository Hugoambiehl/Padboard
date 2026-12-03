//! A fake OBS Studio, to test the desktop app's OBS client without OBS: a
//! small obs-websocket v5 server (no password) with a scene list and one
//! audio input, answering the requests Padboard sends.
//!
//! ```sh
//! cargo run -p padboard-desktop --example fake-obs -- --port 4455 [--loading 4] \
//!     [--source CamA --source CamB] Jeu Pause
//! ```
//!
//! Scenes are given top-down, as OBS shows them (the first one is the
//! current scene). `--loading N`: for its first N seconds every request is
//! refused with 207, as OBS does while it loads its scene collection. Once
//! it listens it prints `listening <port>`, then `identified
//! subscriptions=<n>` for each client, `request <type>` for each request
//! (`not ready <type>` while loading) and `batch <n>` for each
//! `RequestBatch`. Commands on stdin, one per line (scene names without
//! spaces), each sent to the clients as OBS events: `create <scene>`,
//! `rename <old> <new>`, `remove <scene>`, `toggle <scene> <source>` (its
//! eye clicked in OBS), `add <scene> <source>` (a new, visible item, on
//! top).
//!
//! `--source NAME` (repeated): every scene given holds these sources,
//! top-down, the first one visible and the others hidden. Showing or
//! hiding one (`SetSceneItemEnabled`) prints `item <scene> <source>
//! <true|false>`.

#![allow(clippy::print_stdout, clippy::print_stderr, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message as WsMessage;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const INPUT: &str = "Mic/Aux";
static EMPTY: Vec<(u64, String, bool)> = Vec::new();

#[derive(Debug, Default)]
struct Obs {
    /// Top-down, as OBS shows them.
    scenes: Vec<String>,
    /// The sources of each scene, top-down: id, source, visible.
    items: std::collections::HashMap<String, Vec<(u64, String, bool)>>,
    next_item: u64,
    current: Option<String>,
    /// Requests are refused with 207 until then.
    loaded_at: Option<Instant>,
}

type Shared = Arc<Mutex<Obs>>;

#[tokio::main]
async fn main() -> Result<()> {
    let mut port = 4455;
    let mut loading = 0;
    let mut scenes = Vec::new();
    let mut sources = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--port" {
            port = args.next().and_then(|p| p.parse().ok()).unwrap_or_else(|| {
                eprintln!("usage: fake-obs [--port N] [scene ...]");
                std::process::exit(2);
            });
        } else if arg == "--loading" {
            loading = args.next().and_then(|p| p.parse().ok()).unwrap_or_else(|| {
                eprintln!("usage: fake-obs [--port N] [--loading SECONDS] [scene ...]");
                std::process::exit(2);
            });
        } else if arg == "--source" {
            sources.push(args.next().unwrap_or_else(|| {
                eprintln!("usage: fake-obs [--source NAME] [scene ...]");
                std::process::exit(2);
            }));
        } else {
            scenes.push(arg);
        }
    }
    let mut obs = Obs {
        current: scenes.first().cloned(),
        loaded_at: Some(Instant::now() + Duration::from_secs(loading)),
        ..Obs::default()
    };
    for scene in &scenes {
        for (i, source) in sources.iter().enumerate() {
            obs.add_item(scene, source, i == 0);
        }
    }
    obs.scenes = scenes;
    let obs: Shared = Arc::new(Mutex::new(obs));
    let (events, _) = broadcast::channel::<Value>(64);

    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("listening {}", listener.local_addr()?.port());

    let commands_obs = Arc::clone(&obs);
    let commands_events = events.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            match command(&commands_obs, &line) {
                Some(event) => {
                    let _ = commands_events.send(event);
                    println!("sent {line}");
                }
                None => eprintln!("fake-obs: unknown command {line:?}"),
            }
        }
    });

    loop {
        let (stream, _) = listener.accept().await?;
        let obs = Arc::clone(&obs);
        let events = events.subscribe();
        tokio::spawn(async move {
            if let Err(e) = client(stream, obs, events).await {
                eprintln!("fake-obs: client: {e}");
            }
        });
    }
}

impl Obs {
    /// Adds `source` on top of `scene`; returns its id.
    fn add_item(&mut self, scene: &str, source: &str, visible: bool) -> u64 {
        self.next_item += 1;
        let id = self.next_item;
        self.items
            .entry(scene.to_owned())
            .or_default()
            .push((id, source.to_owned(), visible));
        id
    }

    fn item(&mut self, scene: &str, id: u64) -> Option<&mut (u64, String, bool)> {
        self.items.get_mut(scene)?.iter_mut().find(|i| i.0 == id)
    }
}

/// Applies a stdin command; returns the event to send.
fn command(obs: &Shared, line: &str) -> Option<Value> {
    let mut obs = obs.lock().unwrap();
    let words: Vec<&str> = line.split_whitespace().collect();
    let (kind, data) = match words.as_slice() {
        ["create", name] => {
            obs.scenes.push((*name).to_owned());
            (
                "SceneCreated",
                json!({ "sceneName": name, "isGroup": false }),
            )
        }
        ["rename", old, new] => {
            for scene in &mut obs.scenes {
                if scene == old {
                    (*new).clone_into(scene);
                }
            }
            if obs.current.as_deref() == Some(*old) {
                obs.current = Some((*new).to_owned());
            }
            if let Some(items) = obs.items.remove(*old) {
                obs.items.insert((*new).to_owned(), items);
            }
            (
                "SceneNameChanged",
                json!({ "oldSceneName": old, "sceneName": new }),
            )
        }
        ["toggle", scene, source] => {
            let item = obs
                .items
                .get_mut(*scene)?
                .iter_mut()
                .find(|i| i.1 == *source)?;
            item.2 = !item.2;
            (
                "SceneItemEnableStateChanged",
                json!({ "sceneName": scene, "sceneItemId": item.0, "sceneItemEnabled": item.2 }),
            )
        }
        ["add", scene, source] => {
            if !obs.scenes.iter().any(|s| s == scene) {
                return None;
            }
            let id = obs.add_item(scene, source, true);
            // OBS puts a new item on top.
            if let Some(items) = obs.items.get_mut(*scene) {
                items.rotate_right(1);
            }
            (
                "SceneItemCreated",
                json!({ "sceneName": scene, "sourceName": source, "sceneItemId": id, "sceneItemIndex": 0 }),
            )
        }
        ["remove", name] => {
            obs.scenes.retain(|s| s != name);
            obs.items.remove(*name);
            (
                "SceneRemoved",
                json!({ "sceneName": name, "isGroup": false }),
            )
        }
        _ => return None,
    };
    Some(json!({ "op": 5, "d": { "eventType": kind, "eventIntent": 4, "eventData": data } }))
}

async fn client(
    stream: TcpStream,
    obs: Shared,
    mut events: broadcast::Receiver<Value>,
) -> Result<()> {
    let mut ws = tokio_tungstenite::accept_async(stream).await?;
    let send = |value: Value| WsMessage::text(value.to_string());
    ws.send(send(json!({ "op": 0, "d": {
        "obsWebSocketVersion": "5.7.6-fake",
        "rpcVersion": 1,
    }})))
    .await?;
    let mut identified = false;
    loop {
        tokio::select! {
            frame = ws.next() => {
                let Some(frame) = frame else { return Ok(()) };
                let WsMessage::Text(text) = frame? else { continue };
                let message: Value = serde_json::from_str(&text)?;
                match message["op"].as_u64() {
                    Some(1) => {
                        identified = true;
                        ws.send(send(json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }))).await?;
                        println!("identified subscriptions={}", message["d"]["eventSubscriptions"]);
                    }
                    Some(6) if identified => {
                        let (answer, event) = request(&obs, &message["d"]);
                        ws.send(send(answer)).await?;
                        if let Some(event) = event {
                            ws.send(send(event)).await?;
                        }
                    }
                    // RequestBatch: answered in order, its events dropped.
                    Some(8) if identified => {
                        let d = &message["d"];
                        let list = d["requests"].as_array().cloned().unwrap_or_default();
                        println!("batch {}", list.len());
                        let results: Vec<Value> = list
                            .iter()
                            .map(|r| request(&obs, r).0["d"].clone())
                            .collect();
                        ws.send(send(json!({ "op": 9, "d": {
                            "requestId": d["requestId"],
                            "results": results,
                        }}))).await?;
                    }
                    _ => {}
                }
            }
            event = events.recv() => {
                let Ok(event) = event else { continue };
                if identified {
                    ws.send(send(event)).await?;
                }
            }
        }
    }
}

/// The answer to a request, and the event it causes.
fn request(obs: &Shared, d: &Value) -> (Value, Option<Value>) {
    let mut obs = obs.lock().unwrap();
    let data = &d["requestData"];
    let kind = d["requestType"].as_str().unwrap_or_default();
    if obs.loaded_at.is_some_and(|at| Instant::now() < at) {
        println!("not ready {kind}");
        let answer = json!({ "op": 7, "d": {
            "requestType": kind,
            "requestId": d["requestId"],
            "requestStatus": {
                "result": false,
                "code": 207,
                "comment": "OBS is not ready to perform the request.",
            },
        }});
        return (answer, None);
    }
    obs.loaded_at = None;
    println!("request {kind}");
    let mut event = None;
    let response = match kind {
        "GetVersion" => {
            Some(json!({ "obsVersion": "33.0.1-fake", "obsWebSocketVersion": "5.7.6-fake" }))
        }
        "GetCurrentProgramScene" => Some(json!({
            "currentProgramSceneName": obs.current,
            "sceneName": obs.current,
        })),
        "GetRecordStatus" | "GetStreamStatus" => Some(json!({ "outputActive": false })),
        // OBS lists scenes bottom-up.
        "GetSceneList" => {
            let scenes: Vec<Value> = obs
                .scenes
                .iter()
                .rev()
                .enumerate()
                .map(|(index, name)| json!({ "sceneName": name, "sceneIndex": index }))
                .collect();
            Some(json!({ "currentProgramSceneName": obs.current, "scenes": scenes }))
        }
        "GetInputList" => Some(json!({ "inputs": [{ "inputName": INPUT }] })),
        "GetInputMute" => Some(json!({ "inputMuted": false })),
        "SetCurrentProgramScene" => {
            let name = data["sceneName"].as_str().unwrap_or_default();
            if obs.scenes.iter().any(|s| s == name) {
                obs.current = Some(name.to_owned());
                event = Some(json!({ "op": 5, "d": {
                    "eventType": "CurrentProgramSceneChanged",
                    "eventIntent": 4,
                    "eventData": { "sceneName": name },
                }}));
                Some(json!({}))
            } else {
                None
            }
        }
        // Bottom-up, like OBS (index 0 at the bottom).
        "GetSceneItemList" => obs
            .items
            .get(data["sceneName"].as_str().unwrap_or_default())
            .or_else(|| {
                obs.scenes
                    .iter()
                    .any(|s| data["sceneName"] == s.as_str())
                    .then_some(&EMPTY)
            })
            .map(|items| {
                let list: Vec<Value> = items
                    .iter()
                    .rev()
                    .enumerate()
                    .map(|(index, (id, source, visible))| {
                        json!({ "sceneItemId": id, "sceneItemIndex": index, "sourceName": source, "sceneItemEnabled": visible, "isGroup": false })
                    })
                    .collect();
                json!({ "sceneItems": list })
            }),
        "GetSceneItemId" => obs
            .items
            .get(data["sceneName"].as_str().unwrap_or_default())
            .and_then(|items| items.iter().find(|i| data["sourceName"] == i.1.as_str()))
            .map(|(id, _, _)| json!({ "sceneItemId": id })),
        "GetSceneItemEnabled" => {
            let scene = data["sceneName"].as_str().unwrap_or_default();
            let id = data["sceneItemId"].as_u64().unwrap_or_default();
            obs.item(scene, id)
                .map(|i| json!({ "sceneItemEnabled": i.2 }))
        }
        "SetSceneItemEnabled" => {
            let scene = data["sceneName"].as_str().unwrap_or_default().to_owned();
            let id = data["sceneItemId"].as_u64().unwrap_or_default();
            let enabled = data["sceneItemEnabled"].as_bool().unwrap_or(false);
            obs.item(&scene, id).map(|item| {
                item.2 = enabled;
                println!("item {scene} {} {enabled}", item.1);
                event = Some(json!({ "op": 5, "d": {
                    "eventType": "SceneItemEnableStateChanged",
                    "eventIntent": 128,
                    "eventData": { "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": enabled },
                }}));
                json!({})
            })
        }
        _ => None,
    };
    let status = match &response {
        Some(_) => json!({ "result": true, "code": 100 }),
        None => json!({ "result": false, "code": 600, "comment": "not found" }),
    };
    let mut answer = json!({ "op": 7, "d": {
        "requestType": d["requestType"],
        "requestId": d["requestId"],
        "requestStatus": status,
    }});
    if let Some(response) = response {
        answer["d"]["responseData"] = response;
    }
    (answer, event)
}
