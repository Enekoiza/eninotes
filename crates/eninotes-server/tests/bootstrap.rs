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
