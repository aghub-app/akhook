//! The tool hooks: PreToolUse, PostToolUse, PostToolUseFailure and
//! PermissionRequest.

mod strategies;

use akhook_agent::{Cx, Output, reason};
use akhook_schema::{Decision, Event};

pub use strategies::tools;

use crate::{
    Call,
    output::Writer,
    types::{Behavior, Permission, ToolCall, Verdict, parse},
};

impl ToolCall {
    fn event(&self, call: &Call) -> Result<Event, String> {
        let mut event = self.common.event(call)?;
        let cx = Cx { cwd: &event.cwd };
        let tool = call
            .tools
            .tool(&self.tool_name, self.tool_input.clone(), &cx)
            .map_err(|e| format!("{}: {e}", self.tool_name))?;
        event.tool = Some(tool);
        Ok(event)
    }
}

/// Allow, ask or deny the call, with the reason; context for the model.
pub fn pre_tool_use(call: &Call, input: &str) -> Result<Output, String> {
    let input: ToolCall = parse(input)?;
    let answer = (call.rules)(&input.event(call)?);
    let mut out = Writer::new(call.hook);
    if let Some(decision) = answer.decision {
        let specific = out.specific();
        specific.permission_decision = Some(match decision {
            Decision::Allow => Permission::Allow,
            Decision::Ask => Permission::Ask,
            Decision::Deny => Permission::Deny,
        });
        specific.permission_decision_reason = Some(reason(&answer));
    }
    out.context(&answer);
    Ok(out.finish())
}

/// A deny tells the model why the result is not good; context too.
pub fn post_tool_use(call: &Call, input: &str) -> Result<Output, String> {
    let input: ToolCall = parse(input)?;
    let answer = (call.rules)(&input.event(call)?);
    let mut out = Writer::new(call.hook);
    out.block(&answer);
    out.context(&answer);
    Ok(out.finish())
}

/// Context for the model, nothing else.
pub fn post_tool_use_failure(call: &Call, input: &str) -> Result<Output, String> {
    let input: ToolCall = parse(input)?;
    let answer = (call.rules)(&input.event(call)?);
    let mut out = Writer::new(call.hook);
    out.no_decision(&answer);
    out.context(&answer);
    Ok(out.finish())
}

/// Allow or deny the request; ask is what Claude Code does anyway.
pub fn permission_request(call: &Call, input: &str) -> Result<Output, String> {
    let input: ToolCall = parse(input)?;
    let answer = (call.rules)(&input.event(call)?);
    let mut out = Writer::new(call.hook);
    let verdict = match answer.decision {
        None | Some(Decision::Ask) => None,
        Some(Decision::Allow) => Some(Verdict {
            behavior: Behavior::Allow,
            message: None,
        }),
        Some(Decision::Deny) => Some(Verdict {
            behavior: Behavior::Deny,
            message: Some(reason(&answer)),
        }),
    };
    if let Some(verdict) = verdict {
        out.specific().decision = Some(verdict);
    }
    out.context(&answer);
    Ok(out.finish())
}
