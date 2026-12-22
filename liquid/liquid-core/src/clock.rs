use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) fn since_epoch() -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    #[cfg(feature = "test-clock")]
    let now = now + passed::total();
    now
}

pub(crate) fn now_ms() -> i64 {
    since_epoch().as_millis() as i64
}

#[cfg(feature = "test-clock")]
pub mod passed {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    static MILLIS: AtomicU64 = AtomicU64::new(0);

    pub fn add(millis: u64) {
        MILLIS.fetch_add(millis, Ordering::Relaxed);
    }

    pub(crate) fn total() -> Duration {
        Duration::from_millis(MILLIS.load(Ordering::Relaxed))
    }
}
