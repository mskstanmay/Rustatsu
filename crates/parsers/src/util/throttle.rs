//! Minimum spacing between requests, for sites whose upstream parser waits.

use std::time::{Duration, Instant};

use futures::lock::Mutex;

pub struct Throttle {
    delay: Duration,
    last: Mutex<Option<Instant>>,
}

impl Throttle {
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            last: Mutex::new(None),
        }
    }

    /// Waits until `delay` has passed since the previous call returned.
    pub async fn wait(&self) {
        let mut last = self.last.lock().await;
        if let Some(rest) = last.and_then(|t| self.delay.checked_sub(t.elapsed())) {
            tokio::time::sleep(rest).await;
        }
        *last = Some(Instant::now());
    }
}
