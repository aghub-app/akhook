# Answer

An answer is what the rules want done about an event (`akhook-schema`).
It has three effects, independent of each other, and each means the same
kind of thing before and after:

| Effect | On a `before` | On an `after` |
|---|---|---|
| `decision` | deny: it does not happen. ask: the user decides. allow: skip the agent's own prompt | deny: what happened does not stand (a tool's result is rejected; a turn goes on instead of ending) |
| `context` | text for the model | text for the model |
| `replace` | what is about to be done instead (a tool's input) | what was done instead (a tool's output) |

In one line, deny means **the agent does not get past this moment**.

The answer also carries its `hits`: the rules behind the decision, each
with its reason.

## Capabilities

Agents can carry different effects at different moments. An agent says
so with its `Capabilities`: for each moment it sends, the decisions it
takes, whether it takes context, and whether it takes a replacement. A
moment it does not list, it never sends.

What an agent cannot carry is dropped, and the adapter says so in a
diagnostic for the host to show.
