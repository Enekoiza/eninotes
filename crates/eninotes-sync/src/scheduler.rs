//! When to sync (FR-SY-02, FR-SY-05): on start, every interval, a short while
//! after the last local change, and on request. One background thread runs
//! the rounds, one at a time.

use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use crate::{Error, Failure, Result, Summary};

/// What the status bar shows (FR-SY-04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Synced,
    Syncing,
    Offline,
    /// The server no longer accepts this device; syncing waits for a new sign-in.
    SignedOut,
    Error(Failure),
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Between rounds while the app is open.
    pub interval: Duration,
    /// How long after the last local change a round starts.
    pub debounce: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(60),
            debounce: Duration::from_secs(2),
        }
    }
}

type Job<S> = Box<dyn FnOnce(&mut S) + Send>;

enum Command<S> {
    LocalChange,
    SyncNow,
    Resume,
    /// Something else that needs what the rounds use.
    Run(Job<S>),
    Stop,
}

/// `S` is what the rounds work with, such as the engine; jobs share it.
pub struct Scheduler<S = ()> {
    commands: Sender<Command<S>>,
    status: Arc<Mutex<Status>>,
}

impl Scheduler {
    /// Starts the thread, which runs `round` at once. `on_round` hears of each
    /// finished round: the new status and what it did, also when a refused
    /// change made it fail.
    pub fn spawn(
        timing: Timing,
        mut round: impl FnMut() -> Result<Summary> + Send + 'static,
        on_round: impl Fn(&Status, Option<Summary>) + Send + 'static,
    ) -> Self {
        Self::spawn_with_state(timing, (), move |()| round(), on_round)
    }
}

impl<S: Send + 'static> Scheduler<S> {
    /// As [`Scheduler::spawn`], with rounds that work on `state`.
    pub fn spawn_with_state(
        timing: Timing,
        mut state: S,
        mut round: impl FnMut(&mut S) -> Result<Summary> + Send + 'static,
        on_round: impl Fn(&Status, Option<Summary>) + Send + 'static,
    ) -> Self {
        let (commands, inbox) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::Syncing));
        let shared = status.clone();
        std::thread::Builder::new()
            .name("eninotes-sync".into())
            .spawn(move || {
                let mut next_round = Some(Instant::now());
                let mut quiet_until: Option<Instant> = None;
                let mut paused = false;
                loop {
                    let due = [next_round, quiet_until].into_iter().flatten().min();
                    let heard = match due {
                        Some(at) if !paused => {
                            inbox.recv_timeout(at.saturating_duration_since(Instant::now()))
                        }
                        _ => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    let mut now_round = false;
                    match heard {
                        Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                        Ok(Command::LocalChange) => {
                            quiet_until = Some(Instant::now() + timing.debounce);
                        }
                        Ok(Command::SyncNow) => now_round = true,
                        Ok(Command::Resume) => {
                            paused = false;
                            now_round = true;
                        }
                        // Also while paused: the job finds out for itself.
                        Ok(Command::Run(job)) => job(&mut state),
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let now = Instant::now();
                    let is_due = |at: Option<Instant>| at.is_some_and(|at| at <= now);
                    if !paused && (now_round || is_due(next_round) || is_due(quiet_until)) {
                        *shared.lock().expect("not poisoned") = Status::Syncing;
                        let result = round(&mut state);
                        let (new_status, done) = outcome(result);
                        if new_status == Status::SignedOut {
                            paused = true;
                        }
                        *shared.lock().expect("not poisoned") = new_status.clone();
                        next_round = Some(Instant::now() + timing.interval);
                        quiet_until = None;
                        on_round(&new_status, done);
                    }
                }
            })
            .expect("a thread for the sync");
        Self { commands, status }
    }

    pub fn status(&self) -> Status {
        self.status.lock().expect("not poisoned").clone()
    }

    /// The user changed something: a round follows once they pause.
    pub fn local_change(&self) {
        self.commands.send(Command::LocalChange).ok();
    }

    /// A round now (FR-SY-05).
    pub fn sync_now(&self) {
        self.commands.send(Command::SyncNow).ok();
    }

    /// Runs `job` on the sync thread, between rounds, so that what the rounds
    /// use is never used by two at once.
    pub fn run(&self, job: impl FnOnce(&mut S) + Send + 'static) {
        self.commands.send(Command::Run(Box::new(job))).ok();
    }

    /// After signing in again, syncing starts over.
    pub fn resume(&self) {
        self.commands.send(Command::Resume).ok();
    }
}

fn outcome(result: Result<Summary>) -> (Status, Option<Summary>) {
    match result {
        Ok(summary) => (Status::Synced, Some(summary)),
        Err(Error::Offline(_)) => (Status::Offline, None),
        Err(Error::Unauthorized | Error::NotSignedIn) => (Status::SignedOut, None),
        Err(Error::Refused { cause, summary }) => (Status::Error(cause.failure()), Some(summary)),
        Err(error) => (Status::Error(error.failure()), None),
    }
}

impl<S> Drop for Scheduler<S> {
    /// The thread stops once the round it may be in has finished; waiting for
    /// it here could freeze the window for as long as a request takes.
    fn drop(&mut self) {
        self.commands.send(Command::Stop).ok();
    }
}
