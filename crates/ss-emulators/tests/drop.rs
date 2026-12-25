//! `Emulators` plugged into the real drop flow of `ss-sources`: what the
//! GUI will do once it uses this crate instead of `NoEmulators`.

use std::fs;

use ss_emulators::{EmuContext, EmulatorScan, Emulators};
use ss_sources::drop::{DropContext, DropOutcome, DropPayload, DroppedItem, handle_drop};
use ss_sources::py::{Environ, Os};
use ss_sources::steam::InstalledSteamGames;

#[test]
fn dropped_eden_exe_lists_its_games() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("w");
    let exe = root.join("emus/eden-windows-msvc/eden.exe");
    fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
    fs::write(&exe, b"").expect("write");
    let save = root.join(
        "appdata/eden/nand/user/save/0000000000000000/97A1DAE861CD445AB9645267B3AB99BE/0100000000010000",
    );
    fs::create_dir_all(&save).expect("mkdir");

    let environ = Environ::from_pairs([
        ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
        ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
    ]);
    let emulators = Emulators::new(EmuContext {
        os: Os::Windows,
        environ: environ.clone(),
    });
    let steam_games = InstalledSteamGames::default();
    let ctx = DropContext {
        steam_games: &steam_games,
        emulators: &emulators,
        environ: &environ,
        os: Os::HOST,
    };
    let exe_text = exe.to_str().expect("utf-8").to_owned();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe_text.clone())],
    };
    let DropOutcome::Emulator { key, target, .. } = handle_drop(&payload, &ctx) else {
        panic!("the drop is not an emulator");
    };
    assert_eq!(key, "eden");
    let EmulatorScan::Games(games) = emulators.find_profiles(&key, &target) else {
        panic!("eden is ported");
    };
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].display_name(), "Super Mario Odyssey™");
    assert_eq!(games[0].save_folder, save);
    // Every emulator of the registry is ported: only a key that is not in
    // it answers `NotPorted`.
    assert_eq!(
        emulators.find_profiles("not-an-emulator", &exe_text),
        EmulatorScan::NotPorted
    );
}
