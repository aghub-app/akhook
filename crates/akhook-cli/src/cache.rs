//! What configs load, kept in the database: a process whose config has not
//! changed takes its rules from there and starts no JS to read them.
//!
//! What is kept stands for the files it was loaded from, the config and
//! every module it imports, each as it was then (its time of change and its
//! size), and for this akhook's version. A file that changed, or went away,
//! drops it: the config is loaded again. What is not seen: what a config
//! reads other than by importing it (a file through `node:fs`, the
//! environment), and a new file that an import would now find first.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akhook_agent::Agent;
use akhook_host::{Host, Loaded};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::store::Sqlite;

/// How many realms a process's host keeps: it answers one call, or runs
/// one background function.
pub const REALMS: usize = 1;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How coarse a file's time of change may be. A file that changed this
/// close to its load is not kept: its time would not tell a change right
/// after the load from the one that was read.
const COARSE: Duration = Duration::from_secs(2);

diesel::table! {
    config (path) {
        path -> Text,
        akhook -> Text,
        files -> Text,
        loaded -> Text,
    }
}

/// A host for the config: from what the database keeps of it when that
/// still stands, starting no realm until a call needs JS; loaded in a realm,
/// and kept, otherwise.
pub fn host(
    agent: Box<dyn Agent>,
    config: &Path,
    store: Arc<Sqlite>,
) -> Result<Host<Box<dyn Agent>>, String> {
    let config = config
        .canonicalize()
        .map_err(|e| format!("{}: {e}", config.display()))?;
    let key = config.to_str().ok_or("the config's path is not UTF-8")?;
    if let Some(loaded) = store.loaded(key)? {
        return Host::with(agent, &config, loaded, store, REALMS);
    }
    let before = SystemTime::now();
    let (host, loaded) = Host::load(agent, &config, store.clone(), REALMS)?;
    store.keep(key, &loaded, before)?;
    Ok(host)
}

/// A file as it was when the config was loaded.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct File {
    path: String,
    /// Nanoseconds since the Unix epoch.
    modified: u64,
    size: u64,
}

impl File {
    /// The file as it is now; `None` when it is not a file that can be
    /// read (a module fetched from a URL is not).
    fn now(path: &str) -> Option<Self> {
        let meta = std::fs::metadata(path).ok().filter(|meta| meta.is_file())?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            path: path.to_owned(),
            modified: u64::try_from(modified.as_nanos()).ok()?,
            size: meta.len(),
        })
    }
}

impl Sqlite {
    /// What the config loaded, when it was kept by this version of akhook
    /// and none of its files has changed since.
    fn loaded(&self, config: &str) -> Result<Option<Loaded>, String> {
        let row: Option<(String, String, String)> = config::table
            .find(config)
            .select((config::akhook, config::files, config::loaded))
            .first(&mut *self.0.lock().unwrap())
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row
            .filter(|(akhook, ..)| akhook == VERSION)
            .filter(|(_, files, _)| {
                serde_json::from_str::<Vec<File>>(files).is_ok_and(|files| {
                    !files.is_empty()
                        && files
                            .iter()
                            .all(|file| File::now(&file.path).as_ref() == Some(file))
                })
            })
            .and_then(|(.., loaded)| serde_json::from_str(&loaded).ok()))
    }

    /// Keeps what the config loaded, in a load that started at `before`.
    /// Processes loading one config at once each keep it, and the last one
    /// stays: they loaded the same. It is not kept when a file cannot be
    /// checked later, or changed too close to the load to tell.
    fn keep(&self, config: &str, loaded: &Loaded, before: SystemTime) -> Result<(), String> {
        let settled = before
            .checked_sub(COARSE)
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |at| at.as_nanos());
        let files: Option<Vec<File>> = loaded
            .modules
            .iter()
            .map(|path| File::now(path).filter(|file| u128::from(file.modified) < settled))
            .collect();
        let Some(files) = files.filter(|files| !files.is_empty()) else {
            return Ok(());
        };
        let files = serde_json::to_string(&files).map_err(|e| e.to_string())?;
        let loaded = serde_json::to_string(loaded).map_err(|e| e.to_string())?;
        diesel::replace_into(config::table)
            .values((
                config::path.eq(config),
                config::akhook.eq(VERSION),
                config::files.eq(files),
                config::loaded.eq(loaded),
            ))
            .execute(&mut *self.0.lock().unwrap())
            .map(drop)
            .map_err(|e| e.to_string())
    }
}
