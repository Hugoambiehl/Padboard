//! Discord's local RPC transport (#92): the client's IPC endpoint
//! (`discord-ipc-0` to `-9`: a Unix socket, a named pipe on Windows) and
//! its frames (op code and length, little-endian, then JSON). Checked on
//! Hugo's PC with the trial before this code (snap Discord, 2026-12-08).

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, WriteHalf};
use tokio::sync::mpsc;

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

/// Larger frames are refused (Discord's answers are a few KiB).
const MAX_FRAME: usize = 1 << 20;

pub trait Pipe: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Pipe for T {}

/// Where a Unix Discord may listen: its runtime folder, or the one of its
/// Flatpak or Snap package (`/run/user/1000/snap.discord/discord-ipc-0`
/// on Hugo's PC), then the temporary folders.
#[must_use]
#[cfg_attr(not(unix), allow(dead_code))] // tested on every system
pub fn unix_candidates(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(|var| env(var).map(PathBuf::from))
        .collect();
    bases.push("/tmp".into());
    let mut out = Vec::new();
    for base in bases {
        for dir in [
            base.clone(),
            base.join("snap.discord"),
            base.join("app/com.discordapp.Discord"),
            base.join(".flatpak/com.discordapp.Discord/xdg-run"),
        ] {
            for i in 0..10 {
                let path = dir.join(format!("discord-ipc-{i}"));
                if !out.contains(&path) {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// Connects to the running Discord client: the endpoint and its name.
///
/// # Errors
/// No endpoint answers (Discord closed).
pub async fn connect() -> Result<(Box<dyn Pipe>, String), String> {
    #[cfg(unix)]
    for path in unix_candidates(|var| std::env::var_os(var)) {
        if let Ok(s) = tokio::net::UnixStream::connect(&path).await {
            return Ok((Box::new(s), path.display().to_string()));
        }
    }
    #[cfg(windows)]
    for i in 0..10 {
        let name = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(p) = tokio::net::windows::named_pipe::ClientOptions::new().open(&name) {
            return Ok((Box::new(p), name));
        }
    }
    Err("no Discord IPC endpoint".into())
}

/// Encodes one frame.
#[must_use]
pub fn frame(op: u32, payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Reads one frame.
///
/// # Errors
/// The connection ended, or a frame too large or not JSON.
pub async fn read_frame(read: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Value), String> {
    let mut head = [0u8; 8];
    read.read_exact(&mut head)
        .await
        .map_err(|e| format!("read: {e}"))?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > MAX_FRAME {
        return Err(format!("frame of {len} bytes"));
    }
    let mut body = vec![0u8; len];
    read.read_exact(&mut body)
        .await
        .map_err(|e| format!("read: {e}"))?;
    let value = serde_json::from_slice(&body).map_err(|e| format!("not JSON: {e}"))?;
    Ok((op, value))
}

/// Why a command failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// Discord answered `ERROR`: its code and message.
    Refused { code: i64, message: String },
    /// The connection ended or broke.
    Closed(String),
    /// No answer in time.
    Timeout,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { code, message } => write!(f, "Discord refused: {message} ({code})"),
            Self::Closed(why) => write!(f, "connection ended: {why}"),
            Self::Timeout => write!(f, "no answer from Discord"),
        }
    }
}

/// One connection: frames are read by their own task (so waiting for one
/// can be abandoned without losing half a frame), written here. Dropping
/// it closes the pipe: the reading task is stopped too (it held the pipe
/// open while Discord sent nothing, and every unanswered attempt left
/// one connection open until Padboard quit: Windows test plan 40.4,
/// rc.2, Discord no longer answered that process's handshakes).
pub struct Conn {
    write: WriteHalf<Box<dyn Pipe>>,
    reader: tokio::task::JoinHandle<()>,
    frames: mpsc::Receiver<Result<(u32, Value), String>>,
    nonce: u64,
    /// Events read while waiting for an answer, handled afterwards.
    pending_events: Vec<Value>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Conn {
    #[must_use]
    pub fn new(pipe: Box<dyn Pipe>) -> Self {
        let (mut read, write) = tokio::io::split(pipe);
        let (tx, frames) = mpsc::channel(32);
        let reader = tokio::spawn(async move {
            loop {
                let frame = read_frame(&mut read).await;
                let end = frame.is_err();
                if tx.send(frame).await.is_err() || end {
                    break;
                }
            }
        });
        Self {
            write,
            reader,
            frames,
            nonce: 0,
            pending_events: Vec::new(),
        }
    }

    /// # Errors
    /// The connection broke.
    pub async fn send(&mut self, op: u32, payload: &Value) -> Result<(), String> {
        self.write
            .write_all(&frame(op, payload))
            .await
            .map_err(|e| format!("write: {e}"))
    }

    /// The next frame as read (cancel-safe: a channel). Pings are the
    /// caller's to answer ([`Conn::answer`]).
    pub async fn next_raw(&mut self) -> Result<(u32, Value), String> {
        self.frames
            .recv()
            .await
            .unwrap_or_else(|| Err("connection ended".into()))
    }

    /// Answers a ping; turns a close into an error; else the frame's JSON.
    ///
    /// # Errors
    /// Discord closed the connection, or it broke.
    pub async fn answer(&mut self, (op, value): (u32, Value)) -> Result<Option<Value>, String> {
        match op {
            OP_PING => {
                self.send(OP_PONG, &value).await?;
                Ok(None)
            }
            OP_CLOSE => Err(format!(
                "Discord closed the connection: {} ({})",
                value["message"], value["code"]
            )),
            _ => Ok(Some(value)),
        }
    }

    /// The next frame that is not a ping.
    ///
    /// # Errors
    /// See [`Conn::answer`].
    pub async fn next(&mut self) -> Result<Value, String> {
        loop {
            let raw = self.next_raw().await?;
            if let Some(v) = self.answer(raw).await? {
                return Ok(v);
            }
        }
    }

    /// Events read while a command waited.
    pub fn take_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.pending_events)
    }

    /// Sends a command, waits for its answer (by nonce).
    ///
    /// # Errors
    /// Refused by Discord, connection ended, or no answer within `wait`.
    pub async fn call(
        &mut self,
        cmd: &str,
        evt: Option<&str>,
        args: Value,
        wait: Duration,
    ) -> Result<Value, CallError> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut message = json!({ "cmd": cmd, "args": args, "nonce": nonce });
        if let Some(evt) = evt {
            message["evt"] = json!(evt);
        }
        self.send(OP_FRAME, &message)
            .await
            .map_err(CallError::Closed)?;
        tokio::time::timeout(wait, async {
            loop {
                let v = self.next().await.map_err(CallError::Closed)?;
                if v["nonce"] == json!(nonce) {
                    if v["evt"] == "ERROR" {
                        return Err(CallError::Refused {
                            code: v["data"]["code"].as_i64().unwrap_or(0),
                            message: v["data"]["message"].as_str().unwrap_or("").to_owned(),
                        });
                    }
                    return Ok(v["data"].clone());
                }
                if v["evt"].is_string() {
                    self.pending_events.push(v);
                }
            }
        })
        .await
        .map_err(|_| CallError::Timeout)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_and_flatpak_discord_are_looked_for() {
        let env = |var: &str| (var == "XDG_RUNTIME_DIR").then(|| OsString::from("/run/user/1000"));
        let paths = unix_candidates(env);
        for want in [
            "/run/user/1000/discord-ipc-0",
            "/run/user/1000/snap.discord/discord-ipc-0",
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0",
            "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0",
            "/tmp/discord-ipc-9",
        ] {
            assert!(paths.contains(&PathBuf::from(want)), "{want}");
        }
        // The plain runtime folder first.
        assert_eq!(paths[0], PathBuf::from("/run/user/1000/discord-ipc-0"));
    }

    #[tokio::test]
    async fn frames_round_trip_and_pings_are_answered() {
        let (ours, mut theirs) = tokio::io::duplex(4096);
        let mut conn = Conn::new(Box::new(ours));
        theirs
            .write_all(&frame(OP_PING, &json!({"x": 1})))
            .await
            .unwrap();
        theirs
            .write_all(&frame(OP_FRAME, &json!({"evt": "READY"})))
            .await
            .unwrap();
        assert_eq!(conn.next().await.unwrap()["evt"], "READY");
        assert_eq!(
            read_frame(&mut theirs).await.unwrap(),
            (OP_PONG, json!({"x": 1}))
        );
        // A too large frame ends the connection.
        let mut huge = 2u32.pow(21).to_le_bytes().to_vec();
        huge.splice(0..0, OP_FRAME.to_le_bytes());
        theirs.write_all(&huge).await.unwrap();
        assert!(conn.next().await.is_err());
    }
}
