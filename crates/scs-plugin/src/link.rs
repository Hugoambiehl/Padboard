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
    /// Presses the game did not ask for within [`PRESS_MAX_AGE`] are
    /// dropped and logged.
    pub fn next_input(&self, first_in_frame: bool) -> Option<(usize, bool)> {
        let (next, dropped) = {
            let mut q = lock(&self.inputs);
            let next = q.next(first_in_frame);
            (next, q.take_dropped())
        };
        if !dropped.is_empty() {
            self.log(dropped_line(&dropped));
        }
        next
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

/// What [`InputQueue::take_dropped`] gave, for the game's log: each
/// press by its input's name and how late the game asked for it.
fn dropped_line(dropped: &[Dropped]) -> String {
    let presses: Vec<String> = dropped
        .iter()
        .map(|d| {
            let name = INPUTS.get(d.index).map_or("?", |&(name, _)| name);
            format!("{name} ({} ms)", d.late.as_millis())
        })
        .collect();
    format!(
        "{} press(es) dropped with their release, the game asked for them more than {} ms later (not in front?): {}",
        dropped.len(),
        PRESS_MAX_AGE.as_millis(),
        presses.join(", ")
    )
}

/// A press dropped as too old.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    /// Index in [`INPUTS`].
    pub index: usize,
    /// How long it waited for the game.
    pub late: Duration,
}

/// A press older than this when the game asks for it is dropped, with
/// its release: ETS2 keeps the device active while it is not in front
/// and only stops asking, so a press made meanwhile would otherwise be
/// performed when the game comes back (a horn 30 s later, Windows test
/// plan 38.4). Long enough for a few slow frames (loading).
pub const PRESS_MAX_AGE: Duration = Duration::from_millis(500);

/// Presses waiting for the game, each input changing at most once a
/// frame (a down and its up in the same frame could be missed).
#[derive(Debug, Default)]
pub struct InputQueue {
    events: VecDeque<(usize, bool, Instant)>,
    /// Inputs already changed in this frame (bit = index in [`INPUTS`]).
    this_frame: u64,
    /// Inputs whose down was dropped as too old: their up is dropped too.
    dropped: u64,
    /// Presses dropped since [`InputQueue::take_dropped`].
    dropped_presses: Vec<Dropped>,
}

impl InputQueue {
    pub fn push(&mut self, index: usize, down: bool) {
        self.push_at(index, down, Instant::now());
    }

    pub fn push_at(&mut self, index: usize, down: bool, at: Instant) {
        self.events.push_back((index, down, at));
    }

    pub fn next(&mut self, first_in_frame: bool) -> Option<(usize, bool)> {
        self.next_at(first_in_frame, Instant::now())
    }

    /// The next change for the game at `now`. A down older than
    /// [`PRESS_MAX_AGE`] is dropped with its up; an up whose down was
    /// given to the game is always given, however late, so no input is
    /// ever left held.
    pub fn next_at(&mut self, first_in_frame: bool, now: Instant) -> Option<(usize, bool)> {
        if first_in_frame {
            self.this_frame = 0;
        }
        loop {
            let &(index, down, at) = self.events.front()?;
            let bit = 1u64 << index;
            let late = now.saturating_duration_since(at);
            if down && late > PRESS_MAX_AGE {
                self.events.pop_front();
                self.dropped |= bit;
                self.dropped_presses.push(Dropped { index, late });
                continue;
            }
            if !down && self.dropped & bit != 0 {
                self.events.pop_front();
                self.dropped &= !bit;
                continue;
            }
            if self.this_frame & bit != 0 {
                return None; // next frame
            }
            self.this_frame |= bit;
            self.events.pop_front();
            return Some((index, down));
        }
    }

    /// The presses dropped as too old since the last call (their
    /// releases are not counted: one press is one entry).
    pub fn take_dropped(&mut self) -> Vec<Dropped> {
        std::mem::take(&mut self.dropped_presses)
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
    fn a_press_the_game_reads_late_is_dropped_with_its_release() {
        // ETS2 behind another window: still "active", it only stops
        // asking. The horn pressed meanwhile must not sound when the
        // game comes back 30 s later.
        let t0 = Instant::now();
        let mut q = InputQueue::default();
        q.push_at(3, true, t0);
        q.push_at(3, false, t0 + Duration::from_millis(100));
        q.push_at(5, true, t0 + Duration::from_millis(200));
        q.push_at(5, false, t0 + Duration::from_millis(300));
        let back = t0 + Duration::from_secs(30);
        assert_eq!(q.next_at(true, back), None);
        let dropped = q.take_dropped();
        assert_eq!(
            dropped,
            [
                Dropped {
                    index: 3,
                    late: Duration::from_secs(30)
                },
                Dropped {
                    index: 5,
                    late: Duration::from_millis(29_800)
                },
            ]
        );
        assert_eq!(
            dropped_line(&dropped),
            format!(
                "2 press(es) dropped with their release, the game asked for them more than 500 ms later (not in front?): {} (30000 ms), {} (29800 ms)",
                INPUTS[3].0, INPUTS[5].0
            )
        );
        assert!(q.events.is_empty());
        // A fresh press after that goes through.
        q.push_at(3, true, back);
        assert_eq!(q.next_at(true, back), Some((3, true)));
    }

    #[test]
    fn a_release_whose_press_was_given_is_always_given() {
        let t0 = Instant::now();
        let mut q = InputQueue::default();
        q.push_at(4, true, t0);
        assert_eq!(q.next_at(true, t0), Some((4, true)));
        // Held, then the game goes behind; released meanwhile.
        q.push_at(4, false, t0 + Duration::from_secs(1));
        assert_eq!(
            q.next_at(true, t0 + Duration::from_secs(40)),
            Some((4, false))
        );
        assert!(q.take_dropped().is_empty());
    }

    #[test]
    fn a_press_within_the_limit_is_given() {
        let t0 = Instant::now();
        let mut q = InputQueue::default();
        q.push_at(2, true, t0);
        q.push_at(2, false, t0 + Duration::from_millis(100));
        assert_eq!(q.next_at(true, t0 + PRESS_MAX_AGE), Some((2, true)));
        // Its release, older than the limit by now, still goes.
        let late = t0 + PRESS_MAX_AGE * 3;
        assert_eq!(q.next_at(true, late), Some((2, false)));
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
