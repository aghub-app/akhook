use clap::ValueEnum;

/// A hook event, as Claude Code names it in hooks.json (Codex uses the same
/// names). `akhook <agent> hook <action>` takes its snake_case action name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Event {
    #[value(name = "pre_tool_use")]
    PreToolUse,
    #[value(name = "post_tool_use")]
    PostToolUse,
    #[value(name = "post_tool_use_failure")]
    PostToolUseFailure,
    #[value(name = "permission_request")]
    PermissionRequest,
    /// The user submitted a prompt: runs the prompt_submit rules, whose
    /// output becomes the turn's context.
    #[value(name = "prompt_submit")]
    UserPromptSubmit,
    /// The agent finished its turn: runs the stop rules.
    #[value(name = "stop")]
    Stop,
    #[value(name = "subagent_start")]
    SubagentStart,
    #[value(name = "subagent_stop")]
    SubagentStop,
    #[value(name = "session_start")]
    SessionStart,
    #[value(name = "session_end")]
    SessionEnd,
    #[value(name = "pre_compact")]
    PreCompact,
    #[value(name = "post_compact")]
    PostCompact,
    #[value(name = "notification")]
    Notification,
}

/// What exit code 2 from a hook does on an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExitTwo {
    /// Denies the tool call, with stderr as the reason.
    Deny,
    /// `decision: "block"` with stderr as the reason.
    Block,
    /// Nothing: the event cannot be blocked.
    None,
}

impl Event {
    pub fn name(self) -> &'static str {
        match self {
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PermissionRequest => "PermissionRequest",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::Stop => "Stop",
            Self::SubagentStart => "SubagentStart",
            Self::SubagentStop => "SubagentStop",
            Self::SessionStart => "SessionStart",
            Self::SessionEnd => "SessionEnd",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::Notification => "Notification",
        }
    }

    /// The action name on akhook's command line.
    pub fn action(self) -> String {
        self.to_possible_value()
            .expect("no skipped variants")
            .get_name()
            .to_owned()
    }

    /// The input field a matcher is compared with; events without one run
    /// every hook and ignore matchers.
    pub fn matcher_field(self) -> Option<&'static str> {
        match self {
            Self::PreToolUse
            | Self::PostToolUse
            | Self::PostToolUseFailure
            | Self::PermissionRequest => Some("tool_name"),
            Self::SessionStart => Some("source"),
            Self::SessionEnd => Some("reason"),
            Self::SubagentStart | Self::SubagentStop => Some("agent_type"),
            Self::PreCompact | Self::PostCompact => Some("trigger"),
            Self::Notification => Some("notification_type"),
            Self::UserPromptSubmit | Self::Stop => None,
        }
    }

    pub fn is_tool_event(self) -> bool {
        self.matcher_field() == Some("tool_name")
    }

    /// Plain (non-JSON) stdout of a successful hook is context for the model
    /// on these events, and only logged on the others.
    pub fn plain_stdout_is_context(self) -> bool {
        matches!(
            self,
            Self::UserPromptSubmit | Self::SessionStart | Self::SubagentStart
        )
    }

    pub fn exit_two(self) -> ExitTwo {
        match self {
            Self::PreToolUse => ExitTwo::Deny,
            Self::PostToolUse | Self::UserPromptSubmit | Self::Stop | Self::SubagentStop => {
                ExitTwo::Block
            }
            _ => ExitTwo::None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::value_variants()
            .iter()
            .copied()
            .find(|event| event.name() == name)
    }
}
