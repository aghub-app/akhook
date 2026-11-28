# TODO

## Context on Stop and PreCompact

`capabilities()` says Claude Code takes no context on `turn.after` (Stop,
SubagentStop) and `compact.before` (PreCompact), and their replies drop it
with a diagnostic. Claude Code does take text there, with another meaning:

- **Stop / SubagentStop** take `hookSpecificOutput.additionalContext`, but
  Claude Code shows it as "Stop hook feedback", not as context for the model
  the way other hooks use it.
- **PreCompact** reads plain stdout (exit 0) as instructions for the
  compaction summary, not as context.

Both could likely be smoothed into `context` later: feedback that keeps the
agent informed at the end of a turn, and context the compaction should keep.
Decide what `context` means at these moments before wiring them up.
