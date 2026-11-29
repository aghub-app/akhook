// Conditions, and the built-in tests: what `when` returns is the condition
// data the core matches with. A test takes the field first, then what to
// test it with.

import { isField, pathOf } from "./field.js"

export const match = (ref, test) => ({ match: { field: pathOf(ref), test } })

export const all = (...conds) => ({ all: conds })
export const any = (...conds) => ({ any: conds })
export const not = (cond) => ({ not: cond })

export const eq = (ref, value) => match(ref, { eq: value })
export const glob = (ref, pattern) => match(ref, { glob: pattern })
export const argv = (ref, words) => match(ref, { argv: words })

/// A JS regex keeps its i, m and s flags, as inline flags.
export const regex = (ref, pattern) => match(ref, { regex: pattern instanceof RegExp ? flags(pattern) + pattern.source : pattern })

/// oneOf(field, values) tests a field; oneOf(...words) is one word of argv.
export const oneOf = (first, ...rest) =>
  isField(first) ? match(first, { one_of: rest.flat() }) : { one_of: [first, ...rest] }

const flags = (re) => {
  const inline = [...re.flags].filter((f) => "ims".includes(f)).join("")
  return inline ? `(?${inline})` : ""
}
