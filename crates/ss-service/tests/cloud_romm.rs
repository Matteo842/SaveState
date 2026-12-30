//! `RomM` through the service, on a fake server: the token stays out of the
//! file, only the profiles linked to a game go up, and the links do not
//! follow to another server.

mod cloud_fixture;

use std::fs;

use cloud_fixture::{Fixture, back_up_alpha, zips};
use serde_json::json;
use ss_cloud::{SecretKey, SecretStore};
use ss_cloud_testkit::romm::{FakeRomm, TOKEN};
use ss_service::{AppService, CloudDirection, NoEvents, ProviderSetup};

fn form(url: &str, token: &str) -> ProviderSetup {
    serde_json::from_value(json!({
        "kind": "romm", "url": url, "password": token, "verifySsl": true, "autoConnect": false
    }))
    .expect("form")
}

/// Saves the form and makes `RomM` the cloud.
fn set_up(service: &AppService, server: &FakeRomm) {
    service
        .cloud_save_setup(&form(server.url(), TOKEN))
        .expect("save");
    service
        .cloud_set_provider(ss_cloud::ProviderKind::Romm)
        .expect("provider");
}

fn link(service: &AppService, folder: &str, game: u64) {
    service.romm_link(folder, Some(game)).expect("link");
}

fn links(service: &AppService) -> usize {
    service.cloud_status().expect("status").romm_links
}

#[test]
fn the_token_is_tested_and_kept_in_the_keychain() {
    let server = FakeRomm::start(&[7]);
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let code = |form: &ProviderSetup| service.cloud_test(form).unwrap_err().code();
    assert_eq!(code(&form("", TOKEN)), "cloudNotConfigured");
    assert_eq!(code(&form(server.url(), "")), "cloudMissingPassword");
    assert_eq!(code(&form(server.url(), "rmm_wrong")), "cloudAuth");
    service
        .cloud_test(&form(server.url(), TOKEN))
        .expect("connects");

    set_up(&service, &server);
    let key = SecretKey::romm(server.url());
    let stored = fixture.secrets.get(&key).expect("get").expect("stored");
    assert_eq!(stored.expose(), TOKEN);
    let file = fs::read_to_string(fixture.config().join("cloud_settings.json")).expect("read");
    assert!(!file.contains(TOKEN));
    let view = service.cloud_setup().expect("view");
    assert!(view.romm.password_saved);
    assert_eq!(view.configured, ["romm"]);
    assert!(!serde_json::to_string(&view).expect("json").contains(TOKEN));
}

#[test]
fn only_a_profile_with_a_game_goes_up() {
    let server = FakeRomm::start(&[7]);
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    set_up(&service, &server);
    let name = back_up_alpha(&service, &fixture);
    let alpha = ["Alpha".to_owned()];

    // Asked for by name: the user must know why nothing happened.
    for direction in [CloudDirection::Upload, CloudDirection::UploadLatest] {
        let refused = service.cloud_sync(direction, Some(&alpha), &NoEvents);
        assert_eq!(refused.unwrap_err().code(), "cloudNotLinked");
    }
    // Together with the others it is only left out.
    let all = service
        .cloud_sync(CloudDirection::Upload, None, &NoEvents)
        .expect("sync");
    assert_eq!(all.skipped, [("Alpha".to_owned(), "notLinked")]);
    assert!(all.failed.is_empty() && server.saves().is_empty());

    link(&service, "Alpha", 7);
    let mixed = ["Alpha".to_owned(), "Beta".to_owned()];
    let view = service
        .cloud_sync(CloudDirection::Upload, Some(&mixed), &NoEvents)
        .expect("sync");
    assert_eq!(view.uploaded, [format!("Alpha/{name}")]);
    assert_eq!(view.failed.len(), 1);
    assert_eq!(
        (view.failed[0].folder.as_str(), view.failed[0].code),
        ("Beta", "cloudNotLinked")
    );
    let again = service
        .cloud_sync(CloudDirection::Upload, None, &NoEvents)
        .expect("sync");
    assert_eq!((again.uploaded.len(), again.unchanged), (0, 1));

    // Lost here, back from RomM.
    let folder = fixture.backups().join("Alpha");
    let bytes = fs::read(folder.join(&name)).expect("backup");
    fs::remove_file(folder.join(&name)).expect("remove");
    let down = service
        .cloud_sync(CloudDirection::Download, None, &NoEvents)
        .expect("sync");
    assert_eq!(down.downloaded, [format!("Alpha/{name}")]);
    assert_eq!(zips(&folder), std::slice::from_ref(&name));
    assert_eq!(fs::read(folder.join(&name)).expect("backup"), bytes);

    service.cloud_delete_folder("Alpha").expect("delete");
    assert_eq!(server.saves().len(), 0);
    assert_eq!(links(&service), 1, "the link stays");
}

#[test]
fn the_links_do_not_follow_to_another_server() {
    let server = FakeRomm::start(&[7]);
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    set_up(&service, &server);
    link(&service, "Alpha", 7);
    // The same server at another port or behind https: the games are the same.
    service
        .cloud_save_setup(&form("https://127.0.0.1/", TOKEN))
        .expect("save");
    assert_eq!(links(&service), 1);
    service
        .cloud_save_setup(&form("https://other.example", TOKEN))
        .expect("save");
    assert_eq!(links(&service), 0);
}

#[test]
fn a_game_has_one_profile() {
    let server = FakeRomm::start(&[7, 8]);
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    set_up(&service, &server);
    let owner = |id: u64| {
        let found = service.romm_games("Game").expect("games").games;
        let game = found.into_iter().find(|game| game.id == id);
        game.expect("game").linked_to
    };
    assert_eq!(owner(7), None);
    assert_eq!(service.romm_linked_game("Alpha").expect("none"), None);

    assert_eq!(service.romm_link("Alpha", Some(7)).expect("link"), None);
    assert_eq!(owner(7).as_deref(), Some("Alpha"));
    let game = service.romm_linked_game("Alpha").expect("game");
    assert_eq!(game.expect("linked").name, "Game 7");
    // The same link again changes nothing.
    assert_eq!(service.romm_link("Alpha", Some(7)).expect("link"), None);

    let before = service.romm_link("Beta", Some(7)).expect("moved");
    assert_eq!(before.as_deref(), Some("Alpha"));
    let links = service.cloud_setup().expect("view").romm_links;
    assert_eq!(
        links.into_iter().collect::<Vec<_>>(),
        [("Beta".to_owned(), 7)]
    );

    service.romm_link("Beta", Some(8)).expect("another game");
    assert_eq!((owner(7), owner(8).as_deref()), (None, Some("Beta")));
    server.remove_game(8);
    assert_eq!(service.romm_linked_game("Beta").expect("gone"), None);
    service.romm_link("Beta", None).expect("unlink");
    assert_eq!(service.cloud_status().expect("status").romm_links, 0);
    let refused = service.romm_link("../Beta", Some(8)).unwrap_err();
    assert_eq!(refused.code(), "invalidValue");
}

#[test]
fn the_test_of_the_connection_wants_the_library_too() {
    let server = FakeRomm::start(&[7]);
    server.hide_library_from_token();
    let fixture = Fixture::new(&json!({}));
    let refused = fixture.open().cloud_test(&form(server.url(), TOKEN));
    assert_eq!(refused.unwrap_err().code(), "cloudForbidden");
}

/// A PC game that is not in the library: created, linked, and its backup
/// goes there.
#[test]
fn a_profile_without_a_game_gets_a_new_one() {
    let server = FakeRomm::start(&[7]);
    server.add_platform(3, "gba", "Game Boy Advance");
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    set_up(&service, &server);
    let name = back_up_alpha(&service, &fixture);

    let platforms = service.romm_platforms().expect("platforms");
    let windows = platforms.last().expect("windows");
    assert!(windows.windows && windows.id.is_none());
    let refused = service.romm_create_game("???", None).unwrap_err();
    assert_eq!(refused.code(), "invalidValue");
    let made = service.romm_create_game("Alpha", None).expect("created");
    assert_eq!((made.file.as_str(), made.scan), ("Alpha.dummy", "started"));
    let game = service.romm_new_game(made.platform, &made.file);
    let game = game.expect("answer").expect("scanned");
    assert_eq!(game.linked_to, None);

    link(&service, "Alpha", game.id);
    let view = service
        .cloud_sync(CloudDirection::Upload, None, &NoEvents)
        .expect("sync");
    assert_eq!(view.uploaded, [format!("Alpha/{name}")]);
    assert_eq!(server.saves()[0].game, game.id);
}
