//! `ctx.state`: what rules keep, by scope. `run` lives as long as one
//! event's answer and stays in memory; the others go to a [`Store`].

use std::time::Duration;

use akhook_schema::Event;
use serde::Deserialize;
use serde_json::{Map, Value};

/// Where state lives, given by whoever runs the host. Keys are opaque; a
/// value of `None` is no value. Hosts in several processes may share one.
pub trait Store: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Value>, String>;
    fn set(&self, key: &str, value: Option<Value>, ttl: Option<Duration>) -> Result<(), String>;
    /// Sets the value only if it is still `expected`, and says whether it did.
    fn cas(
        &self,
        key: &str,
        expected: Option<&Value>,
        value: Option<Value>,
        ttl: Option<Duration>,
    ) -> Result<bool, String>;
}

/// Replaces a value with what `f` makes of it, retrying until no one else
/// wrote in between; gives the new value.
pub fn update(
    store: &dyn Store,
    key: &str,
    f: impl Fn(Option<Value>) -> Value,
) -> Result<Value, String> {
    loop {
        let current = store.get(key)?;
        let next = f(current.clone());
        if store.cas(key, current.as_ref(), Some(next.clone()), None)? {
            return Ok(next);
        }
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
        run: &mut Map<String, Value>,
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
            Kind::Get => store.get(&key)?.unwrap_or(Value::Null),
            Kind::Set => {
                store.set(&key, self.value, ttl)?;
                Value::Null
            }
            Kind::Cas => Value::Bool(store.cas(&key, self.expected.as_ref(), self.value, ttl)?),
        })
    }
}
