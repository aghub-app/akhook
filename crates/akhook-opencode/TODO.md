# TODO

## The command the plugin runs

`forward` spawns `$AKHOOK_BIN opencode hook <hook>`, which does not exist
until akhook has a CLI (or broker). Once it does, point the plugin at it,
and decide how the plugin is installed (`.opencode/plugins/akhook/` in a
project, or the global config's plugins directory).

## Not tried against a running OpenCode

The plugin was written against OpenCode 2.4.1's plugin types and docs, and
run only against a stand-in context. To check in OpenCode itself:

- a throw from the `prompt` hook keeps the prompt out and shows the user its
  message;
- `ctx.permission.assert` from inside `execute.before` prompts the user and
  a decline fails the call;
- appending to a failed call's `error.message` reaches the model;
- the stored prompt metadata reaches the `context` hook's messages.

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
