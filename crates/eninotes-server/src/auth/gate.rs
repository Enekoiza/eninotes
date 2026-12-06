//! Caps how many password checks run at once.
//!
//! Argon2 holds about 19 MiB while it runs, so unlimited concurrent sign-ins
//! could exhaust the server's memory.

use tokio::sync::Semaphore;

use crate::error::ApiError;

pub(crate) struct Gate(Semaphore);

impl Gate {
    pub(crate) fn new(permits: usize) -> Self {
        Self(Semaphore::new(permits))
    }

    /// Runs `work` on a blocking thread once a place is free.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let _place = self.0.acquire().await.map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(ApiError::internal)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use super::Gate;

    #[tokio::test]
    async fn runs_at_most_the_allowed_number_of_jobs_at_once() {
        let gate = Arc::new(Gate::new(3));
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));

        let jobs: Vec<_> = (0..12)
            .map(|n| {
                let (gate, running, peak) = (gate.clone(), running.clone(), peak.clone());
                tokio::spawn(async move {
                    gate.run(move || {
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(30));
                        running.fetch_sub(1, Ordering::SeqCst);
                        n
                    })
                    .await
                    .unwrap()
                })
            })
            .collect();
        let mut results = Vec::new();
        for job in jobs {
            results.push(job.await.unwrap());
        }

        results.sort();
        assert_eq!(results, (0..12).collect::<Vec<_>>());
        assert_eq!(peak.load(Ordering::SeqCst), 3);
    }
}
