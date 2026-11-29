//! Rules and how a rule set answers an event.

use std::collections::HashSet;

use akhook_cond::{Call, Compiled, Cond, Matchers};
use akhook_schema::{Answer, Decision, Event, Hit, Moment};
use garde::Validate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::fields::{EventFields, element};

/// A rule: on an event, when its condition holds, then an outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS, Validate)]
#[ts(export, optional_fields)]
#[serde(deny_unknown_fields)]
#[garde(context(Matchers))]
pub struct Rule {
    #[garde(custom(not_blank))]
    pub id: String,
    #[garde(skip)]
    pub on: Moment,
    /// Without one, the rule holds on every `on` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(custom(compiles))]
    pub when: Option<Cond>,
    #[garde(custom(fits(self.on)))]
    pub then: Then,
    /// The rule's function runs without holding the hook up; what it
    /// returns is context, given with the session's next event.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[garde(custom(in_background(&self.then)))]
    #[ts(as = "Option<bool>", optional)]
    pub background: bool,
}

fn in_background(then: &Then) -> impl FnOnce(&bool, &Matchers) -> garde::Result + '_ {
    move |background, _| match (background, then) {
        (true, Then::Outcome(_)) => {
            Err(garde::Error::new("only a function runs in the background"))
        }
        _ => Ok(()),
    }
}

/// What a rule does when it holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(untagged)]
pub enum Then {
    /// This outcome.
    Outcome(Outcome),
    /// What the rule's function in JS returns: `"js"`.
    Js(Js),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub enum Js {
    #[serde(rename = "js")]
    Js,
}

/// What a rule wants done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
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
    /// Put this in place of what the event is about: a tool's input before
    /// it runs, its output after, a prompt before it is sent.
    Replace(Value),
}

impl Outcome {
    fn decision(&self) -> Option<Decision> {
        match self {
            Self::Deny(_) => Some(Decision::Deny),
            Self::Ask(_) => Some(Decision::Ask),
            Self::Allow => Some(Decision::Allow),
            Self::Context(_) | Self::Replace(_) => None,
        }
    }

    fn reason(&self) -> Option<&str> {
        match self {
            Self::Deny(text) | Self::Ask(text) => Some(text),
            Self::Allow | Self::Context(_) | Self::Replace(_) => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Deny(_) => "deny",
            Self::Ask(_) => "ask",
            Self::Allow => "allow",
            Self::Context(_) => "context",
            Self::Replace(_) => "replace",
        }
    }

    /// Whether the outcome means anything at the moment.
    fn fits(&self, on: Moment) -> bool {
        use Moment::*;
        match self {
            // Nothing is left to keep from happening or standing.
            Self::Deny(_) => !matches!(on, SessionAfter | CompactAfter),
            Self::Ask(_) | Self::Allow => on == ToolBefore,
            Self::Context(_) => on != SessionAfter,
            Self::Replace(_) => matches!(on, ToolBefore | ToolAfter | TurnBefore),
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

fn fits(on: Moment) -> impl FnOnce(&Then, &Matchers) -> garde::Result {
    move |then, _| {
        let Then::Outcome(then) = then else {
            return Ok(());
        };
        if !then.fits(on) {
            let on = serde_json::to_value(on).expect("moments serialize");
            return Err(garde::Error::new(format!(
                "{} means nothing on {on}",
                then.name()
            )));
        }
        match then {
            Outcome::Deny(text) | Outcome::Ask(text) | Outcome::Context(text) => blank(text),
            Outcome::Allow | Outcome::Replace(_) => Ok(()),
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

/// A rule that holds on an event, and the elements it holds with: one map
/// per way it holds (`{"file": {...}}`), or one empty map.
#[derive(Debug, Clone, PartialEq)]
pub struct Matched<'a> {
    pub rule: &'a Rule,
    pub matches: Vec<Map<String, Value>>,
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

    /// The external tests to run before [`matching`](Self::matching) can
    /// tell which rules hold on the event.
    pub fn calls(&self, event: &Event) -> Vec<Call> {
        let value = value(event);
        let mut calls: Vec<Call> = Vec::new();
        for (_, when) in self.at(event) {
            for call in when.iter().flat_map(|when| when.calls(&value)) {
                if !calls.contains(&call) {
                    calls.push(call);
                }
            }
        }
        calls
    }

    /// The rules that hold on the event, in order, given the results of its
    /// external tests.
    pub fn matching(&self, event: &Event, results: &[(Call, bool)]) -> Vec<Matched<'_>> {
        let value = value(event);
        let result = |call: &Call| results.iter().any(|(c, held)| *held && c == call);
        self.at(event)
            .filter_map(|(rule, when)| {
                let Some(when) = when else {
                    return Some(Matched {
                        rule,
                        matches: vec![Map::new()],
                    });
                };
                let solutions = when.solve_with(&value, &result);
                if solutions.is_empty() {
                    return None;
                }
                let matches = solutions
                    .into_iter()
                    .map(|picks| {
                        when.arrays()
                            .iter()
                            .zip(picks)
                            .map(|(path, index)| {
                                let item = path
                                    .iter()
                                    .try_fold(&value, |v, key| v.get(key))
                                    .and_then(|items| items.get(index))
                                    .cloned()
                                    .unwrap_or_default();
                                (element(path).to_owned(), item)
                            })
                            .collect()
                    })
                    .collect();
                Some(Matched { rule, matches })
            })
            .collect()
    }

    /// The answer of rules whose outcomes are all fixed; rules that ask JS
    /// are left out.
    pub fn answer(&self, event: &Event) -> Answer {
        merge(
            self.matching(event, &[])
                .into_iter()
                .filter_map(|m| match &m.rule.then {
                    Then::Outcome(outcome) => Some((m.rule.id.clone(), outcome.clone())),
                    Then::Js(_) => None,
                }),
        )
    }

    fn at(&self, event: &Event) -> impl Iterator<Item = (&Rule, &Option<Compiled>)> {
        self.rules
            .iter()
            .filter(move |(rule, _)| rule.on == event.on)
            .map(|(rule, when)| (rule, when))
    }
}

fn value(event: &Event) -> Value {
    serde_json::to_value(event).expect("events serialize")
}

/// The rules' outcomes, in rule order, as one answer: the strictest
/// decision wins, context joins in order, and a later replacement takes the
/// place of an earlier one.
pub fn merge(outcomes: impl IntoIterator<Item = (String, Outcome)>) -> Answer {
    let mut answer = Answer::default();
    let mut hits = Vec::new();
    for (rule, outcome) in outcomes {
        match outcome {
            Outcome::Context(text) => answer.context.push(text),
            Outcome::Replace(value) => answer.replace = Some(value),
            outcome => hits.push(Hit {
                rule,
                decision: outcome.decision().expect("the rest decide"),
                reason: outcome.reason().map(str::to_owned),
            }),
        }
    }
    answer.decision = hits.iter().map(|hit| hit.decision).max();
    answer.hits = hits
        .into_iter()
        .filter(|hit| Some(hit.decision) == answer.decision)
        .collect();
    answer
}
