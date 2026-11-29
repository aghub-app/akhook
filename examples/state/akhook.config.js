// ctx.state: rules keep what they learn. A file is edited only after it was
// read in the same session, and every turn counts its edits.
import { defineConfig } from "akhook"
import { context, deny } from "akhook/then"
import { eq, oneOf } from "akhook/when"

export default defineConfig([
  {
    id: "remember-reads",
    on: "tool.after",
    when: ({ file }) => eq(file.action, "read"),
    then: async (event, matches, { state }) => {
      for (const { file } of matches) await state.session.set(`read:${file.path}`, true)
    },
  },
  {
    id: "read-before-edit",
    on: "tool.before",
    when: ({ file }) => eq(file.action, "write"),
    then: async (event, matches, { state }) => {
      for (const { file } of matches) {
        if (!(await state.session.get(`read:${file.path}`))) return deny(`read ${file.path} before editing it`)
      }
      await state.run.set("checked", matches.length)
    },
  },
  {
    id: "edits-this-turn",
    on: "tool.before",
    when: ({ tool }) => oneOf(tool.kind, ["edit"]),
    then: async (event, matches, { state }) => {
      // `run` is shared with the rules before this one in the same answer.
      if (!(await state.run.get("checked"))) return
      const edits = await state.turn.update("edits", (n) => (n ?? 0) + 1)
      if (edits > 2) return context(`edit ${edits} this turn: consider summing up before going on`)
    },
  },
])
