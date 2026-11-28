//! akhook's rules in JavaScript, run by Xmas.JS: a config module loaded into
//! a realm, and what it left in JS (`then` functions, matchers) called with
//! the contract's data, as JSON.

use std::path::Path;

use akhook_cond::Call;
use akhook_core::{Outcome, Rule};
use akhook_schema::Event;
use quickjs_oxide::engine::api::core::Value;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Map;
use xmas_runtime::{driver::Driver, entry, host::Host};

/// What a config gives: its rules as data, and the matchers it wrote in JS.
#[derive(Debug, Deserialize)]
pub struct Loaded {
    pub rules: Vec<Rule>,
    pub matchers: Vec<String>,
}

/// One realm with a config loaded.
pub struct Js {
    driver: Driver,
}

impl Js {
    pub fn load(config: &Path) -> Result<(Self, Loaded), String> {
        let path = config
            .canonicalize()
            .map_err(|e| format!("{}: {e}", config.display()))?;
        let mut driver = entry::realm(Host::new(), "")?;
        entry::evaluate_file(&mut driver, &path)?;
        let mut js = Self { driver };
        let loaded = js.call("__akhook.load(__xmas_entry.default)")?;
        Ok((js, loaded))
    }

    /// The outcomes of a rule's `then` function.
    pub fn then(
        &mut self,
        rule: &str,
        event: &Event,
        matches: &[Map<String, serde_json::Value>],
    ) -> Result<Vec<Outcome>, String> {
        self.call(&format!(
            "__akhook.then({}, {}, {})",
            json(&rule),
            json(event),
            json(&matches)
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
        self.driver.run_until_idle_blocking()?;
        let Value::String(out) = self.driver.eval("globalThis.__akhook_out")? else {
            return Err(format!("{expression} did not settle"));
        };
        match serde_json::from_str(&out.to_utf8_lossy()).map_err(|e| e.to_string())? {
            Settled::Ok(value) => serde_json::from_value(value).map_err(|e| e.to_string()),
            Settled::Err(error) => Err(error),
        }
    }
}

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
