use std::{
    cell::Cell,
    time::{Duration, Instant},
};

thread_local! {
    static SPENT: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

pub struct OwnTime {
    began: Instant,
    limit: Duration,
    granted: Duration,
    spent_before: Duration,
}

impl OwnTime {
    pub fn start(limit: Duration) -> Self {
        Self {
            began: Instant::now(),
            limit,
            granted: Duration::ZERO,
            spent_before: SPENT.get(),
        }
    }

    pub fn deadline(&self) -> Instant {
        self.began + self.limit + self.granted
    }

    pub fn grant<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let (began, spent) = (Instant::now(), SPENT.get());
        let done = work();
        let own = SPENT.get().saturating_sub(spent);
        self.granted += began.elapsed().saturating_sub(own);
        done
    }
}

impl Drop for OwnTime {
    fn drop(&mut self) {
        let own = self.began.elapsed().saturating_sub(self.granted);
        SPENT.set(self.spent_before + own);
    }
}

#[cfg(test)]
mod tests {
    use super::OwnTime;
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    const LIMIT: Duration = Duration::from_secs(10);
    const STEP: Duration = Duration::from_millis(40);

    fn moved(time: &mut OwnTime, work: impl FnOnce()) -> Duration {
        let before = time.deadline();
        time.grant(work);
        time.deadline() - before
    }

    #[test]
    fn only_granted_work_moves_the_deadline() {
        let mut time = OwnTime::start(LIMIT);
        let first = time.deadline();
        sleep(STEP);
        assert_eq!(time.deadline(), first);
        assert!(moved(&mut time, || sleep(STEP)) >= STEP);
        assert!(moved(&mut time, || sleep(STEP)) >= STEP);
        assert!(time.deadline() - first >= 2 * STEP);
    }

    #[test]
    fn the_own_time_of_an_app_inside_granted_work_still_counts() {
        let mut outer = OwnTime::start(LIMIT);
        let began = Instant::now();
        let left = moved(&mut outer, || {
            let mut inner = OwnTime::start(LIMIT);
            sleep(5 * STEP);
            inner.grant(|| sleep(STEP));
        });
        let whole = began.elapsed();
        assert!(
            left >= STEP && left <= whole - 5 * STEP,
            "{left:?} of {whole:?}"
        );
    }
}
