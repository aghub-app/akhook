# Claude Code adapter

akhook's events were shaped with Claude Code's hooks in view, so most of
this adapter is a direct mapping. What there is to say is the mapping and
a few choices.

## Hooks

| Hook | Moment | Event reads | Reply |
|---|---|---|---|
| PreToolUse | `tool.before` | the call | `permissionDecision` + reason; `updatedInput`; context |
| PermissionRequest | `tool.before` | the call | `decision.behavior` allow/deny (+ `updatedInput` on allow) |
| PostToolUse | `tool.after` | the call, `tool_response` as output | `decision: "block"` + reason; `updatedToolOutput`; context |
| PostToolUseFailure | `tool.after` | the call, `error` | context |
| UserPromptSubmit | `turn.before` | `prompt` | `decision: "block"` + reason; context |
| Stop | `turn.after` | `last_assistant_message`, `stop_hook_active` | `decision: "block"` + reason |
| SubagentStop | `turn.after`, in a subagent | the same | the same |
| SessionStart | `session.before` | — | context |
| SubagentStart | `session.before`, in a subagent | — | context |
| SessionEnd | `session.after` | — | — |
| PreCompact | `compact.before` | — | `decision: "block"` + reason |
| PostCompact | `compact.after` | — | — |

Every hook's `session_id` becomes `scope.session`; `agent_id` and
`agent_type`, which Claude Code sets on any hook fired in a subagent,
become `scope.subagent`.

## Choices

- **PermissionRequest is `tool.before`.** Rules write one moment for a tool
  call; the adapter carries the answer at whichever hook fires. Ask is
  what Claude Code does at a permission request anyway, so it writes
  nothing.
- **Tools.** `Bash` gives a command; `Edit`, `MultiEdit`, `Write` and
  `NotebookEdit` give a written file with the added text (MultiEdit's new
  strings joined); `Read` gives a read file. Other tools are sorted into
  kinds by name (`mcp__*` is `mcp`). `Write` may create or overwrite;
  Claude Code's input does not say which, and the adapter does no IO to
  find out, so it is a write.
- **Shell scripts are not split into `argv` yet**; `command.argv` is empty.
- **Unknown hooks** (Notification, and Claude Code's many others) are
  `UnknownHook`: none is a moment rules act on.
- **Input is trusted.** The adapter reads what it needs and does not check
  Claude Code's input for it.
- **Exit code is always 0.** Everything goes through JSON output; exit 2 is
  not used.

What is still open is in [TODO.md](TODO.md).
