//! A host: one agent's hook calls, answered by the rules of one config.
//!
//! It receives a call through the agent's adapter, runs the matchers written
//! in JS that the event needs, finds the rules that hold, takes each one's
//! outcome (calling its `then` in JS when it has one), merges them and has
//! the call reply.

use std::path::Path;

use akhook_agent::{Agent, Output};
use akhook_core::{Outcome, RuleSet, Then, merge};
use akhook_js::Js;
use akhook_schema::Moment;

pub struct Host<A> {
    agent: A,
    rules: RuleSet,
    js: Js,
}

impl<A: Agent> Host<A> {
    pub fn load(agent: A, config: &Path) -> Result<Self, String> {
        let (js, loaded) = Js::load(config)?;
        let matchers = loaded
            .matchers
            .into_iter()
            .fold(akhook_std::matchers(), |m, name| m.with_external(name));
        let rules = RuleSet::new(loaded.rules, &matchers).map_err(|report| report.to_string())?;
        Ok(Self { agent, rules, js })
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
        for matched in self.rules.matching(event, &results) {
            let id = &matched.rule.id;
            match &matched.rule.then {
                Then::Outcome(outcome) => outcomes.push((id.clone(), outcome.clone())),
                Then::Js(_) => match self.js.then(id, event, &matched.matches) {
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
        let mut output = call.reply(&merge(outcomes));
        output.diagnostics.extend(diagnostics);
        Ok(output)
    }
}
