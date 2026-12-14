//! Any bytes as a card image: mostly tests the superblock checks.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_ps2mc_fuzz::exercise(data.to_vec());
});
