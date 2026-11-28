//! The tool hooks: PreToolUse, PostToolUse, PostToolUseFailure and
//! PermissionRequest.

mod strategies;

use akhook_agent::reason;
use akhook_schema::{Answer, Decision, Event};

pub use strategies::tools;

use crate::{
    Convert, Cx,
    types::{
        Behavior, BlockOutput, ContextOutput, Permission, PermissionRequestOutput,
        PermissionRequestSpecific, PreToolUseOutput, PreToolUseSpecific, ToolCall, Verdict,
    },
};

fn event(cx: &Cx, input: &ToolCall) -> Result<Event, String> {
    let mut event = input.common.event(cx)?;
    let tool = cx
        .tools
        .tool(
            &input.tool_name,
            input.tool_input.clone(),
            &akhook_agent::Cx { cwd: &event.cwd },
        )
        .map_err(|e| format!("{}: {e}", input.tool_name))?;
    event.tool = Some(tool);
    Ok(event)
}

pub struct PreToolUse;

impl Convert for PreToolUse {
    type Input = ToolCall;
    type Output = PreToolUseOutput;

    fn event(cx: &Cx, input: &ToolCall) -> Result<Event, String> {
        event(cx, input)
    }

    /// Allow, ask or deny the call, with the reason; context for the model.
    fn output(cx: &Cx, _: &ToolCall, answer: &Answer) -> PreToolUseOutput {
        let context = (!answer.context.is_empty()).then(|| answer.context.join("\n\n"));
        if answer.decision.is_none() && context.is_none() {
            return PreToolUseOutput::default();
        }
        PreToolUseOutput {
            hook_specific_output: Some(PreToolUseSpecific {
                hook_event_name: cx.hook.name,
                permission_decision: answer.decision.map(|decision| match decision {
                    Decision::Allow => Permission::Allow,
                    Decision::Ask => Permission::Ask,
                    Decision::Deny => Permission::Deny,
                }),
                permission_decision_reason: answer.decision.map(|_| reason(answer)),
                additional_context: context,
            }),
        }
    }
}

pub struct PostToolUse;

impl Convert for PostToolUse {
    type Input = ToolCall;
    type Output = BlockOutput;

    fn event(cx: &Cx, input: &ToolCall) -> Result<Event, String> {
        event(cx, input)
    }

    /// A deny tells the model the result is not good; context too.
    fn output(cx: &Cx, _: &ToolCall, answer: &Answer) -> BlockOutput {
        BlockOutput::new(cx.hook, answer)
    }
}

pub struct PostToolUseFailure;

impl Convert for PostToolUseFailure {
    type Input = ToolCall;
    type Output = ContextOutput;

    fn event(cx: &Cx, input: &ToolCall) -> Result<Event, String> {
        event(cx, input)
    }

    /// Context for the model.
    fn output(cx: &Cx, _: &ToolCall, answer: &Answer) -> ContextOutput {
        ContextOutput::new(cx.hook, answer)
    }
}

pub struct PermissionRequest;

impl Convert for PermissionRequest {
    type Input = ToolCall;
    type Output = PermissionRequestOutput;

    fn event(cx: &Cx, input: &ToolCall) -> Result<Event, String> {
        event(cx, input)
    }

    /// Allow or deny the request; ask is what Claude Code does anyway.
    fn output(cx: &Cx, _: &ToolCall, answer: &Answer) -> PermissionRequestOutput {
        let decision = match answer.decision {
            None | Some(Decision::Ask) => return PermissionRequestOutput::default(),
            Some(Decision::Allow) => Verdict {
                behavior: Behavior::Allow,
                message: None,
            },
            Some(Decision::Deny) => Verdict {
                behavior: Behavior::Deny,
                message: Some(reason(answer)),
            },
        };
        PermissionRequestOutput {
            hook_specific_output: Some(PermissionRequestSpecific {
                hook_event_name: cx.hook.name,
                decision,
            }),
        }
    }
}
