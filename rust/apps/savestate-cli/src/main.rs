//! `savestate-cli`: command line of SaveState 4.0.
//!
//! Phase 0: only `--version` and `--help`. The real commands (`backup`,
//! `restore`, `list`, `export-json`, `doctor`) arrive in phase 1.

use std::process::ExitCode;

const USAGE: &str = "\
Usage: savestate-cli [--version | --help]

No commands yet: phase 0 of the SaveState 4.0 rewrite.";

fn main() -> ExitCode {
    let first_arg = std::env::args().nth(1);
    match first_arg.as_deref() {
        None | Some("--help" | "-h") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("--version" | "-V") => {
            println!("savestate-cli {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown argument: {other}\n\n{USAGE}");
            // Exit code 2 = wrong usage, the same convention as most CLI tools.
            ExitCode::from(2)
        }
    }
}
