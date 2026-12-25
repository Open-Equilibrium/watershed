use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) fn since_epoch() -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    #[cfg(feature = "test-clock")]
    let now = now + passed::total();
    #[cfg(test)]
    let now = fixed::now().unwrap_or(now);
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

    pub fn set(millis: u64) {
        MILLIS.store(millis, Ordering::Relaxed);
    }

    pub(crate) fn total() -> Duration {
        Duration::from_millis(MILLIS.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
pub(crate) mod fixed {
    use std::cell::Cell;
    use std::time::Duration;

    thread_local! {
        static NOW: Cell<Option<Duration>> = const { Cell::new(None) };
        static PACE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub(crate) fn pass_at_each_look(seconds: u64) {
        PACE.set(Duration::from_secs(seconds));
    }

    pub(crate) fn set(seconds: i64) {
        NOW.set(Some(Duration::from_secs(seconds as u64)));
    }

    pub(super) fn now() -> Option<Duration> {
        let now = NOW.get();
        NOW.set(now.map(|now| now + PACE.get()));
        now
    }
}
