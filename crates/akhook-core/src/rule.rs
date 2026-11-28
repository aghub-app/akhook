//! Rules and how a rule set answers an event.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{
    cond::{Compiled, Cond, CondError},
    event::{Event, EventSchema, Kind},
};

/// A rule: on an event, when its condition holds, then an outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub on: Kind,
    /// Without one, the rule holds on every `on` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Cond>,
    pub then: Outcome,
}

/// What a rule wants done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    /// Refuse: the tool call does not run, the prompt is not sent, the
    /// agent does not stop. The text is the reason.
    Deny(String),
    /// Have the user decide the tool call. The text is the reason.
    Ask(String),
    /// Let the tool call run without the agent's own permission prompt.
    /// It overrides no other rule's deny or ask.
    Allow,
    /// Tell the model this.
    Context(String),
}

/// Decisions from the most permissive: the strictest one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

impl Outcome {
    fn decision(&self) -> Option<Decision> {
        match self {
            Self::Deny(_) => Some(Decision::Deny),
            Self::Ask(_) => Some(Decision::Ask),
            Self::Allow => Some(Decision::Allow),
            Self::Context(_) => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Deny(_) => "deny",
            Self::Ask(_) => "ask",
            Self::Allow => "allow",
            Self::Context(_) => "context",
        }
    }

    /// Whether the outcome means anything on the event.
    fn fits(&self, kind: Kind) -> bool {
        use Kind::*;
        match self {
            Self::Deny(_) => matches!(
                kind,
                ToolBefore | ToolAfter | Permission | Prompt | Stop | SubagentStop
            ),
            Self::Ask(_) => kind == ToolBefore,
            Self::Allow => matches!(kind, ToolBefore | Permission),
            Self::Context(_) => !matches!(kind, SessionEnd | CompactAfter | Notification),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum RuleError {
    #[error("rule id must not be blank")]
    BlankId,
    #[error("two rules are called {0:?}")]
    DuplicateId(String),
    #[error("rule {id:?}: {outcome} means nothing on {kind:?}")]
    OutcomeMisfits {
        id: String,
        outcome: &'static str,
        kind: Kind,
    },
    #[error("rule {id:?}: {error}")]
    Cond { id: String, error: CondError },
}

/// A rule that held, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub rule: String,
    pub decision: Decision,
    pub reason: Option<String>,
}

/// A rule set's answer to an event.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Answer {
    /// The strictest decision of the rules that held; none when no rule
    /// decided.
    pub decision: Option<Decision>,
    /// The rules behind the decision, in rule order.
    pub hits: Vec<Hit>,
    /// Context for the model, in rule order.
    pub context: Vec<String>,
}

/// Rules, compiled, in order.
#[derive(Debug, Clone)]
pub struct RuleSet {
    rules: Vec<(Rule, Option<Compiled>)>,
}

impl RuleSet {
    pub fn new(rules: Vec<Rule>) -> Result<Self, RuleError> {
        let mut ids = HashSet::new();
        let rules = rules
            .into_iter()
            .map(|rule| {
                if rule.id.trim().is_empty() {
                    return Err(RuleError::BlankId);
                }
                if !ids.insert(rule.id.clone()) {
                    return Err(RuleError::DuplicateId(rule.id));
                }
                if !rule.then.fits(rule.on) {
                    return Err(RuleError::OutcomeMisfits {
                        id: rule.id,
                        outcome: rule.then.name(),
                        kind: rule.on,
                    });
                }
                let compiled = rule
                    .when
                    .as_ref()
                    .map(|when| when.compile(&EventSchema))
                    .transpose()
                    .map_err(|error| RuleError::Cond {
                        id: rule.id.clone(),
                        error,
                    })?;
                Ok((rule, compiled))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { rules })
    }

    pub fn answer(&self, event: &Event) -> Answer {
        let value = serde_json::to_value(event).expect("events serialize");
        let mut answer = Answer::default();
        let mut hits = Vec::new();
        for (rule, when) in &self.rules {
            if rule.on != event.kind {
                continue;
            }
            let holds = when.as_ref().is_none_or(|when| when.holds(&value));
            if !holds {
                continue;
            }
            match &rule.then {
                Outcome::Context(text) => answer.context.push(text.clone()),
                outcome => {
                    let decision = outcome.decision().expect("only context decides nothing");
                    let reason = match outcome {
                        Outcome::Deny(reason) | Outcome::Ask(reason) => Some(reason.clone()),
                        _ => None,
                    };
                    hits.push(Hit {
                        rule: rule.id.clone(),
                        decision,
                        reason,
                    });
                }
            }
        }
        answer.decision = hits.iter().map(|hit| hit.decision).max();
        answer.hits = hits
            .into_iter()
            .filter(|hit| Some(hit.decision) == answer.decision)
            .collect();
        answer
    }
}
