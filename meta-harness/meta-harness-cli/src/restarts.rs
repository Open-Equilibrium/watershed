use std::time::Duration;

use tokio::time::{Instant, sleep};

const PAUSES: [u64; 5] = [5, 10, 20, 40, 80];
const STEADY: Duration = Duration::from_secs(10 * 60);

pub(crate) struct Restarts {
    pauses: std::slice::Iter<'static, u64>,
    started: Instant,
}

impl Restarts {
    pub(crate) fn new() -> Self {
        Self {
            pauses: PAUSES.iter(),
            started: Instant::now(),
        }
    }

    pub(crate) async fn start<T>(
        &mut self,
        start: impl AsyncFn() -> Result<T, String>,
    ) -> Result<T, String> {
        if self.started.elapsed() >= STEADY {
            self.pauses = PAUSES.iter();
        }
        let mut reason = "T3 ended or its connection was lost.".to_owned();
        for pause in self.pauses.by_ref() {
            eprintln!("meta: {reason} Starting it again in {pause} seconds.");
            sleep(Duration::from_secs(*pause)).await;
            match start().await {
                Ok(started) => {
                    self.started = Instant::now();
                    return Ok(started);
                }
                Err(error) => reason = error,
            }
        }
        Err(format!("Gave up starting T3 again. {reason}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_lost_t3_gets_a_few_slower_tries_and_fresh_ones_after_steady_work() {
        let works = async || Ok(());
        let fails = async || Err::<(), _>("no T3".to_owned());
        let begun = Instant::now();
        let mut restarts = Restarts::new();
        assert!(restarts.start(fails).await.is_err());
        assert!(begun.elapsed() >= Duration::from_secs(60));
        assert!(restarts.start(works).await.is_err());

        let mut restarts = Restarts::new();
        let mut recovered = 0;
        while restarts.start(works).await.is_ok() {
            recovered += 1;
            assert!(recovered < 100);
        }
        assert!(recovered > 1);

        let mut restarts = Restarts::new();
        for _ in 0..100 {
            restarts.start(works).await.unwrap();
            sleep(STEADY).await;
        }
    }
}
