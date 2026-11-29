# TODO

## A denied prompt's reason

A deny on `turn.before` keeps the prompt out, but the user sees only a
server error (`UnexpectedStatus: 500`), not the reason: OpenCode's `prompt`
hook cannot fail (in 2.3.0 and 2.4.1 only `execute.before` can), and a
plugin has no way to show the user a message. It needs a failure channel
for the hook in OpenCode, or a UI one for plugins.

## The message of akhook's permission prompt

The end-to-end test runs OpenCode headless, where `opencode run` answers
the prompt without showing it: it checks that akhook's prompt is raised
(action `akhook`, the tool as resource), that a decline fails the call and
an approval runs it. That the user sees the reason as the prompt's message
(`permission.evaluate` setting `message`) is only seen in an interactive
client, and is not tried.

## The agent's last message on `turn.after`

`experimental.idle` carries no message, so `turn.message` is never set. The
plugin could read the session's last assistant message
(`ctx.session.context`) before forwarding.

## Context in the system prompt

Context is added at the end of the system prompt on every request. That
keeps it but changes the system prompt as context grows, which can cost
the provider's prompt cache. Adding it as a system message after the
prompt it came with (`Message.system` in `@opencode/ai`) would keep the
prefix stable; it needs the plugin to build OpenCode's message values.

## Sessions after a compaction

Context of a session's start goes with its first prompt's messages; once a
compaction summarizes them, it is gone. Claude Code fires SessionStart
again after a compaction; OpenCode has no such moment. The `compaction`
hook could carry it over.

## Tools

- Code Mode (`codemode: true`) calls run inside an `execute` program; the
  plugin forwards them like other calls, and the event does not say so.
- `subagent`, `question`, `skill`, `todowrite`, `generate_image` and
  OpenCode's other tools are `other`; `subagent`'s prompt could be read.
- A plugin tool with a namespace of its own is taken for an MCP tool.
- OpenCode 2.3.0 (nixpkgs's, the end-to-end test's) gives the tool hooks no
  `info` and no `codemode`: there, no tool is `mcp` by its namespace.
