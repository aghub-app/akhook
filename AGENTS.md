# AGENTS.md

akhook is an embeddable hook runtime for coding agents: an agent's hooks
become events, rules answer them, answers go back in the agent's format.
Concepts are in [docs/SPEC.md](docs/SPEC.md); read it first.

## Layout

```
docs/                SPEC.md (concepts) and one doc per concept
examples/            configs with hook calls and the output they get; also
                     akhook-examples's test fixtures
packages/akhook/     the npm package, in TS (Xmas.JS runs it as is):
                     generated/ holds the contract's types, generated from
                     Rust; src/ wraps and exports them: akhook (defineConfig,
                     the types), akhook/when, akhook/then;
                     src/runtime.ts is the internal side the runtime calls
crates/
  akhook-cond        condition solver over JSON; knows no events, no tests
  akhook-shell       shell scripts as the commands they run
  akhook-std         standard tests (eq, one_of, glob, regex, argv)
  akhook-schema      data model: Event, Answer, Capabilities
  akhook-core        rules: Rule, RuleSet, the event's fields
  akhook-agent       the Agent and Call traits adapters implement
  akhook-<agent>     one adapter per agent (a provider): akhook-claude-code,
                     akhook-codex, akhook-opencode (with the OpenCode plugin
                     that forwards its hooks)
  akhook-js          a config loaded into Xmas.JS; calls into what it left in JS
  akhook-host        a library: receive → JS matchers → matching → then →
                     merge → reply; picks no agent; given what a config
                     loaded before, starts JS only for a call that needs it
  akhook-examples    runs examples/: picks adapters by name, a host per agent
  akhook-cli         the `akhook` command: a process per hook call, state
                     and what configs load in SQLite (Diesel, with migrations)
```

## Boundaries

- Adapters translate: agent input → `Event`, `Answer` → agent output. They
  never see rules and do no IO.
- `akhook-core` judges. It knows no agent formats and does no IO.
- The host wires them (`receive` → ask the rules → `reply`) and does IO.
- Adapters and core never depend on each other; both depend on
  `akhook-schema`. Split crates to force a boundary, not for size.
- Everything but `akhook-js`, `akhook-host`, `akhook-examples` and
  `akhook-cli` builds for `wasm32-unknown-unknown`.
- Entries (`akhook-cli`, `akhook-examples`) pick the adapters, the store
  and how many realms a host keeps; the host picks none of them.

## Provider crates

```
crates/akhook-<agent>/
  src/types.rs       the agent's own types: each hook's input (a type per
                     hook) and the hook output; data only
  src/<kind>.rs      one module per kind of hook: `impl Hook` with the
                     event in its input and its reply, side by side
  src/lib.rs         which type reads which hook (one match), capabilities
  SPEC.md            the hook → moment mapping, and the choices made
  TODO.md            what is known and left open
  tests/             input → event, answer → output, one rule end to end
  e2e/               the real agent against a scripted model, in Docker:
                     default.nix (the image), seed.yaml (the model's
                     script), run.sh (the run and its checks)
```

- Map hooks onto the eight moments; don't add moments for one agent.
- What the agent cannot carry is dropped with a diagnostic, never silently.
- Trust the agent's input: read what you need, don't validate it for the
  agent.
- Keep each hook's knowledge in one place; prefer a type plus one match
  over tables, registries or parallel matches.

## Code

- The contract's Rust types are its single source: `cargo test` writes
  their TS types to `packages/akhook/generated/` (ts-rs; the directory is
  set in `.cargo/config.toml`). Never edit those files; commit them with
  the Rust change.
- Validation goes through garde; report every problem with where it is.
- New tests belong in `akhook-std` (or a crate like it) as a `Matcher`,
  never in the solver.
- Docs and code comments are in English.

## Checks

Develop in `nix develop` (Rust with the wasm target, Node).

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --exclude akhook-js --exclude akhook-host --exclude akhook-examples --exclude akhook-cli --target wasm32-unknown-unknown
(cd packages/akhook && npm ci && npx tsc -p .)
```

Run an agent end to end (`nix run .#e2e-claude-code`): nix builds an image
with akhook, the agent and a project registering akhook, and Docker runs
it; nothing on this machine is touched. The agent talks to emulate's AI
service, scripted by the crate's `e2e/seed.yaml`; `nix/e2e.sh` holds what
the scripts share.

Run an example's cases (in name order, through one host per agent; a case
is for Claude Code unless it names another `"agent"`; `--update` writes the
outputs into the cases):
`cargo run -p akhook-examples -- examples/state`

A new feature comes with an example under `examples/`.
