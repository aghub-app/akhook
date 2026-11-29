//! A host: one agent's hook calls, answered by the rules of one config.
//!
//! It receives a call through the agent's adapter, runs the matchers written
//! in JS that the event needs, finds the rules that hold, takes each one's
//! outcome (calling its `then` in JS when it has one), merges them and has
//! the call reply. What JS asks of it meanwhile is in [`calls`]. It keeps
//! nothing between calls but what is in the [`Store`] it is given, and runs
//! nothing after a call: functions that run in the background come back as
//! [`Job`]s for whoever runs the host to run, with [`Host::background`].

mod calls;
mod state;

use std::{path::Path, sync::Arc};

use akhook_agent::{Agent, Output};
use akhook_core::{Outcome, RuleSet, Then, merge};
use akhook_js::Pool;
use akhook_schema::{Capabilities, Event, Moment};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use calls::Calls;
pub use state::{Store, update as state_update};

pub struct Host<A> {
    agent: A,
    capabilities: Capabilities,
    rules: RuleSet,
    js: Pool,
    calls: Arc<Calls>,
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

/// How many realms a host keeps: one per core, four at most.
fn realms() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

/// Where what a session's background functions returned waits for its next
/// event that takes context.
fn waiting(session: &str) -> String {
    format!("akhook:background:{session}")
}

impl<A: Agent> Host<A> {
    /// A host for the config, keeping state in `store`.
    pub fn load(agent: A, config: &Path, store: Arc<dyn Store>) -> Result<Self, String> {
        let calls = Arc::new(Calls::new(store));
        let serving = calls.clone();
        let (js, loaded) = Pool::load(
            config,
            realms(),
            Arc::new(move |op, args| serving.serve(op, args)),
        )?;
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
            .map(|c| self.js.matcher(&c).map(|held| (c, held)))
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
                Then::Js(_) => match self.js.then(id, event, &matched.matches, &name) {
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
        let result = self.js.then(&rule, &event, &matches, &name);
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
