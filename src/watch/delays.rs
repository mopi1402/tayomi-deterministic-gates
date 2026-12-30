// How long a watch is waited for.
use std::time::Duration;

// A watch that has not opened a cycle this long after the engine touched its sync file is touched again: it may look
// for changes only once its first cycle is over, as Angular and tsc do, and never see a touch made before. Each wait
// is twice the one before. The wait changes no verdict, which only ever comes from a cycle the watch opened after a
// touch.
pub(super) const RESYNC_MS: f64 = 1000.0;
// A watch that opens no cycle after this many touches, 31 s after the first, does not look at its sync file.
pub(super) const SYNC_TOUCHES: u32 = 5;
pub(super) const POLL_MS: u64 = 100;

// A prompt waits this long at most for the reports of its compared gates, under the 60 s its hook has.
pub const TURN_START_MS: f64 = 45_000.0;

// A start that holds its lock longer than this died on the way: the next hook takes the lock over.
pub(super) const STALE_START_MS: f64 = 10_000.0;
// A watch stops by itself after this long without a prompt nor a stop on its repo, as for a session left open.
const IDLE_MS: f64 = 30.0 * 60.0 * 1000.0;

/** The idle delay, which the tests of the engine shorten. */
pub(super) fn idle_ms() -> f64 {
    let said = std::env::var("GATES_WATCH_IDLE_MS").ok().and_then(|value| value.trim().parse::<f64>().ok());
    said.filter(|value| *value != 0.0 && !value.is_nan()).unwrap_or(IDLE_MS)
}

pub(super) fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
