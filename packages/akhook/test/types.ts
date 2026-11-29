// The types hold rules to the contract: `tsc -p .` fails when a line
// expected to be an error stops being one.

import { defineConfig } from "../src/index.ts"
import { context, deny } from "../src/then.ts"
import { all, argv, eq, glob, matcher, oneOf, regex } from "../src/when.ts"

const todo = matcher("todo", (text: string, _: null) => text.includes("TODO"))

defineConfig([
  {
    id: "fine",
    on: "tool.before",
    when: ({ tool, file, command, turn, scope }) =>
      all(
        eq(tool.kind, "edit"),
        oneOf(file.action, ["write", "delete"]),
        glob(file.path, "src/**"),
        regex(file.added, /\.unwrap\(\)/i),
        argv(command, ["git", "push", oneOf("-f", "--force")]),
        eq(turn.continued, false),
        eq(scope.subagent.type, "reviewer"),
        eq(tool.input.target.env, "prod"),
        todo(file.added, null),
      ),
    then: async (event, matches, { state }) => {
      await state.session.set(`seen:${matches[0]?.file?.path}`, true)
      return event.tool?.error ? context("it failed") : deny("no")
    },
  },
  {
    id: "wrong",
    on: "tool.before",
    when: ({ tool, file, turn }) =>
      all(
        // @ts-expect-error: no such tool kind
        eq(tool.kind, "raed"),
        // @ts-expect-error: a boolean takes no glob
        glob(turn.continued, "x"),
        // @ts-expect-error: no such field
        glob(file.name, "x"),
      ),
    then: deny("no"),
  },
  {
    id: "not-an-outcome",
    on: "tool.before",
    // @ts-expect-error: not an outcome
    then: { block: "x" },
  },
])
