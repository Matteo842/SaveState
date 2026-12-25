//! Any bytes as a backup RAM image: mostly tests the size and header checks.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_saturn_bup_fuzz::exercise(data.to_vec());
});
