//! Plays "the new SaveState" in the restart tests (built only with the
//! test feature). The first argument says what it does:
//! - `fail`: exits with code 3 without confirming;
//! - `hang`: never confirms, waits to be stopped;
//! - anything else: confirms the start like the real program does
//!   ([`ss_updater::confirm_started`]) and exits 0 (4 if it could not).

use std::time::Duration;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("fail") => std::process::exit(3),
        Some("hang") => std::thread::sleep(Duration::from_secs(120)),
        _ => {
            if !ss_updater::confirm_started() {
                std::process::exit(4);
            }
        }
    }
}
