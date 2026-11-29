// The bench's configs (crates/akhook-examples/benches/omp.rs): omp's rules
// that are patterns (the interceptor's, TTSR's, the generated file names)
// three ways, and as many of them as asked for.
//
//   fixed    `when` and `then` are data: Rust matches, JS never runs
//   then     the same `when`; `then` is a JS function giving the outcome
//   matcher  the same rules; their regexes are a matcher written in JS
//
// Past omp's 37 rules, copies follow whose patterns end in a word nothing
// holds: more distinct rules to match, the same few that hold.

import { defineConfig } from "akhook"
import { context, deny } from "akhook/then"

import { generatedMessage, generatedNames, interceptor, ttsr, when } from "./omp.js"

const base = [
  ...interceptor.map((r) => ({ ...r, field: "command", outcome: deny(r.message) })),
  ...ttsr.map((r) => ({ ...r, field: "file.added", outcome: context(r.text) })),
  { id: "generated-name", field: "file.path", patterns: [generatedNames], outcome: deny(generatedMessage) },
]

// Bash and file rules alternate, so that any count has some of each.
const bash = base.filter((r) => r.field === "command")
const files = base.filter((r) => r.field !== "command")
const mixed = Array.from({ length: base.length }, (_, i) =>
  i % 2 === 0 && bash.length ? bash.shift() : files.shift() ?? bash.shift(),
)

const copy = (rule, n) =>
  n === 0
    ? rule
    : {
        ...rule,
        id: `${rule.id}-${n}`,
        patterns: rule.patterns.map((p) => {
          const [, flags = "", body] = /^(\(\?[ims]+\))?([\s\S]*)$/.exec(p)
          return `${flags}(?:${body})zz${n}q`
        }),
        unless: undefined,
      }

export const config = (way, count) =>
  defineConfig(
    Array.from({ length: count }, (_, i) => copy(mixed[i % mixed.length], Math.floor(i / mixed.length))).map(
      (rule) => ({
        id: rule.id,
        on: "tool.before",
        when: when(rule, way === "matcher"),
        then: way === "then" ? async () => rule.outcome : rule.outcome,
      }),
    ),
  )
