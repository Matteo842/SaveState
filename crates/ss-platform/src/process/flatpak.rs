//! The programs of the computer, read from inside a Flatpak. The `/proc`
//! of the sandbox shows only the sandbox, so `flatpak-spawn --host` reads
//! the real one (permission `--talk-name=org.freedesktop.Flatpak`).
//!
//! One `grep` reads every process: with `-z` a file ends at its first zero
//! byte, so `-m1` gives the whole of the short files and, of `cmdline`,
//! only the program. Each answer is `<pid>/<file>:<text>` and a zero byte.

use std::collections::{BTreeMap, BTreeSet};

use super::{ProcessError, Programs, RunningProgram, non_empty, normalize_process_name};

/// The files of one process, by name.
type Files<'a> = BTreeMap<&'a str, String>;

/// See [`super::ProcessList::running_names`].
#[cfg(target_os = "linux")]
pub(super) fn running_names() -> Result<BTreeSet<String>, ProcessError> {
    names(&read(&["comm", "cmdline"])?)
}

/// See [`super::ProcessList::running_programs`].
#[cfg(target_os = "linux")]
pub(super) fn running_programs() -> Result<Vec<RunningProgram>, ProcessError> {
    // The sandbox has the user id of the session.
    let user = rustix::process::geteuid().as_raw();
    programs(&read(&["cmdline", "statm", "status"])?, user)
}

#[cfg(target_os = "linux")]
fn read(files: &[&str]) -> Result<Vec<u8>, ProcessError> {
    let paths: Vec<_> = files.iter().map(|file| format!("[0-9]*/{file}")).collect();
    let output = std::process::Command::new("flatpak-spawn")
        .args([
            "--host",
            "--watch-bus",
            "--directory=/proc",
            "--env=LC_ALL=C",
        ])
        .args(["sh", "-c"])
        .arg(format!("exec grep -Hzas -m1 '' {}", paths.join(" ")))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(ProcessError::Io)?;
    // `grep` also fails when a process ended while it was reading: only an
    // answer with nothing in it is an error (the permission was taken away).
    if output.stdout.is_empty() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(ProcessError::Io(std::io::Error::other(format!(
            "flatpak-spawn: {} ({})",
            reason.trim(),
            output.status
        ))));
    }
    Ok(output.stdout)
}

fn processes(answer: &[u8]) -> BTreeMap<u32, Files<'_>> {
    let mut found: BTreeMap<u32, Files<'_>> = BTreeMap::new();
    for record in answer.split(|byte| *byte == 0) {
        let Some(colon) = record.iter().position(|byte| *byte == b':') else {
            continue;
        };
        let (path, text) = (&record[..colon], &record[colon + 1..]);
        let Some((pid, file)) = std::str::from_utf8(path)
            .ok()
            .and_then(|path| path.split_once('/'))
        else {
            continue;
        };
        if let Ok(pid) = pid.parse() {
            let text = String::from_utf8_lossy(text).into_owned();
            found.entry(pid).or_default().insert(file, text);
        }
    }
    found
}

fn names(answer: &[u8]) -> Result<BTreeSet<String>, ProcessError> {
    non_empty(
        processes(answer)
            .values()
            .flat_map(BTreeMap::values)
            .map(|name| normalize_process_name(name))
            .filter(|name| !name.is_empty())
            .collect(),
    )
}

/// Only the programs of `user`; kernel threads have no command line and are
/// left out.
fn programs(answer: &[u8], user: u32) -> Result<Vec<RunningProgram>, ProcessError> {
    let mut programs = Programs::default();
    for files in processes(answer).values() {
        let owner = files
            .get("status")
            .and_then(|text| text.lines().find_map(|line| line.strip_prefix("Uid:")))
            .and_then(|ids| ids.split_whitespace().next()?.parse().ok());
        if owner != Some(user) {
            continue;
        }
        // "grep" is the reader itself.
        if let Some(program) = files.get("cmdline").filter(|name| *name != "grep") {
            let pages = files
                .get("statm")
                .and_then(|text| text.split_whitespace().nth(1)?.parse().ok())
                .unwrap_or(0);
            programs.add(program, pages);
        }
    }
    programs.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_short_and_the_full_one() {
        let answer = b"1/comm:systemd\n\0\
            42/comm:MyVeryLongGame.\n\0\
            2/comm:kthreadd\n\0\
            1/cmdline:/sbin/init\0\
            42/cmdline:/games/My Games: 2/MyVeryLongGame.x86_64\0\
            77/cmdline:Z:\\Games\\Hades\\Hades.exe\0";
        let names = names(answer).expect("names");
        let expected = [
            "systemd",
            "init",
            "kthreadd",
            "myverylonggame.",
            "myverylonggame.x86_64",
            "hades.exe",
        ];
        assert_eq!(names, expected.map(str::to_owned).into());
    }

    #[test]
    fn programs_are_the_ones_of_the_user_with_their_memory() {
        let answer = b"10/cmdline:Z:\\Games\\Hades\\Hades.exe\0\
            11/cmdline:/games/hades.exe\0\
            12/cmdline:/usr/bin/other\0\
            13/cmdline:/games/ended\0\
            14/cmdline:grep\0\
            10/statm:999 300 1 0 0 0 0\n\0\
            11/statm:999 50 1 0 0 0 0\n\0\
            12/statm:999 70 1 0 0 0 0\n\0\
            2/status:Name:\tkthreadd\nUid:\t1000\t1000\t1000\t1000\n\0\
            10/status:Name:\tHades.exe\nUid:\t1000\t1000\t1000\t1000\n\0\
            11/status:Name:\thades.exe\nUid:\t1000\t1000\t1000\t1000\n\0\
            12/status:Name:\tother\nUid:\t0\t0\t0\t0\n\0\
            14/status:Name:\tgrep\nUid:\t1000\t1000\t1000\t1000\n\0";
        assert_eq!(
            programs(answer, 1000).expect("programs"),
            [RunningProgram {
                name: "Hades.exe".to_owned(),
                memory: 350
            }]
        );
    }

    #[test]
    fn an_answer_without_processes_is_an_error() {
        assert!(matches!(names(b"\0"), Err(ProcessError::Empty)));
        assert!(matches!(programs(b"", 1000), Err(ProcessError::Empty)));
    }
}
