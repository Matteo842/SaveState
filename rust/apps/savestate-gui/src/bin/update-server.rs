//! `update-server`: a fake GitHub on this computer, to try the updates of
//! the window without the real one (feature `local-test-server` only; a
//! release build with it does not compile).
//!
//! It works on a sandbox (`make-sandbox`) and writes only there:
//!
//! - with `--install <exe>` it copies that program to `app/SaveState.exe`,
//!   the only one an update may replace: the window of `pnpm sandbox` can
//!   check but not install. `pnpm sandbox:build` makes one with its page;
//! - it publishes a release, signed with the public TEST keys, whose program
//!   is the same one with a few bytes added at the end, or with `--broken` a
//!   program that ends at once;
//! - it writes `update-test.json`, that names this server, and removes it at
//!   the end (Enter). When the program has been replaced it also writes the
//!   new version there, so the updated window finds nothing newer.

use std::fs;
use std::io::{BufRead, stdin};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;
use ss_service::{SANDBOX_MARKER_FILE_NAME, SANDBOX_PROGRAM_DIR, SANDBOX_UPDATE_FILE_NAME};
use ss_updater::testing::{FakeGitHub, Reply, TEST_PUBLIC_KEY};

const USAGE: &str = "\
update-server [--sandbox <dir>] [--install <SaveState.exe>] [--tag <tag>] [--broken] [--slow]

  --sandbox   sandbox folder (default rust/target/gui-sandbox)
  --install   copies this built program to <sandbox>/app/SaveState.exe first
  --tag       version of the fake release (default v9.0.0)
  --broken    the new program ends at once: the old one must come back
  --slow      the download takes about 12 seconds";

const PROGRAM: &str = "SaveState.exe";
/// Added after the end of the program (Windows ignores it): the new file is
/// not the old one, but starts the same.
const TRAILER: &[u8] = b"SaveState test release";

const NOTES: &str = "\
## What's new

- **Faster backups** of big folders
- The *cloud* panel remembers its columns
- Fixed `config` files left behind

1. First step
2. Second step

See the [release page](https://github.com/Matteo842/SaveState/releases).
This link must stay text: [local file](file:///C:/Windows/notepad.exe).
<b>This is not HTML</b>
";

struct Args {
    sandbox: PathBuf,
    install: Option<PathBuf>,
    tag: String,
    broken: bool,
    slow: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        sandbox: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/gui-sandbox"),
        install: None,
        tag: "v9.0.0".into(),
        broken: false,
        slow: false,
    };
    let mut items = std::env::args().skip(1);
    while let Some(item) = items.next() {
        let mut value = |name: &str| items.next().ok_or(format!("{name} needs a value"));
        match item.as_str() {
            "--sandbox" => args.sandbox = PathBuf::from(value("--sandbox")?),
            "--install" => args.install = Some(PathBuf::from(value("--install")?)),
            "--tag" => args.tag = value("--tag")?,
            "--broken" => args.broken = true,
            "--slow" => args.slow = true,
            // Also what the broken release does with the window's arguments.
            _ => return Err(USAGE.into()),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    // A copy of this tool is the broken program: it must not start a server
    // when it is started without arguments.
    let broken_copy = std::env::current_exe()
        .is_ok_and(|exe| exe.file_name().is_some_and(|name| name == PROGRAM));
    if broken_copy {
        return ExitCode::FAILURE;
    }
    match parse_args().and_then(|args| run(&args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    fs::write(path, data).map_err(|error| format!("{}: {error}", path.display()))
}

fn run(args: &Args) -> Result<(), String> {
    let sandbox = std::path::absolute(&args.sandbox).map_err(|error| error.to_string())?;
    if !sandbox.join(SANDBOX_MARKER_FILE_NAME).is_file() {
        return Err(format!("{} is not a sandbox", sandbox.display()));
    }
    let folder = sandbox.join(SANDBOX_PROGRAM_DIR);
    let program = folder.join(PROGRAM);
    if let Some(built) = &args.install {
        fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        write(&program, &read(built)?)?;
    }

    let published = if args.broken {
        read(&std::env::current_exe().map_err(|error| error.to_string())?)?
    } else {
        let mut data = read(&program)
            .map_err(|error| format!("{error}\nGive the built program with --install"))?;
        data.extend_from_slice(TRAILER);
        data
    };
    let server = FakeGitHub::start();
    let mut release = server.publish_windows(&args.tag, &published);
    release["body"] = NOTES.into();
    server.serve(&FakeGitHub::latest_path(), Reply::json(&release));
    if args.slow {
        server.slow_down();
    }

    let file = sandbox.join(SANDBOX_UPDATE_FILE_NAME);
    let describe = |version: Option<&str>| {
        let value = json!({
            "api": server.api_base(),
            "publicKey": TEST_PUBLIC_KEY,
            "version": version,
        });
        write(&file, value.to_string().as_bytes())
    };
    describe(None)?;
    println!("Fake GitHub: {} publishes {}", server.api_base(), args.tag);
    println!("Program to update: {}", program.display());
    println!("Press Enter to stop (or delete {}).", file.display());

    let (stop, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        // Without a keyboard (started by a script) only the file counts.
        if matches!(stdin().lock().read_line(&mut String::new()), Ok(read) if read > 0) {
            let _ = stop.send(());
        }
        std::thread::sleep(Duration::MAX);
    });
    let new_size = published.len() as u64;
    let mut replaced = false;
    while file.is_file() && stopped.recv_timeout(Duration::from_millis(250)).is_err() {
        let is_new = fs::metadata(&program).is_ok_and(|found| found.len() == new_size);
        if is_new != replaced {
            replaced = is_new;
            let what = if is_new { "new" } else { "old" };
            println!("The {what} program is in place.");
            describe(is_new.then_some(args.tag.as_str()))?;
        }
    }
    let _ = fs::remove_file(&file);
    println!("Asked for: {:#?}", server.requests());
    Ok(())
}
