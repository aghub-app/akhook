# OpenCode adapter

OpenCode has no command hooks, only JS plugins. So support is two parts:

- **The plugin** ([`plugin/akhook.js`](plugin/akhook.js), exported as
  `PLUGIN`): it registers OpenCode's plugin hooks, forwards each hook's
  event to akhook as JSON, and applies the JSON that comes back. It holds
  no rules.
- **The adapter** (this crate): it reads what the plugin forwards into
  events and turns answers into what the plugin applies.

## Which plugin API

The plugin uses **OpenCode 2's plugin API** (`@opencode/plugin`: a default
export `{ id, setup(ctx) }`, hooks registered with
`ctx.<domain>.hook(name, fn)`). It is what current OpenCode releases
(2.x; 2.4.1 when this was written) run. V1 plugins (`@opencode-ai/plugin`,
`"tool.execute.before": (input, output) => ...`) do not run in OpenCode 2,
and OpenCode 1 is not supported. The plugin uses no import from
`@opencode/plugin`, since `Plugin.define` only returns its argument.

The end-to-end test (`nix run .#e2e-opencode`, in [`e2e/`](e2e)) runs
nixpkgs's OpenCode, 2.3.0, headless (`opencode run`) with the
[opencode-guard](../../examples/opencode-guard) example's rules. 2.3.0's
tool hooks carry no `info` and no `codemode` (2.4.1 added them), so with
2.3.0 the plugin forwards neither a tool's namespace nor whether Code Mode
made the call.

## How the plugin reaches akhook

`forward(hook, input)` in the plugin runs `$AKHOOK_BIN opencode hook <hook>`
(default `akhook`) with the input as JSON on stdin and reads the answer from
stdout: empty means nothing to apply; stderr is shown as diagnostics.
`akhook init opencode` installs the plugin (`.opencode/plugins/akhook/` in a
project, `~/.config/opencode/plugins/akhook/` with `--global`). The examples
answer the same calls in-process (`Host::hook(hook, stdin)`).

## Hooks

The hook names are the plugin hooks', `<domain>.<hook>`. The plugin adds
to every input the `directory` it was loaded in and the session's
`parentID` and `agent` (from `ctx.session.get`).

| Hook | Moment | Event reads | The plugin applies |
|---|---|---|---|
| `tool.execute.before` | `tool.before` | `tool`, `input`, `id`, `namespace` | `deny`: throws; `ask`: OpenCode's permission prompt; `allow`: the call's own permission checks pass; `input`: the input it runs with |
| `tool.execute.after` | `tool.after` | the same, `result` as output or `error.message` | `result`: what the model sees; `append`: text added to the result (or to the error) |
| `session.start` | `session.before` | — | `context` |
| `session.prompt` | `turn.before` | `prompt.text` | `deny`: throws, so the prompt is not admitted; `context` |
| `session.compaction` | `compact.before` | — | `context`: added to the compaction's system prompt |
| `session.experimental.idle` | `turn.after` | `message`, `continued` | `continue`: a synthetic message, so the session goes on |

`session.start` is not an OpenCode hook: OpenCode has none for a session's
start, so the plugin sends it on a session's first prompt, before
`session.prompt`. It remembers which sessions it has seen in `ctx.storage`.

A session with a `parentID` is a subagent's (OpenCode runs a subagent as a
child session): `scope.session` is the parent, `scope.subagent` is the
child session's id with its agent as the type. The main session's
`scope.session` is its own id.

OpenCode never sends `session.after` (it has no hook at a session's end)
or `compact.after`.

## Choices

- **Deny before a tool runs throws.** OpenCode fails that call alone with
  the reason, and the model goes on. A tool call akhook could not check
  (akhook failed) does not run either; at the other hooks a failure is
  logged and nothing is applied.
- **A denied prompt fails with a server error.** OpenCode lets no hook but
  `execute.before` fail: a throw from the `prompt` hook is a defect, so the
  prompt is not admitted and the request to submit it fails with HTTP 500
  (`opencode run` prints `UnexpectedStatus: 500`). The user is not shown
  the reason; it is in OpenCode's log, with the throw. The model never sees
  the prompt.
- **Ask and allow go through OpenCode's permissions.** On ask, the plugin
  calls `ctx.permission.assert` with the action `akhook` and the tool as
  resource, and its `permission.evaluate` hook makes that evaluation `ask`
  with the reason as message, whatever the configured rules say (a
  configured `deny` for `akhook` still wins; unattended sessions deny).
  Headless, `opencode run` rejects the prompt with its own feedback ("This
  non-interactive run cannot ask the user for permission, ..."), which
  fails the call and goes to the model; with `--auto` it approves it. On
  allow, the plugin's `evaluate` hook turns the call's own `ask`
  evaluations into `allow`; denies stay.
- **Context before a tool runs is dropped.** `execute.before` has nowhere to
  put text for the model.
- **Context for a session and a prompt goes with every request.** The
  plugin stores it in the prompt's metadata, and its `session.context` hook
  adds the context of every message in the request to the system prompt
  (the request's messages carry the stored messages' metadata).
  So it stays for the rest of the session, as context does in Claude Code's
  transcript, until a compaction drops the messages it came with.
- **After a tool, text is appended.** Context and a deny's reason are added
  to the result as text parts; a replacement is the result (a string is its
  `content`). A failed call has no result: context is added to its error's
  message, which the model gets as the call's error; a deny or a
  replacement is dropped.
- **A deny at the end of a turn keeps the session going.** OpenCode 2's
  `experimental.idle` hook runs before a session goes idle, and input it
  admits runs in the same execution: the plugin admits the reason as a
  synthetic message. `turn.continued` is the plugin's record that it did
  so since the last prompt. The hook is experimental in OpenCode.
- **The agent's last message is read before the end of a turn.** The idle
  hook carries no message, so the plugin reads the session's messages
  (`ctx.session.context`, oldest first, from the last compaction on) and
  forwards the text of the last assistant message as `turn.message`; none
  when that message has no text or the read fails.
- **A compaction cannot be denied.** The `compaction` hook can only change
  the summary's request or supply a summary.
- **Tools.** `shell` (and `bash`, which runs as `shell`) gives its command;
  `edit` and `write` give a written file with the added text (`newString`,
  `content`); `patch` gives each file in its headers: added and updated
  files are written with their `+` lines, deleted files deleted, a moved
  file deleted at its old path and written at the new; `read` gives a read
  file. `glob` and `grep` are `search`, `webfetch` and `websearch` are
  `web`. A tool whose definition has a namespace other than `opencode` (an
  MCP server's) is `mcp`; the rest are `other`.
- **Input is trusted.** The adapter reads what it needs and does not check
  what the plugin forwards.
- **Exit code is always 0.** Everything goes through the JSON answer.

What is still open is in [TODO.md](TODO.md).
