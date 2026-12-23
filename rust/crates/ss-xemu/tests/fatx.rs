//! FATX reading, free clusters and remap on the `xemu_tools` fixture, plus
//! damaged chains.

mod common;

use common::{E_FAT, XboxDisk, dirent, fixture_region, synthetic_fatx, title, toy_backup};
use ss_xemu::fatx::{MemoryDevice, Volume};
use ss_xemu::remap::{build_remap_plan, same_guest_possible};
use ss_xemu::{BlockDevice, Error, Qcow2, game_display_name, list_games, title_meta_bytes};

fn fixture() -> (MemoryDevice, Volume) {
    let mut device = MemoryDevice {
        data: synthetic_fatx(),
    };
    let volume = Volume::open(&mut device, fixture_region()).expect("test fixture");
    (device, volume)
}

fn names(volume: &Volume, device: &mut MemoryDevice, cluster: u64) -> Vec<String> {
    volume
        .list_directory(device, cluster)
        .expect("test fixture")
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

#[test]
fn works_out_the_fat_and_file_area_from_the_header() {
    let (_, volume) = fixture();
    assert_eq!(volume.header.cluster_size, 0x4000);
    assert!(volume.header.is_fat16());
    assert_eq!(volume.header.fat_size, 0x1000);
    assert_eq!(volume.header.file_area_offset, 0x2000);
}

#[test]
fn lists_the_game_and_reads_its_file() {
    let (mut device, volume) = fixture();
    let games = volume.list_games(&mut device, &["UDATA", "TDATA"]).unwrap();
    let found: Vec<_> = games
        .iter()
        .map(|g| (g.area.as_str(), g.title_id.as_str()))
        .collect();
    assert_eq!(found, [("UDATA", "45410083")]);
    let save = volume
        .find_child(&mut device, games[0].entry.first_cluster, "savemeta.XBX")
        .unwrap();
    let save = save.unwrap();
    assert_eq!(save.directory_cluster, 3);
    assert_eq!(volume.read_file(&mut device, &save).unwrap(), b"test");
}

#[test]
fn a_never_used_entry_hides_the_stale_ones_after_it() {
    let mut data = synthetic_fatx();
    data[0x2000 + 0x40] = 0x00;
    data[0x2000 + 0x80..0x2000 + 0xC0].copy_from_slice(&dirent("DEADBEEF", 0x10, 2, 0));
    let mut device = MemoryDevice { data };
    let volume = Volume::open(&mut device, fixture_region()).unwrap();
    let root = volume.header.root_dir_first_cluster;
    assert_eq!(names(&volume, &mut device, root), ["UDATA"]);
}

#[test]
fn deleted_entries_are_skipped() {
    let mut data = synthetic_fatx();
    data[0x2000 + 0x40..0x2000 + 0x80].copy_from_slice(&dirent("OLD", 0x10, 9, 0));
    data[0x2000 + 0x40] = 0xE5;
    data[0x2000 + 0x80] = 0xFF;
    let mut device = MemoryDevice { data };
    let volume = Volume::open(&mut device, fixture_region()).unwrap();
    assert_eq!(names(&volume, &mut device, 1), ["UDATA"]);
}

#[test]
fn free_clusters_skip_the_used_ones() {
    let (mut device, volume) = fixture();
    let free = volume.find_free_clusters(&mut device, 2).unwrap();
    assert_eq!(free.len(), 2);
    for cluster in free {
        assert!(cluster >= 5);
        assert!(volume.is_cluster_free(&mut device, cluster).unwrap());
    }
}

#[test]
fn the_directory_slot_is_the_end_marker() {
    let (mut device, volume) = fixture();
    let udata = volume.find_child(&mut device, 1, "UDATA").unwrap().unwrap();
    let (offset, cluster) = volume
        .find_directory_slot(&mut device, udata.first_cluster)
        .unwrap();
    assert_eq!(cluster, udata.first_cluster);
    assert_eq!(device.read_at(offset, 1).unwrap(), [0xFF]);
}

#[test]
fn same_guest_when_the_clusters_are_free() {
    let (mut device, volume) = fixture();
    assert!(same_guest_possible(&toy_backup(5), &volume, &mut device).unwrap());
}

#[test]
fn remap_when_another_title_uses_the_clusters() {
    let (mut device, volume) = fixture();
    assert!(!same_guest_possible(&toy_backup(2), &volume, &mut device).unwrap());
}

#[test]
fn remap_installs_the_title_and_keeps_the_other_one() {
    let (mut device, volume) = fixture();
    let plan = build_remap_plan(&toy_backup(2), &volume, &mut device).unwrap();
    assert!(!plan.cluster_map.values().any(|&new| new == 2));
    for &new in plan.cluster_map.values() {
        assert!(volume.is_cluster_free(&mut device, new).unwrap());
    }
    for (offset, payload) in &plan.pending {
        let start = usize::try_from(*offset).unwrap();
        device.data[start..start + payload.len()].copy_from_slice(payload);
    }

    let volume = Volume::open(&mut device, fixture_region()).unwrap();
    let mut games: Vec<_> = volume
        .list_games(&mut device, &["UDATA", "TDATA"])
        .unwrap()
        .into_iter()
        .map(|game| game.title_id)
        .collect();
    games.sort();
    assert_eq!(games, ["45410083", "4c410015"]);

    let udata = volume
        .find_child(&mut device, 1, "UDATA")
        .unwrap()
        .unwrap()
        .first_cluster;
    let new_game = volume
        .find_child(&mut device, udata, "4c410015")
        .unwrap()
        .unwrap();
    assert_eq!(new_game.first_cluster, plan.game_first_cluster);
    assert_eq!(
        names(&volume, &mut device, new_game.first_cluster),
        ["SaveMeta.xbx"]
    );
    let meta = volume
        .find_child(&mut device, new_game.first_cluster, "SaveMeta.xbx")
        .unwrap();
    assert_eq!(
        volume.read_file(&mut device, &meta.unwrap()).unwrap(),
        b"hello"
    );

    let old = volume
        .find_child(&mut device, udata, "45410083")
        .unwrap()
        .unwrap();
    let save = volume
        .find_child(&mut device, old.first_cluster, "SaveMeta.xbx")
        .unwrap();
    assert_eq!(
        volume.read_file(&mut device, &save.unwrap()).unwrap(),
        b"test"
    );
}

#[test]
fn a_cyclic_chain_is_an_error_not_a_hang() {
    let mut data = synthetic_fatx();
    // Cluster 4 (the save file) points back to itself.
    data[0x1000 + 8..0x1000 + 10].copy_from_slice(&4u16.to_le_bytes());
    let mut device = MemoryDevice { data };
    let volume = Volume::open(&mut device, fixture_region()).unwrap();
    let error = volume.get_chain(&mut device, 4).unwrap_err();
    assert!(matches!(error, Error::FatxFormat(_)), "{error}");
}

#[test]
fn a_chain_out_of_the_volume_is_an_error() {
    let mut data = synthetic_fatx();
    data[0x1000 + 8..0x1000 + 10].copy_from_slice(&0x7000u16.to_le_bytes());
    let mut device = MemoryDevice { data };
    let volume = Volume::open(&mut device, fixture_region()).unwrap();
    assert!(volume.get_chain(&mut device, 4).is_err());
}

#[test]
fn a_volume_without_magic_is_refused() {
    let mut device = MemoryDevice {
        data: vec![0; 0x20000],
    };
    assert!(matches!(
        Volume::open(&mut device, fixture_region()),
        Err(Error::FatxFormat(_))
    ));
}

#[test]
fn lists_titles_on_a_qcow2_xbox_disk_with_their_names() {
    let mut disk = XboxDisk::new();
    disk.add_title(&title("4d530064", &[("SaveMeta.xbx", b"halo")]));
    disk.add_title(&title("0badf00d", &[("save.dat", &vec![7; 20_000])]));
    let image = disk.finish();
    let mut device = Qcow2::open(image).unwrap();
    let games = list_games(&mut device, &["UDATA", "TDATA"]).unwrap();
    let listed: Vec<_> = games
        .iter()
        .map(|g| (g.title_id.as_str(), g.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [("4d530064", "Halo 2"), ("0badf00d", "Unknown (0badf00d)")]
    );
    assert_eq!(game_display_name("45410083"), "Black");
}

/// The listed names of a disk with the title `0badf00d` holding `files`,
/// after `damage`.
fn listed_name(files: &[(&'static str, &[u8])], damage: impl FnOnce(&mut XboxDisk)) -> String {
    let mut disk = XboxDisk::new();
    // Clusters: the title folder 3, its files from 4.
    disk.add_title(&title("0badf00d", files));
    disk.add_title(&title("4d530064", &[("SaveMeta.xbx", b"halo")]));
    damage(&mut disk);
    let mut device = Qcow2::open(disk.finish()).expect("disk");
    let games = list_games(&mut device, &["UDATA"]).expect("list");
    // Whatever happens to one game, both are in the list.
    let ids: Vec<_> = games.iter().map(|g| g.title_id.as_str()).collect();
    assert_eq!(ids, ["0badf00d", "4d530064"]);
    assert_eq!(games[1].name, "Halo 2");
    games[0].name.clone()
}

/// 3.x knew six names; the disk has the name of every game that wrote it.
#[test]
fn differs_from_3x_the_name_is_read_from_the_disk() {
    let meta = title_meta_bytes("Jet Set Radio Future");
    let none = |_: &mut XboxDisk| {};
    let files: &[(&str, &[u8])] = &[("save.dat", b"x"), ("TitleMeta.xbx", &meta)];
    assert_eq!(listed_name(files, none), "Jet Set Radio Future");
    // The name of the file in any case.
    assert_eq!(
        listed_name(&[("TITLEMETA.XBX", &meta)], none),
        "Jet Set Radio Future"
    );
    // A file much longer than what is read: the name is at its start.
    let mut long = meta.clone();
    long.resize(100_000, 0x41);
    assert_eq!(
        listed_name(&[("TitleMeta.xbx", &long)], none),
        "Jet Set Radio Future"
    );
}

#[test]
fn a_damaged_name_file_never_loses_the_game() {
    const UNKNOWN: &str = "Unknown (0badf00d)";
    let meta = title_meta_bytes("Jet Set Radio Future");
    let none = |_: &mut XboxDisk| {};
    assert_eq!(listed_name(&[], none), UNKNOWN);
    assert_eq!(listed_name(&[("TitleMeta.xbx", b"")], none), UNKNOWN);
    assert_eq!(
        listed_name(&[("TitleMeta.xbx", &[0xD8; 900])], none),
        UNKNOWN
    );
    let files: &[(&str, &[u8])] = &[("TitleMeta.xbx", &meta)];
    // The folder of the game points to itself, or nowhere.
    assert_eq!(listed_name(files, |disk| disk.fat(3, 3)), UNKNOWN);
    assert_eq!(listed_name(files, |disk| disk.fat(3, 0x0FFF_0000)), UNKNOWN);
    // Its content is no folder.
    assert_eq!(
        listed_name(files, |disk| {
            disk.write(common::e_cluster_offset(3), &[0x05; 0x4000]);
        }),
        UNKNOWN
    );
    // The file says it is 4 GB, on a chain that turns round: read once.
    assert_eq!(
        listed_name(files, |disk| {
            let mut entry = dirent("TitleMeta.xbx", 0x20, 4, u32::MAX);
            entry.push(0xFF);
            disk.write(common::e_cluster_offset(3), &entry);
            disk.fat(4, 4);
        }),
        "Jet Set Radio Future"
    );
    // It starts out of the disk, or it is a folder.
    for (attributes, first) in [(0x20, 0), (0x10, 4)] {
        assert_eq!(
            listed_name(files, |disk| {
                let entry = dirent("TitleMeta.xbx", attributes, first, 200);
                disk.write(common::e_cluster_offset(3), &entry);
            }),
            UNKNOWN
        );
    }
}

#[test]
fn the_start_of_a_file_is_read_across_its_clusters() {
    let content: Vec<u8> = (0u8..=250).cycle().take(40_000).collect();
    let mut disk = XboxDisk::new();
    disk.add_title(&title("4d530064", &[("save.dat", &content)]));
    let mut device = Qcow2::open(disk.finish()).unwrap();
    let volume = Volume::open_partition(&mut device, "E").unwrap();
    let file = volume.find_child(&mut device, 3, "save.dat").unwrap();
    let file = file.unwrap();
    let start = |device: &mut Qcow2<Vec<u8>>, limit| volume.read_start(device, &file, limit);
    assert_eq!(start(&mut device, 20_000).unwrap(), content[..20_000]);
    assert_eq!(start(&mut device, 90_000).unwrap(), content);
    assert_eq!(start(&mut device, 0).unwrap(), [] as [u8; 0]);
}

#[test]
fn a_cyclic_chain_on_the_xbox_disk_stops_the_listing_with_an_error() {
    let mut disk = XboxDisk::new();
    disk.add_title(&title("4d530064", &[("SaveMeta.xbx", b"halo")]));
    // UDATA (cluster 2) points to itself.
    disk.fat(2, 2);
    let image = disk.finish();
    let mut device = Qcow2::open(image).unwrap();
    assert!(list_games(&mut device, &["UDATA"]).is_err());
    // The FAT entry is where the builder put it.
    assert_eq!(device.read_at(E_FAT + 8, 4).unwrap(), 2u32.to_le_bytes());
}
