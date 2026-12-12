//! The context built from the configuration on disk.

use std::path::PathBuf;

use ss_engine::AppContext;
use ss_store::{ConfigLocation, ConfigStore, LOCKED_BACKUPS_FILE_NAME, LocationKind};

#[test]
fn the_context_reads_the_locked_backups_next_to_the_settings() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    std::fs::create_dir_all(&config).unwrap();
    let locked = root
        .path()
        .join("backups")
        .join("Game")
        .join("Backup_Game_20261212_170550.zip");
    let text = serde_json::json!({ "locked": { "Game": locked } }).to_string();
    std::fs::write(config.join(LOCKED_BACKUPS_FILE_NAME), text).unwrap();

    let location = ConfigLocation {
        dir: config,
        kind: LocationKind::AppData,
        notes: Vec::new(),
    };
    let store = ConfigStore::open(location, &root.path().join("backups"));
    let ctx = AppContext::from_store(&store);
    assert_eq!(ctx.settings.backup_base_dir, root.path().join("backups"));
    assert_eq!(ctx.locked.of("Game").map(PathBuf::from), Some(locked));
    assert_eq!(ctx.locked.of("Other"), None);
}
