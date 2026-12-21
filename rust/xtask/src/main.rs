//! Development tasks of the SaveState 4.0 workspace. Never shipped.
//!
//! Run from `rust/` with `cargo xtask <task>` (alias in `.cargo/config.toml`).

mod archive;
mod bup;
mod cloud;
mod detect;
mod emulators;
mod parity;
mod platform;
mod ps2mc;
mod sources;
mod titles;
mod updater;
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
  parity-bup      Run the 3.x Saturn backup RAM code (ymir_manager) on
                  synthetic backup RAM images inside a sandbox, and the 3.x
                  restore on a 4.0 Ymir backup; same options as
                  parity-export.
  parity-sources  Run the 3.x drop and launcher code (shortcuts, Steam,
                  Heroic, Playnite) on fixture trees inside a sandbox; same
                  options as parity-export. --real-folder <folder>: compare
                  3.x and 4.0 on a real folder, read only, local report in
                  rust/target/sources-real/.
  parity-detect   Run the 3.x save path finders on fixture trees inside a
                  sandbox (rust/target/detect-sandbox/) and save what they
                  find in rust/tests/parity/detect/; same options as
                  parity-export, plus --mode <windows|ini|linux-names|linux>
                  (default: the modes of this system).
                  --fake-games <sandbox> and/or --real-folder <folder>
                  (Windows): compare 3.x and 4.0 on the fake games suite
                  installed in <sandbox> (under rust/target/detect/) and on
                  a real folder of shortcuts, read only; local reports in
                  rust/target/detect/real/.
  parity-emulators
                  Run the 3.x emulator recognition and finders (yuzu
                  family) on synthetic emulator folders inside a sandbox
                  and save the results in rust/tests/parity/emulators/;
                  same options as parity-export.
  parity-platform Run the 3.x shortcut, Playnite/Heroic script and
                  autostart code inside a sandbox and save the text it
                  writes in rust/tests/parity/platform/; same options as
                  parity-export.
  parity-updater  Run the 3.x updater's tag order and asset choice
                  (_compare_tags, _pick_release_asset) inside a sandbox and
                  save the answers in rust/tests/parity/updater/; same
                  options as parity-export. No network call.
  cloud-parity    Upload the same profile folder with the 3.x WebDAV, FTP and
                  Google Drive code and with ss-cloud, each to a local test
                  server or fake Google (rust/target/cloud-parity/), and
                  compare the remote trees; --python <exe>, --keep-sandbox.
  convert-title-maps
                  Decode the 3.x title maps (emulator_utils/*.pkl) into the
                  text files of crates/ss-emulators/data/titles/
                  (--python <exe>).

Options of parity-export:
  --python <exe>    Python to use (default: python)
  --keep-sandbox    Do not delete rust/target/parity-sandbox/ at the end";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("parity-export") => parity::Options::parse(&args[1..]).and_then(|o| parity::run(&o)),
        Some("parity-ps2mc") => ps2mc::Options::parse(&args[1..]).and_then(|o| ps2mc::run(&o)),
        Some("parity-xemu") => xemu::Options::parse(&args[1..]).and_then(|o| xemu::run(&o)),
        Some("parity-bup") => bup::Options::parse(&args[1..]).and_then(|o| bup::run(&o)),
        Some("parity-sources") => {
            sources::Options::parse(&args[1..]).and_then(|o| sources::run(&o))
        }
        Some("parity-detect") => detect::Options::parse(&args[1..]).and_then(|o| detect::run(&o)),
        Some("parity-emulators") => {
            emulators::Options::parse(&args[1..]).and_then(|o| emulators::run(&o))
        }
        Some("parity-platform") => {
            platform::Options::parse(&args[1..]).and_then(|o| platform::run(&o))
        }
        Some("parity-updater") => {
            updater::Options::parse(&args[1..]).and_then(|o| updater::run(&o))
        }
        Some("cloud-parity") => cloud::Options::parse(&args[1..]).and_then(|o| cloud::run(&o)),
        Some("convert-title-maps") => {
            titles::Options::parse(&args[1..]).and_then(|o| titles::run(&o))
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
