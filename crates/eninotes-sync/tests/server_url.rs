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
