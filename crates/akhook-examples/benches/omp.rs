//! Per-call latency of `Host::hook` on omp's rules (examples/omp), in
//! process, with the store in memory:
//!
//! ```sh
//! nix develop -c cargo bench -p akhook-examples --bench omp
//! ```
//!
//! The calls are the example's PreToolUse cases (Bash, Edit and Write
//! calls, some held by a rule and most not), answered round after round.
//! The configs are examples/omp/bench.js's: the same rules with fixed
//! `when` and `then` (Rust only), with a JS `then`, and with a JS matcher in
//! `when`, at several rule counts; and the example's own config. Every call
//! is timed on its own, so the percentiles are of single calls: a plain
//! loop over `Instant`, not a statistics harness, since what is asked is
//! p50/p99 of a call, not a mean over batches. `AKHOOK_BENCH_SECS` sets how
//! long each config runs (2 s by default).
//!
//! A second table times the fixed configs' matching alone,
//! `RuleSet::answer` on events already received: what omp's own checks
//! compare with (examples/omp/bench-omp.ts).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use akhook_core::RuleSet;
use akhook_examples::{Memory, agent, realms};
use akhook_host::Host;
use akhook_js::Pool;
use akhook_schema::Event;
use serde_json::Value;

const WAYS: [&str; 3] = ["fixed", "then", "matcher"];
const COUNTS: [usize; 4] = [10, 37, 100, 1000];

fn main() -> Result<(), String> {
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/omp")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let budget = Duration::from_secs_f64(
        std::env::var("AKHOOK_BENCH_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2.0),
    );
    let calls = calls(&example)?;
    println!(
        "{} PreToolUse calls a round, {:?} a config, {} threads\n",
        calls.len(),
        budget,
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    println!("| config | rules | load ms | calls held | p50 µs | p99 µs | mean µs |");
    println!("|---|---|---|---|---|---|---|");
    let generated = example.join("bench");
    fs::create_dir_all(&generated).map_err(|e| e.to_string())?;
    for count in COUNTS {
        let mut answers: Option<Vec<String>> = None;
        for way in WAYS {
            let config = generated.join(format!("{way}-{count}.config.js"));
            fs::write(
                &config,
                format!(
                    "// Written by the bench.\nimport {{ config }} from \"../bench.js\"\nexport default config({way:?}, {count})\n"
                ),
            )
            .map_err(|e| e.to_string())?;
            let run = run(&config, &calls, budget)?;
            // The three ways are the same rules: they answer alike.
            match &answers {
                None => answers = Some(run.answers.clone()),
                Some(fixed) if *fixed != run.answers => {
                    return Err(format!("{way}-{count} answers unlike fixed-{count}"));
                }
                Some(_) => {}
            }
            run.row(way, count);
        }
    }
    let config = example.join("akhook.config.js");
    run(&config, &calls, budget)?.row("example", 41);

    println!("\nMatching alone, fixed rules:\n");
    println!("| rules | compile ms | p50 µs | p99 µs | mean µs |");
    println!("|---|---|---|---|---|");
    let events = calls
        .iter()
        .map(|c| {
            agent("claude-code")?
                .receive("PreToolUse", c)
                .map(|call| call.event().clone())
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<Event>, _>>()?;
    for count in COUNTS {
        matching(
            &generated.join(format!("fixed-{count}.config.js")),
            &events,
            budget,
        )?
        .row(count);
    }
    Ok(())
}

/// `RuleSet::answer` alone, on the config's rules.
fn matching(config: &Path, events: &[Event], budget: Duration) -> Result<Samples, String> {
    let (_js, loaded) = Pool::load(config, 1, Arc::new(|_, _| Err("no host".into())))?;
    let start = Instant::now();
    let rules = RuleSet::new(loaded.rules, &akhook_std::matchers()).map_err(|r| r.to_string())?;
    let compile = start.elapsed();
    let times = sample(events, budget, |event| {
        rules.answer(event);
        Ok(())
    })?;
    Ok(Samples {
        load: compile,
        times,
    })
}

/// Each item timed on its own, round after round, for the budget and five
/// rounds at least, after three rounds of warm-up.
fn sample<T>(
    items: &[T],
    budget: Duration,
    mut f: impl FnMut(&T) -> Result<(), String>,
) -> Result<Vec<Duration>, String> {
    for _ in 0..3 {
        for item in items {
            f(item)?;
        }
    }
    let mut times = Vec::new();
    let start = Instant::now();
    while start.elapsed() < budget || times.len() < items.len() * 5 {
        for item in items {
            let one = Instant::now();
            f(item)?;
            times.push(one.elapsed());
        }
    }
    times.sort();
    Ok(times)
}

struct Samples {
    load: Duration,
    times: Vec<Duration>,
}

impl Samples {
    /// Load ms, then p50, p99 and mean µs, as table cells.
    fn cells(&self) -> [String; 4] {
        let at = |q: f64| self.times[((self.times.len() - 1) as f64 * q) as usize];
        let us = |d: Duration| format!("{:.1}", d.as_secs_f64() * 1e6);
        let mean = self.times.iter().sum::<Duration>() / self.times.len() as u32;
        [
            format!("{:.1}", self.load.as_secs_f64() * 1e3),
            us(at(0.5)),
            us(at(0.99)),
            us(mean),
        ]
    }

    fn row(&self, count: usize) {
        println!("| {count} | {} |", self.cells().join(" | "));
    }
}

/// The example's PreToolUse calls.
fn calls(example: &Path) -> Result<Vec<String>, String> {
    let mut paths: Vec<PathBuf> = fs::read_dir(example.join("cases"))
        .map_err(|e| e.to_string())?
        .map(|entry| entry.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    paths.sort();
    let mut calls = Vec::new();
    for path in paths {
        let case: Value =
            serde_json::from_str(&fs::read_to_string(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if case["hook"] == "PreToolUse" {
            calls.push(
                case["input"]
                    .to_string()
                    .replace("{{example}}", &example.display().to_string()),
            );
        }
    }
    Ok(calls)
}

struct Run {
    load: Duration,
    answers: Vec<String>,
    times: Vec<Duration>,
}

fn run(config: &Path, calls: &[String], budget: Duration) -> Result<Run, String> {
    let start = Instant::now();
    let (host, _) = Host::load(
        agent("claude-code")?,
        config,
        Arc::new(Memory::default()),
        realms(),
    )?;
    let load = start.elapsed();
    let hook = |input: &str| host.hook("PreToolUse", input).map(|a| a.output.stdout);
    let answers = calls
        .iter()
        .map(|c| hook(c))
        .collect::<Result<Vec<_>, _>>()?;
    for _ in 0..3 {
        for call in calls {
            hook(call)?;
        }
    }
    let mut times = Vec::new();
    let start = Instant::now();
    while start.elapsed() < budget || times.len() < calls.len() * 5 {
        for call in calls {
            let one = Instant::now();
            hook(call)?;
            times.push(one.elapsed());
        }
    }
    times.sort();
    Ok(Run {
        load,
        answers,
        times,
    })
}

impl Run {
    fn row(&self, way: &str, count: usize) {
        let at = |q: f64| self.times[((self.times.len() - 1) as f64 * q) as usize];
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        let mean = self.times.iter().sum::<Duration>() / self.times.len() as u32;
        let held = self.answers.iter().filter(|a| !a.is_empty()).count();
        println!(
            "| {way} | {count} | {:.1} | {held}/{} | {:.1} | {:.1} | {:.1} |",
            self.load.as_secs_f64() * 1e3,
            self.answers.len(),
            us(at(0.5)),
            us(at(0.99)),
            us(mean),
        );
    }
}
