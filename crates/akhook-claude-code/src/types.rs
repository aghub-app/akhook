//! What Claude Code's hooks share: the input every hook gets, and the
//! output every hook may print.

use akhook_agent::{Output, reason};
use akhook_schema::{Answer, Decision, Event, Kind};
use serde::{Deserialize, Serialize};

use crate::NAME;

/// What every hook gets.
#[derive(Debug, Deserialize)]
pub struct Common {
    pub cwd: String,
    #[serde(default)]
    pub session_id: Option<String>,
}

impl Common {
    pub fn event(&self, kind: Kind) -> Result<Event, String> {
        if !self.cwd.starts_with('/') {
            return Err(format!("cwd {:?} is not absolute", self.cwd));
        }
        Ok(Event {
            kind,
            agent: NAME.to_owned(),
            cwd: self.cwd.clone(),
            session: self.session_id.clone(),
            turn: None,
            tool: None,
            prompt: None,
            last_message: None,
        })
    }
}

/// The input of the hooks akhook reads nothing more from.
#[derive(Debug, Deserialize)]
pub struct Plain {
    #[serde(flatten)]
    pub common: Common,
}

impl Plain {
    pub fn event(&self, kind: Kind) -> Result<Event, String> {
        self.common.event(kind)
    }
}

/// What a hook prints: every field any hook takes, each where it may.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookOutput {
    /// `"block"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<Specific>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Specific {
    pub hook_event_name: &'static str,
    /// PreToolUse's: allow, ask or deny.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_decision_reason: Option<String>,
    /// PermissionRequest's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
}

/// A permission request's decision.
#[derive(Debug, Serialize)]
pub struct Verdict {
    /// allow or deny.
    pub behavior: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// A hook's output, and what of the answer it could not carry.
pub struct Reply {
    name: &'static str,
    output: HookOutput,
    dropped: Vec<String>,
}

impl Reply {
    /// Context where the hook takes it; no decision.
    pub fn context(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self {
            name,
            output: HookOutput::default(),
            dropped: Vec::new(),
        };
        if !answer.context.is_empty() {
            if takes_context {
                reply.specific().additional_context = Some(answer.context.join("\n\n"));
            } else {
                reply.dropped.push(format!("context on {name}"));
            }
        }
        reply
    }

    /// Context, and no decision at all.
    pub fn quiet(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self::context(name, answer, takes_context);
        if let Some(decision) = answer.decision {
            reply.cannot(decision);
        }
        reply
    }

    /// `decision: "block"` for a deny, which holds Claude Code back.
    pub fn block(name: &'static str, answer: &Answer, takes_context: bool) -> Self {
        let mut reply = Self::context(name, answer, takes_context);
        match answer.decision {
            None => {}
            Some(Decision::Deny) => {
                reply.output.decision = Some("block");
                reply.output.reason = Some(reason(answer));
            }
            Some(decision) => reply.cannot(decision),
        }
        reply
    }

    /// `hookSpecificOutput`, made on first use.
    pub fn specific(&mut self) -> &mut Specific {
        let name = self.name;
        self.output
            .hook_specific_output
            .get_or_insert_with(|| Specific {
                hook_event_name: name,
                ..Specific::default()
            })
    }

    pub fn cannot(&mut self, decision: Decision) {
        self.dropped
            .push(format!("{} on {}", decision_name(decision), self.name));
    }

    pub fn output(self) -> Output {
        let empty = self.output.decision.is_none()
            && self.output.reason.is_none()
            && self.output.hook_specific_output.is_none();
        Output {
            stdout: if empty {
                String::new()
            } else {
                serde_json::to_string(&self.output).expect("hook output serializes")
            },
            exit_code: 0,
            diagnostics: self
                .dropped
                .into_iter()
                .map(|what| format!("Claude Code takes no {what}"))
                .collect(),
        }
    }
}

pub fn decision_name(decision: Decision) -> &'static str {
    match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    }
}
