//! A real disk layout (Halo 2 and Mercenaries) with damaged bytes in the
//! QCOW2 tables, the FAT and the folders: loops, crossed chains, offsets
//! out of the file, bad compressed clusters.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_xemu_fuzz::exercise_image(ss_xemu_fuzz::patched(ss_xemu_fuzz::basic_disk(), data));
});
