//! A real image with damaged bytes in its first blocks: save headers,
//! block lists that loop, cross or run out of range, huge sizes.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ss_saturn_bup_fuzz::exercise(ss_saturn_bup_fuzz::patched(data));
});
