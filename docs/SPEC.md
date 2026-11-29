# akhook

akhook is an embeddable hook runtime for coding agents. An agent's hooks
are translated into one kind of event; rules, written once, answer the
event; the answer is translated back into what that agent understands.

```
agent hook call ──▶ adapter ──Event──▶ rules ──Answer──▶ adapter ──▶ hook output
                   (receive)                            (reply)
```

## Concepts

| Concept | In one line | Doc |
|---|---|---|
| **Event** | A moment in an agent's life, the same for every agent | [event.md](event.md) |
| **Rule** | On a moment, when a condition holds, then an outcome | [rule.md](rule.md) |
| **Condition** | A rule's `when`, as data, solved against an event | [cond.md](cond.md) |
| **Answer** | What the rules want done, and what an agent can do | [answer.md](answer.md) |
| **Agent** | An adapter between one agent's hooks and events | [agent.md](agent.md) |

Each is cut so that its parts are orthogonal: an event is a moment, a
scope and a payload; an answer is a decision, context and a replacement;
a condition is fields times tests. Combinations need no names of their
own.

## Boundaries

- An **adapter** translates. It never sees the rules and does no IO.
- The **rules** judge. They know no agent formats and do no IO.
- The **host** wires them, and does the IO: it receives a hook call from
  an adapter, asks the rules about the event in it, and has the call
  reply.

```rust
let call = agent.receive(hook, stdin)?;
let answer = rules.answer(call.event());
let output = call.reply(&answer);
```

## Crates

```
akhook-cond         condition solver over JSON          serde
akhook-shell        shell scripts as commands           (none)
akhook-std          standard tests: eq, glob, regex...  → cond, shell, regex, globset
akhook-schema       Event, Answer, Capabilities         serde
akhook-core         Rule, RuleSet, event fields         → cond, schema, garde
akhook-agent        Agent and Call traits               → schema
akhook-claude-code  Claude Code's adapter               → agent, schema
akhook-codex        Codex's adapter                     → agent, schema
akhook-opencode     OpenCode's adapter and plugin       → agent, schema
akhook-js           a config in Xmas.JS                 → core, xmas-runtime
akhook-host         the wiring, as one function         → agent, core, js, std
akhook-examples     runs examples/                      → host, the adapters
akhook-cli          the `akhook` command                → host, the adapters, diesel
```

The core and the adapters do not depend on each other; both depend on
the schema. All but `akhook-js`, `akhook-host`, `akhook-examples` and `akhook-cli` build for
`wasm32-unknown-unknown`. Rules are written with the npm package
`packages/akhook`; `examples/` has configs and the hook calls they answer.

## Not built yet

`akhook init`, and the wasm build of the core for JS hosts.
