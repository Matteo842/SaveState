//! Any bytes as an XBSV backup file (and as its sidecar).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_xemu_fuzz::exercise_xbsv(data);
});
