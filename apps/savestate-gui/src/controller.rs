//! The game controller in the window program: `ss-controller` reads it, the
//! page decides what a press does (`ui/src/controller/`). Here is who may
//! hear it: with the window in front the page gets everything; otherwise
//! only the shortcuts the user marked as active in the tray, so what is
//! pressed in a game does nothing in `SaveState`.
//!
//! The thread that reads exists only while the support is on.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use ss_controller::{
    Button, Buttons, Direction, Event, Input, Listening, Pace, Reader, Shortcut, Source,
};
use ss_service::{ControllerSettings, ControllerShortcut};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{Answer, blocking, service};
use crate::{AppState, MAIN_LABEL, show_main_window};

const EVENT: &str = "controller";

/// What the page is told.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum PageEvent {
    /// How many controllers are connected.
    Connected {
        count: usize,
    },
    /// The window came to the front, or went away.
    Front {
        on: bool,
    },
    Press {
        button: &'static str,
    },
    Move {
        to: &'static str,
        repeat: bool,
    },
    LtHeld {
        on: bool,
    },
    /// LT and RT together.
    BothTriggers,
    /// `background`: another program is in front.
    Shortcut {
        shortcut: ControllerShortcut,
        background: bool,
    },
    /// What is down now, for the capture of a shortcut.
    Down {
        buttons: Vec<&'static str>,
    },
}

/// What the reading thread needs, apart from the reader itself: the end of
/// the reader waits for the thread, so it must not wait for the reader.
#[derive(Default)]
struct Shared {
    connected: AtomicUsize,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    focused: bool,
    /// In the tray. A hidden window is not always told that it lost the
    /// focus, and there every button would still work.
    hidden: bool,
    /// As numbered in [`Listening`].
    shortcuts: Vec<ControllerShortcut>,
}

#[derive(Default)]
pub struct Controller {
    shared: Arc<Shared>,
    reader: Mutex<Reading>,
}

#[derive(Default)]
struct Reading {
    reader: Option<Reader>,
    /// `SaveState` is ending.
    stopped: bool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Now {
    fn in_front(&self) -> bool {
        self.focused && !self.hidden
    }

    fn listening(&self) -> Listening {
        let shortcuts = self.shortcuts.iter().enumerate();
        Listening {
            in_front: self.in_front(),
            shortcuts: shortcuts
                .filter(|(_, shortcut)| !shortcut.action.is_empty())
                .filter_map(|(id, shortcut)| {
                    Some(Shortcut {
                        id,
                        buttons: Buttons::from_names(shortcut.buttons.iter().map(String::as_str))?,
                        in_background: shortcut.in_background,
                    })
                })
                .collect(),
        }
    }
}

impl Controller {
    /// `None`: the support is off, nobody looks.
    fn connected(&self) -> Option<usize> {
        let on = locked(&self.reader).reader.is_some();
        on.then(|| self.shared.connected.load(Ordering::SeqCst))
    }

    /// The main window came to the front or went away.
    pub fn set_focused(&self, app: &AppHandle, focused: bool) {
        self.change(app, |now| now.focused = focused);
    }

    /// The main window went to the tray or came back.
    pub fn set_hidden(&self, app: &AppHandle, hidden: bool) {
        self.change(app, |now| now.hidden = hidden);
    }

    fn change(&self, app: &AppHandle, change: impl FnOnce(&mut Now)) {
        let (listening, in_front) = {
            let mut now = locked(&self.shared.now);
            let before = now.in_front();
            change(&mut now);
            if now.in_front() == before {
                return;
            }
            (now.listening(), !before)
        };
        if let Some(reader) = &locked(&self.reader).reader {
            reader.listen(listening);
        }
        tell(app, PageEvent::Front { on: in_front });
    }

    fn follow(&self, app: &AppHandle, settings: ControllerSettings) {
        let listening = {
            let mut now = locked(&self.shared.now);
            now.shortcuts = settings.shortcuts;
            now.listening()
        };
        let mut reading = locked(&self.reader);
        if reading.stopped {
            return;
        }
        match (&reading.reader, settings.enabled) {
            (Some(reader), true) => reader.listen(listening),
            (None, true) => {
                let (handle, shared) = (app.clone(), Arc::clone(&self.shared));
                let sources = app.clone();
                reading.reader = Reader::start(
                    move || open_source(&sources),
                    listening,
                    Pace::default(),
                    move |event| hear(&handle, &shared, event),
                )
                .map_err(|error| tracing::error!("Controllers are not read: {error}"))
                .ok();
            }
            (Some(_), false) => {
                // Ends the thread, which never waits for this lock.
                reading.reader = None;
                self.shared.connected.store(0, Ordering::SeqCst);
            }
            (None, false) => {}
        }
    }

    /// The end of the program.
    pub fn stop(&self) {
        let mut reading = locked(&self.reader);
        reading.stopped = true;
        reading.reader = None;
    }
}

/// Uses the settings as they are now: at the start, and after a change.
pub fn follow_settings(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(service) = &state.service {
        let settings = service.controller_settings();
        state.controller.follow(app, settings);
    }
}

fn open_source(app: &AppHandle) -> Result<Box<dyn Source>, String> {
    #[cfg(debug_assertions)]
    if let Some(fake) = fake::find(app) {
        return Ok(Box::new(fake));
    }
    let _ = app;
    ss_controller::system_source()
}

fn tell(app: &AppHandle, event: PageEvent) {
    let _ = app.emit_to(MAIN_LABEL, EVENT, event);
}

/// Runs in the reading thread.
fn hear(app: &AppHandle, shared: &Shared, event: Event) {
    let input = match event {
        Event::Connected(count) => {
            if shared.connected.swap(count, Ordering::SeqCst) != count {
                tracing::info!("Controllers connected: {count}");
            }
            tell(app, PageEvent::Connected { count });
            return;
        }
        Event::Input(input) => input,
    };
    let event = match input {
        Input::Press(button) => PageEvent::Press {
            button: button.name(),
        },
        Input::Move { to, repeat } => PageEvent::Move {
            to: match to {
                Direction::Up => "up",
                Direction::Down => "down",
                Direction::Left => "left",
                Direction::Right => "right",
            },
            repeat,
        },
        Input::LtHeld(on) => PageEvent::LtHeld { on },
        Input::BothTriggers => PageEvent::BothTriggers,
        Input::Down(buttons) => PageEvent::Down {
            buttons: buttons.iter().map(Button::name).collect(),
        },
        Input::Shortcut(id) => {
            let now = locked(&shared.now);
            let Some(shortcut) = now.shortcuts.get(id).cloned() else {
                return;
            };
            tracing::info!(
                "Controller shortcut {} for '{}'",
                shortcut.action,
                shortcut.target_profile
            );
            PageEvent::Shortcut {
                shortcut,
                background: !now.in_front(),
            }
        }
    };
    tell(app, event);
}

/// The panel.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerState {
    settings: ControllerSettings,
    /// `None`: the support is off.
    connected: Option<usize>,
    /// Closing the window leaves `SaveState` in the tray.
    stays_in_tray: bool,
}

#[tauri::command]
pub async fn controller_state(state: State<'_, AppState>) -> Answer<ControllerState> {
    let service = service(&state)?;
    let connected = state.controller.connected();
    blocking(move || {
        Ok(ControllerState {
            settings: service.controller_settings(),
            connected,
            stays_in_tray: service.background().keeps_running(),
        })
    })
    .await
}

#[tauri::command]
pub async fn save_controller_settings(
    settings: ControllerSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || {
        service
            .save_controller_settings(&settings)
            .map_err(|error| error.view())?;
        follow_settings(&app);
        Ok(())
    })
    .await
}

/// A shortcut used while the window was away needs an answer.
#[tauri::command]
pub async fn show_window(app: AppHandle) -> Answer<()> {
    show_main_window(&app);
    Ok(())
}

/// A pretended controller for a sandbox, debug builds only: the buttons in
/// `<sandbox>/fake-controller.txt` are down ("LB A", "Stick-Down"; the word
/// "unplugged", or no file: no controller). `pnpm sandbox:press` writes it.
#[cfg(debug_assertions)]
mod fake {
    use std::path::PathBuf;

    use ss_controller::{Button, PadState, Source};
    use ss_service::Sandbox;
    use tauri::{AppHandle, Manager};

    use crate::AppState;

    const FILE: &str = "fake-controller.txt";

    pub struct FakeFile(PathBuf);

    /// Used instead of the real one when the file is there at the start.
    pub fn find(app: &AppHandle) -> Option<FakeFile> {
        let state = app.state::<AppState>();
        let root = Sandbox::find_for(&state.service.as_ref().ok()?.config_folder())?;
        let file = root.join(FILE);
        if !file.is_file() {
            return None;
        }
        tracing::info!("Pretended controller: {}", file.display());
        Some(FakeFile(file))
    }

    impl Source for FakeFile {
        fn read(&mut self, _look_for_new: bool) -> Result<Vec<(usize, PadState)>, String> {
            let Ok(text) = std::fs::read_to_string(&self.0) else {
                return Ok(Vec::new());
            };
            if text.trim() == "unplugged" {
                return Ok(Vec::new());
            }
            Ok(vec![(0, state_of(&text))])
        }
    }

    pub fn state_of(text: &str) -> PadState {
        let mut state = PadState::default();
        for word in text.split_whitespace() {
            match word {
                "Stick-Up" => state.stick.1 = i16::MAX,
                "Stick-Down" => state.stick.1 = i16::MIN,
                "Stick-Left" => state.stick.0 = i16::MIN,
                "Stick-Right" => state.stick.0 = i16::MAX,
                _ => match Button::from_name(word) {
                    Some(Button::Lt) => state.left_trigger = u8::MAX,
                    Some(Button::Rt) => state.right_trigger = u8::MAX,
                    Some(button) => state.buttons = state.buttons.with(button),
                    None => {}
                },
            }
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(buttons: &[&str], action: &str, in_background: bool) -> ControllerShortcut {
        ControllerShortcut {
            buttons: buttons.iter().map(ToString::to_string).collect(),
            action: action.into(),
            target_profile: String::new(),
            in_background,
            extra: serde_json::Map::new(),
        }
    }

    #[test]
    fn only_complete_shortcuts_are_listened_to() {
        let now = Now {
            focused: false,
            hidden: false,
            shortcuts: vec![
                shortcut(&["LB", "A"], "", true),
                shortcut(&["LB", "Y"], "backup", true),
                shortcut(&["LB", "X"], "restore", false),
            ],
        };
        let listening = now.listening();
        let ids: Vec<usize> = listening.shortcuts.iter().map(|one| one.id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(!listening.is_deaf());
        let quiet = Now {
            focused: false,
            hidden: false,
            shortcuts: vec![shortcut(&["LB", "X"], "restore", false)],
        };
        assert!(quiet.listening().is_deaf());
    }

    #[test]
    fn a_window_in_the_tray_is_never_in_front() {
        let mut now = Now {
            focused: true,
            hidden: true,
            shortcuts: Vec::new(),
        };
        assert!(!now.in_front());
        now.hidden = false;
        assert!(now.in_front());
    }

    #[test]
    fn the_page_gets_the_names_it_expects() {
        let json = |event: PageEvent| serde_json::to_value(event).expect("json");
        let moved = json(PageEvent::Move {
            to: "down",
            repeat: true,
        });
        assert_eq!(
            moved,
            serde_json::json!({"type": "move", "to": "down", "repeat": true})
        );
        let used = json(PageEvent::Shortcut {
            shortcut: shortcut(&["LB"], "backup", true),
            background: true,
        });
        assert_eq!(used["type"], "shortcut");
        assert_eq!(used["shortcut"]["inBackground"], true);
        assert_eq!(json(PageEvent::LtHeld { on: true })["type"], "ltHeld");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_pretended_controller_reads_names() {
        let state = fake::state_of("LB  LT Stick-Down Nonsense\n");
        assert_eq!(state.buttons.names(), ["LB"]);
        assert_eq!((state.left_trigger, state.right_trigger), (255, 0));
        assert_eq!(state.stick, (0, i16::MIN));
    }
}
