//! Any bytes as a FATX volume: header, FAT, folders, cyclic chains.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_xemu_fuzz::exercise_fatx(data);
});
