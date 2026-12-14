//! Development tasks of the SaveState 4.0 workspace. Never shipped.
//!
//! Run from `rust/` with `cargo xtask <task>` (alias in `.cargo/config.toml`).

mod archive;
mod parity;
mod ps2mc;
mod sources;
mod xemu;

use std::process::ExitCode;

const USAGE: &str = "\
Usage: cargo xtask <task> [options]

Tasks:
  parity-export   Run the Python 3.x on the config-v3 fixtures and on the
                  archive cases inside a sandbox and save its results in
                  rust/tests/parity/ (needs Python 3.x with the SaveState
                  requirements installed).
  parity-ps2mc    Run the 3.x PS2 memory card code (mymc+) on synthetic
                  cards inside a sandbox; same options as parity-export.
  parity-xemu     Run the 3.x xemu code (xemu_lab) on synthetic xemu disks
                  inside a sandbox; same options as parity-export.
  parity-sources  Run the 3.x drop and launcher code (shortcuts, Steam,
                  Heroic, Playnite) on fixture trees inside a sandbox; same
                  options as parity-export. --real-folder <folder>: compare
                  3.x and 4.0 on a real folder, read only, local report in
                  rust/target/sources-real/.

Options of parity-export:
  --python <exe>    Python to use (default: python)
  --keep-sandbox    Do not delete rust/target/parity-sandbox/ at the end";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("parity-export") => parity::Options::parse(&args[1..]).and_then(|o| parity::run(&o)),
        Some("parity-ps2mc") => ps2mc::Options::parse(&args[1..]).and_then(|o| ps2mc::run(&o)),
        Some("parity-xemu") => xemu::Options::parse(&args[1..]).and_then(|o| xemu::run(&o)),
        Some("parity-sources") => {
            sources::Options::parse(&args[1..]).and_then(|o| sources::run(&o))
        }
        None | Some("--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(other) => Err(format!("unknown task: {other}\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}
