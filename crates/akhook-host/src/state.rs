//! `ctx.state`: what rules keep, by scope. `run` lives as long as one
//! event's answer and stays in memory; the others go to a [`Store`].

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use akhook_schema::Event;
use serde::Deserialize;
use serde_json::Value;

/// Where state lives. Keys are opaque; a value of `None` is no value.
pub trait Store: Send + Sync {
    fn get(&self, key: &str) -> Option<Value>;
    fn set(&self, key: &str, value: Option<Value>, ttl: Option<Duration>);
    /// Sets the value only if it is still `expected`, and says whether it did.
    fn cas(
        &self,
        key: &str,
        expected: Option<&Value>,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) -> bool;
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
    fn get(&self, key: &str) -> Option<Value> {
        Self::live(&mut self.0.lock().unwrap(), key)
    }

    fn set(&self, key: &str, value: Option<Value>, ttl: Option<Duration>) {
        Self::put(&mut self.0.lock().unwrap(), key, value, ttl);
    }

    fn cas(
        &self,
        key: &str,
        expected: Option<&Value>,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) -> bool {
        let mut map = self.0.lock().unwrap();
        if Self::live(&mut map, key).as_ref() != expected {
            return false;
        }
        Self::put(&mut map, key, value, ttl);
        true
    }
}

/// One state operation from JS.
#[derive(Deserialize)]
pub struct Op {
    op: Kind,
    scope: Scope,
    key: String,
    #[serde(default)]
    value: Option<Value>,
    #[serde(default)]
    expected: Option<Value>,
    #[serde(default)]
    ttl_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Get,
    Set,
    Cas,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Scope {
    Run,
    Turn,
    Session,
    Project,
    Global,
}

impl Op {
    /// The operation, on `run` (this call's own map) or on the store, with
    /// the key the event puts it under.
    pub fn apply(
        self,
        run: &mut HashMap<String, Value>,
        store: &dyn Store,
        event: &Event,
        turn: &str,
    ) -> Result<Value, String> {
        let ttl = self.ttl_ms.map(Duration::from_millis);
        let scoped = match self.scope {
            Scope::Run => None,
            Scope::Turn => Some(format!("turn:{turn}")),
            Scope::Session => Some(format!(
                "session:{}",
                event
                    .scope
                    .session
                    .as_deref()
                    .ok_or("the event has no session")?
            )),
            Scope::Project => Some(format!("project:{}", event.cwd)),
            Scope::Global => Some("global".to_owned()),
        };
        let Some(scoped) = scoped else {
            return Ok(match self.op {
                Kind::Get => run.get(&self.key).cloned().unwrap_or(Value::Null),
                Kind::Set => {
                    match self.value {
                        Some(value) => run.insert(self.key, value),
                        None => run.remove(&self.key),
                    };
                    Value::Null
                }
                Kind::Cas => {
                    let held = run.get(&self.key) == self.expected.as_ref();
                    if held {
                        match self.value {
                            Some(value) => run.insert(self.key, value),
                            None => run.remove(&self.key),
                        };
                    }
                    Value::Bool(held)
                }
            });
        };
        let key = format!("{scoped}:{}", self.key);
        Ok(match self.op {
            Kind::Get => store.get(&key).unwrap_or(Value::Null),
            Kind::Set => {
                store.set(&key, self.value, ttl);
                Value::Null
            }
            Kind::Cas => Value::Bool(store.cas(&key, self.expected.as_ref(), self.value, ttl)),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use serde_json::json;

    use super::{Memory, Store};

    #[test]
    fn cas_writes_only_over_what_it_expects() {
        let store = Memory::default();
        assert!(store.cas("k", None, Some(json!(1)), None));
        assert!(!store.cas("k", None, Some(json!(2)), None));
        assert!(store.cas("k", Some(&json!(1)), None, None));
        assert_eq!(store.get("k"), None);
    }

    #[test]
    fn values_expire() {
        let store = Memory::default();
        store.set("k", Some(json!("v")), Some(Duration::from_millis(20)));
        assert_eq!(store.get("k"), Some(json!("v")));
        thread::sleep(Duration::from_millis(30));
        assert_eq!(store.get("k"), None);
    }
}
