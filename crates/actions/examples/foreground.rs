//! What profiles following the application in front see (#39): how the
//! front is known here, then every second for 10 s the application in
//! front and the number of running programs.
//! `cargo run -p padboard-actions --example foreground [-- --x11]`
//! (`--x11`: read X11 even on Wayland, through XWayland: X clients only).

use padboard_actions::foreground::{Tracking, Watcher, running_programs, tracking};

fn main() {
    let force_x11 = std::env::args().any(|a| a == "--x11");
    if force_x11 {
        // SAFETY: single-threaded at this point.
        unsafe { std::env::set_var("XDG_SESSION_TYPE", "x11") };
    }
    let how = tracking();
    println!("tracking: {how:?}");
    let mut watcher = (how == Tracking::Foreground).then(Watcher::new).flatten();
    if how == Tracking::Foreground && watcher.is_none() {
        println!("cannot read the application in front");
    }
    for _ in 0..10 {
        let front = watcher.as_mut().and_then(Watcher::current);
        let running = running_programs();
        println!("front: {front:?}; {} running programs", running.len());
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
