// Tests written in JS. The core lists the calls an event needs; the runtime
// makes them here.

import { match } from "./when.js"

export const matchers = new Map()

/// (value, args) => boolean | Promise<boolean>. Gives the function rules use
/// in `when`, like the built-in tests.
export const matcher = (name, test) => {
  if (matchers.has(name)) throw new Error(`two matchers are called ${name}`)
  matchers.set(name, test)
  return (ref, args) => match(ref, { [name]: args ?? null })
}
