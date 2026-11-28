# Event

An event is a moment in an agent's life that rules can answer. Every
agent's hooks become the same events (`akhook-schema`).

An event is three things, each independent of the others: **when** it
happens (the moment), **where** (the scope), and **what** it is about (the
payload).

```json
{
  "on": "tool.before",
  "agent": "claude-code",
  "cwd": "/repo",
  "scope": { "session": "s-1", "subagent": { "id": "a-7", "type": "reviewer" } },
  "tool": { "id": "toolu_1", "name": "Edit", "kind": "edit", "input": {},
            "files": [{ "path": "src/lib.rs", "action": "write", "added": "..." }] }
}
```

## Moment

What the event is about, before or after it happens:

|             | `before`: about to happen       | `after`: has happened           |
|-------------|---------------------------------|---------------------------------|
| **session** | a session, or a subagent, starts | a session has ended            |
| **turn**    | the user submitted a prompt     | the agent is about to end its turn |
| **tool**    | a tool is about to run          | a tool has run, and succeeded or failed |
| **compact** | the context is about to be compacted | the context has been compacted |

Eight moments, every one meaningful. Some things are deliberately not
moments of their own:

- A **subagent** is a scope: its start is `session.before`, its end is
  `turn.after`, with `scope.subagent` set.
- A **failed tool call** is `tool.after` with an `error`.
- A **permission request** is `tool.before`: the same call, at the point
  the agent would ask the user.

Events that can only be observed (notifications, model requests, display
updates) are not moments: rules would have nothing to do with them.

## Scope

Where the event happens, on every event: `session`, `turn`, and
`subagent` (`id`, `type`) when it happens in a subagent. A rule limited to
the main agent, or to one kind of subagent, reads the scope; it needs no
events of its own.

## Payload

Only what the event is about decides its payload. A `before` carries what
is about to be done; an `after` carries what was done.

| About | `before` | `after` |
|---|---|---|
| tool | `id`, `name`, `kind`, `input`, `files`, `command` | the same, and `output` or `error` |
| turn | `prompt` | `message` (the agent's last), `continued` |
| session, compact | — | — |

- `tool.kind` sorts tools whatever an agent calls them: `read`, `edit`,
  `shell`, `search`, `web`, `mcp`, `other`.
- `tool.files` are the files a call reads, writes or deletes. A write
  creates or changes a file; agents often cannot tell which, so akhook does
  not either. A path is relative to `cwd` when inside it.
- `tool.command` is a shell call's script, as the agent passed it. Reading
  it as commands is a test's job (`argv`), not the event's.
- `turn.continued` is set when the agent goes on in a turn because a deny on
  `turn.after` kept it from ending before; rules use it to avoid looping.
