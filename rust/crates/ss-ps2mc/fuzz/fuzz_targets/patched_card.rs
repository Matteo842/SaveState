//! A real card layout with damaged bytes in its superblock, FAT and
//! folders: loops, crossed chains, huge lengths, bad names.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_ps2mc_fuzz::exercise(ss_ps2mc_fuzz::patched(data));
});
