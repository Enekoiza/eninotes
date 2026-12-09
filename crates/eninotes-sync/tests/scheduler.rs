//! When a sync starts: on start, every interval, shortly after the last local
//! change, when the window gets the focus back, and on request (FR-SY-02,
//! FR-SY-05).

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread::sleep,
    time::{Duration, Instant},
};

use eninotes_sync::{Error, Failure, Scheduler, Status, Summary, Timing};

const INTERVAL: Duration = Duration::from_millis(400);
const DEBOUNCE: Duration = Duration::from_millis(80);
const FOCUS_GAP: Duration = Duration::from_millis(300);

fn timing() -> Timing {
    Timing {
        interval: INTERVAL,
        debounce: DEBOUNCE,
        focus_gap: FOCUS_GAP,
    }
}

/// Nothing starts by itself while a test runs, except the first round.
fn only_on_demand() -> Timing {
    Timing {
        interval: Duration::from_secs(60),
        debounce: Duration::from_secs(60),
        focus_gap: FOCUS_GAP,
    }
}

fn counting() -> (
    Arc<AtomicUsize>,
    impl FnMut() -> Result<Summary, Error> + Send + 'static,
) {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    (runs, move || {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Summary::default())
    })
}

/// When each finished round started and ended.
type Rounds = Arc<Mutex<Vec<(Instant, Instant)>>>;

/// Rounds that note their times; `hold` gets the number of the round, from 0,
/// and can keep it running.
fn timed(
    mut hold: impl FnMut(usize) + Send + 'static,
) -> (
    Rounds,
    impl FnMut() -> Result<Summary, Error> + Send + 'static,
) {
    let rounds = Rounds::default();
    let seen = rounds.clone();
    (rounds, move || {
        let start = Instant::now();
        let number = seen.lock().unwrap().len();
        hold(number);
        seen.lock().unwrap().push((start, Instant::now()));
        Ok(Summary::default())
    })
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn it_syncs_as_soon_as_it_starts() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(timing(), run, |_, _| {});
    wait_for("the first sync", || runs.load(Ordering::SeqCst) == 1);
    wait_for("synced", || scheduler.status() == Status::Synced);
}

#[test]
fn it_syncs_again_every_interval() {
    let (runs, run) = counting();
    let _scheduler = Scheduler::spawn(timing(), run, |_, _| {});
    wait_for("three syncs", || runs.load(Ordering::SeqCst) >= 3);
}

#[test]
fn a_local_change_syncs_after_the_quiet_period_and_each_change_restarts_it() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(
        Timing {
            interval: Duration::from_secs(60),
            debounce: DEBOUNCE,
            ..timing()
        },
        run,
        |_, _| {},
    );
    wait_for("the first sync", || runs.load(Ordering::SeqCst) == 1);

    // Changes keep coming faster than the quiet period: nothing is sent yet.
    for _ in 0..4 {
        scheduler.local_change();
        sleep(DEBOUNCE / 2);
    }
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    wait_for("the sync after the last change", || {
        runs.load(Ordering::SeqCst) == 2
    });
    sleep(DEBOUNCE * 3);
    assert_eq!(runs.load(Ordering::SeqCst), 2, "one sync for the burst");
}

#[test]
fn sync_now_does_not_wait() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || runs.load(Ordering::SeqCst) == 1);
    scheduler.sync_now();
    wait_for("the manual sync", || runs.load(Ordering::SeqCst) == 2);
}

#[test]
fn the_status_follows_the_outcome() {
    let outcomes = Arc::new(std::sync::Mutex::new(vec![
        Err(Error::Offline("no route".into())),
        Err(Error::Rejected {
            status: 500,
            detail: "boom".into(),
        }),
        Ok(Summary::default()),
    ]));
    let queue = outcomes.clone();
    let scheduler = Scheduler::spawn(
        only_on_demand(),
        move || queue.lock().unwrap().remove(0),
        |_, _| {},
    );
    wait_for("offline", || scheduler.status() == Status::Offline);
    scheduler.sync_now();
    wait_for("an error with its reason", || {
        scheduler.status() == Status::Error(Failure::Rejected(500))
    });
    scheduler.sync_now();
    wait_for("synced again", || scheduler.status() == Status::Synced);
}

#[test]
fn a_rejected_device_stops_syncing_until_it_is_resumed() {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    let scheduler = Scheduler::spawn(
        timing(),
        move || {
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(Error::Unauthorized)
            } else {
                Ok(Summary::default())
            }
        },
        |_, _| {},
    );
    wait_for("signed out", || scheduler.status() == Status::SignedOut);
    sleep(INTERVAL * 2);
    scheduler.local_change();
    sleep(DEBOUNCE * 3);
    assert_eq!(runs.load(Ordering::SeqCst), 1, "no more attempts");

    scheduler.resume();
    wait_for("synced after signing in again", || {
        scheduler.status() == Status::Synced
    });
}

#[test]
fn dropping_the_scheduler_stops_the_thread() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(timing(), run, |_, _| {});
    wait_for("the first sync", || runs.load(Ordering::SeqCst) >= 1);
    drop(scheduler);
    let after = runs.load(Ordering::SeqCst);
    sleep(INTERVAL * 2);
    assert_eq!(runs.load(Ordering::SeqCst), after);
}

#[test]
fn it_reports_each_finished_round_to_the_listener() {
    let (_, run) = counting();
    let heard = Arc::new(AtomicUsize::new(0));
    let count = heard.clone();
    let _scheduler = Scheduler::spawn(timing(), run, move |_, _| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    wait_for("the listener", || heard.load(Ordering::SeqCst) >= 2);
}

#[test]
fn a_round_with_a_refused_change_still_reports_what_it_did() {
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = heard.clone();
    let _scheduler = Scheduler::spawn(
        timing(),
        || {
            Err(Error::Refused {
                cause: Box::new(Error::Rejected {
                    status: 409,
                    detail: "change 0: a row with this id already exists".into(),
                }),
                summary: Summary {
                    pulled: 2,
                    ..Default::default()
                },
            })
        },
        move |status: &Status, summary: Option<Summary>| {
            sink.lock().unwrap().push((status.clone(), summary));
        },
    );
    wait_for("the listener", || !heard.lock().unwrap().is_empty());
    assert_eq!(
        heard.lock().unwrap()[0],
        (
            Status::Error(Failure::Rejected(409)),
            Some(Summary {
                pulled: 2,
                ..Default::default()
            })
        )
    );
}

#[test]
fn a_management_job_runs_on_the_sync_thread() {
    let scheduler = Scheduler::spawn_with_state(
        Timing {
            interval: Duration::from_secs(60),
            debounce: DEBOUNCE,
            ..timing()
        },
        0_usize,
        |rounds| {
            *rounds += 1;
            Ok(Summary::default())
        },
        |_, _| {},
    );
    let (send, answers) = std::sync::mpsc::channel();
    scheduler.run(move |rounds| {
        let thread = std::thread::current().name().map(str::to_owned);
        send.send((thread, *rounds)).unwrap();
    });

    let (thread, rounds) = answers.recv_timeout(Duration::from_secs(5)).unwrap();

    assert_eq!(thread.as_deref(), Some("eninotes-sync"));
    // The job shares what the rounds use, and does not start one itself.
    assert!(rounds <= 1);
    wait_for("synced", || scheduler.status() == Status::Synced);
}

#[test]
fn a_job_still_runs_while_signed_out() {
    let scheduler =
        Scheduler::spawn_with_state(timing(), (), |()| Err(Error::NotSignedIn), |_, _| {});
    wait_for("signed out", || scheduler.status() == Status::SignedOut);
    let (send, answers) = std::sync::mpsc::channel();

    scheduler.run(move |()| send.send(()).unwrap());

    answers.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(scheduler.status(), Status::SignedOut);
}

#[test]
fn focus_syncs_at_once_when_the_last_round_is_old() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || runs.load(Ordering::SeqCst) == 1);
    sleep(FOCUS_GAP * 2);

    scheduler.focused();

    wait_for("the sync on focus", || runs.load(Ordering::SeqCst) == 2);
}

#[test]
fn focus_right_after_a_round_waits_for_the_gap() {
    let (rounds, run) = timed(|_| {});
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || rounds.lock().unwrap().len() == 1);

    scheduler.focused();

    wait_for("the postponed sync", || rounds.lock().unwrap().len() == 2);
    let rounds = rounds.lock().unwrap();
    assert!(
        rounds[1].0 >= rounds[0].1 + FOCUS_GAP,
        "too soon after the last one"
    );
}

#[test]
fn focus_during_a_round_brings_one_the_gap_after_it_ends() {
    let (started_tx, started) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let (rounds, run) = timed(move |number| {
        if number == 1 {
            started_tx.send(()).ok();
            gate.recv().ok();
        }
    });
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || rounds.lock().unwrap().len() == 1);
    scheduler.sync_now();
    started.recv_timeout(Duration::from_secs(5)).unwrap();

    scheduler.focused();
    release.send(()).unwrap();

    wait_for("the postponed sync", || rounds.lock().unwrap().len() == 3);
    let rounds = rounds.lock().unwrap();
    assert!(rounds[2].0 >= rounds[1].1 + FOCUS_GAP);
}

#[test]
fn several_focuses_within_the_gap_make_one_round() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || scheduler.status() == Status::Synced);

    for _ in 0..4 {
        scheduler.focused();
    }

    wait_for("the sync on focus", || runs.load(Ordering::SeqCst) == 2);
    sleep(FOCUS_GAP * 2);
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn focus_does_nothing_while_signed_out() {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    let scheduler = Scheduler::spawn(
        only_on_demand(),
        move || {
            seen.fetch_add(1, Ordering::SeqCst);
            Err(Error::Unauthorized)
        },
        |_, _| {},
    );
    wait_for("signed out", || scheduler.status() == Status::SignedOut);
    sleep(FOCUS_GAP * 2);

    scheduler.focused();
    sleep(FOCUS_GAP);

    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn focus_before_the_first_round_does_not_cancel_it() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});

    scheduler.focused();

    wait_for("the first sync", || runs.load(Ordering::SeqCst) >= 1);
}

#[test]
fn flush_runs_a_round_before_returning() {
    let (runs, run) = counting();
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    wait_for("the first sync", || scheduler.status() == Status::Synced);

    scheduler.flush(Duration::from_secs(5));

    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn flush_behind_a_running_round_waits_for_a_round_of_its_own() {
    let (started_tx, started) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let (rounds, run) = timed(move |number| {
        if number == 0 {
            started_tx.send(()).ok();
            gate.recv().ok();
        }
    });
    let scheduler = Scheduler::spawn(only_on_demand(), run, |_, _| {});
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let helper = std::thread::spawn(move || {
        sleep(Duration::from_millis(100));
        release.send(()).ok();
    });
    let called = Instant::now();

    scheduler.flush(Duration::from_secs(5));

    assert_eq!(
        rounds.lock().unwrap().len(),
        2,
        "the flush had a round of its own"
    );
    assert!(called.elapsed() < Duration::from_secs(4));
    helper.join().unwrap();
}

#[test]
fn flush_gives_up_when_a_running_round_takes_too_long() {
    let scheduler = Scheduler::spawn(
        only_on_demand(),
        || {
            sleep(Duration::from_secs(2));
            Ok(Summary::default())
        },
        |_, _| {},
    );
    let started = Instant::now();

    scheduler.flush(Duration::from_millis(100));

    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn flush_gives_up_when_its_own_round_takes_too_long() {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    let scheduler = Scheduler::spawn(
        only_on_demand(),
        move || {
            if seen.fetch_add(1, Ordering::SeqCst) > 0 {
                sleep(Duration::from_secs(2));
            }
            Ok(Summary::default())
        },
        |_, _| {},
    );
    wait_for("the first sync", || scheduler.status() == Status::Synced);
    let started = Instant::now();

    scheduler.flush(Duration::from_millis(100));

    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn flush_returns_at_once_while_signed_out() {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    let scheduler = Scheduler::spawn(
        only_on_demand(),
        move || {
            seen.fetch_add(1, Ordering::SeqCst);
            Err(Error::Unauthorized)
        },
        |_, _| {},
    );
    wait_for("signed out", || scheduler.status() == Status::SignedOut);
    let started = Instant::now();

    scheduler.flush(Duration::from_secs(5));

    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}
