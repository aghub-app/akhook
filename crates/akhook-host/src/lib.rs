//! A host: one agent's hook calls, answered by the rules of one config.
//!
//! It receives a call through the agent's adapter, runs the matchers written
//! in JS that the event needs, finds the rules that hold, takes each one's
//! outcome (calling its `then` in JS when it has one), merges them and has
//! the call reply.

mod exec;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use akhook_agent::{Agent, Output};
use akhook_core::{Outcome, RuleSet, Then, merge};
use akhook_js::Js;
use akhook_schema::{Event, Moment};
use serde_json::Value;

pub struct Host<A> {
    agent: A,
    rules: RuleSet,
    js: Js,
    calls: Arc<Calls>,
}

/// The events of the `then` calls under way, by the name JS knows a call by.
#[derive(Default)]
struct Calls {
    events: Mutex<HashMap<String, Event>>,
    next: AtomicU64,
}

impl Calls {
    fn open(&self, event: &Event) -> String {
        let name = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        self.events
            .lock()
            .unwrap()
            .insert(name.clone(), event.clone());
        name
    }

    fn close(&self, name: &str) {
        self.events.lock().unwrap().remove(name);
    }

    fn event(&self, args: &Value) -> Result<Event, String> {
        let name = args["call"].as_str().ok_or("no call")?;
        self.events
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .ok_or_else(|| format!("no call {name} under way"))
    }

    /// What JS asks of the host during a call.
    fn serve(&self, op: &str, args: Value) -> Result<Value, String> {
        let event = self.event(&args)?;
        match op {
            "exec" => {
                let exec = serde_json::from_value(args).map_err(|e| e.to_string())?;
                exec::run(exec, &event.cwd)
            }
            _ => Err(format!("the host does no {op}")),
        }
    }
}

impl<A: Agent> Host<A> {
    pub fn load(agent: A, config: &Path) -> Result<Self, String> {
        let calls = Arc::<Calls>::default();
        let serving = calls.clone();
        let (js, loaded) = Js::load(config, Box::new(move |op, args| serving.serve(op, args)))?;
        let matchers = loaded
            .matchers
            .into_iter()
            .fold(akhook_std::matchers(), |m, name| m.with_external(name));
        let rules = RuleSet::new(loaded.rules, &matchers).map_err(|report| report.to_string())?;
        Ok(Self {
            agent,
            rules,
            js,
            calls,
        })
    }

    pub fn hook(&mut self, hook: &str, stdin: &str) -> Result<Output, String> {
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
        let name = self.calls.open(event);
        for matched in self.rules.matching(event, &results) {
            let id = &matched.rule.id;
            match &matched.rule.then {
                Then::Outcome(outcome) => outcomes.push((id.clone(), outcome.clone())),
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
        self.calls.close(&name);
        let mut output = call.reply(&merge(outcomes));
        output.diagnostics.extend(diagnostics);
        Ok(output)
    }
}
