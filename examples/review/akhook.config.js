// Outcomes from functions, and a matcher written in JS.
import { defineConfig } from "akhook"
import { ask, context, deny } from "akhook/then"
import { all, eq, glob, matcher } from "akhook/when"

const todo = matcher("todo", (text) => /\bTODO\b/.test(text))

const paths = (matches) => matches.map(({ file }) => file.path).join(", ")

export default defineConfig([
  {
    id: "migrations",
    on: "tool.before",
    when: ({ file }) => all(glob(file.path, "migrations/**"), eq(file.action, "write")),
    then: (event, matches) => ask(`this changes existing migrations: ${paths(matches)}`),
  },
  {
    id: "new-todos",
    on: "tool.before",
    when: ({ file }) => todo(file.added),
    then: async (event, matches) => context(`new TODOs in ${paths(matches)}: track each in an issue`),
  },
  {
    id: "tests-before-stop",
    on: "turn.after",
    when: ({ turn }) => eq(turn.continued, false),
    then: ({ turn }) =>
      /tests pass/i.test(turn.message ?? "") ? undefined : deny("run the tests and say whether they pass"),
  },
])
