pub mod library;
pub mod merge;

use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Pool, Sqlite};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
pub struct Database {
    /// Concurrent read-only pool in WAL mode.
    pub read: Pool<Sqlite>,
    /// Serialized single-connection writer pool to eliminate SQLITE_BUSY under async load.
    pub write: Pool<Sqlite>,
}

impl Database {
    pub async fn connect(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create database directory {}", parent.display())
            })?;
        }

        let url = format!("sqlite://{}", db_path.display());
        let base_opts = SqliteConnectOptions::from_str(&url)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5))
            .foreign_keys(true);

        let write = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(base_opts.clone())
            .await
            .context("failed to open SQLite writer pool")?;

        sqlx::migrate!("./migrations")
            .run(&write)
            .await
            .context("failed to run SQLite migrations")?;

        let read = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(base_opts.read_only(true))
            .await
            .context("failed to open SQLite reader pool")?;

        let db = Self { read, write };
        merge::reconcile_normalization_on_startup(&db)
            .await
            .context("failed to reconcile entity normalization on startup")?;

        Ok(db)
    }

    /// Returns a persistent UPnP UDN (either configured, previously stored, or newly generated).
    pub async fn get_or_create_udn(&self, configured: Option<&str>) -> Result<String> {
        if let Some(udn) = configured
            && !udn.trim().is_empty()
        {
            return Ok(udn.to_string());
        }
        if let Some((existing,)) =
            sqlx::query_as::<_, (String,)>("SELECT value FROM app_state WHERE key = 'udn'")
                .fetch_optional(&self.read)
                .await?
        {
            return Ok(existing);
        }
        let udn = format!("uuid:{}", Uuid::new_v4());
        sqlx::query("INSERT OR REPLACE INTO app_state (key, value) VALUES ('udn', ?)")
            .bind(&udn)
            .execute(&self.write)
            .await?;
        Ok(udn)
    }

    pub async fn checkpoint_wal(&self) -> Result<()> {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE);")
            .execute(&self.write)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn connects_runs_migrations_and_persists_udn() {
        let dir = tempdir().unwrap();
        let db = Database::connect(&dir.path().join("test.sqlite"))
            .await
            .unwrap();
        let u1 = db.get_or_create_udn(None).await.unwrap();
        let u2 = db.get_or_create_udn(None).await.unwrap();
        assert_eq!(u1, u2);
        assert!(u1.starts_with("uuid:"));
        db.checkpoint_wal().await.unwrap();
    }
}
