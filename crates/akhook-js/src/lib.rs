//! akhook's rules in JavaScript, run by Xmas.JS: a config module loaded into
//! a realm, and what it left in JS (`then` functions, matchers) called with
//! the contract's data, as JSON. What JS asks of the host (`ctx.exec`,
//! `ctx.state`) goes through one function the host gives: [`HostFn`].
//! A realm stays on its thread; [`Pool`] keeps several, one per thread.

mod pool;

pub use pool::Pool;

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use akhook_cond::Call;
use akhook_core::{Outcome, Rule};
use akhook_schema::Event;
use quickjs_oxide::engine::api::core::{RuntimeError, Scope, Value};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Map;
use xmas_runtime::{driver::Driver, entry, host::Host};

/// What a config gives: its rules as data, the matchers it wrote in JS, and
/// the modules it was loaded from: the config and all it imports, each by
/// its file's path (its URL, for one that was fetched). It is plain data: a
/// realm that loads the same modules gives the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loaded {
    pub rules: Vec<Rule>,
    pub matchers: Vec<String>,
    #[serde(default)]
    pub modules: Vec<String>,
}

/// What JS asks of the host: an operation (`exec`, `state`) and its
/// arguments, answered with a value or an error.
pub type HostFn =
    dyn Fn(&str, serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync;

/// One realm with a config loaded.
pub struct Js {
    driver: Driver,
}

impl Js {
    pub fn load(config: &Path, host: std::sync::Arc<HostFn>) -> Result<(Self, Loaded), String> {
        let path = config
            .canonicalize()
            .map_err(|e| format!("{}: {e}", config.display()))?;
        let mut driver = entry::realm(Host::new(), "")?;
        install(&mut driver, host)?;
        entry::evaluate_file(&mut driver, &path)?;
        let mut js = Self { driver };
        let mut loaded: Loaded = js.call("__akhook.load(__xmas_entry.default)")?;
        let modules = js.driver.host.modules.all();
        loaded.modules = modules.iter().map(|m| m.path.clone()).collect();
        Ok((js, loaded))
    }

    /// The outcomes of a rule's `then` function. `call` names this call in
    /// what it asks of the host.
    pub fn then(
        &mut self,
        rule: &str,
        event: &Event,
        matches: &[Map<String, serde_json::Value>],
        call: &str,
    ) -> Result<Vec<Outcome>, String> {
        self.call(&format!(
            "__akhook.then({}, {}, {}, {})",
            json(&rule),
            json(event),
            json(&matches),
            json(&call)
        ))
    }

    /// Whether a matcher written in JS holds.
    pub fn matcher(&mut self, call: &Call) -> Result<bool, String> {
        self.call(&format!(
            "__akhook.matcher({}, {}, {})",
            json(&call.test),
            json(&call.value),
            json(&call.args)
        ))
    }

    /// Evaluates the expression, awaits it, and reads what it settles to.
    fn call<T: DeserializeOwned>(&mut self, expression: &str) -> Result<T, String> {
        self.driver.eval(&format!(
            "globalThis.__akhook_out = undefined;
             Promise.resolve().then(() => {expression}).then(
               (ok) => {{ globalThis.__akhook_out = JSON.stringify({{ ok: ok ?? null }}) }},
               (e) => {{ globalThis.__akhook_out = JSON.stringify({{ err: String((e && e.stack) || e) }}) }})"
        ))?;
        let out = self.settle()?;
        match serde_json::from_str(&out).map_err(|e| e.to_string())? {
            Settled::Ok(value) => serde_json::from_value(value).map_err(|e| e.to_string()),
            Settled::Err(error) => Err(error),
        }
    }
}

/// `__akhook_host(op, args)`: JSON in, `{"ok": ...}` or `{"err": ...}` out.
fn install(driver: &mut Driver, host: std::sync::Arc<HostFn>) -> Result<(), String> {
    let global = driver
        .context()
        .global_object()
        .map_err(|e| format!("global: {e}"))?;
    driver
        .context()
        .define_function(
            &global,
            "__akhook_host",
            2,
            move |_: &mut Scope<'_>, op: String, args: String| -> Result<String, RuntimeError> {
                let settled = serde_json::from_str(&args)
                    .map_err(|e| e.to_string())
                    .and_then(|args| host(&op, args));
                Ok(match settled {
                    Ok(value) => json(&serde_json::json!({ "ok": value })),
                    Err(error) => json(&serde_json::json!({ "err": error })),
                })
            },
        )
        .map_err(|e| format!("install __akhook_host: {e}"))?;
    Ok(())
}

impl Js {
    /// Turns the realm until the call's promise settles, and no longer:
    /// timers and work the call left behind keep for later turns.
    fn settle(&mut self) -> Result<String, String> {
        loop {
            if let Value::String(out) = self.driver.eval("globalThis.__akhook_out")? {
                return Ok(out.to_utf8_lossy());
            }
            let slice = self.driver.slice()?;
            if self.driver.pending_jobs()?
                || slice.jobs + slice.settled as u64 + slice.timers as u64 > 0
            {
                continue;
            }
            let host = &self.driver.host;
            let until_timer = host
                .timers
                .next_deadline()
                .map(|when| when.saturating_duration_since(Instant::now()));
            match until_timer {
                // Host work (a child process, a file) reports back first.
                Some(wait) if host.pending.outstanding() > 0 => thread::sleep(wait.min(TICK)),
                None if host.pending.outstanding() > 0 => host.pending.wait_blocking(),
                Some(wait) => thread::sleep(wait),
                None => return Err("the call can never settle: nothing is left to run".into()),
            }
        }
    }
}

/// How long to wait at most while both a timer and host work are pending.
const TICK: Duration = Duration::from_millis(1);

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Settled {
    Ok(serde_json::Value),
    Err(String),
}

/// A value as a JS expression: JSON is one.
fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("contract data serializes")
}
