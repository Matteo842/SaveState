//! The whole log as a program uses it. One test: the log is one per program.

use std::path::Path;
use std::time::Duration;

use ss_log::{LOG_DIR_NAME, Level, current_file, last_errors, lines_after};

const SECRET: &str = "hunter2Secret";

/// An error whose text and `Debug` both show a secret.
#[derive(Debug)]
struct Refused {
    #[allow(dead_code)]
    password: Option<&'static str>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "https://m:{SECRET}@nas/dav refused the login")
    }
}

fn read(logs: &Path) -> String {
    ss_log::flush(Duration::from_secs(5));
    std::fs::read_to_string(current_file(logs)).expect("log file")
}

#[test]
fn lines_reach_the_panel_and_the_file_without_a_secret_whichever_way_they_come() {
    let dir = tempfile::tempdir().expect("temp");
    let logs = dir.path().join(LOG_DIR_NAME);
    ss_log::start("test");
    ss_log::start("again: does nothing");
    tracing::info!(target: "savestate_test", "before the folder is known");
    ss_log::set_dir(Some(logs.clone()));

    // Every way in: message, arguments, fields (text, Display, Debug), an
    // error, a remembered word, a panic.
    let error = Refused {
        password: Some(SECRET),
    };
    let header = format!("Bearer {SECRET}");
    tracing::info!(target: "ss_cloud", "password={SECRET}");
    tracing::warn!(target: "ss_cloud", %error, "the sync stopped");
    tracing::error!(target: "ss_cloud", ?error, authorization = header.as_str(), "refused");
    tracing::error!(target: "ss_cloud", token = SECRET);
    ss_log::redact::remember("a plain w0rd");
    tracing::info!(target: "savestate_gui::page", "550 user a plain w0rd unknown");
    // Not ours, and too detailed: neither is taken.
    tracing::error!(target: "ureq::tls", "header of a library");
    tracing::debug!(target: "ss_cloud", "detail one");
    ss_log::set_detailed(true);
    assert!(ss_log::is_detailed());
    tracing::debug!(target: "ss_cloud", "detail two");
    let panicked = std::thread::Builder::new()
        .name("scheduler".into())
        .spawn(|| panic!("broken with api_key: {SECRET}"))
        .expect("thread")
        .join();
    assert!(panicked.is_err());

    let lines = lines_after(0);
    let text = read(&logs);
    for all in [
        &text,
        &lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    ] {
        assert!(!all.contains(SECRET), "{all}");
        assert!(!all.contains("w0rd"), "{all}");
        assert!(all.contains("before the folder is known"), "{all}");
        assert!(
            all.contains("the sync stopped (error=https://***@nas/dav refused"),
            "{all}"
        );
        assert!(all.contains("550 user *** unknown"), "{all}");
        assert!(!all.contains("header of a library"), "{all}");
        assert!(
            !all.contains("detail one") && all.contains("detail two"),
            "{all}"
        );
        assert!(all.contains("Panic in thread 'scheduler' at "), "{all}");
    }
    assert!(text.contains(&format!("[test {}] ", std::process::id())));
    assert_eq!(text.lines().count(), lines.len());

    // The panel asks only for what is new.
    let last = lines.last().expect("lines");
    assert_eq!(last.level, Level::Error);
    assert_eq!(lines_after(last.number), []);
    assert_eq!(lines_after(last.number - 1), std::slice::from_ref(last));

    // `doctor` reads the errors back.
    let errors = last_errors(&logs, 10);
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[2].contains("Panic in thread"));

    // Memory has a limit too.
    for number in 0..5000 {
        tracing::info!(target: "ss_cloud", "line {number}");
    }
    let lines = lines_after(0);
    assert_eq!(lines.len(), 2000);
    assert!(lines[1999].text.ends_with("line 4999"));
}
