//! Creates the single account on first start (SRS 2.2).

use std::fmt;

use argon2::{Argon2, PasswordHasher};
use sqlx::MySqlPool;
use uuid::Uuid;

use crate::{clock, config::AccountSecret};

#[derive(Debug)]
pub enum Error {
    NoAccount,
    Hash,
    Database(sqlx::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAccount => write!(
                f,
                "there is no account yet: the secret needs `account_email` and `account_password`"
            ),
            Self::Hash => write!(f, "could not hash the account password"),
            Self::Database(error) => write!(f, "database error: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Does nothing when an account exists: the secret never overwrites it.
pub async fn ensure_account(pool: &MySqlPool, secret: Option<&AccountSecret>) -> Result<(), Error> {
    let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    if accounts > 0 {
        return Ok(());
    }
    let secret = secret.ok_or(Error::NoAccount)?;
    let hash = Argon2::default()
        .hash_password(secret.password.as_bytes())
        .map_err(|_| Error::Hash)?
        .to_string();
    let id = Uuid::now_v7().to_string();

    let mut tx = pool.begin().await?;
    sqlx::query("INSERT INTO users (id, email, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&secret.email)
        .bind(hash)
        .bind(clock::now())
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO rev_counter (user_id) VALUES (?)")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
