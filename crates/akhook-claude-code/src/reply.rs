//! How a hook's output carries an answer.

use akhook_agent::reason;
use akhook_schema::{Answer, Decision};
use serde_json::{Map, Value};

/// A hook's output, as replies build it.
#[derive(Default)]
pub struct Out {
    pub top: Map<String, Value>,
    /// `hookSpecificOutput`, without `hookEventName`.
    pub specific: Map<String, Value>,
    pub diagnostics: Vec<String>,
}

pub trait Reply: Sync {
    /// Whether the hook's output gives the model context.
    fn context(&self) -> bool {
        false
    }

    /// Whether the hook carries a deny.
    fn deny(&self) -> bool {
        false
    }

    /// The answer's decision in the output. `hook` is for diagnostics.
    fn decide(&self, hook: &str, decision: Decision, _answer: &Answer, out: &mut Out) {
        out.diagnostics
            .push(format!("Claude Code takes no {} on {hook}", name(decision)));
    }
}

/// `permissionDecision`: allow, ask or deny, with the reason.
pub struct Permission;

impl Reply for Permission {
    fn context(&self) -> bool {
        true
    }

    fn deny(&self) -> bool {
        true
    }

    fn decide(&self, _: &str, decision: Decision, answer: &Answer, out: &mut Out) {
        out.specific
            .insert("permissionDecision".into(), name(decision).into());
        out.specific
            .insert("permissionDecisionReason".into(), reason(answer).into());
    }
}

/// `decision.behavior`, allow or deny, on a permission request; an ask is
/// what Claude Code does without one.
pub struct PermissionRequest;

impl Reply for PermissionRequest {
    fn deny(&self) -> bool {
        true
    }

    fn decide(&self, _: &str, decision: Decision, answer: &Answer, out: &mut Out) {
        let verdict = match decision {
            Decision::Ask => return,
            Decision::Allow => serde_json::json!({"behavior": "allow"}),
            Decision::Deny => serde_json::json!({"behavior": "deny", "message": reason(answer)}),
        };
        out.specific.insert("decision".into(), verdict);
    }
}

/// `decision: "block"` with the reason: the deny holds Claude Code back.
pub struct Block {
    pub context: bool,
}

impl Reply for Block {
    fn context(&self) -> bool {
        self.context
    }

    fn deny(&self) -> bool {
        true
    }

    fn decide(&self, hook: &str, decision: Decision, answer: &Answer, out: &mut Out) {
        if decision != Decision::Deny {
            return Context.decide(hook, decision, answer, out);
        }
        out.top.insert("decision".into(), "block".into());
        out.top.insert("reason".into(), reason(answer).into());
    }
}

/// Context, and nothing else.
pub struct Context;

impl Reply for Context {
    fn context(&self) -> bool {
        true
    }
}

/// Nothing at all.
pub struct Quiet;

impl Reply for Quiet {}

fn name(decision: Decision) -> &'static str {
    match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    }
}
