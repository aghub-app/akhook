// The runtime's side, reached through globalThis.__akhook: a config's rules
// as data, and calls into what stayed in JS (`then` functions, matchers).
// Internal: users import akhook, akhook/when, akhook/then, akhook/plugin.

const PATH = Symbol("akhook.field")

/// A reference to a field, which `when` gets instead of the event:
/// `file.path` is the field "file.path", not its value.
const field = (path = "") =>
  new Proxy({}, {
    get: (_, key) => (key === PATH ? path : field(path ? `${path}.${String(key)}` : String(key))),
  })

export const isField = (value) => typeof value?.[PATH] === "string"

export const pathOf = (ref) => {
  if (!isField(ref)) throw new TypeError("expected a field, such as file.path")
  return ref[PATH]
}

const matchers = new Map()
const thens = new Map()

export const register = (name, test) => {
  if (matchers.has(name)) throw new Error(`two matchers are called ${name}`)
  matchers.set(name, test)
}

/// What JS asks of the host, JSON both ways.
const host = (op, args) => {
  const settled = JSON.parse(globalThis.__akhook_host(op, JSON.stringify(args)))
  if ("err" in settled) throw new Error(settled.err)
  return settled.ok
}

/// ctx.state for one answer (`call`): `run` is shared by the rules of the
/// answer; `turn`, `session`, `project` and `global` outlive it. A missing
/// value is undefined; setting undefined deletes; `update` retries `fn`
/// until no one else wrote in between.
const state = (call) =>
  Object.fromEntries(
    ["run", "turn", "session", "project", "global"].map((scope) => {
      const op = (op, key, rest = {}) => host("state", { call, scope, op, key, ...rest })
      const get = async (key) => op("get", key) ?? undefined
      const set = async (key, value, { ttl_ms } = {}) => void op("set", key, { value: value ?? null, ttl_ms })
      const update = async (key, fn, { ttl_ms } = {}) => {
        for (;;) {
          const current = await get(key)
          const next = await fn(current)
          if (op("cas", key, { expected: current ?? null, value: next ?? null, ttl_ms })) return next
        }
      }
      return [scope, { get, set, delete: (key) => set(key, undefined), update }]
    }),
  )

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

  /// Commands, files and the rest come from the runtime's own modules
  /// (node:child_process, node:fs); ctx has what only the host has.
  async then(id, event, matches, call) {
    const outcome = await thens.get(id)(event, matches, { state: state(call) })
    return outcome === undefined ? [] : [outcome].flat()
  },

  async matcher(name, value, args) {
    return Boolean(await matchers.get(name)(value, args))
  },
}
