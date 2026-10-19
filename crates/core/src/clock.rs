//! The chain clock: the highest slot and the newest block time the caller's ingest lane has
//! delivered. Slot-activated fee schedules read the slot; fee periods, dynamic-fee decay and vault
//! profit unlocks read the cluster clock. The core runs no ingest lane of its own: a caller feeds
//! both through [`note_slot`] and [`note_block_time`], and a caller that feeds neither quotes at
//! slot 0 on the wall clock.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};

/// Highest slot seen on any stream (Geyser block/account updates or the RPC
/// blockSubscribe fallback). Read by slot-activated fee schedules (DAMM v2).
pub static LATEST_SLOT: AtomicU64 = AtomicU64::new(0);

pub fn note_slot(slot: u64) {
    LATEST_SLOT.fetch_max(slot, Relaxed);
}

pub fn latest_slot() -> u64 {
    LATEST_SLOT.load(Relaxed)
}

/// Newest block timestamp seen (unix s) and the wall-clock second it arrived.
static LATEST_BLOCK_TIME: AtomicI64 = AtomicI64::new(0);
static BLOCK_TIME_SEEN_AT: AtomicI64 = AtomicI64::new(0);

fn wall_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn note_block_time(unix: i64) {
    if unix > LATEST_BLOCK_TIME.load(Relaxed) {
        BLOCK_TIME_SEEN_AT.store(wall_unix(), Relaxed);
        LATEST_BLOCK_TIME.store(unix, Relaxed);
    }
}

/// The cluster clock (`Clock::unix_timestamp`) as best known: the newest block
/// timestamp, advanced by the wall time since that block arrived; the wall
/// clock before any block. Fee schedules, dynamic-fee decay and vault profit
/// unlocks run on the cluster clock, which trails wall time by 1–2 s — at a
/// period boundary the wall clock picks the wrong period.
pub fn chain_unix_time() -> u64 {
    let t = LATEST_BLOCK_TIME.load(Relaxed);
    if t == 0 {
        return wall_unix().max(0) as u64;
    }
    (t + (wall_unix() - BLOCK_TIME_SEEN_AT.load(Relaxed)).max(0)).max(0) as u64
}
