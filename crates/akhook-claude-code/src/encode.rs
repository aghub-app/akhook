use akhook_agent::Output;
use akhook_schema::{Answer, Decision, Event, Kind};
use serde_json::{Map, Value, json};

use crate::{CONTEXT, DENY, hook};

pub fn output(event: &Event, answer: &Answer) -> Output {
    let mut diagnostics = Vec::new();
    let mut top = Map::new();
    let mut specific = Map::new();
    let reason = answer
        .hits
        .iter()
        .map(|hit| match &hit.reason {
            Some(reason) => format!("akhook [{}]: {reason}", hit.rule),
            None => format!("akhook [{}]", hit.rule),
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    match (event.kind, answer.decision) {
        (_, None) => {}
        (Kind::ToolBefore, Some(decision)) => {
            let decision = match decision {
                Decision::Allow => "allow",
                Decision::Ask => "ask",
                Decision::Deny => "deny",
            };
            specific.insert("permissionDecision".into(), decision.into());
            specific.insert("permissionDecisionReason".into(), reason.into());
        }
        (Kind::Permission, Some(Decision::Ask)) => {}
        (Kind::Permission, Some(decision)) => {
            let mut verdict = Map::new();
            let behavior = if decision == Decision::Deny {
                "deny"
            } else {
                "allow"
            };
            verdict.insert("behavior".into(), behavior.into());
            if decision == Decision::Deny {
                verdict.insert("message".into(), reason.into());
            }
            specific.insert("decision".into(), Value::Object(verdict));
        }
        (kind, Some(Decision::Deny)) if DENY.contains(&kind) => {
            top.insert("decision".into(), "block".into());
            top.insert("reason".into(), reason.into());
        }
        (kind, Some(decision)) => {
            diagnostics.push(format!("Claude Code cannot {decision:?} on {}", hook(kind)));
        }
    }

    if !answer.context.is_empty() {
        if CONTEXT.contains(&event.kind) {
            specific.insert(
                "additionalContext".into(),
                answer.context.join("\n\n").into(),
            );
        } else {
            diagnostics.push(format!(
                "Claude Code takes no context on {}",
                hook(event.kind)
            ));
        }
    }

    if !specific.is_empty() {
        specific.insert("hookEventName".into(), hook(event.kind).into());
        top.insert("hookSpecificOutput".into(), Value::Object(specific));
    }
    Output {
        stdout: if top.is_empty() {
            String::new()
        } else {
            json!(top).to_string()
        },
        exit_code: 0,
        diagnostics,
    }
}
