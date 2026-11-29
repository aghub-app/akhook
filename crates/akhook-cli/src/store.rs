//! State in SQLite, through Diesel: one database that every akhook process
//! of the user shares, its schema kept by migrations.

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akhook_host::Store;
use diesel::{connection::SimpleConnection, prelude::*, sqlite::SqliteConnection};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use serde_json::Value;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

diesel::table! {
    state (key) {
        key -> Text,
        value -> Text,
        expires_at -> Nullable<BigInt>,
    }
}

pub struct Sqlite(Mutex<SqliteConnection>);

impl Sqlite {
    /// Opens the database, making it and bringing its schema up to date.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let url = path.to_str().ok_or("the state path is not UTF-8")?;
        let mut conn = SqliteConnection::establish(url).map_err(|e| format!("{url}: {e}"))?;
        // Processes share the database: let them wait for each other.
        conn.batch_execute("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 10000;")
            .map_err(|e| e.to_string())?;
        if let Err(error) = conn.run_pending_migrations(MIGRATIONS) {
            // Another process may have migrated meanwhile.
            if conn
                .has_pending_migration(MIGRATIONS)
                .map_err(|e| e.to_string())?
            {
                return Err(error.to_string());
            }
        }
        Ok(Self(Mutex::new(conn)))
    }
}

fn now() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

fn live(conn: &mut SqliteConnection, key: &str) -> QueryResult<Option<Value>> {
    let text: Option<String> = state::table
        .filter(state::key.eq(key))
        .filter(state::expires_at.is_null().or(state::expires_at.gt(now())))
        .select(state::value)
        .first(conn)
        .optional()?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}

fn put(
    conn: &mut SqliteConnection,
    key: &str,
    value: Option<Value>,
    ttl: Option<Duration>,
) -> QueryResult<()> {
    match value {
        None => diesel::delete(state::table.filter(state::key.eq(key))).execute(conn)?,
        Some(value) => diesel::replace_into(state::table)
            .values((
                state::key.eq(key),
                state::value.eq(value.to_string()),
                state::expires_at
                    .eq(ttl.map(|ttl| now() + i64::try_from(ttl.as_millis()).unwrap_or(i64::MAX))),
            ))
            .execute(conn)?,
    };
    Ok(())
}

impl Store for Sqlite {
    fn get(&self, key: &str) -> Result<Option<Value>, String> {
        live(&mut self.0.lock().unwrap(), key).map_err(|e| e.to_string())
    }

    fn set(&self, key: &str, value: Option<Value>, ttl: Option<Duration>) -> Result<(), String> {
        put(&mut self.0.lock().unwrap(), key, value, ttl).map_err(|e| e.to_string())
    }

    fn cas(
        &self,
        key: &str,
        expected: Option<&Value>,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) -> Result<bool, String> {
        // IMMEDIATE: no other process writes between the read and the write.
        self.0
            .lock()
            .unwrap()
            .immediate_transaction(|conn| {
                if live(conn, key)?.as_ref() != expected {
                    return Ok(false);
                }
                put(conn, key, value, ttl)?;
                Ok(true)
            })
            .map_err(|e: diesel::result::Error| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use akhook_host::Store;
    use serde_json::json;

    use super::Sqlite;

    fn store(name: &str) -> Sqlite {
        let dir = std::env::temp_dir().join(format!("akhook-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Sqlite::open(&dir.join("state.db")).unwrap()
    }

    #[test]
    fn cas_writes_only_over_what_it_expects() {
        let store = store("cas");
        assert!(store.cas("k", None, Some(json!(1)), None).unwrap());
        assert!(!store.cas("k", None, Some(json!(2)), None).unwrap());
        assert_eq!(store.get("k").unwrap(), Some(json!(1)));
        assert!(store.cas("k", Some(&json!(1)), None, None).unwrap());
        assert_eq!(store.get("k").unwrap(), None);
    }

    #[test]
    fn values_expire() {
        let store = store("ttl");
        store
            .set(
                "k",
                Some(json!({"a": [1]})),
                Some(Duration::from_millis(30)),
            )
            .unwrap();
        assert_eq!(store.get("k").unwrap(), Some(json!({"a": [1]})));
        thread::sleep(Duration::from_millis(50));
        assert_eq!(store.get("k").unwrap(), None);
    }
}
