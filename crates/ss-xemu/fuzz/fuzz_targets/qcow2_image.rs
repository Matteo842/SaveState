//! Any bytes as an xemu disk: mostly tests the QCOW2 header checks.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_xemu_fuzz::exercise_image(data.to_vec());
});
