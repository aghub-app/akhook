# Agent

An agent's adapter translates between the agent's hooks and events, and
does nothing else (`akhook-agent`): it does not judge, and it does no IO.

```rust
pub trait Agent {
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn receive(&self, hook: &str, stdin: &str) -> Result<Box<dyn Call>, HookError>;
}

pub trait Call {
    fn event(&self) -> &Event;
    fn reply(self: Box<Self>, answer: &Answer) -> Output;
}
```

## Call

`receive` reads one call of one of the agent's hooks. The `Call` it
returns gives the event in it and, once the host has asked the rules,
replies to the answer with the hook's output (`stdout`, exit code, and
diagnostics for what the agent could not take). The call keeps the
agent's input, so the reply has it at hand.

Calls are independent: an adapter keeps nothing between them.

## Writing an adapter

An adapter crate keeps the agent's own types apart from what akhook makes
of them:

- `types.rs`: the agent's types, as it defines them: each hook's input
  and the hook output.
- a module per kind of hook: for each hook, the event in its input and its
  reply to an answer, side by side.
- `lib.rs`: which type reads which hook, and the agent's capabilities.

An adapter trusts its agent's input: it reads what it needs and does not
check what is the agent's to get right.

Adapters: [Claude Code](../crates/akhook-claude-code/SPEC.md),
[Codex](../crates/akhook-codex/SPEC.md),
[OpenCode](../crates/akhook-opencode/SPEC.md).
