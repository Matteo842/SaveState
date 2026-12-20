//! `ss-platform`: what SaveState asks of the operating system. For now
//! only [`process`], the names of the running programs, used by the
//! automatic backup "when the game closes". Shortcuts, start with the
//! system, notifications and single instance come later (phase 4, piece 4).

pub mod process;
