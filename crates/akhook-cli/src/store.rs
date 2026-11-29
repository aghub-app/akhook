//! State in SQLite, through Diesel: one database that every akhook process
//! of the user shares, its schema kept by migrations. What configs load is
//! kept in it too: see [`cache`](crate::cache).

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use akhook_host::Store;
use diesel::{connection::SimpleConnection, prelude::*, sqlite::SqliteConnection};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use serde_json::Value;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

/// How long a process waits for another to let go of the database.
const BUSY: Duration = Duration::from_secs(10);

diesel::table! {
    state (key) {
        key -> Text,
        value -> Text,
        expires_at -> Nullable<BigInt>,
    }
}

pub struct Sqlite(pub(crate) Mutex<SqliteConnection>);

impl Sqlite {
    /// Opens the database, making it and bringing its schema up to date.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let url = path.to_str().ok_or("the state path is not UTF-8")?;
        let mut conn = SqliteConnection::establish(url).map_err(|e| format!("{url}: {e}"))?;
        // Processes share the database: let them wait for each other.
        conn.batch_execute("PRAGMA busy_timeout = 10000;")
            .map_err(|e| e.to_string())?;
        // WAL, so readers and a writer go at once. It sticks to the file,
        // but switching to it does not wait for a lock as other statements
        // do: processes opening a new database at once retry.
        let since = Instant::now();
        while let Err(error) = conn.batch_execute("PRAGMA journal_mode = WAL;") {
            if since.elapsed() > BUSY {
                return Err(format!("{url}: {error}"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Migrate holding the write lock from the start: a transaction that
        // only takes it to write fails at once, without waiting, when another
        // process writes.
        conn.immediate_transaction(|conn| {
            conn.run_pending_migrations(MIGRATIONS)
                .map(drop)
                .map_err(diesel::result::Error::QueryBuilderError)
        })
        .map_err(|e| format!("migrating {url}: {e}"))?;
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
    fn processes_open_it_at_once() {
        let dir = std::env::temp_dir().join(format!("akhook-store-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.db");
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                thread::spawn(move || {
                    let store = Sqlite::open(&path).unwrap();
                    for n in 0..20 {
                        akhook_host::state_update(&store, "count", |v| {
                            json!(v.and_then(|v| v.as_u64()).unwrap_or(0) + 1)
                        })
                        .unwrap();
                        store
                            .set(&format!("{i}-{n}"), Some(json!(n)), None)
                            .unwrap();
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(
            Sqlite::open(&path).unwrap().get("count").unwrap(),
            Some(json!(160))
        );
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
