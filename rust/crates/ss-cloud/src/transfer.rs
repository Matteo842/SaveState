//! Cancel, progress and the bandwidth limit, done once for every provider:
//! a provider reads the upload from a [`Meter`] and writes the download into
//! one, so it never needs to know about them.

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Shared "stop" flag. Cloning gives another handle to the same flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses an existing flag (the one `ss-service` keeps for every job).
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What a sync reports while it runs.
pub trait Progress {
    /// Action `index` of `total` (from 1) starts; `label` names the file.
    fn step(&mut self, index: usize, total: usize, label: &str);
    /// Bytes of the current file moved so far.
    fn bytes(&mut self, done: u64, total: u64);
}

/// Progress nobody listens to.
pub struct NoProgress;

impl Progress for NoProgress {
    fn step(&mut self, _index: usize, _total: usize, _label: &str) {}
    fn bytes(&mut self, _done: u64, _total: u64) {}
}

/// Largest piece moved at once: small enough for smooth progress and a
/// quick reaction to cancel.
const CHUNK: usize = 64 * 1024;

/// The error a [`Meter`] returns after cancel.
#[derive(Debug)]
pub(crate) struct CancelledMarker;

impl std::fmt::Display for CancelledMarker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for CancelledMarker {}

/// Wraps the reader of an upload or the writer of a download: counts bytes,
/// reports progress, stops on cancel and keeps under `bytes_per_second`.
pub(crate) struct Meter<'a, T> {
    inner: T,
    total: u64,
    done: u64,
    started: Instant,
    bytes_per_second: Option<u64>,
    cancel: &'a CancelToken,
    progress: &'a mut dyn Progress,
}

impl<'a, T> Meter<'a, T> {
    pub(crate) fn new(
        inner: T,
        total: u64,
        bytes_per_second: Option<u64>,
        cancel: &'a CancelToken,
        progress: &'a mut dyn Progress,
    ) -> Self {
        Self {
            inner,
            total,
            done: 0,
            started: Instant::now(),
            bytes_per_second: bytes_per_second.filter(|rate| *rate > 0),
            cancel,
            progress,
        }
    }

    pub(crate) fn done(&self) -> u64 {
        self.done
    }

    fn check_cancel(&self) -> io::Result<()> {
        if self.cancel.is_cancelled() {
            Err(io::Error::other(CancelledMarker))
        } else {
            Ok(())
        }
    }

    /// Counts `n` more bytes, then sleeps if they came faster than allowed.
    fn account(&mut self, n: usize) {
        self.done += n as u64;
        self.progress.bytes(self.done, self.total);
        if let Some(rate) = self.bytes_per_second {
            // Precision of f64 is far beyond what a sleep needs.
            #[allow(clippy::cast_precision_loss)]
            let due = Duration::from_secs_f64(self.done as f64 / rate as f64);
            if let Some(wait) = due.checked_sub(self.started.elapsed()) {
                thread::sleep(wait);
            }
        }
    }
}

impl<T: Read> Read for Meter<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check_cancel()?;
        let limit = buf.len().min(CHUNK);
        let n = self.inner.read(&mut buf[..limit])?;
        self.account(n);
        Ok(n)
    }
}

impl<T: Write> Write for Meter<'_, T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.check_cancel()?;
        let limit = buf.len().min(CHUNK);
        let n = self.inner.write(&buf[..limit])?;
        self.account(n);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// 3.x: `limit_bps = bandwidth_limit_mbps * 1024 * 1024 / 8.0`
/// (`google_drive_manager.py`), so "10 Mbps" is 1.25 MiB per second.
pub(crate) fn bytes_per_second(mbps: f64) -> Option<u64> {
    if !mbps.is_finite() || mbps <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((mbps * 1024.0 * 1024.0 / 8.0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Count(Vec<u64>);
    impl Progress for Count {
        fn step(&mut self, _: usize, _: usize, _: &str) {}
        fn bytes(&mut self, done: u64, _: u64) {
            self.0.push(done);
        }
    }

    #[test]
    fn meter_counts_and_stops_on_cancel() {
        let cancel = CancelToken::new();
        let mut progress = Count(Vec::new());
        let data = vec![7u8; 200 * 1024];
        let mut out = Vec::new();
        {
            let mut meter = Meter::new(&data[..], 200 * 1024, None, &cancel, &mut progress);
            io::copy(&mut meter, &mut out).unwrap();
            assert_eq!(meter.done(), 200 * 1024);
        }
        assert_eq!(out.len(), data.len());
        assert!(
            progress.0.len() >= 4,
            "progress in pieces of at most 64 KiB"
        );

        cancel.cancel();
        let mut meter = Meter::new(&data[..], 1, None, &cancel, &mut progress);
        let error = io::copy(&mut meter, &mut out).unwrap_err();
        assert!(
            error
                .get_ref()
                .is_some_and(<dyn std::error::Error + Send + Sync>::is::<CancelledMarker>)
        );
    }

    #[test]
    fn bandwidth_limit_slows_the_transfer() {
        let cancel = CancelToken::new();
        let data = vec![0u8; 100 * 1024];
        let mut progress = NoProgress;
        let start = Instant::now();
        let mut meter = Meter::new(&data[..], 0, Some(400 * 1024), &cancel, &mut progress);
        io::copy(&mut meter, &mut io::sink()).unwrap();
        // 100 KiB at 400 KiB/s: at least a quarter of a second.
        assert!(start.elapsed() >= Duration::from_millis(240));
    }

    #[test]
    fn mbps_like_3x() {
        assert_eq!(bytes_per_second(10.0), Some(1_310_720));
        assert_eq!(bytes_per_second(0.0), None);
    }
}
