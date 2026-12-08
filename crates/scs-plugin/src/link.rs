//! The module's side of the link with Padboard: one thread that accepts
//! Padboard on `127.0.0.1`, sends the truck's state and queues the
//! presses for the game's input callback. The game's threads only touch
//! [`Shared`] (short locks, no input / output).

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use padboard_scs_wire::{
    FromGame, INPUTS, MAX_LINE, Telemetry, ToGame, WIRE_VERSION, input_index, line, same_token,
};

/// Between two states sent.
pub const STATE_EVERY: Duration = Duration::from_millis(100);
/// A connection that has not said hello by then is closed.
pub const HELLO_WITHIN: Duration = Duration::from_secs(2);
/// The thread's pace.
const TICK: Duration = Duration::from_millis(15);
/// Connections waiting for their hello.
const MAX_PENDING: usize = 4;
/// Unsent bytes beyond this close the connection (Padboard stopped
/// reading).
const MAX_OUT: usize = 1 << 20;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the game's callbacks and the link thread share.
#[derive(Debug)]
pub struct Shared {
    game: String,
    telemetry: Mutex<Telemetry>,
    changed: AtomicBool,
    inputs: Mutex<InputQueue>,
    stop: AtomicBool,
    /// Lines for the game's log, written from the game's thread.
    logs: Mutex<Vec<String>>,
}

impl Shared {
    #[must_use]
    pub fn new(game: &str) -> Self {
        Self {
            game: game.to_owned(),
            telemetry: Mutex::new(Telemetry::default()),
            changed: AtomicBool::new(false),
            inputs: Mutex::new(InputQueue::default()),
            stop: AtomicBool::new(false),
            logs: Mutex::new(Vec::new()),
        }
    }

    /// Changes the truck's state (game thread); only a real change is
    /// sent.
    pub fn update(&self, change: impl FnOnce(&mut Telemetry)) {
        let mut t = lock(&self.telemetry);
        let before = t.clone();
        change(&mut t);
        if *t != before {
            self.changed.store(true, Ordering::Release);
        }
    }

    #[must_use]
    pub fn telemetry(&self) -> Telemetry {
        lock(&self.telemetry).clone()
    }

    /// The next press for the game's input callback.
    pub fn next_input(&self, first_in_frame: bool) -> Option<(usize, bool)> {
        lock(&self.inputs).next(first_in_frame)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn log(&self, message: String) {
        lock(&self.logs).push(message);
    }

    #[must_use]
    pub fn take_logs(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.logs))
    }
}

/// Presses waiting for the game, each input changing at most once a
/// frame (a down and its up in the same frame could be missed).
#[derive(Debug, Default)]
pub struct InputQueue {
    events: VecDeque<(usize, bool)>,
    /// Inputs already changed in this frame (bit = index in [`INPUTS`]).
    this_frame: u64,
}

impl InputQueue {
    pub fn push(&mut self, index: usize, down: bool) {
        self.events.push_back((index, down));
    }

    pub fn next(&mut self, first_in_frame: bool) -> Option<(usize, bool)> {
        if first_in_frame {
            self.this_frame = 0;
        }
        let &(index, down) = self.events.front()?;
        let bit = 1u64 << index;
        if self.this_frame & bit != 0 {
            return None; // next frame
        }
        self.this_frame |= bit;
        self.events.pop_front();
        Some((index, down))
    }
}

/// One TCP connection, non-blocking, line by line.
#[derive(Debug)]
struct Conn {
    stream: TcpStream,
    input: Vec<u8>,
    out: Vec<u8>,
    since: Instant,
}

impl Conn {
    fn new(stream: TcpStream) -> std::io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            input: Vec::new(),
            out: Vec::new(),
            since: Instant::now(),
        })
    }

    /// The complete lines received; `Err` once the connection is over.
    fn lines(&mut self) -> Result<Vec<String>, ()> {
        let mut buf = [0u8; 4096];
        loop {
            match self.stream.read(&mut buf) {
                Ok(0) => return Err(()),
                Ok(n) => self.input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(()),
            }
        }
        let mut lines = Vec::new();
        while let Some(end) = self.input.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = self.input.drain(..=end).collect();
            lines.push(String::from_utf8_lossy(&raw[..end]).into_owned());
        }
        if self.input.len() > MAX_LINE {
            return Err(());
        }
        Ok(lines)
    }

    fn send(&mut self, message: &FromGame) {
        self.out.extend_from_slice(line(message).as_bytes());
    }

    /// Writes what it can; `Err` once the connection is over.
    fn flush(&mut self) -> Result<(), ()> {
        while !self.out.is_empty() {
            match self.stream.write(&self.out) {
                Ok(0) => return Err(()),
                Ok(n) => {
                    self.out.drain(..n);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(()),
            }
        }
        if self.out.len() > MAX_OUT {
            return Err(());
        }
        Ok(())
    }
}

/// Padboard, connected.
#[derive(Debug)]
struct Client {
    conn: Conn,
    /// Inputs it holds down (bit = index in [`INPUTS`]).
    down: u64,
    last_state: Option<Instant>,
}

/// Serves Padboard until [`Shared::stop`].
pub fn run(shared: &Shared, listener: &TcpListener, token: &str, plugin_version: &str) {
    if let Err(e) = listener.set_nonblocking(true) {
        shared.log(format!("cannot listen: {e}"));
        return;
    }
    let mut pending: Vec<Conn> = Vec::new();
    let mut client: Option<Client> = None;
    while !shared.stop.load(Ordering::Acquire) {
        loop {
            match listener.accept() {
                Ok((stream, _)) if pending.len() < MAX_PENDING => {
                    if let Ok(conn) = Conn::new(stream) {
                        pending.push(conn);
                    }
                }
                Ok(_) => {} // dropped: too many waiting
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        let mut i = 0;
        while i < pending.len() {
            match hello(&mut pending[i], token) {
                Hello::Waiting => i += 1,
                Hello::Refused => drop(pending.swap_remove(i)),
                Hello::Said(rest) => {
                    let conn = pending.swap_remove(i);
                    if let Some(old) = client.take() {
                        release(shared, old.down);
                    }
                    shared.log("Padboard connected".into());
                    let mut c = Client {
                        conn,
                        down: 0,
                        last_state: None,
                    };
                    c.conn.send(&FromGame::Welcome {
                        game: shared.game.clone(),
                        plugin: plugin_version.to_owned(),
                        version: WIRE_VERSION,
                    });
                    for text in rest {
                        handle(shared, &mut c, &text);
                    }
                    client = Some(c);
                }
            }
        }

        if let Some(c) = client.as_mut() {
            let alive = serve(shared, c);
            if !alive {
                release(shared, c.down);
                shared.log("Padboard disconnected".into());
                client = None;
            }
        }
        std::thread::sleep(TICK);
    }
    if let Some(c) = client {
        release(shared, c.down);
    }
}

enum Hello {
    Waiting,
    Refused,
    /// The lines after the hello.
    Said(Vec<String>),
}

fn hello(conn: &mut Conn, token: &str) -> Hello {
    if conn.since.elapsed() > HELLO_WITHIN {
        return Hello::Refused;
    }
    let Ok(mut lines) = conn.lines() else {
        return Hello::Refused;
    };
    if lines.is_empty() {
        return Hello::Waiting;
    }
    if is_hello(&lines[0], token) {
        lines.remove(0);
        Hello::Said(lines)
    } else {
        Hello::Refused
    }
}

fn is_hello(text: &str, token: &str) -> bool {
    matches!(
        serde_json::from_str::<ToGame>(text),
        Ok(ToGame::Hello { token: t, version }) if version == WIRE_VERSION && same_token(&t, token)
    )
}

/// One turn for the connected Padboard; `false` once it is gone.
fn serve(shared: &Shared, c: &mut Client) -> bool {
    let Ok(lines) = c.conn.lines() else {
        return false;
    };
    for text in lines {
        handle(shared, c, &text);
    }
    let due = c.last_state.is_none_or(|t| t.elapsed() >= STATE_EVERY);
    if due && (c.last_state.is_none() || shared.changed.swap(false, Ordering::AcqRel)) {
        c.conn.send(&FromGame::State(shared.telemetry()));
        c.last_state = Some(Instant::now());
    }
    c.conn.flush().is_ok()
}

fn handle(shared: &Shared, c: &mut Client, text: &str) {
    let Ok(ToGame::Input { id, down }) = serde_json::from_str::<ToGame>(text) else {
        return; // ignored: a newer Padboard's message, or a second hello
    };
    let Some(index) = input_index(&id) else {
        return;
    };
    let bit = 1u64 << index;
    if (c.down & bit != 0) == down {
        return; // already there
    }
    c.down ^= bit;
    lock(&shared.inputs).push(index, down);
}

/// Lets go of every input in `down` (Padboard gone).
fn release(shared: &Shared, down: u64) {
    let mut q = lock(&shared.inputs);
    for index in 0..INPUTS.len() {
        if down & (1u64 << index) != 0 {
            q.push(index, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_changes_once_a_frame() {
        let mut q = InputQueue::default();
        q.push(3, true);
        q.push(5, true);
        q.push(3, false);
        q.push(5, false);
        assert_eq!(q.next(true), Some((3, true)));
        assert_eq!(q.next(false), Some((5, true)));
        assert_eq!(q.next(false), None, "3 already changed in this frame");
        assert_eq!(q.next(true), Some((3, false)));
        assert_eq!(q.next(false), Some((5, false)));
        assert_eq!(q.next(false), None);
        assert_eq!(q.next(true), None);
    }

    #[test]
    fn only_real_changes_are_sent() {
        let s = Shared::new("eut2");
        s.update(|t| t.engine = false);
        assert!(!s.changed.load(Ordering::Acquire));
        s.update(|t| t.engine = true);
        assert!(s.changed.load(Ordering::Acquire));
    }
}
