//! The tool hooks: PreToolUse, PostToolUse, PostToolUseFailure and
//! PermissionRequest.

mod strategies;

use akhook_agent::{Cx, reason};
use akhook_schema::{Decision, Event};

pub use strategies::tools;

use crate::{
    Call,
    types::{
        Behavior, BlockOutput, ContextOutput, Permission, PermissionRequestOutput,
        PermissionRequestSpecific, PreToolUseOutput, PreToolUseSpecific, ToolCall, Verdict,
    },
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
pub fn pre_tool_use(call: &Call, input: ToolCall) -> Result<PreToolUseOutput, String> {
    let answer = call.ask(&input.event(call)?);
    let context = (!answer.context.is_empty()).then(|| answer.context.join("\n\n"));
    if answer.decision.is_none() && context.is_none() {
        return Ok(PreToolUseOutput::default());
    }
    Ok(PreToolUseOutput {
        hook_specific_output: Some(PreToolUseSpecific {
            hook_event_name: call.hook.name,
            permission_decision: answer.decision.map(|decision| match decision {
                Decision::Allow => Permission::Allow,
                Decision::Ask => Permission::Ask,
                Decision::Deny => Permission::Deny,
            }),
            permission_decision_reason: answer.decision.map(|_| reason(&answer)),
            additional_context: context,
        }),
    })
}

/// A deny tells the model the result is not good; context too.
pub fn post_tool_use(call: &Call, input: ToolCall) -> Result<BlockOutput, String> {
    let answer = call.ask(&input.event(call)?);
    Ok(BlockOutput::new(call.hook, &answer))
}

/// Context for the model.
pub fn post_tool_use_failure(call: &Call, input: ToolCall) -> Result<ContextOutput, String> {
    let answer = call.ask(&input.event(call)?);
    Ok(ContextOutput::new(call.hook, &answer))
}

/// Allow or deny the request; ask is what Claude Code does anyway.
pub fn permission_request(call: &Call, input: ToolCall) -> Result<PermissionRequestOutput, String> {
    let answer = call.ask(&input.event(call)?);
    let decision = match answer.decision {
        None | Some(Decision::Ask) => return Ok(PermissionRequestOutput::default()),
        Some(Decision::Allow) => Verdict {
            behavior: Behavior::Allow,
            message: None,
        },
        Some(Decision::Deny) => Verdict {
            behavior: Behavior::Deny,
            message: Some(reason(&answer)),
        },
    };
    Ok(PermissionRequestOutput {
        hook_specific_output: Some(PermissionRequestSpecific {
            hook_event_name: call.hook.name,
            decision,
        }),
    })
}
