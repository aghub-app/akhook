//! Where an `akhook <agent> hook` process spends its time, step by step, in
//! process: what `hook::hook` does, each step timed on its own, fresh each
//! time, for omp's example (examples/omp) and its rules fixed:
//!
//! ```sh
//! nix develop -c cargo bench -p akhook-cli --bench cli
//! ```
//!
//! The process as a whole, cold and warm, is timed with hyperfine by
//! examples/omp/bench.sh.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use akhook_cli::{
    agents::agent,
    cache::{self, REALMS},
    hook::find,
    store::Sqlite,
};
use akhook_core::RuleSet;
use akhook_host::Host;
use akhook_js::Pool;

const ROUNDS: usize = 20;

fn main() -> Result<(), String> {
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/omp")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let fixed = example.join("bench/fixed-37.config.js");
    fs::create_dir_all(example.join("bench")).map_err(|e| e.to_string())?;
    // Left as they are when they are there: a config that changed just now
    // is not kept.
    let write = |path: &Path, text: &str| -> Result<(), String> {
        if fs::read_to_string(path).is_ok_and(|there| there == text) {
            return Ok(());
        }
        fs::write(path, text).map_err(|e| e.to_string())
    };
    write(
        &fixed,
        "// Written by the bench.\nimport { config } from \"../bench.js\"\nexport default config(\"fixed\", 37)\n",
    )?;
    let empty = example.join("bench/empty.config.js");
    write(
        &empty,
        "// Written by the bench.\nimport { defineConfig } from \"akhook\"\nexport default defineConfig([])\n",
    )?;
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-bench");
    let _ = fs::remove_dir_all(&scratch);
    let stdin = |case: &str| -> Result<String, String> {
        let text =
            fs::read_to_string(example.join("cases").join(case)).map_err(|e| e.to_string())?;
        let case: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut input = case["input"].clone();
        input["cwd"] = example.display().to_string().into();
        Ok(input.to_string())
    };
    let miss = stdin("14-bash-plain.json")?;
    let hit = stdin("01-bash-cat.json")?;

    println!("median of {ROUNDS}, ms; {REALMS} realm a host\n");
    println!("| step | example (41 rules, JS) | fixed (37 rules) |");
    println!("|---|---|---|");
    let both = |name: &str, f: &dyn Fn(&Path) -> Result<Duration, String>| -> Result<(), String> {
        let ms = |config: &Path| -> Result<String, String> {
            let mut times = (0..ROUNDS)
                .map(|_| f(config))
                .collect::<Result<Vec<_>, _>>()?;
            times.sort();
            Ok(format!("{:.2}", times[ROUNDS / 2].as_secs_f64() * 1e3))
        };
        println!(
            "| {name} | {} | {} |",
            ms(&example.join("akhook.config.js"))?,
            ms(&fixed)?
        );
        Ok(())
    };
    let timed = |f: &dyn Fn() -> Result<(), String>| -> Result<Duration, String> {
        let start = Instant::now();
        f()?;
        Ok(start.elapsed())
    };

    both("read the call, find the config", &|_| {
        timed(&|| {
            let call = agent("claude-code")?
                .receive("PreToolUse", &miss)
                .map_err(|e| e.to_string())?;
            find(Path::new(&call.event().cwd)).ok_or("no config")?;
            Ok(())
        })
    })?;
    let new_dbs: Vec<PathBuf> = (0..ROUNDS * 2)
        .map(|i| scratch.join(format!("new-{i}/state.db")))
        .collect();
    let next = std::cell::Cell::new(0);
    both("open SQLite, new database (migrations)", &|_| {
        let path = &new_dbs[next.replace(next.get() + 1)];
        timed(&|| Sqlite::open(path).map(drop))
    })?;
    let db = scratch.join("warm/state.db");
    Sqlite::open(&db)?;
    both("open SQLite, existing database", &|_| {
        timed(&|| Sqlite::open(&db).map(drop))
    })?;
    let no_host = || -> Arc<akhook_js::HostFn> { Arc::new(|_, _| Err("no host".into())) };
    both("load the config into a realm", &|config| {
        timed(&|| Pool::load(config, REALMS, no_host()).map(drop))
    })?;
    both("of which a realm and akhook, with no rules", &|_| {
        timed(&|| Pool::load(&empty, 1, no_host()).map(drop))
    })?;
    both("compile the rules", &|config| {
        let (_js, loaded) = Pool::load(config, 1, no_host())?;
        let matchers = loaded
            .matchers
            .iter()
            .fold(akhook_std::matchers(), |m, name| {
                m.with_external(name.clone())
            });
        let start = Instant::now();
        RuleSet::new(loaded.rules, &matchers).map_err(|r| r.to_string())?;
        Ok(start.elapsed())
    })?;
    both("Host::load: a realm, and the rules compiled", &|config| {
        timed(&|| {
            Host::load(
                agent("claude-code")?,
                config,
                Arc::new(Sqlite::open(&db)?),
                REALMS,
            )
            .map(drop)
        })
    })?;
    // What the command does: a host from what the database keeps of the
    // config, which starts a realm only at a call that needs JS.
    let new_dbs: Vec<PathBuf> = (0..ROUNDS * 2)
        .map(|i| scratch.join(format!("unkept-{i}/state.db")))
        .collect();
    let next = std::cell::Cell::new(0);
    both("a host, nothing kept: Host::load, and keep it", &|config| {
        let store = Arc::new(Sqlite::open(&new_dbs[next.replace(next.get() + 1)])?);
        timed(&|| cache::host(agent("claude-code")?, config, store.clone()).map(drop))
    })?;
    let kept = |config: &Path| -> Result<Host<_>, String> {
        let host = cache::host(agent("claude-code")?, config, Arc::new(Sqlite::open(&db)?))?;
        if host.started() {
            return Err(format!("{} is not kept", config.display()));
        }
        Ok(host)
    };
    both(
        "a host, kept: check the files, compile the rules",
        &|config| {
            cache::host(agent("claude-code")?, config, Arc::new(Sqlite::open(&db)?))?;
            timed(&|| kept(config).map(drop))
        },
    )?;
    for (name, input) in [
        ("a call no rule holds", &miss),
        ("a call a rule denies", &hit),
    ] {
        both(&format!("its first call: {name}"), &|config| {
            let host = kept(config)?;
            timed(&|| host.hook("PreToolUse", input).map(drop))
        })?;
    }
    Ok(())
}
