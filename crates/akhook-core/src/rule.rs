//! Rules and how a rule set answers an event.

use std::collections::HashSet;

use akhook_cond::{Compiled, Cond, Matchers};
use akhook_schema::{Answer, Decision, Event, Hit, Kind};
use garde::Validate;
use serde::{Deserialize, Serialize};

use crate::fields::EventFields;

/// A rule: on an event, when its condition holds, then an outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(context(Matchers))]
pub struct Rule {
    #[garde(custom(not_blank))]
    pub id: String,
    #[garde(skip)]
    pub on: Kind,
    /// Without one, the rule holds on every `on` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(custom(compiles))]
    pub when: Option<Cond>,
    #[garde(custom(fits(self.on)))]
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

impl Outcome {
    fn decision(&self) -> Option<Decision> {
        match self {
            Self::Deny(_) => Some(Decision::Deny),
            Self::Ask(_) => Some(Decision::Ask),
            Self::Allow => Some(Decision::Allow),
            Self::Context(_) => None,
        }
    }

    fn reason(&self) -> Option<&str> {
        match self {
            Self::Deny(text) | Self::Ask(text) => Some(text),
            Self::Allow | Self::Context(_) => None,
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

fn not_blank(value: &str, _: &Matchers) -> garde::Result {
    blank(value)
}

fn blank(value: &str) -> garde::Result {
    if value.trim().is_empty() {
        return Err(garde::Error::new("must not be blank"));
    }
    Ok(())
}

fn compiles(when: &Option<Cond>, matchers: &Matchers) -> garde::Result {
    match when {
        Some(when) => when
            .compile(&EventFields, matchers)
            .map(drop)
            .map_err(|error| garde::Error::new(error.to_string())),
        None => Ok(()),
    }
}

fn fits(on: Kind) -> impl FnOnce(&Outcome, &Matchers) -> garde::Result {
    move |then, _| {
        if !then.fits(on) {
            let on = serde_json::to_value(on).expect("kinds serialize");
            return Err(garde::Error::new(format!(
                "{} means nothing on {on}",
                then.name()
            )));
        }
        match then {
            Outcome::Deny(text) | Outcome::Ask(text) | Outcome::Context(text) => blank(text),
            Outcome::Allow => Ok(()),
        }
    }
}

/// The rules of a set, checked together.
#[derive(Validate)]
#[garde(context(Matchers))]
struct Rules<'a> {
    #[garde(dive, custom(unique_ids))]
    rules: &'a [Rule],
}

fn unique_ids(rules: &[Rule], _: &Matchers) -> garde::Result {
    let mut ids = HashSet::new();
    match rules.iter().find(|rule| !ids.insert(rule.id.as_str())) {
        Some(rule) => Err(garde::Error::new(format!(
            "two rules are called {:?}",
            rule.id
        ))),
        None => Ok(()),
    }
}

/// Rules, compiled, in order.
#[derive(Debug, Clone)]
pub struct RuleSet {
    rules: Vec<(Rule, Option<Compiled>)>,
}

impl RuleSet {
    /// The rules, checked: every problem is in the report, by where it is.
    /// `matchers` are the tests the rules' conditions may run.
    pub fn new(rules: Vec<Rule>, matchers: &Matchers) -> Result<Self, garde::Report> {
        Rules { rules: &rules }.validate_with(matchers)?;
        let rules = rules
            .into_iter()
            .map(|rule| {
                let when = rule.when.as_ref().map(|when| {
                    when.compile(&EventFields, matchers)
                        .expect("validated rules compile")
                });
                (rule, when)
            })
            .collect();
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
                    hits.push(Hit {
                        rule: rule.id.clone(),
                        decision,
                        reason: outcome.reason().map(str::to_owned),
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
