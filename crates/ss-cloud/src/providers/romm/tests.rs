use ss_cloud_testkit::romm::{FakeRomm, TOKEN};

use super::*;

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

fn provider(server: &FakeRomm, token: &str, links: &[(&str, u64)]) -> RommProvider {
    RommProvider::new(RommOptions {
        // A trailing slash in the setting changes nothing.
        url: format!("{}/", server.url()),
        token: Secret::new(token),
        links: links
            .iter()
            .map(|(name, id)| ((*name).to_owned(), *id))
            .collect(),
        trust: Trust::System,
    })
}

fn connected(server: &FakeRomm, links: &[(&str, u64)]) -> RommProvider {
    let mut provider = provider(server, TOKEN, links);
    provider.connect().unwrap();
    provider
}

fn send(provider: &mut RommProvider, to: &str, name: &str, data: &[u8]) -> Result<(), CloudError> {
    provider.upload(&folder(to), name, &mut Cursor::new(data), data.len() as u64)
}

#[test]
fn backups_go_up_and_come_back() {
    let server = FakeRomm::start(&[7, 9]);
    let mut provider = connected(&server, &[("Pokémon & Co", 7), ("Beta", 9)]);
    assert_eq!(provider.list().unwrap(), [], "no saves yet: no folders");

    let game = folder("Pokémon & Co");
    let name = "Backup_Pokémon & Co_20261212_070509.zip";
    let data: Vec<u8> = (0..70_000u32).map(|i| i.to_le_bytes()[0]).collect();
    send(&mut provider, "Pokémon & Co", name, &data).unwrap();
    let stored = server.saves();
    assert_eq!(stored.len(), 1);
    assert_eq!((stored[0].game, stored[0].name.as_str()), (7, name));
    assert_eq!(stored[0].emulator.as_deref(), Some(EMULATOR));
    assert_eq!(stored[0].content, data);

    // The same name again replaces the save.
    send(&mut provider, "Pokémon & Co", name, b"new").unwrap();
    assert_eq!(server.saves().len(), 1);

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Pokémon & Co");
    assert_eq!(listed[0].files[0].name, name);
    assert_eq!(listed[0].files[0].size, 3);
    assert!(listed[0].files[0].modified.is_some());
    assert_eq!(
        provider.list_folder(&game).unwrap().as_ref(),
        Some(&listed[0])
    );

    let mut out = Vec::new();
    provider
        .download(&game, &listed[0].files[0], &mut out)
        .unwrap();
    assert_eq!(out, b"new");

    provider.delete_file(&game, name).unwrap();
    assert!(matches!(
        provider.delete_file(&game, name),
        Err(CloudError::NotFound(_))
    ));
    assert_eq!(provider.list_folder(&game).unwrap(), None);
    assert_eq!(provider.quota().unwrap(), None);
}

#[test]
fn the_saves_of_other_apps_are_left_alone() {
    let server = FakeRomm::start(&[7]);
    let same_name = "Backup_Alpha_20261212_070509.zip";
    server.add_save(7, Some("mgba"), "Alpha.sav", b"battery");
    server.add_save(7, None, same_name, b"by hand");
    let mut provider = connected(&server, &[("Alpha", 7)]);
    assert_eq!(provider.list().unwrap(), []);
    assert!(matches!(
        provider.delete_folder(&folder("Alpha")),
        Err(CloudError::NotFound(_))
    ));

    send(&mut provider, "Alpha", same_name, b"ours").unwrap();
    send(&mut provider, "Alpha", "Backup_Alpha_2.zip", b"ours 2").unwrap();
    assert_eq!(provider.list().unwrap()[0].files.len(), 2);
    provider.delete_folder(&folder("Alpha")).unwrap();
    let left: Vec<Vec<u8>> = server.saves().into_iter().map(|s| s.content).collect();
    assert_eq!(left, [b"battery".to_vec(), b"by hand".to_vec()]);
}

#[test]
fn a_folder_without_a_game_has_no_place() {
    let server = FakeRomm::start(&[7]);
    let mut provider = connected(&server, &[("Alpha", 7)]);
    assert!(provider.accepts(&folder("Alpha")));
    assert!(!provider.accepts(&folder("Beta")));
    let error = send(&mut provider, "Beta", "Backup_x.zip", b"x").unwrap_err();
    assert_eq!(error.code(), "cloudNotLinked");
    assert_eq!(provider.list_folder(&folder("Beta")).unwrap(), None);
    assert_eq!(server.saves(), []);

    // The game was deleted in RomM after the link.
    server.remove_game(7);
    let error = send(&mut provider, "Alpha", "Backup_x.zip", b"x").unwrap_err();
    assert_eq!(error.code(), "cloudNotLinked");
}

#[test]
fn a_token_that_is_wrong_or_may_not_write_is_told() {
    let server = FakeRomm::start(&[7]);
    let refused = |server: &FakeRomm| {
        let error = provider(server, "rmm_wrong", &[]).connect().unwrap_err();
        assert!(!error.to_string().contains("rmm_wrong"));
        error.code()
    };
    assert_eq!(refused(&server), "cloudAuth");
    server.act_like_4_8();
    assert_eq!(refused(&server), "cloudForbidden");

    server.make_token_read_only();
    let mut provider = connected(&server, &[("Alpha", 7)]);
    let error = send(&mut provider, "Alpha", "Backup_x.zip", b"x").unwrap_err();
    assert_eq!(error.code(), "cloudForbidden");
}

#[test]
fn a_file_above_the_limit_is_refused_before_it_is_sent() {
    let server = FakeRomm::start(&[7]);
    server.set_upload_limit(100_000);
    let mut provider = connected(&server, &[("Alpha", 7)]);
    let big = vec![1u8; 5_000_000];
    let error = send(&mut provider, "Alpha", "Backup_big.zip", &big).unwrap_err();
    assert_eq!(error.code(), "cloudTooLarge");
    assert!(error.to_string().contains("Backup_big.zip"));
    assert_eq!(server.received(), 0);
    send(&mut provider, "Alpha", "Backup_small.zip", b"x").unwrap();
}

#[test]
fn an_upload_that_stops_leaves_nothing() {
    /// Gives some bytes, then fails (a cancel or a broken disk).
    struct Failing(usize);
    impl Read for Failing {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::Error::other("stopped"));
            }
            let n = buf.len().min(self.0);
            self.0 -= n;
            Ok(n)
        }
    }
    let server = FakeRomm::start(&[7]);
    let mut provider = connected(&server, &[("Alpha", 7)]);
    provider
        .upload(
            &folder("Alpha"),
            "Backup_x.zip",
            &mut Failing(100_000),
            1_000_000,
        )
        .unwrap_err();
    assert_eq!(server.saves(), []);
}

#[test]
fn many_games_are_asked_for_in_parts() {
    let games: Vec<u64> = (1..=120).collect();
    let server = FakeRomm::start(&games);
    let names: Vec<String> = games.iter().map(|id| format!("Game {id}")).collect();
    let links: Vec<(&str, u64)> = names.iter().map(String::as_str).zip(games).collect();
    for (_, game) in &links {
        server.add_save(*game, Some(EMULATOR), "Backup_x.zip", b"x");
    }
    // The save of a game that is not linked here.
    server.add_save(500, Some(EMULATOR), "Backup_x.zip", b"x");
    let mut provider = connected(&server, &links);
    let listings = |server: &FakeRomm| {
        let is_listing = |line: &&String| line.starts_with("GET /api/saves?");
        server.log().iter().filter(is_listing).count()
    };
    for old in [false, true] {
        if old {
            // Every answer has all the saves: none is counted twice.
            server.act_like_4_8();
        }
        let before = listings(&server);
        let listed = provider.list().unwrap();
        assert_eq!(listed.len(), 120);
        assert!(listed.iter().all(|folder| folder.files.len() == 1));
        assert_eq!(listings(&server) - before, 3);
    }
}

#[test]
fn another_web_server_is_not_romm() {
    let dir = tempfile::tempdir().unwrap();
    let server = ss_cloud_testkit::WebDavServer::start(dir.path());
    let mut provider = RommProvider::new(RommOptions {
        url: server.url().to_owned(),
        token: Secret::new(TOKEN),
        links: BTreeMap::new(),
        trust: Trust::System,
    });
    let error = provider.connect().unwrap_err();
    assert_eq!(error.code(), "cloudConnect");
    assert!(error.to_string().contains("no RomM at this address"));
}

fn names(found: &RommGames) -> Vec<&str> {
    found.games.iter().map(|game| game.name.as_str()).collect()
}

#[test]
fn a_game_is_found_from_the_name_of_a_profile() {
    let server = FakeRomm::start(&[]);
    server.add_game(1, Some("Metroid Fusion"), "GBA", "Metroid Fusion (USA).gba");
    server.add_game(
        2,
        Some("The Legend of Zelda: The Minish Cap"),
        "GBA",
        "Zelda - Minish Cap (Europe).gba",
    );
    server.add_game(3, Some("The Legend of Zelda"), "NES", "Zelda (USA).nes");
    server.add_game(4, None, "SNES", "100% & Co. (Japan).sfc");
    // No connection first: the window only searches.
    let mut provider = provider(&server, TOKEN, &[]);
    for old in [false, true] {
        if old {
            server.act_like_4_8();
        }
        let mut find = |text: &str| provider.find_games(text).unwrap();
        // Another title, more words, a region: the right one is still first.
        for profile in [
            "Zelda - The Minish Cap (USA)",
            "Minish Cap",
            "zelda minish cap",
        ] {
            assert_eq!(find(profile).games[0].id, 2, "{profile} {old}");
        }
        assert_eq!(names(&find("Metroid")), ["Metroid Fusion"]);
        assert_eq!(names(&find("100% & Co.")), ["100% & Co. (Japan).sfc"]);
        assert_eq!(find("Something else").games, []);
        assert_eq!(find(" ").games.len(), 4);
    }
    assert_eq!(provider.game(3).unwrap().unwrap().platform, "NES");
    assert_eq!(provider.game(99).unwrap(), None);
}

#[test]
fn a_long_list_is_cut_and_says_so() {
    let games: Vec<u64> = (1..=70).collect();
    let server = FakeRomm::start(&games);
    let found = provider(&server, TOKEN, &[]).find_games("Game").unwrap();
    assert_eq!((found.games.len(), found.total), (GAMES_SHOWN, 70));
}

#[test]
fn the_library_needs_its_own_permission() {
    let server = FakeRomm::start(&[7]);
    server.hide_library_from_token();
    let mut provider = connected(&server, &[]);
    let error = provider.find_games("Game").unwrap_err();
    assert_eq!(error.code(), "cloudForbidden");
}

/// The game appears at the scan, whoever starts it.
#[test]
fn a_game_that_is_not_in_the_library_is_created() {
    let server = FakeRomm::start(&[7]);
    server.add_platform(3, "gba", "Game Boy Advance");
    server.add_platform(5, "win", "PC (Microsoft Windows)");
    let mut provider = provider(&server, TOKEN, &[]);
    let platforms = provider.platforms().unwrap();
    let names: Vec<&str> = platforms.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Game Boy Advance", "PC (Microsoft Windows)"]);
    assert!(platforms[1].windows && platforms[1].id == Some(5));

    let file = placeholder_file("Pokémon: ポケモン").unwrap();
    let made = provider.create_game(Some(3), &file).unwrap();
    assert_eq!(made.scan, RommScan::Started);
    let stored = server.files();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Pokémon - ポケモン.dummy");
    assert_eq!(stored[0].platform, "Game Boy Advance");
    let text = String::from_utf8(stored[0].content.clone()).unwrap();
    assert!(text.contains("\"Pokémon - ポケモン\""), "{text}");

    let game = provider.new_game(made.platform, &made.file).unwrap();
    let game = game.expect("the scan has added it");
    assert_eq!((game.file, game.id), (file.clone(), 8));
    // The same file on another console is another game.
    assert_eq!(provider.new_game(5, &file).unwrap(), None);

    // Once more: the file is there already, and that is fine.
    let again = provider.create_game(Some(3), &file).unwrap();
    assert_eq!((again, server.files().len()), (made, 0));
}

#[test]
fn a_library_without_windows_gets_it() {
    let server = FakeRomm::start(&[]);
    server.add_platform(3, "gba", "Game Boy Advance");
    let mut provider = provider(&server, TOKEN, &[]);
    let windows = provider.platforms().unwrap().pop().unwrap();
    assert!(windows.windows && windows.id.is_none());
    let made = provider.create_game(windows.id, "Celeste.dummy").unwrap();
    assert_eq!(made.platform, 4);
    let platforms = provider.platforms().unwrap();
    assert_eq!(platforms.len(), 2);
    assert_eq!(platforms[1].id, Some(4));
}

#[test]
fn the_user_starts_the_scan_when_the_token_cannot() {
    let by_hand = |server: &FakeRomm, file: &str| {
        let mut provider = provider(server, TOKEN, &[]);
        let made = provider.create_game(Some(3), file).unwrap();
        assert_eq!(made.scan, RommScan::ByHand);
        assert_eq!(provider.new_game(3, file).unwrap(), None);
        server.scan();
        assert!(provider.new_game(3, file).unwrap().is_some());
    };
    // A token of a user who is not an administrator.
    let server = FakeRomm::start(&[]);
    server.add_platform(3, "gba", "Game Boy Advance");
    server.forbid("POST /api/tasks");
    by_hand(&server, "Celeste.dummy");

    // Before 5.4 there is nothing to start; the name is in the header.
    let old = FakeRomm::start(&[]);
    old.add_platform(3, "gba", "Game Boy Advance");
    old.act_like_4_8();
    by_hand(&old, "Pokémon.dummy");
    // These letters do not fit there: no file with another name.
    let refused = provider(&old, TOKEN, &[]).create_game(Some(3), "ポ.dummy");
    assert!(matches!(refused, Err(CloudError::Server { .. })));
    assert_eq!(old.files(), []);
}

#[test]
fn a_scan_that_is_running_is_waited_for() {
    let server = FakeRomm::start(&[]);
    server.add_platform(3, "gba", "Game Boy Advance");
    server.set_scan_busy(true);
    let mut provider = provider(&server, TOKEN, &[]);
    let busy = provider.create_game(Some(3), "Celeste.dummy").unwrap();
    assert_eq!(busy.scan, RommScan::Busy);
    server.set_scan_busy(false);
    let made = provider.create_game(Some(3), "Celeste.dummy").unwrap();
    assert_eq!(made.scan, RommScan::Started);
    assert!(provider.new_game(3, "Celeste.dummy").unwrap().is_some());
}

#[test]
fn creating_games_needs_its_own_permissions() {
    let server = FakeRomm::start(&[]);
    server.add_platform(3, "gba", "Game Boy Advance");
    server.forbid("GET /api/platforms");
    server.forbid("PUT /api/roms/upload");
    let mut provider = provider(&server, TOKEN, &[]);
    let refused = provider.platforms();
    assert!(matches!(refused, Err(CloudError::Forbidden { .. })));
    let refused = provider.create_game(Some(3), "Celeste.dummy");
    assert!(matches!(refused, Err(CloudError::Forbidden { .. })));
    assert_eq!(server.files(), []);
    assert!(server.log().last().unwrap().ends_with("/cancel"));
}
