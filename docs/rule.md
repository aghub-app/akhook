# Rule

A rule says: **on** a moment, **when** a condition holds, **then** an
outcome (`akhook-core`).

```json
{
  "id": "no-force-push",
  "on": "tool.before",
  "when": { "match": { "field": "command",
                       "test": { "argv": ["git", "push", { "one_of": ["--force", "-f"] }] } } },
  "then": { "deny": "check the remote branch first" }
}
```

## on

One of the eight [moments](event.md#moment).

## when

A [condition](cond.md) on the event's fields. Without one, the rule holds
on every event at its moment.

## then

The outcome, as a value:

| Outcome | Means | Fits |
|---|---|---|
| `{"deny": reason}` | the agent does not get past the moment | every moment but `session.after`, `compact.after` |
| `{"ask": reason}` | the user decides the tool call | `tool.before` |
| `"allow"` | the call runs without the agent's own permission prompt | `tool.before` |
| `{"context": text}` | tell the model this | every moment but `session.after` |

`{"replace": value}` puts a value in place of what the event is about (a
tool's input before it runs, its output after, a prompt before it is sent).

In a config, `then` can also be a function, `(event, matches, ctx) =>`
outcomes; its rule's data says `"js"`. `matches` are the elements the rule
holds with (`[{ file }]`). `ctx.state` keeps values by scope (`run`,
shared by one event's rules; `turn`, `session`, `project`, `global`), with
an atomic `update`. Commands and files come from the runtime's own modules
(node:child_process, node:fs). A function rule with `background: true` does
not hold the hook up: its context reaches the model with the session's
next event. A function that fails denies on `tool.before`.

`plugin()` from `akhook/plugin` turns a plugin written for Claude Code's
hooks into such rules. `examples/` shows each of these.

## Rule sets

A `RuleSet` is rules in order. Building it checks them all and reports
every problem with where it is (`rules[2].when: unknown field
"file.name"`): ids that are blank or repeat, outcomes that mean nothing at
their moment, and conditions that do not compile against the event's
fields.

When several rules hold on one event:

- **The strictest decision wins**: deny over ask over allow. The answer
  does not depend on rule order, and adding rules can only make it
  stricter. There are no priorities.
- **Allow overrides nothing**: it skips the agent's own prompt, never
  another rule's deny or ask.
- **Context** from every rule that holds is joined, in rule order.
- The rules behind the decision are its **hits**, each with its reason.
