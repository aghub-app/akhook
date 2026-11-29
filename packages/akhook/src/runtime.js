// The runtime's side, reached through globalThis.__akhook: a config's rules
// as data, and calls into what stayed in JS (`then` functions, matchers).

import { field } from "./field.js"
import { matchers } from "./matcher.js"
import { state } from "./state.js"

const thens = new Map()

globalThis.__akhook = {
  load(rules) {
    thens.clear()
    return {
      rules: rules.map((rule) => {
        const js = typeof rule.then === "function"
        if (js) thens.set(rule.id, rule.then)
        return {
          id: rule.id,
          on: rule.on,
          ...(rule.when && { when: rule.when(field()) }),
          then: js ? "js" : rule.then,
          ...(rule.background && { background: true }),
        }
      }),
      matchers: [...matchers.keys()],
    }
  },

  /// `call` names the answer, so what the function asks of the host is for
  /// its event. Commands, files and the rest come from the runtime's own
  /// modules (node:child_process, node:fs).
  async then(id, event, matches, call) {
    const outcome = await thens.get(id)(event, matches, { state: state(call) })
    return outcome === undefined ? [] : [outcome].flat()
  },

  async matcher(name, value, args) {
    return Boolean(await matchers.get(name)(value, args))
  },
}
