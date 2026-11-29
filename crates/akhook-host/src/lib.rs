//! A host: one agent's hook calls, answered by the rules of one config.
//!
//! It receives a call through the agent's adapter, runs the matchers written
//! in JS that the event needs, finds the rules that hold, takes each one's
//! outcome (calling its `then` in JS when it has one), merges them and has
//! the call reply. What JS asks of it meanwhile is in [`calls`]. A host
//! made [`with`](Host::with) what its config loaded before starts its realms
//! at the first call that needs JS, and never for calls that need none. It keeps
//! nothing between calls but what is in the [`Store`] it is given, and runs
//! nothing after a call: functions that run in the background come back as
//! [`Job`]s for whoever runs the host to run, with [`Host::background`].

mod calls;
mod state;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use akhook_agent::{Agent, Output};
use akhook_core::{Outcome, RuleSet, Then, merge};
pub use akhook_js::Loaded;
use akhook_js::{HostFn, Pool};
use akhook_schema::{Capabilities, Event, Moment};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use calls::Calls;
pub use state::{Store, update as state_update};

pub struct Host<A> {
    agent: A,
    capabilities: Capabilities,
    rules: RuleSet,
    js: Realms,
    calls: Arc<Calls>,
}

/// A host's realms, each with the config loaded: started at the first call
/// that needs JS, unless the host started them to load the config.
struct Realms {
    config: PathBuf,
    size: usize,
    serve: Arc<HostFn>,
    pool: OnceLock<Result<Pool, String>>,
}

impl Realms {
    fn new(config: &Path, size: usize, calls: Arc<Calls>) -> Self {
        Self {
            config: config.to_owned(),
            size,
            serve: Arc::new(move |op, args| calls.serve(op, args)),
            pool: OnceLock::new(),
        }
    }

    /// Starts the realms now, and gives what the config loads.
    fn load(&self) -> Result<Loaded, String> {
        let (pool, loaded) = Pool::load(&self.config, self.size, self.serve.clone())?;
        let _ = self.pool.set(Ok(pool));
        Ok(loaded)
    }

    fn pool(&self) -> Result<&Pool, String> {
        self.pool
            .get_or_init(|| {
                Pool::load(&self.config, self.size, self.serve.clone()).map(|(pool, _)| pool)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// A call's output, and the functions to run in the background after it.
pub struct Answered {
    pub output: Output,
    pub background: Vec<Job>,
}

/// A rule's function to run after its answer: the event, the elements the
/// rule held with, and the answer's turn and `run` state as it ended.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub rule: String,
    pub event: Event,
    pub matches: Vec<Map<String, Value>>,
    pub turn: String,
    pub run: Map<String, Value>,
}

/// Where what a session's background functions returned waits for its next
/// event that takes context.
fn waiting(session: &str) -> String {
    format!("akhook:background:{session}")
}

impl<A: Agent> Host<A> {
    /// A host for the config, keeping state in `store` and running JS in
    /// `realms` realms: as many calls are in JS at once. It starts them to
    /// load the config, and gives what the config loaded, for whoever runs
    /// the host to keep for [`with`](Self::with).
    pub fn load(
        agent: A,
        config: &Path,
        store: Arc<dyn Store>,
        realms: usize,
    ) -> Result<(Self, Loaded), String> {
        let calls = Arc::new(Calls::new(store));
        let js = Realms::new(config, realms, calls.clone());
        let loaded = js.load()?;
        Ok((Self::new(agent, loaded.clone(), js, calls)?, loaded))
    }

    /// A host for a config that was loaded before: `loaded` is what
    /// [`load`](Self::load) gave for it, and still holds. It starts no realm
    /// until a call needs JS: a rule that holds and whose `then` is a
    /// function, or a `when` with a matcher written in JS.
    pub fn with(
        agent: A,
        config: &Path,
        loaded: Loaded,
        store: Arc<dyn Store>,
        realms: usize,
    ) -> Result<Self, String> {
        let calls = Arc::new(Calls::new(store));
        let js = Realms::new(config, realms, calls.clone());
        Self::new(agent, loaded, js, calls)
    }

    /// Whether its realms have started.
    pub fn started(&self) -> bool {
        self.js.pool.get().is_some()
    }

    fn new(agent: A, loaded: Loaded, js: Realms, calls: Arc<Calls>) -> Result<Self, String> {
        let matchers = loaded
            .matchers
            .into_iter()
            .fold(akhook_std::matchers(), |m, name| m.with_external(name));
        let rules = RuleSet::new(loaded.rules, &matchers).map_err(|report| report.to_string())?;
        Ok(Self {
            capabilities: agent.capabilities(),
            agent,
            rules,
            js,
            calls,
        })
    }

    /// Answers one hook call. Calls can be answered at once from several
    /// threads.
    pub fn hook(&self, hook: &str, stdin: &str) -> Result<Answered, String> {
        let call = self.agent.receive(hook, stdin).map_err(|e| e.to_string())?;
        let event = call.event();
        let results = self
            .rules
            .calls(event)
            .into_iter()
            .map(|c| self.js.pool()?.matcher(&c).map(|held| (c, held)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut outcomes = Vec::new();
        let mut diagnostics = Vec::new();
        if self
            .capabilities
            .0
            .get(&event.on)
            .is_some_and(|e| e.context)
        {
            self.waited(event, &mut outcomes, &mut diagnostics)?;
        }
        let name = self.calls.open(event)?;
        let mut later = Vec::new();
        for matched in self.rules.matching(event, &results) {
            let id = &matched.rule.id;
            match &matched.rule.then {
                Then::Outcome(outcome) => outcomes.push((id.clone(), outcome.clone())),
                Then::Js(_) if matched.rule.background => later.push((id.clone(), matched.matches)),
                Then::Js(_) => match self.then(id, event, &matched.matches, &name) {
                    Ok(theirs) => outcomes.extend(theirs.into_iter().map(|o| (id.clone(), o))),
                    Err(error) => {
                        diagnostics.push(format!("akhook [{id}] failed: {error}"));
                        // A tool call a rule could not check does not run.
                        if event.on == Moment::ToolBefore {
                            outcomes.push((id.clone(), Outcome::Deny("the rule failed".into())));
                        }
                    }
                },
            }
        }
        let (turn, run) = self.calls.close(&name);
        let background = later
            .into_iter()
            .map(|(rule, matches)| Job {
                rule,
                event: event.clone(),
                matches,
                turn: turn.clone(),
                run: run.clone(),
            })
            .collect();
        let mut output = call.reply(&merge(outcomes));
        output.diagnostics.extend(diagnostics);
        Ok(Answered { output, background })
    }

    /// Runs a rule's function after its answer. What it returns is context
    /// for the session's next event that takes it; any other outcome is
    /// dropped with a diagnostic, given then too.
    pub fn background(&self, job: Job) -> Result<(), String> {
        let Job {
            rule,
            event,
            matches,
            turn,
            run,
        } = job;
        let name = self.calls.resume(event.clone(), turn, run);
        let result = self.then(&rule, &event, &matches, &name);
        self.calls.close(&name);
        let done: Vec<Value> = match result {
            Ok(outcomes) => outcomes
                .into_iter()
                .map(|outcome| match outcome {
                    Outcome::Context(text) => json!({ "rule": rule, "context": text }),
                    _ => json!({ "diagnostic": format!("akhook [{rule}] runs in the background: only its context is kept") }),
                })
                .collect(),
            Err(error) => vec![json!({ "diagnostic": format!("akhook [{rule}] failed: {error}") })],
        };
        let key = waiting(event.scope.session.as_deref().unwrap_or_default());
        state::update(self.calls.store.as_ref(), &key, |current| {
            let mut all = current
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            all.extend(done.iter().cloned());
            Value::Array(all)
        })?;
        Ok(())
    }

    /// A rule's `then`, called in a realm.
    fn then(
        &self,
        rule: &str,
        event: &Event,
        matches: &[Map<String, Value>],
        call: &str,
    ) -> Result<Vec<Outcome>, String> {
        self.js.pool()?.then(rule, event, matches, call)
    }

    /// Takes what the session's background functions left.
    fn waited(
        &self,
        event: &Event,
        outcomes: &mut Vec<(String, Outcome)>,
        diagnostics: &mut Vec<String>,
    ) -> Result<(), String> {
        let store = self.calls.store.as_ref();
        let key = waiting(event.scope.session.as_deref().unwrap_or_default());
        let taken = loop {
            let current = store.get(&key)?;
            if current.is_none() || store.cas(&key, current.as_ref(), None, None)? {
                break current;
            }
        };
        for done in taken
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
        {
            match (done["context"].as_str(), done["diagnostic"].as_str()) {
                (Some(text), _) => {
                    let rule = done["rule"].as_str().unwrap_or_default().to_owned();
                    outcomes.push((rule, Outcome::Context(text.to_owned())));
                }
                (_, Some(text)) => diagnostics.push(text.to_owned()),
                _ => {}
            }
        }
        Ok(())
    }
}
