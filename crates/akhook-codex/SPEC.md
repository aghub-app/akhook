# Codex adapter

Codex's hooks follow Claude Code's closely, so this adapter maps most of
them directly. The differences are in what Codex accepts back: it refuses a
hook's output (marks the run failed and goes on as if there were none) when
it has a field the hook does not take, or a value it does not support yet.
So each reply writes only what its hook takes, and drops the rest with a
diagnostic.

Sources: [Codex hooks](https://developers.openai.com/codex/hooks) and
Codex's hook schemas (`codex-rs/hooks/src/schema.rs`,
`engine/output_parser.rs`).

## Hooks

| Hook | Moment | Event reads | Reply |
|---|---|---|---|
| PreToolUse | `tool.before` | the call | `permissionDecision: "deny"` + reason; `"allow"` + `updatedInput`; context |
| PermissionRequest | `tool.before` | the call | `decision.behavior` allow/deny (+ `message` on deny) |
| PostToolUse | `tool.after` | the call, `tool_response` as output | `decision: "block"` + reason; context |
| UserPromptSubmit | `turn.before` | `prompt` | `decision: "block"` + reason; context |
| Stop | `turn.after` | `last_assistant_message`, `stop_hook_active` | `decision: "block"` + reason |
| SubagentStop | `turn.after`, in a subagent | the same | the same |
| SessionStart | `session.before` | — | context |
| SubagentStart | `session.before`, in a subagent | — | context |
| SessionEnd | `session.after` | — | — |
| PreCompact | `compact.before` | — | `continue: false` + `stopReason` |
| PostCompact | `compact.after` | — | — |

Every hook's `session_id` becomes `scope.session` (a subagent's hooks get
its parent's), `turn_id` becomes `scope.turn`, and `agent_id` and
`agent_type` become `scope.subagent`.

## Choices

- **No ask.** Codex parses `permissionDecision: "ask"` but refuses it, and
  runs the tool anyway. `capabilities()` says no moment takes ask;
  PreToolUse drops an ask with a diagnostic. At PermissionRequest an ask
  writes nothing: Codex asks the user there, as without akhook.
- **Allow is a PermissionRequest's.** Codex refuses PreToolUse's
  `permissionDecision: "allow"` unless it carries `updatedInput`, and a
  PreToolUse allow does not approve the call anyway. So PreToolUse writes
  allow only to carry a replacement (whatever the decision, but deny), and
  an allow reaches Codex at PermissionRequest, which fires for the same
  call when it needs approval. A deny drops the replacement.
- **PermissionRequest takes no input.** Codex reserves `updatedInput`
  there and fails closed on it, so a replacement is dropped.
- **PostToolUse replaces nothing.** On a deny Codex gives the model the
  reason in place of the result; it takes no new output
  (`updatedMCPToolOutput` is refused, and there is no `updatedToolOutput`).
- **PreCompact's deny is `continue: false`.** Codex stops before
  compacting; `decision: "block"` is not a field there.
- **Tools.** `Bash`, which Codex reports for unified exec too, gives
  `tool_input.command` as the command. `apply_patch` gives its patch
  (also in `tool_input.command`) as files: `*** Add File` and
  `*** Update File` are writes with the patch's added lines (joined, so
  `added` holds only new text), `*** Delete File` a delete, and
  `*** Move to` a delete of the old path and a write of the new. Lines the
  format does not know are skipped. `mcp__*` is `mcp`; other tools are
  `other`.
- **Unknown hooks.** PreModelRequest, PostModelRequest and Interrupt only
  observe (their output cannot steer Codex); none is a moment, so they are
  `UnknownHook`.
- **Input is trusted.** The adapter reads what it needs and does not check
  Codex's input for it.
- **Exit code is always 0.** Everything goes through JSON output; exit 2 is
  not used.

What is still open is in [TODO.md](TODO.md).
