//! Copies of the database file (SRS NFR-06).

use std::path::{Path, PathBuf};

use jiff::civil::Date;

use super::{Error, Result, Store};

/// How many daily copies stay in the folder.
const KEPT: usize = 7;

const PREFIX: &str = "eninotes-";
const SUFFIX: &str = ".db";

impl Store {
    /// Writes a consistent copy of the whole database to `target`, which
    /// must not exist yet. Changes still in the WAL are included.
    pub fn backup_to(&self, target: &Path) -> Result<()> {
        let text = target.to_str().ok_or_else(|| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the backup path is not valid text",
            ))
        })?;
        self.run(async {
            sqlx::query("VACUUM INTO ?")
                .bind(text)
                .execute(&self.pool)
                .await?;
            Ok(())
        })
    }

    /// Makes today's copy in `folder` unless it is already there, then keeps
    /// only the newest seven. Returns the file made, if any. Files that are
    /// not copies are never touched.
    pub fn backup_daily(&self, folder: &Path, today: Date) -> Result<Option<PathBuf>> {
        std::fs::create_dir_all(folder)?;
        let target = folder.join(format!("{PREFIX}{today}{SUFFIX}"));
        if target.exists() {
            return Ok(None);
        }
        // Written aside and renamed, so a copy that exists is a complete one.
        let partial = folder.join(format!("{PREFIX}{today}{SUFFIX}.partial"));
        if partial.exists() {
            std::fs::remove_file(&partial)?;
        }
        if let Err(e) = self.backup_to(&partial) {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
        std::fs::rename(&partial, &target)?;
        prune(folder)?;
        Ok(Some(target))
    }
}

/// Deletes the oldest copies beyond the ones kept.
fn prune(folder: &Path) -> Result<()> {
    let mut copies: Vec<(Date, PathBuf)> = std::fs::read_dir(folder)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let day = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
            Some((day.parse().ok()?, entry.path()))
        })
        .collect();
    copies.sort();
    let surplus = copies.len().saturating_sub(KEPT);
    for (_, path) in copies.into_iter().take(surplus) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}
