//! A host: one agent's hook calls, answered by the rules of one config.
//!
//! It receives a call through the agent's adapter, runs the matchers written
//! in JS that the event needs, finds the rules that hold, takes each one's
//! outcome (calling its `then` in JS when it has one), merges them and has
//! the call reply. What JS asks of it meanwhile is in [`calls`].

mod calls;
mod exec;
mod state;

use std::{path::Path, sync::Arc};

use akhook_agent::{Agent, Output};
use akhook_core::{Outcome, RuleSet, Then, merge};
use akhook_js::Pool;
use akhook_schema::Moment;

use calls::Calls;
pub use state::{Memory, Store};

pub struct Host<A> {
    agent: A,
    rules: RuleSet,
    js: Pool,
    calls: Arc<Calls>,
}

/// How many realms a host keeps: one per core, four at most.
fn realms() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

impl<A: Agent> Host<A> {
    /// With state in this process's memory.
    pub fn load(agent: A, config: &Path) -> Result<Self, String> {
        Self::load_with(agent, config, Arc::new(Memory::default()))
    }

    pub fn load_with(agent: A, config: &Path, store: Arc<dyn Store>) -> Result<Self, String> {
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
            agent,
            rules,
            js,
            calls,
        })
    }

    /// Answers one hook call. Calls can be answered at once from several
    /// threads.
    pub fn hook(&self, hook: &str, stdin: &str) -> Result<Output, String> {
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
