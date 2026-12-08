//! Which server addresses the client will sign in to.

use eninotes_sync::server_url;

#[test]
fn only_https_or_loopback_http_is_accepted() {
    assert_eq!(server_url("https://x").as_deref(), Some("https://x"));
    assert_eq!(
        server_url("http://localhost:8080").as_deref(),
        Some("http://localhost:8080")
    );
    assert!(server_url("http://127.0.0.1").is_some());
    assert!(server_url("http://[::1]:1").is_some());
    assert_eq!(
        server_url("https://notes.example/api/").as_deref(),
        Some("https://notes.example/api")
    );
    assert!(server_url("http://x.com").is_none());
    assert!(server_url("ftp://x").is_none());
    assert!(server_url("not a url").is_none());
}

/// A redirect could carry the session to an address in the clear (NFR-09).
#[test]
fn a_redirect_is_not_followed() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            let moved = format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{address}/elsewhere\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(moved.as_bytes()).unwrap();
        }
    });

    let api = eninotes_sync::HttpApi::new(&format!("http://{address}"));
    let answer = eninotes_sync::Api::refresh(&api, "token");

    assert!(matches!(
        answer,
        Err(eninotes_sync::Error::Rejected { status: 307, .. })
    ));
}
