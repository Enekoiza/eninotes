//! What the MCP server needs to reach the notes, as it is kept between runs.

use eninotes_sync::{McpConnection, McpKeyStore, MemoryMcpKeys};

#[test]
fn a_connection_survives_being_stored() {
    let connection = McpConnection {
        server_url: "https://notes.example.com".into(),
        api_key: "enk_0123".into(),
    };

    assert_eq!(
        McpConnection::decode(&connection.encode()),
        Some(connection.clone())
    );
    assert_eq!(McpConnection::decode("enk_0123"), None);
    assert_eq!(
        McpConnection::decode("http://evil.example.com\nenk_1"),
        None
    );

    let keys = MemoryMcpKeys::default();
    assert_eq!(keys.load().unwrap(), None);
    keys.save(&connection).unwrap();
    assert_eq!(keys.load().unwrap(), Some(connection));
    keys.clear().unwrap();
    assert_eq!(keys.load().unwrap(), None);
}
