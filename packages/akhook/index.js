// akhook's DSL. A config default-exports defineConfig([...rules]); `when`
// builds the condition data the core matches with, `then` is an outcome or a
// function the runtime calls. The runtime reaches this module through
// globalThis.__akhook.

const PATH = Symbol("akhook.field")

/// A field reference: `file.path` is { [PATH]: "file.path" }.
const field = (path) =>
  new Proxy({}, {
    get: (_, key) => (key === PATH ? path : field(path ? `${path}.${String(key)}` : String(key))),
  })

const pathOf = (ref) => {
  const path = ref?.[PATH]
  if (typeof path !== "string") throw new TypeError("expected a field, such as file.path")
  return path
}

const match = (ref, test) => ({ match: { field: pathOf(ref), test } })

// Conditions.
export const all = (...conds) => ({ all: conds })
export const any = (...conds) => ({ any: conds })
export const not = (cond) => ({ not: cond })

// Built-in tests: the field first, then what to test it with.
export const eq = (ref, value) => match(ref, { eq: value })
export const glob = (ref, pattern) => match(ref, { glob: pattern })
export const regex = (ref, pattern) =>
  match(ref, { regex: pattern instanceof RegExp ? flags(pattern) + pattern.source : pattern })
export const argv = (ref, words) => match(ref, { argv: words })

/// oneOf(field, values) tests a field; oneOf(...words) is one word of argv.
export const oneOf = (first, ...rest) =>
  first?.[PATH] !== undefined ? match(first, { one_of: rest.flat() }) : { one_of: [first, ...rest] }

const flags = (re) => {
  const inline = [...re.flags].filter((f) => "ims".includes(f)).join("")
  return inline ? `(?${inline})` : ""
}

// Outcomes.
export const deny = (reason) => ({ deny: reason })
export const ask = (reason) => ({ ask: reason })
export const allow = () => "allow"
export const context = (text) => ({ context: text })
export const replace = (value) => ({ replace: value })

const matchers = new Map()

/// A test written in JS: (value, args) => boolean | Promise<boolean>. It
/// returns the function rules use in `when`.
export const matcher = (name, test) => {
  if (matchers.has(name)) throw new Error(`two matchers are called ${name}`)
  matchers.set(name, test)
  return (ref, args) => match(ref, { [name]: args ?? null })
}

export const defineConfig = (rules) => rules

const thens = new Map()

/// Asks the host: `op` with `args`, as JSON both ways.
const host = (op, args) => {
  const settled = JSON.parse(globalThis.__akhook_host(op, JSON.stringify(args)))
  if ("err" in settled) throw new Error(settled.err)
  return settled.ok
}

/// What a `then` function can do besides answering. `call` names the call,
/// so the host knows which event it is for.
const ctx = (call) => ({
  /// Runs a command, in the event's cwd unless told otherwise:
  /// { code, stdout, stderr }.
  exec: async (command, args = [], options = {}) => host("exec", { call, command, args, ...options }),
  /// What rules keep: `run` (this event's rules), `turn`, `session`,
  /// `project` and `global`.
  state: Object.fromEntries(["run", "turn", "session", "project", "global"].map((scope) => [scope, store(call, scope)])),
})

/// One scope of state. A missing value is undefined; setting undefined
/// deletes. `update` retries `fn` until no one else wrote in between.
const store = (call, scope) => {
  const op = (op, key, rest = {}) => host("state", { call, scope, op, key, ...rest })
  const get = async (key) => op("get", key) ?? undefined
  const set = async (key, value, { ttl_ms } = {}) => void op("set", key, { value: value ?? null, ttl_ms })
  return {
    get,
    set,
    delete: (key) => set(key, undefined),
    async update(key, fn, { ttl_ms } = {}) {
      for (;;) {
        const current = await get(key)
        const next = await fn(current)
        if (op("cas", key, { expected: current ?? null, value: next ?? null, ttl_ms })) return next
      }
    },
  }
}

/// The runtime's side: rules as data, and calls into what stayed in JS.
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
          ...(rule.when && { when: rule.when(field("")) }),
          then: js ? "js" : rule.then,
          ...(rule.background && { background: true }),
        }
      }),
      matchers: [...matchers.keys()],
    }
  },
  async then(id, event, matches, call) {
    const outcome = await thens.get(id)(event, matches, ctx(call))
    return outcome === undefined ? [] : [outcome].flat()
  },
  async matcher(name, value, args) {
    return Boolean(await matchers.get(name)(value, args))
  },
}
