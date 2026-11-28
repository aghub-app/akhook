# Condition

A condition is a rule's `when`, as data: a tree that is compiled once and
then solved against each event. The solver (`akhook-cond`) knows neither
events nor tests; it is handed both.

```json
{ "all": [
    { "match": { "field": "file.path", "test": { "glob": "**/*.rs" } } },
    { "not": { "match": { "field": "file.path", "test": { "glob": "src/generated/**" } } } },
    { "match": { "field": "file.added", "test": { "regex": "\\.unwrap\\(\\)" } } }
] }
```

## Tree

`all`, `any` and `not` combine conditions; `match` tests one field. A
field the event does not have passes no test.

## Fields

`Fields` name what a tree may read: where each field is in the value, and
what it holds (`string`, `bool`, a `choice` of strings, an `array` of something,
or `any` value). The event's fields are `EventFields` (`akhook-core`):
`agent`, `cwd`, `scope.*`, `tool.id|name|kind|input|output|error`,
`file.path|action|added`, `command`, `turn.prompt|message`, `turn.continued` (a boolean),
and paths into JSON such as `tool.input.to`.

A field whose path goes through an array (`file.path` is
`tool.files[].path`) is **matched once per element**: the fields a tree
reads through the same array come from the same element, so `file.path`
and `file.added` always describe one file. Fields through different
arrays pair every element. A tree over an empty array never holds.

## Tests

`Matchers` are tests by name. A test compiles its arguments for the
field's type, so a test that does not apply (a regex on `argv`) or a value
a field never holds (`tool.kind` = `"raed"`) is an error before any event
arrives.

The standard tests (`akhook-std`):

| Test | Arguments | Applies to |
|---|---|---|
| `eq` | a value | anything |
| `one_of` | values | anything |
| `glob` | a pattern; `*` stays in a segment, `**` crosses | strings |
| `regex` | a pattern, found anywhere | strings |
| `argv` | leading words, each a word or `{"one_of": [...]}` | strings, read as shell scripts |

`argv` reads a script the way a shell would split it: quotes and escapes,
lists and pipelines, subshells, `$(...)` and backticks, and the scripts of
`bash -c`; leading assignments, redirections and comments are no words. It
holds when some simple command of the script starts with its words. It
does not expand variables or look through wrappers such as `sudo`.

Other tests are written the same way, as a `Matcher`, without touching the
solver.
