//! Schema migrations and the single account.

mod common;

use argon2::{Argon2, PasswordHash, PasswordVerifier};
use common::TestDb;
use eninotes_server::{bootstrap, config::AccountSecret, db};

fn account(password: &str) -> AccountSecret {
    AccountSecret {
        email: "owner@example.com".to_owned(),
        password: password.to_owned(),
    }
}

async fn migrated() -> TestDb {
    let test = TestDb::empty().await;
    db::migrate(&test.pool).await.unwrap();
    test
}

async fn password_hashes(test: &TestDb) -> Vec<String> {
    sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_all(&test.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn migrations_create_the_schema() {
    let test = migrated().await;

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT CAST(table_name AS CHAR) FROM information_schema.tables
         WHERE table_schema = DATABASE()",
    )
    .fetch_all(&test.pool)
    .await
    .unwrap();

    for table in [
        "users",
        "devices",
        "refresh_tokens",
        "rev_counter",
        "notebooks",
        "notes",
        "processed_changes",
    ] {
        assert!(tables.iter().any(|t| t == table), "{table} is missing");
    }
}

#[tokio::test]
async fn positions_sort_byte_by_byte() {
    let test = migrated().await;

    let collations: Vec<String> = sqlx::query_scalar(
        "SELECT CAST(collation_name AS CHAR) FROM information_schema.columns
         WHERE table_schema = DATABASE() AND column_name = 'position'",
    )
    .fetch_all(&test.pool)
    .await
    .unwrap();

    assert_eq!(collations, ["ascii_bin", "ascii_bin"]);
}

#[tokio::test]
async fn creates_the_account_once() {
    let test = migrated().await;

    bootstrap::ensure_account(&test.pool, Some(&account("first password")))
        .await
        .unwrap();
    let first = password_hashes(&test).await;
    bootstrap::ensure_account(&test.pool, Some(&account("second password")))
        .await
        .unwrap();
    bootstrap::ensure_account(&test.pool, None).await.unwrap();

    assert_eq!(first.len(), 1);
    assert_eq!(password_hashes(&test).await, first);
    let counters: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rev_counter")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    assert_eq!(counters, 1);
}

#[tokio::test]
async fn stores_an_argon2id_hash() {
    let test = migrated().await;

    bootstrap::ensure_account(&test.pool, Some(&account("account password")))
        .await
        .unwrap();

    let hash = password_hashes(&test).await.remove(0);
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    let parsed = PasswordHash::new(&hash).unwrap();
    Argon2::default()
        .verify_password(b"account password", &parsed)
        .unwrap();
}

#[tokio::test]
async fn refuses_to_start_without_an_account() {
    let test = migrated().await;

    let error = bootstrap::ensure_account(&test.pool, None)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("account_email"), "{error}");
    assert!(password_hashes(&test).await.is_empty());
}

// What a rolled back binary finds after a newer one has migrated the database.
#[tokio::test]
async fn starts_when_the_database_has_a_newer_migration() {
    let test = migrated().await;
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
         VALUES (9999, 'from a newer release', TRUE, X'00', 0)",
    )
    .execute(&test.pool)
    .await
    .unwrap();

    db::migrate(&test.pool).await.unwrap();
}

#[tokio::test]
async fn an_account_with_notes_is_deleted_notes_first() {
    let test = migrated().await;
    bootstrap::ensure_account(&test.pool, Some(&account("account password")))
        .await
        .unwrap();
    let user: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let device = "00000000-0000-7000-8000-000000000001";
    sqlx::query(
        "INSERT INTO notebooks (id, user_id, name, position, created_at, updated_at, rev,
             updated_by_device, name_rev, name_device, position_rev, position_device,
             color_rev, color_device, lifecycle_rev, lifecycle_device)
         VALUES ('nb', ?, 'Inbox', 'a0', 't', 't', 1, ?, 1, ?, 1, ?, 1, ?, 1, ?)",
    )
    .bind(&user)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .execute(&test.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notes (id, user_id, notebook_id, title, body, position, created_at,
             updated_at, rev, updated_by_device, content_rev, content_device, placement_rev,
             placement_device, flags_rev, flags_device, lifecycle_rev, lifecycle_device)
         VALUES ('note', ?, 'nb', 'Title', 'Body', 'a0', 't', 't', 2, ?, 2, ?, 2, ?, 2, ?, 2, ?)",
    )
    .bind(&user)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .execute(&test.pool)
    .await
    .unwrap();

    // Notes never go as a side effect of removing a notebook, so the database
    // refuses to drop the account while notes remain.
    sqlx::query("DELETE FROM users")
        .execute(&test.pool)
        .await
        .expect_err("notes protect their notebooks");
    sqlx::query("DELETE FROM notes WHERE user_id = ?")
        .bind(&user)
        .execute(&test.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users")
        .execute(&test.pool)
        .await
        .expect("the account can be deleted once its notes are gone");

    for table in ["notebooks", "notes", "rev_counter"] {
        let left: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&test.pool)
                .await
                .unwrap();
        assert_eq!(left, 0, "{table}");
    }
}

#[tokio::test]
async fn a_note_written_without_its_size_still_gets_one() {
    let test = migrated().await;
    bootstrap::ensure_account(&test.pool, Some(&account("account password")))
        .await
        .unwrap();
    let user: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let device = "00000000-0000-7000-8000-000000000001";
    sqlx::query(
        "INSERT INTO notebooks (id, user_id, name, position, created_at, updated_at, rev,
             updated_by_device, name_rev, name_device, position_rev, position_device,
             color_rev, color_device, lifecycle_rev, lifecycle_device)
         VALUES ('nb', ?, 'Inbox', 'a0', 't', 't', 1, ?, 1, ?, 1, ?, 1, ?, 1, ?)",
    )
    .bind(&user)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .execute(&test.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notes (id, user_id, notebook_id, title, body, position, created_at,
             updated_at, rev, updated_by_device, content_rev, content_device, placement_rev,
             placement_device, flags_rev, flags_device, lifecycle_rev, lifecycle_device)
         VALUES ('note', ?, 'nb', 'Title', 'Body', 'a0', 't', 't', 2, ?, 2, ?, 2, ?, 2, ?, 2, ?)",
    )
    .bind(&user)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .bind(device)
    .execute(&test.pool)
    .await
    .unwrap();
    let size = || async {
        sqlx::query_scalar::<_, i64>("SELECT text_bytes FROM notes WHERE id = 'note'")
            .fetch_one(&test.pool)
            .await
            .unwrap()
    };

    assert_eq!(size().await, 9);

    sqlx::query("UPDATE notes SET body = 'Longer body' WHERE id = 'note'")
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(size().await, 16);
}
