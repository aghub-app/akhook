//! Runs the examples: the place that picks an agent's adapter by name,
//! loads a host with a config and a store, and answers each case's hook
//! call. `cargo run -p akhook-examples -- examples/state [--update]`, and
//! the tests, go through it.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use akhook_agent::{Agent, Output};
use akhook_claude_code::ClaudeCode;
use akhook_codex::Codex;
use akhook_host::{Host, Store};
use akhook_opencode::OpenCode;
use serde_json::Value;

/// The adapter an agent's name picks.
pub fn agent(name: &str) -> Result<Box<dyn Agent>, String> {
    Ok(match name {
        "claude-code" => Box::new(ClaudeCode),
        "codex" => Box::new(Codex),
        "opencode" => Box::new(OpenCode),
        other => return Err(format!("no adapter {other:?}")),
    })
}

/// How many realms an example's host keeps: one per core, four at most.
/// Cases are answered one after another, and examples/parallel at once.
pub fn realms() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

/// A host for the example's config, its state in memory.
pub fn host(agent: Box<dyn Agent>, dir: &Path) -> Result<Host<Box<dyn Agent>>, String> {
    Host::load(
        agent,
        &dir.join("akhook.config.js"),
        Arc::new(Memory::default()),
        realms(),
    )
    .map(|(host, _)| host)
}

/// One case run: where it is, the case, and the output its call got.
pub struct Ran {
    pub path: std::path::PathBuf,
    pub case: Value,
    pub output: Output,
}

/// Runs an example's cases in name order, on one host per agent (a case's
/// `"agent"`, Claude Code when it names none): later cases see earlier ones'
/// state. `{{example}}` in an input is the example's directory.
pub fn cases(dir: &Path) -> Result<Vec<Ran>, String> {
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<_> = fs::read_dir(dir.join("cases"))
        .map_err(|e| e.to_string())?
        .map(|entry| entry.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    paths.sort();
    let mut hosts = BTreeMap::new();
    let mut ran = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let case: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = case["agent"].as_str().unwrap_or("claude-code").to_owned();
        if !hosts.contains_key(&name) {
            hosts.insert(name.clone(), host(agent(&name)?, &dir)?);
        }
        let host = &hosts[&name];
        let input = case["input"]
            .to_string()
            .replace("{{example}}", &dir.display().to_string());
        let answered = host.hook(case["hook"].as_str().unwrap_or_default(), &input)?;
        // Background functions run right after their call, so cases stay
        // deterministic.
        for job in answered.background {
            host.background(job)?;
        }
        ran.push(Ran {
            path,
            case,
            output: answered.output,
        });
    }
    Ok(ran)
}

/// A store in this process's memory.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<String, (Value, Option<Instant>)>>);

impl Memory {
    fn live(map: &mut HashMap<String, (Value, Option<Instant>)>, key: &str) -> Option<Value> {
        match map.get(key) {
            Some((_, Some(expiry))) if *expiry <= Instant::now() => {
                map.remove(key);
                None
            }
            entry => entry.map(|(value, _)| value.clone()),
        }
    }

    fn put(
        map: &mut HashMap<String, (Value, Option<Instant>)>,
        key: &str,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) {
        match value {
            Some(value) => {
                map.insert(key.to_owned(), (value, ttl.map(|ttl| Instant::now() + ttl)));
            }
            None => {
                map.remove(key);
            }
        }
    }
}

impl Store for Memory {
    fn get(&self, key: &str) -> Result<Option<Value>, String> {
        Ok(Self::live(&mut self.0.lock().unwrap(), key))
    }

    fn set(&self, key: &str, value: Option<Value>, ttl: Option<Duration>) -> Result<(), String> {
        Self::put(&mut self.0.lock().unwrap(), key, value, ttl);
        Ok(())
    }

    fn cas(
        &self,
        key: &str,
        expected: Option<&Value>,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) -> Result<bool, String> {
        let mut map = self.0.lock().unwrap();
        if Self::live(&mut map, key).as_ref() != expected {
            return Ok(false);
        }
        Self::put(&mut map, key, value, ttl);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use serde_json::json;

    use akhook_host::Store;

    use super::Memory;

    #[test]
    fn cas_writes_only_over_what_it_expects() {
        let store = Memory::default();
        assert!(store.cas("k", None, Some(json!(1)), None).unwrap());
        assert!(!store.cas("k", None, Some(json!(2)), None).unwrap());
        assert!(store.cas("k", Some(&json!(1)), None, None).unwrap());
        assert_eq!(store.get("k").unwrap(), None);
    }

    #[test]
    fn values_expire() {
        let store = Memory::default();
        store
            .set("k", Some(json!("v")), Some(Duration::from_millis(20)))
            .unwrap();
        assert_eq!(store.get("k").unwrap(), Some(json!("v")));
        thread::sleep(Duration::from_millis(30));
        assert_eq!(store.get("k").unwrap(), None);
    }
}
