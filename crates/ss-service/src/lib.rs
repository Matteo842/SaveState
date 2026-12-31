//! `ss-service`: the one front door of SaveState 4.0 for the GUI. The GUI
//! (Tauri commands in `apps/savestate-gui`) calls only this crate; this
//! crate calls the engine, the store and the archive crate.
//!
//! - [`AppService`] holds the configuration for the whole run and answers
//!   the GUI: the Home rows ([`ProfileRow`]), the backups of a profile
//!   ([`BackupRow`]), favorites, locks, theme.
//! - Backups and restores run one at a time ([`ServiceError::Busy`]) and
//!   report progress through an [`EventSink`].
//! - With a [`Sandbox`] every write must stay inside one folder: during
//!   development the GUI runs on a copy of the configuration, never on the
//!   real one.
//!
//! Like the crates below, results carry data, not user text: the GUI picks
//! the translated words from the codes (`ErrorView::code`).

mod auto_backup;
mod batch;
mod cloud;
mod cloud_compare;
mod cloud_panel;
mod cloud_setup;
mod computer;
mod config_files;
mod controller;
mod detect;
mod drop;
mod edit;
mod emulators;
mod error;
mod events;
mod game_process;
mod guard;
mod icons;
mod installed;
mod launch;
mod library;
mod log;
mod log_games;
mod missing_saves;
mod platform;
mod profiles;
mod romm;
mod safety;
mod save_list;
mod service;
mod startup;
mod steam;
mod store_import;
mod themes;
mod update;
mod views;

pub use auto_backup::{
    AUTO_BACKUP_LOCK_FILE_NAME, AutoBackupLock, BackgroundView, NoticeProfile, ServiceHost,
};
pub use batch::{
    AnalysisStep, BatchProfile, BatchProfiles, BatchSaved, GameAnalyzed, GameItem, GameSource,
    GameToAnalyze, NotSaved, SavedProfile,
};
pub use cloud::{
    CloudDirection, CloudFailure, CloudFolderRow, CloudLinkTarget, CloudStatusView, CloudSyncView,
    OnlineSyncView,
};
pub use cloud_compare::CloudComparedRow;
pub use cloud_panel::{
    CloudAutoLinkView, CloudDeleteView, CloudLinkInfo, CloudLocalRow, CloudLocalView,
    CloudProfileRow, LinkCandidate,
};
pub use cloud_setup::{
    CloudSetupView, CloudStorageView, CloudSyncSettings, FtpSetup, GitSetup, ProviderSetup,
    RommSetup, SmbSetup, WebDavSetup,
};
pub use computer::{
    SANDBOX_COMPUTER_DIR, SANDBOX_LIST_FILE_NAME, SANDBOX_PROGRAM_DIR, SANDBOX_STEAM_FILE_NAME,
    sandbox_env,
};
pub use config_files::ConfigMoveReport;
pub use controller::{
    CONTROLLER_ACTIONS, CONTROLLER_BUTTONS, ControllerSettings, ControllerShortcut,
    MAX_SHORTCUT_BUTTONS,
};
pub use detect::{Detection, FoundPath};
pub use drop::{DropView, GameRequest, NewProfile};
pub use edit::{
    AutoBackupEdit, AutoBackupView, LANGUAGE_CHOICES, MIN_INTERVAL_WITH_SYNC_MINUTES,
    OverridesView, ProfileEdit, ProfileEditView, SettingsEdit, SettingsView,
};
pub use emulators::{
    EmulatorGameGroup, EmulatorGameView, EmulatorProfiles, EmulatorProfilesAdded, ForgetRomFolder,
    JoinedProfile, RomFolderRequest,
};
pub use error::{ConfigRefusal, ErrorView, ServiceError};
pub use events::{EventSink, JobKind, NoEvents, ServiceEvent};
pub use game_process::pickable_programs;
pub use guard::{SANDBOX_MARKER_FILE_NAME, Sandbox};
pub use icons::IconChange;
pub use installed::{
    FoundGameView, FoundGamesView, FoundGroupView, InstalledGameView, InstalledGamesView,
    InstalledStoreView,
};
pub use launch::{
    InstanceListener, InstanceMessage, InstanceServer, InstanceStart, LaunchArgs,
    ShortcutBackupView, ShortcutRun, instance_name, launch_args, run_shortcut_backup,
    shortcut_summary, start_instance,
};
pub use library::{BACKUP_NOTES_FILE_NAME, FAVORITES_FILE_NAME, PROFILE_NOTES_FILE_NAME};
pub use missing_saves::AUTO_BACKUP_STATE_FILE_NAME;
pub use platform::{AutostartView, ShortcutRequest};
pub use profiles::{
    GroupEdit, GroupEditView, GroupMemberView, GroupSettingsEdit, NewGroup, ProfileDeleted,
};
pub use romm::{RommGameRow, RommGamesView, RommNewGameView, RommPlatformRow};
pub use safety::SANDBOX_OLD_SAVESTATE_FILE_NAME;
pub use save_list::{SAVE_LIST_FILE_NAME, SaveListSource, SaveListView};
pub use service::{AppService, BackupChoices, RestoreRequest, ServiceConfig};
/// The cloud types the window needs.
pub use ss_cloud::{
    ProviderKind,
    google::login::{LoginPages, PageText, PasteError, PasteHandle},
};
/// The log of the program.
pub use ss_log;
/// The start-with-the-system entries (the real one for the command line
/// and the window, fakes for tests).
pub use ss_platform::autostart::{
    Autostart, MemoryRegistry, RunKey, XdgAutostart, system_autostart,
};
/// The process list (the real one for the window, fakes for tests).
pub use ss_platform::process::{ProcessList, SystemProcesses};
pub use ss_platform::system_name;
/// The scheduler types the GUI and the command line need.
pub use ss_scheduler::{
    MissingKind, MissingSaves, NextRun, ProfileStatus, SchedulerEvent, SchedulerSink, Signal,
    StatusView, SyncKind, Trigger,
};
/// The computer as the configuration sees it.
pub use ss_store::Env;
/// The updater types the GUI and the command line need.
pub use ss_updater::{
    CONFIRM_ENV as UPDATE_CONFIRM_ENV, CancelToken, Progress, Restart, UpdateError, Updater,
    UpdaterConfig, confirm_started, started_by_update,
};
pub use startup::{ConfigProblem, FirstSetup, StartupQuestion, StartupView};
pub use steam::{
    ExistingProfile, MinecraftSourceView, MinecraftWorldView, SteamAccountView, SteamCloudRow,
    SteamCloudStep, SteamGameRow, SteamStore, minecraft_worlds_with, steam_folder,
};
pub use store_import::import_store_configuration;
pub use themes::{
    MAX_THEME_BYTES, MAX_THEMES, PickedTheme, ThemeFile, ThemesInUse, read_picked_themes,
};
pub use update::{
    CHECK_UPDATES_DEFAULT, CHECK_UPDATES_KEY, DownloadedUpdate, InstallView,
    SANDBOX_UPDATE_FILE_NAME, SKIP_UPDATE_TAG_KEY, UpdateInstalledView, UpdateView, finish_update,
    program_to_start,
};
pub use views::{
    AppInfo, BackupRow, DeleteReport, JobReport, MemberRow, NoteKind, OutcomeNote, OutcomeStatus,
    ProfileOutcome, ProfileRow, RestoreDiskState, RestoreDiskView, RestorePlanView, RestorePreview,
    TargetView,
};
