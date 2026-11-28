//! Writing a hook's output, the parts hooks share.

use akhook_agent::{Output, reason};
use akhook_schema::{Answer, Decision};

use crate::{
    Hook,
    types::{Block, HookOutput, Specific},
};

pub struct Writer {
    hook: &'static Hook,
    out: HookOutput,
    diagnostics: Vec<String>,
}

impl Writer {
    pub fn new(hook: &'static Hook) -> Self {
        Self {
            hook,
            out: HookOutput::default(),
            diagnostics: Vec::new(),
        }
    }

    /// `hookSpecificOutput`, made on first use.
    pub fn specific(&mut self) -> &mut Specific {
        let name = self.hook.name;
        self.out
            .hook_specific_output
            .get_or_insert_with(|| Specific {
                hook_event_name: name,
                ..Specific::default()
            })
    }

    /// A deny as `decision: "block"`: it holds Claude Code back.
    pub fn block(&mut self, answer: &Answer) {
        match answer.decision {
            None => {}
            Some(Decision::Deny) => {
                self.out.decision = Some(Block::Block);
                self.out.reason = Some(reason(answer));
            }
            Some(decision) => self.cannot(decision),
        }
    }

    /// The hook takes no decision at all.
    pub fn no_decision(&mut self, answer: &Answer) {
        if let Some(decision) = answer.decision {
            self.cannot(decision);
        }
    }

    /// The answer's context, where the hook gives the model context.
    pub fn context(&mut self, answer: &Answer) {
        if answer.context.is_empty() {
            return;
        }
        if self.hook.context {
            self.specific().additional_context = Some(answer.context.join("\n\n"));
        } else {
            let hook = self.hook.name;
            self.diagnostics
                .push(format!("Claude Code takes no context on {hook}"));
        }
    }

    pub fn cannot(&mut self, decision: Decision) {
        let decision = match decision {
            Decision::Allow => "allow",
            Decision::Ask => "ask",
            Decision::Deny => "deny",
        };
        let hook = self.hook.name;
        self.diagnostics
            .push(format!("Claude Code takes no {decision} on {hook}"));
    }

    pub fn finish(self) -> Output {
        Output {
            stdout: if self.out.is_empty() {
                String::new()
            } else {
                serde_json::to_string(&self.out).expect("hook output serializes")
            },
            exit_code: 0,
            diagnostics: self.diagnostics,
        }
    }
}
