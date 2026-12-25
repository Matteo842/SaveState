//! Any bytes as a `.bup` / `.ymbup` file, imported into the `basic` image:
//! either an error and the image unchanged, or the save reads back exactly
//! and every other save is as it was.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ss_saturn_bup::{BackupRam, SaveFile};

fuzz_target!(|data: &[u8]| {
    let Ok(file) = SaveFile::parse(data) else {
        return;
    };
    let mut ram = BackupRam::open(ss_saturn_bup_fuzz::basic_image().to_vec()).expect("basic opens");
    let before = ram.clone();
    if ram.import(&file, true).is_err() {
        assert_eq!(ram, before, "a failed import changed the image");
        return;
    }
    let ram = BackupRam::open(ram.into_image()).expect("the written image opens");
    assert!(ram.damaged().is_empty());
    let name = file.header.name();
    assert_eq!(ram.export(&name).expect("the save exports").data, file.data);
    for save in before.saves().iter().filter(|save| save.name() != name) {
        assert_eq!(
            ram.export(&save.name()).expect("export"),
            before.export(&save.name()).expect("export")
        );
    }
});
