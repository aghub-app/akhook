# akhook

Rules for coding agents' hooks, written once in JavaScript and answered the
same way for every agent.

An agent's hook call becomes one kind of event. Rules answer it: deny, ask,
allow, add context for the model, or replace what the agent is about to do
or just did. The answer goes back in the agent's own format.

```js
// akhook.config.js
import { defineConfig } from "akhook"
import { ask, deny } from "akhook/then"
import { all, argv, glob, oneOf, regex } from "akhook/when"

export default defineConfig([
  {
    id: "no-force-push",
    on: "tool.before",
    when: ({ command }) => argv(command, ["git", "push", oneOf("-f", "--force")]),
    then: deny("check the remote branch before force-pushing"),
  },
  {
    id: "no-env-writes",
    on: "tool.before",
    when: ({ file }) => all(glob(file.path, "**/.env*"), oneOf(file.action, ["write", "delete"])),
    then: deny("env files hold secrets; edit them by hand"),
  },
  {
    id: "read-before-edit",
    on: "tool.before",
    when: ({ file }) => oneOf(file.action, ["write"]),
    then: async (event, matches, { state }) => {
      for (const { file } of matches) {
        if (!(await state.session.get(`read:${file.path}`))) return deny(`read ${file.path} first`)
      }
    },
  },
])
```

> Status: early. The v2 rewrite lives on the `next` branch. Claude Code,
> Codex and OpenCode have adapters so far.

## How it works

```
agent hook call ──▶ adapter ──Event──▶ rules ──Answer──▶ adapter ──▶ hook output
```

- **Events** are moments: `{session, turn, tool, compact} × {before, after}`.
  Each carries where it happens (session, turn, subagent) and what it is
  about (a tool call's input, files, command, output or error; a turn's
  prompt or last message).
- **Rules** say `on` a moment, `when` a condition holds, `then` an outcome.
  `when` runs once at load and becomes data the core matches with, in Rust.
  `then` is a fixed outcome, or a function the runtime calls; rules whose
  `when` and `then` are fixed never reach JavaScript.
- **Functions** get the event, the elements the rule held with (`matches`),
  and `ctx.state`, kept by scope: `run` (the rules of one event), `turn`,
  `session`, `project`, `global`. They can run in the background
  (`background: true`); their context reaches the model with the session's
  next event. Commands and files come from the runtime's own modules
  (`node:child_process`, `node:fs`).
- **Matchers** written in JS extend `when`:
  `matcher("todo", (text) => /TODO/.test(text))`.
- When several rules hold, the strictest decision wins (deny, ask, allow),
  context joins in rule order, and there are no priorities.

The config runs in [Xmas.JS](https://github.com/0xfe-project/Xmas.JS), a
pool of realms per host. The core (conditions, rules, adapters) is pure Rust
and builds for `wasm32-unknown-unknown`. The npm package's types are
generated from the Rust types.

## Layout

| Path | What |
|---|---|
| `packages/akhook` | the npm package: `akhook`, `akhook/when`, `akhook/then`; `generated/` holds the types generated from Rust |
| `crates/akhook-cond` | the condition solver, over JSON |
| `crates/akhook-std` | the built-in tests: `eq`, `one_of`, `glob`, `regex`, `argv` |
| `crates/akhook-schema` | the data: events, answers, capabilities |
| `crates/akhook-core` | rules, and the event's fields |
| `crates/akhook-agent` | the traits an agent's adapter implements |
| `crates/akhook-claude-code` | Claude Code's adapter |
| `crates/akhook-codex` | Codex's adapter |
| `crates/akhook-opencode` | OpenCode's adapter, and the OpenCode plugin that forwards its hooks |
| `crates/akhook-js` | a config loaded into Xmas.JS |
| `crates/akhook-host` | one hook call, from input to output (a library) |
| `crates/akhook-examples` | runs `examples/`: adapters picked by name |
| `crates/akhook-cli` | the `akhook` command |
| `examples/` | configs with hook calls and the output they get |
| `docs/` | the concepts: [SPEC.md](docs/SPEC.md) |

## The command

An agent runs `akhook <agent> hook <name>` for each hook call, with the
call's input on stdin; the answer is on stdout. Each call is a process of
its own: it finds the nearest `akhook.config.ts` or `akhook.config.js` from
the event's cwd up (or `--config <file>`), answers, and exits. State lives
in SQLite at `$XDG_STATE_HOME/akhook/state.db`, so it outlives each call.
What a config loads (its rules, as data) is kept there too, until the
config or a module it imports changes: a call that only meets fixed rules
starts no JS. What a config reads some other way while it loads (a file
through `node:fs`, the environment) is not watched.
A background function runs in a process of its own the call starts and does
not wait for; what it returns reaches the model with the session's next
event.

```sh
akhook init claude-code          # or codex, opencode; --global for the user
akhook claude-code hook PreToolUse < input.json
```

`akhook init` registers the command with an agent, in the project or for
the user (`--global`): a hook entry per hook for Claude Code and Codex, the
forwarding plugin for OpenCode.

## Examples

Each directory under `examples/` has a config and the hook calls it
answers, which are also `akhook-examples`'s tests:

- `guard`: fixed outcomes, matched entirely in Rust
- `review`: functions, and a matcher written in JS
- `state`: read before edit, edits per turn, values passed between rules
- `background`: a slow check that does not hold the agent up
- `command`: a rule that runs a command and reads files
- `parallel`: calls answered at once on a pool of realms
- `opencode-guard`: rules answering OpenCode, through its plugin's hooks

A case is for Claude Code unless it names another agent (`"agent": "opencode"`).

Run an example's cases:

```sh
cargo run -p akhook-examples -- examples/state
```

## Develop

```sh
nix develop
cargo test --workspace
(cd packages/akhook && npm ci && npx tsc -p .)
```

`cargo test` also regenerates `packages/akhook/generated/`. The checks and
the conventions are in [AGENTS.md](AGENTS.md).
