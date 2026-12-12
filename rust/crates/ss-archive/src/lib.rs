//! SaveState backup format: zip archives written with temp file + rename, the
//! `savestate/manifest.json` manifest, verification, listing, rotation, restore
//! preflight and staging, Zip Slip protection.
//!
//! Phase 0: empty crate. Filled in phase 1, see
//! `docs/rust-rewrite/02-architettura-rust.md` §3.4.
