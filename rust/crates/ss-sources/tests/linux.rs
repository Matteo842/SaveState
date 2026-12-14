//! Linux rules, checked on folders built here. The 3.x oracle only runs on
//! Windows, so the expected answers come from reading the 3.x code:
//! `steam_utils._find_steam_linux`, `heroic_manager.get_heroic_config_path`
//! and the `.desktop` / Linux-executable parts of `dropEvent`.
//!
//! The Steam and Heroic rules only join and compare paths, so they run on
//! every system (on Windows with `/` in the test folder). The drop tests
//! need Unix file permissions.

use ss_sources::heroic::{HeroicInstall, config_path};
use ss_sources::py::{Environ, Os};
use ss_sources::steam::steam_path_linux;

/// A fresh folder and its path written with `/`.
fn folder() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temporary folder");
    let text = dir.path().to_string_lossy().replace('\\', "/");
    (dir, text)
}

fn make_dirs(base: &str, relative: &str) {
    std::fs::create_dir_all(format!("{base}/{relative}")).expect("create folder");
}

fn make_file(base: &str, relative: &str, content: &str) {
    let path = format!("{base}/{relative}");
    if let Some((parent, _)) = path.rsplit_once('/') {
        std::fs::create_dir_all(parent).expect("create folder");
    }
    std::fs::write(&path, content).expect("write file");
}

fn environ(home: &str, extra: &[(&str, &str)]) -> Environ {
    let mut environ = Environ::from_pairs([("HOME", home)]);
    for (key, value) in extra {
        environ.set(key, value);
    }
    environ
}

#[test]
fn steam_linux_takes_the_first_folder_that_looks_like_steam() {
    let (_dir, home) = folder();
    let env = environ(&home, &[]);
    assert_eq!(steam_path_linux(&env), None);

    // ~/.local/share/Steam exists but holds nothing of Steam: skipped.
    make_dirs(&home, ".local/share/Steam");
    // ~/.steam/steam has steamapps but no userdata: not enough.
    make_dirs(&home, ".steam/steam/steamapps");
    assert_eq!(steam_path_linux(&env), None);

    // ~/.steam/root has config/config.vdf: that is enough.
    make_file(&home, ".steam/root/config/config.vdf", "");
    assert_eq!(steam_path_linux(&env), Some(format!("{home}/.steam/root")));

    // steamapps plus userdata in an earlier place wins.
    make_dirs(&home, ".steam/steam/userdata");
    assert_eq!(steam_path_linux(&env), Some(format!("{home}/.steam/steam")));

    // The native place comes first of all.
    make_file(&home, ".local/share/Steam/steam.sh", "");
    assert_eq!(
        steam_path_linux(&env),
        Some(format!("{home}/.local/share/Steam"))
    );
}

#[test]
fn steam_linux_reads_xdg_data_home_flatpak_and_snap() {
    let (_dir, home) = folder();
    let xdg = format!("{home}/xdg");
    make_file(&home, "xdg/Steam/steamapps/libraryfolders.vdf", "");
    assert_eq!(
        steam_path_linux(&environ(&home, &[("XDG_DATA_HOME", &xdg)])),
        Some(format!("{home}/xdg/Steam"))
    );
    // Without XDG_DATA_HOME that folder is not looked at.
    assert_eq!(steam_path_linux(&environ(&home, &[])), None);

    make_file(&home, "snap/steam/common/.local/share/Steam/steam.sh", "");
    assert_eq!(
        steam_path_linux(&environ(&home, &[])),
        Some(format!("{home}/snap/steam/common/.local/share/Steam"))
    );
    // Flatpak is checked before Snap.
    make_file(
        &home,
        ".var/app/com.valvesoftware.Steam/data/Steam/steam.sh",
        "",
    );
    assert_eq!(
        steam_path_linux(&environ(&home, &[])),
        Some(format!(
            "{home}/.var/app/com.valvesoftware.Steam/data/Steam"
        ))
    );
}

#[test]
fn heroic_linux_folders() {
    let (_dir, home) = folder();
    let flatpak = format!("{home}/.var/app/com.heroicgameslauncher.hgl/config/heroic");
    let standard = format!("{home}/.config/heroic");
    assert_eq!(config_path(Os::Linux, &environ(&home, &[])), None);

    // Only the Flatpak folder: found as the last resort.
    make_dirs(&home, ".var/app/com.heroicgameslauncher.hgl/config/heroic");
    assert_eq!(
        config_path(Os::Linux, &environ(&home, &[])),
        Some((flatpak.clone(), HeroicInstall::Flatpak))
    );

    // The standard folder comes before the Flatpak one...
    make_dirs(&home, ".config/heroic");
    assert_eq!(
        config_path(Os::Linux, &environ(&home, &[])),
        Some((standard.clone(), HeroicInstall::Standard))
    );
    // ...except when SaveState itself runs as a Flatpak.
    assert_eq!(
        config_path(
            Os::Linux,
            &environ(&home, &[("FLATPAK_ID", "io.github.savestate")])
        ),
        Some((flatpak, HeroicInstall::Flatpak))
    );

    // As a Snap, the real home's ~/.config/heroic comes first.
    let (_real_dir, real_home) = folder();
    let snap = [
        ("SNAP", "/snap/savestate/1"),
        ("SNAP_REAL_HOME", real_home.as_str()),
    ];
    assert_eq!(
        config_path(Os::Linux, &environ(&home, &snap)),
        Some((standard.clone(), HeroicInstall::Standard))
    );
    make_dirs(&real_home, ".config/heroic");
    assert_eq!(
        config_path(Os::Linux, &environ(&home, &snap)),
        Some((format!("{real_home}/.config/heroic"), HeroicInstall::Snap))
    );
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;

    use super::{folder, make_file};
    use ss_sources::drop::{
        DetectionRequest, DropContext, DropOutcome, DropPayload, DroppedItem, NoEmulators,
        handle_drop, scan_folder,
    };
    use ss_sources::names::sanitize_profile_name;
    use ss_sources::py::{Environ, Os};
    use ss_sources::steam::InstalledSteamGames;

    fn set_mode(path: &str, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    }

    fn drop_one(path: &str) -> DropOutcome {
        let games = InstalledSteamGames::default();
        let environ = Environ::from_pairs([("PATH", "")]);
        let ctx = DropContext {
            steam_games: &games,
            emulators: &NoEmulators,
            environ: &environ,
            os: Os::Linux,
        };
        let payload = DropPayload {
            text: None,
            items: vec![DroppedItem::Local(path.to_owned())],
        };
        handle_drop(&payload, &ctx)
    }

    #[test]
    fn desktop_file_gives_its_program_and_name() {
        let (_dir, root) = folder();
        let program = format!("{root}/Games/Hollow Knight/run.sh");
        make_file(&root, "Games/Hollow Knight/run.sh", "#!/bin/sh\n");
        set_mode(&program, 0o755);
        make_file(
            &root,
            "hk.desktop",
            &format!(
                "[Desktop Entry]\nName=Hollow Knight™\nExec=\"{program}\" --fullscreen\nPath={root}/Games/Hollow Knight\n"
            ),
        );
        assert_eq!(
            drop_one(&format!("{root}/hk.desktop")),
            DropOutcome::Detect(DetectionRequest {
                game_install_dir: Some(format!("{root}/Games/Hollow Knight")),
                profile_name: "Hollow Knight".to_owned(),
                with_steam_games: false,
                steam_app_id: None,
                game_executable: Some(program),
            })
        );
    }

    #[test]
    fn desktop_file_without_program_is_refused() {
        let (_dir, root) = folder();
        make_file(
            &root,
            "x.desktop",
            "[Desktop Entry]\nName=X\nExec=/no/such/program\n",
        );
        assert_eq!(
            drop_one(&format!("{root}/x.desktop")),
            DropOutcome::DesktopExecMissing {
                exec: Some("/no/such/program".to_owned())
            }
        );
        make_file(&root, "y.desktop", "[Desktop Entry]\nName=Y\n");
        assert_eq!(
            drop_one(&format!("{root}/y.desktop")),
            DropOutcome::DesktopExecMissing { exec: None }
        );
    }

    #[test]
    fn executable_file_is_a_game_and_other_files_are_refused() {
        let (_dir, root) = folder();
        let program = format!("{root}/Games/Celeste/Celeste");
        make_file(&root, "Games/Celeste/Celeste", "binary");
        set_mode(&program, 0o755);
        assert_eq!(
            drop_one(&program),
            DropOutcome::Detect(DetectionRequest {
                game_install_dir: Some(format!("{root}/Games/Celeste")),
                profile_name: sanitize_profile_name("Celeste"),
                with_steam_games: false,
                steam_app_id: None,
                game_executable: Some(program.clone()),
            })
        );

        let notes = format!("{root}/Games/Celeste/notes.txt");
        make_file(&root, "Games/Celeste/notes.txt", "text");
        set_mode(&notes, 0o644);
        assert_eq!(
            drop_one(&notes),
            DropOutcome::FileTypeNotSupported {
                file_name: "notes.txt".to_owned()
            }
        );
    }

    #[test]
    fn folder_scan_keeps_executables_and_known_extensions() {
        let (_dir, root) = folder();
        for (name, mode) in [("run.sh", 0o755), ("data.bin", 0o644), ("Game.exe", 0o644)] {
            make_file(&root, &format!("Games/Mixed/{name}"), "x");
            set_mode(&format!("{root}/Games/Mixed/{name}"), mode);
        }
        std::fs::create_dir_all(format!("{root}/Games/Mixed/sub.exe")).expect("folder");
        let games = InstalledSteamGames::default();
        let environ = Environ::from_pairs([]);
        let ctx = DropContext {
            steam_games: &games,
            emulators: &NoEmulators,
            environ: &environ,
            os: Os::Linux,
        };
        let mut found = scan_folder(&format!("{root}/Games/Mixed"), &ctx);
        found.sort();
        assert_eq!(
            found,
            [
                format!("{root}/Games/Mixed/Game.exe"),
                format!("{root}/Games/Mixed/run.sh")
            ]
        );
    }
}
