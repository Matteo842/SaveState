//! Which configuration this program may open, and where it keeps the data
//! of the page.
//!
//! - `--config-dir` inside a sandbox (`make-sandbox`): the pretended
//!   computer of that sandbox, and `ss-service` refuses every write outside
//!   it. The same in every build.
//! - Anything else is the user's own configuration (portable pointer,
//!   `--config-dir`, the per-user folder: `ConfigLocation::resolve`). Only a
//!   release build opens it. A development build refuses: our own trials
//!   must never reach real profiles and saves.

use std::path::{Path, PathBuf};

use ss_service::{Env, ErrorView, SANDBOX_MARKER_FILE_NAME, Sandbox, sandbox_env};

/// `WebView2` keeps its files here.
const WEBVIEW_DIR_NAME: &str = "webview-data";

/// What this start works on.
#[derive(Debug)]
pub struct Place {
    /// The computer as the configuration sees it.
    pub env: Env,
    /// The sandbox (`None`: the real computer), or why nothing is opened.
    pub sandbox: Result<Option<PathBuf>, ErrorView>,
}

impl Place {
    pub fn of_this_start(config_dir: Option<&Path>) -> Self {
        Self::choose(config_dir, cfg!(debug_assertions), Env::from_system)
    }

    /// `real` looks at the real computer: a development build never calls it.
    fn choose(
        config_dir: Option<&Path>,
        development: bool,
        real: impl FnOnce(Option<PathBuf>) -> Env,
    ) -> Self {
        if let Some((config_dir, root)) =
            config_dir.and_then(|dir| Some((dir, Sandbox::find_for(dir)?)))
        {
            return Self {
                env: sandbox_env(&root, config_dir),
                sandbox: Ok(Some(root)),
            };
        }
        if !development {
            return Self {
                env: real(config_dir.map(PathBuf::from)),
                sandbox: Ok(None),
            };
        }
        let (code, message) = match config_dir {
            None => (
                "noConfigDir",
                "this development version starts only with --config-dir (a sandbox)".to_owned(),
            ),
            Some(dir) => (
                "noSandbox",
                format!(
                    "{} is not inside a sandbox folder (no {SANDBOX_MARKER_FILE_NAME} found)",
                    dir.display()
                ),
            ),
        };
        Self {
            // Only for the name of the instance channel.
            env: Env {
                config_dir_arg: Some(config_dir.map_or_else(exe_dir, PathBuf::from)),
                ..Env::default()
            },
            sandbox: Err(ErrorView {
                code,
                message,
                details: Vec::new(),
            }),
        }
    }

    /// The `WebView2` data. On the real computer it goes into the per-user
    /// folder, also in portable mode: the folder of the program may be read
    /// only, and the one of the backups may be a stick or a network drive.
    pub fn webview_data_dir(&self) -> PathBuf {
        match &self.sandbox {
            Ok(Some(root)) => root.clone(),
            Ok(None) => self.env.app_data_dir.clone().unwrap_or_else(exe_dir),
            Err(_) => exe_dir(),
        }
        .join(WEBVIEW_DIR_NAME)
    }
}

/// The folder of the running program.
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn not_asked(_: Option<PathBuf>) -> Env {
        panic!("the real computer was looked at")
    }

    fn pretended(config_dir: Option<PathBuf>) -> Env {
        Env {
            config_dir_arg: config_dir,
            app_data_dir: Some(PathBuf::from("per-user")),
            ..Env::default()
        }
    }

    #[test]
    fn a_development_build_opens_only_a_sandbox() {
        let dir = tempfile::tempdir().expect("temp");
        for (config_dir, code) in [(None, "noConfigDir"), (Some(dir.path()), "noSandbox")] {
            let place = Place::choose(config_dir, true, not_asked);
            assert_eq!(place.sandbox.expect_err("refused").code, code);
            assert_eq!(place.env.app_data_dir, None);
        }
    }

    #[test]
    fn the_tests_are_a_development_build() {
        // So is `pnpm sandbox`: this is what keeps it away from real data.
        let place = Place::of_this_start(None);
        assert_eq!(place.sandbox.expect_err("refused").code, "noConfigDir");
    }

    #[test]
    fn a_sandbox_stays_a_sandbox_in_every_build() {
        let dir = tempfile::tempdir().expect("temp");
        fs::write(dir.path().join(SANDBOX_MARKER_FILE_NAME), "").expect("write");
        let config = dir.path().join("config");
        for development in [true, false] {
            let place = Place::choose(Some(&config), development, not_asked);
            assert_eq!(place.env.app_data_dir.as_deref(), Some(config.as_path()));
            let data = place.webview_data_dir();
            let root = place.sandbox.expect("allowed").expect("a sandbox");
            assert_eq!(data, root.join("webview-data"));
        }
    }

    #[test]
    fn a_release_build_opens_the_configuration_of_the_user() {
        let dir = tempfile::tempdir().expect("temp");
        for config_dir in [None, Some(dir.path())] {
            let place = Place::choose(config_dir, false, pretended);
            assert_eq!(place.env.config_dir_arg.as_deref(), config_dir);
            assert_eq!(
                place.webview_data_dir(),
                Path::new("per-user").join("webview-data")
            );
            assert_eq!(place.sandbox.expect("allowed"), None);
        }
    }
}
