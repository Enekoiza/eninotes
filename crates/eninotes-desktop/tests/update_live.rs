//! The real updater looking at a manifest served from this PC. Installing
//! is not tried here: it would run an installer.

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use eninotes_desktop::update::{LiveUpdates, UpdateService, UpdateState};
use eninotes_desktop::window::Repaint;

/// Answers every request with the same response, and counts them.
struct Server {
    url: String,
    requests: Arc<AtomicUsize>,
    /// The status line and the body of the next answers.
    reply: Arc<Mutex<(&'static str, String)>>,
}

impl Server {
    fn answering(status: &'static str, body: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = requests.clone();
        let reply = Arc::new(Mutex::new((status, body)));
        let current = reply.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0; 2048];
                let _ = stream.read(&mut buffer);
                counted.fetch_add(1, Ordering::SeqCst);
                let (status, body) = current.lock().unwrap().clone();
                let text = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(text.as_bytes());
            }
        });
        Self {
            url,
            requests,
            reply,
        }
    }

    fn start_failing(&self) {
        *self.reply.lock().unwrap() = ("500 Internal Server Error", String::new());
    }

    fn with_version(version: &str) -> Self {
        Self::with_version_at(
            version,
            &format!("https://example.invalid/Eninotes_{version}.msi"),
        )
    }

    fn with_version_at(version: &str, url: &str) -> Self {
        let target = cargo_packager_updater::target().expect("a supported platform");
        let manifest = format!(
            r#"{{
                "version": "{version}",
                "notes": "Cambios",
                "pub_date": "2026-12-06T12:00:00Z",
                "platforms": {{
                    "{target}": {{
                        "url": "{url}",
                        "signature": "firma",
                        "format": "wix"
                    }}
                }}
            }}"#
        );
        Self::answering("200 OK", manifest)
    }
}

fn config_for(url: &str) -> cargo_packager_updater::Config {
    cargo_packager_updater::Config {
        endpoints: vec![url.parse().unwrap()],
        pubkey: "clave".into(),
        ..Default::default()
    }
}

fn updates_for(url: &str) -> LiveUpdates {
    LiveUpdates::start(
        config_for(url),
        "0.1.0".parse().unwrap(),
        Repaint::new(|| {}),
    )
}

/// Serves a file of `chunks` KiB that arrives slowly, one chunk every
/// `pause`; returns its address.
fn slow_file(chunks: usize, pause: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/Eninotes_0.2.0.msi",
        listener.local_addr().unwrap()
    );
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut buffer = [0; 2048];
        let _ = stream.read(&mut buffer);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            chunks * 1024
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.flush();
        for _ in 0..chunks {
            thread::sleep(pause);
            let _ = stream.write_all(&[0; 1024]);
        }
    });
    url
}

/// Starts a check and waits for it to finish.
fn check(updates: &LiveUpdates) -> UpdateState {
    updates.check();
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(20));
        if !updates.is_checking() {
            return updates.state();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "the check hung");
    }
}

#[test]
fn a_newer_manifest_reports_an_available_version() {
    let server = Server::with_version("0.2.0");
    let updates = updates_for(&server.url);

    assert_eq!(
        check(&updates),
        UpdateState::Available {
            version: "0.2.0".into()
        }
    );
    assert_eq!(server.requests.load(Ordering::SeqCst), 1);
}

#[test]
fn an_equal_or_older_manifest_reports_nothing() {
    for version in ["0.1.0", "0.0.9"] {
        let server = Server::with_version(version);
        let updates = updates_for(&server.url);

        assert_eq!(check(&updates), UpdateState::Idle, "{version}");
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn an_unreachable_endpoint_reports_nothing() {
    // A port nobody listens on any more.
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/latest.json", listener.local_addr().unwrap())
    };

    assert_eq!(check(&updates_for(&closed)), UpdateState::Idle);
}

#[test]
fn a_server_error_or_a_broken_manifest_reports_nothing() {
    for (status, body) in [
        ("500 Internal Server Error", String::new()),
        ("404 Not Found", "no".to_owned()),
        ("200 OK", "esto no es JSON".to_owned()),
        ("200 OK", r#"{"version":"no-es-una-version"}"#.to_owned()),
    ] {
        let server = Server::answering(status, body);

        assert_eq!(
            check(&updates_for(&server.url)),
            UpdateState::Idle,
            "{status}"
        );
    }
}

#[test]
fn an_offer_stays_if_a_later_check_fails() {
    let server = Server::with_version("0.2.0");
    let updates = updates_for(&server.url);
    let offer = UpdateState::Available {
        version: "0.2.0".into(),
    };
    assert_eq!(check(&updates), offer);

    server.start_failing();

    assert_eq!(check(&updates), offer);
    assert_eq!(server.requests.load(Ordering::SeqCst), 2);
}

#[test]
fn the_download_is_not_cut_short_by_the_check_timeout() {
    let file = slow_file(4, Duration::from_millis(150));
    let server = Server::with_version_at("0.2.0", &file);
    let update = cargo_packager_updater::UpdaterBuilder::new(
        "0.1.0".parse().unwrap(),
        config_for(&server.url),
    )
    .timeout(Duration::from_millis(200))
    .build()
    .unwrap()
    .check()
    .unwrap()
    .expect("an update");

    let error = eninotes_desktop::update::download(&update).unwrap_err();

    // The fake key and signature are rejected only once the whole file has arrived.
    assert!(
        matches!(error, cargo_packager_updater::Error::Base64(_)),
        "{error}"
    );
}
