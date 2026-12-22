//! The settings of the controller (3.x `gui_components/controller_panel.py`
//! and `controller_shortcuts_panel.py`): on or off, what each button does,
//! and the shortcuts for a profile. Same keys and same values as 3.x, so
//! both programs work with the same `settings.json`.
//!
//! Only the settings are here. Reading the buttons is `ss-controller`,
//! doing the actions is the window.

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ss_model::Settings;
use ss_store::ConfigStore;

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

const ENABLED: &str = "controller_support_enabled";
const MAPPINGS: &str = "controller_button_mappings";
const SHORTCUTS: &str = "controller_shortcut_profiles";

const BUTTONS: &str = "buttons";
const ACTION: &str = "action";
const TARGET: &str = "target_profile";
const BACKGROUND: &str = "background_enabled";

/// The buttons the user can give an action to, with the first one of each
/// (3.x `CTRL_DEFAULT_MAPPINGS`).
pub const CONTROLLER_BUTTONS: [(&str, &str); 9] = [
    ("A", "backup"),
    ("B", "back"),
    ("X", "restore"),
    ("Y", "manage_backups"),
    ("Start", "context_menu"),
    ("View/Select", "delete"),
    ("LB", "page_up"),
    ("RB", "page_down"),
    ("LT+RT", "backup_all"),
];

/// What a button can do; the empty one is "(None — disabled)".
pub const CONTROLLER_ACTIONS: [&str; 10] = [
    "",
    "backup",
    "restore",
    "manage_backups",
    "backup_all",
    "context_menu",
    "back",
    "delete",
    "page_up",
    "page_down",
];

/// Every button a shortcut can have (3.x names).
const SHORTCUT_BUTTONS: [&str; 14] = [
    "A",
    "B",
    "X",
    "Y",
    "Start",
    "View/Select",
    "LB",
    "RB",
    "LT",
    "RT",
    "D-Up",
    "D-Down",
    "D-Left",
    "D-Right",
];
pub const MAX_SHORTCUT_BUTTONS: usize = 3;

/// The panel, as it is read and as it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerSettings {
    pub enabled: bool,
    /// Button to action, the buttons of [`CONTROLLER_BUTTONS`]. An action
    /// this version does not know is shown as it is, and kept.
    pub mappings: Map<String, Value>,
    pub shortcuts: Vec<ControllerShortcut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerShortcut {
    /// Up to [`MAX_SHORTCUT_BUTTONS`]; empty: not chosen yet.
    pub buttons: Vec<String>,
    pub action: String,
    /// The name of a profile; empty: the selected one.
    pub target_profile: String,
    /// "Active when app is closed (system tray)".
    pub in_background: bool,
    /// Fields this version does not know, given back as they are.
    #[serde(default)]
    pub extra: Map<String, Value>,
}

impl ControllerShortcut {
    /// `None`: written by another version in a way this one cannot show.
    fn read(value: &Value) -> Option<Self> {
        let mut extra = value.as_object()?.clone();
        let mut text = |key: &str| match extra.shift_remove(key) {
            None | Some(Value::Null) => Some(String::new()),
            Some(Value::String(text)) => Some(text),
            Some(_) => None,
        };
        let action = text(ACTION)?;
        let target_profile = text(TARGET)?;
        let buttons = match extra.shift_remove(BUTTONS) {
            None => Vec::new(),
            Some(Value::Array(names)) => names
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?,
            Some(_) => return None,
        };
        let in_background = extra
            .shift_remove(BACKGROUND)
            .is_some_and(|value| value == Value::Bool(true));
        let shortcut = Self {
            buttons,
            action,
            target_profile,
            in_background,
            extra,
        };
        shortcut.has_known_buttons().then_some(shortcut)
    }

    fn has_known_buttons(&self) -> bool {
        self.buttons.len() <= MAX_SHORTCUT_BUTTONS
            && self
                .buttons
                .iter()
                .all(|name| SHORTCUT_BUTTONS.contains(&name.as_str()))
    }

    fn write(&self) -> Value {
        let mut object = Map::new();
        object.insert(BUTTONS.into(), self.buttons.clone().into());
        object.insert(ACTION.into(), self.action.clone().into());
        object.insert(TARGET.into(), self.target_profile.clone().into());
        object.insert(BACKGROUND.into(), self.in_background.into());
        for (key, value) in &self.extra {
            object.entry(key.clone()).or_insert_with(|| value.clone());
        }
        Value::Object(object)
    }
}

fn read(settings: &Settings) -> ControllerSettings {
    let saved = settings.extra.get(MAPPINGS).and_then(Value::as_object);
    let mappings = CONTROLLER_BUTTONS
        .into_iter()
        .map(|(button, first)| {
            // Empty is a choice of the user, "(None — disabled)". 3.x used
            // the default action for it.
            let action = saved
                .and_then(|saved| saved.get(button))
                .and_then(Value::as_str)
                .unwrap_or(first);
            (button.to_owned(), action.into())
        })
        .collect();
    ControllerSettings {
        enabled: settings
            .extra
            .get(ENABLED)
            .and_then(Value::as_bool)
            .unwrap_or(true),
        mappings,
        shortcuts: saved_shortcuts(settings)
            .iter()
            .filter_map(ControllerShortcut::read)
            .collect(),
    }
}

fn saved_shortcuts(settings: &Settings) -> &[Value] {
    settings
        .extra
        .get(SHORTCUTS)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Puts `edit` over what the file holds now.
fn write(settings: &mut Settings, edit: &ControllerSettings) {
    // Shortcuts nobody could see in the panel are not deleted by saving it.
    let unknown: Vec<Value> = saved_shortcuts(settings)
        .iter()
        .filter(|value| ControllerShortcut::read(value).is_none())
        .cloned()
        .collect();
    let shortcuts = edit
        .shortcuts
        .iter()
        .map(ControllerShortcut::write)
        .chain(unknown)
        .collect();
    let extra = &mut settings.extra;
    extra.insert(ENABLED.into(), edit.enabled.into());
    extra.insert(SHORTCUTS.into(), Value::Array(shortcuts));
    let mappings = extra.entry(MAPPINGS).or_insert(Value::Null);
    if !mappings.is_object() {
        *mappings = Value::Object(Map::new());
    }
    if let Some(mappings) = mappings.as_object_mut() {
        for (button, _) in CONTROLLER_BUTTONS {
            if let Some(action) = edit.mappings.get(button) {
                mappings.insert(button.into(), action.clone());
            }
        }
    }
}

impl AppService {
    pub fn controller_settings(&self) -> ControllerSettings {
        read(self.store().settings())
    }

    /// Saves the panel.
    ///
    /// # Errors
    /// A shortcut with an unknown button or too many, outside the sandbox,
    /// or `settings.json` cannot be saved.
    pub fn save_controller_settings(&self, edit: &ControllerSettings) -> Result<(), ServiceError> {
        if !edit
            .shortcuts
            .iter()
            .all(ControllerShortcut::has_known_buttons)
        {
            return Err(ServiceError::InvalidValue(SHORTCUTS));
        }
        if !edit.mappings.values().all(Value::is_string) {
            return Err(ServiceError::InvalidValue(MAPPINGS));
        }
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| write(settings, edit))?;
        tracing::info!("Controller settings saved");
        Ok(())
    }
}

/// A shortcut follows its profile when it gets another name. The profile is
/// already saved: a problem here is only written to the log.
pub(crate) fn rename_shortcut_target(store: &mut ConfigStore, old_name: &str, new_name: &str) {
    let is_target = |value: &Value| value.get(TARGET).and_then(Value::as_str) == Some(old_name);
    if !saved_shortcuts(store.settings()).iter().any(is_target) {
        return;
    }
    let saved = store.update_settings(&ZonedDateTime::now(), |settings| {
        let Some(Value::Array(shortcuts)) = settings.extra.get_mut(SHORTCUTS) else {
            return;
        };
        for shortcut in shortcuts.iter_mut().filter(|value| is_target(value)) {
            shortcut[TARGET] = new_name.into();
        }
    });
    if let Err(error) = saved {
        tracing::warn!("The controller shortcuts of '{old_name}' keep the old name: {error}");
    }
}
