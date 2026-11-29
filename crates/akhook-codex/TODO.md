# TODO

## Context where Codex reads plain text

`capabilities()` says Codex takes no context on `turn.after` (Stop,
SubagentStop) or `compact.*`. Codex takes `systemMessage` on most hooks, a
warning shown to the user, not context for the model. Whether akhook should
use it (for diagnostics, or for reasons the user should see) is open.

## PostToolUse with `continue: false`

Besides `decision: "block"`, Codex takes `continue: false` + `stopReason`
on PostToolUse, which also replaces the result with feedback, and stops
the turn. akhook has no outcome for stopping a turn from `tool.after`.

## SessionStart after a compaction

Codex runs SessionStart with `source: "compact"` before the next model
request after a compaction, where `continue: false` ends the turn. The event
does not carry `source`, so rules cannot tell this start from others.

## Other shell tools

Codex reports unified exec as `Bash`. If it ever reports `exec_command` or
`shell` by their own names, their inputs (`cmd`, an argv array) need reading
as commands too.
