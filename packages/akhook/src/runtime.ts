// The runtime's side, reached through globalThis.__akhook: a config's rules
// as data, and calls into what stayed in JS (`then` functions, matchers).
// Internal: users import akhook, akhook/when, akhook/then, akhook/plugin.

import type { JsonValue } from "../generated/serde_json/JsonValue"
import type { Ctx, Rule, Store } from "./index.ts"

const PATH = Symbol("akhook.field")

/// A reference to a field, which `when` gets instead of the event:
/// `file.path` is the field "file.path", not its value.
const field = (path = ""): unknown =>
  new Proxy({}, {
    get: (_, key) => (key === PATH ? path : field(path ? `${path}.${String(key)}` : String(key))),
  })

export const isField = (value: unknown): boolean =>
  typeof (value as Record<symbol, unknown> | undefined)?.[PATH] === "string"

export const pathOf = (ref: unknown): string => {
  if (!isField(ref)) throw new TypeError("expected a field, such as file.path")
  return (ref as Record<symbol, string>)[PATH]
}

type Test = (value: never, args: never) => boolean | Promise<boolean>

const matchers = new Map<string, Test>()
const thens = new Map<string, Function>()

export const register = (name: string, test: Test) => {
  if (matchers.has(name)) throw new Error(`two matchers are called ${name}`)
  matchers.set(name, test)
}

declare global {
  var __akhook_host: (op: string, args: string) => string
  var __akhook: unknown
}

/// What JS asks of the host, JSON both ways.
const host = (op: string, args: object): any => {
  const settled = JSON.parse(globalThis.__akhook_host(op, JSON.stringify(args)))
  if ("err" in settled) throw new Error(settled.err)
  return settled.ok
}

const store = (call: string, scope: string): Store => {
  const op = (op: string, key: string, rest = {}) => host("state", { call, scope, op, key, ...rest })
  const get = async (key: string) => op("get", key) ?? undefined
  const set = async (key: string, value: JsonValue | undefined, { ttl_ms }: { ttl_ms?: number } = {}) =>
    void op("set", key, { value: value ?? null, ttl_ms })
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

const ctx = (call: string): Ctx => ({
  state: {
    run: store(call, "run"),
    turn: store(call, "turn"),
    session: store(call, "session"),
    project: store(call, "project"),
    global: store(call, "global"),
  },
})

globalThis.__akhook = {
  load(rules: Rule[]) {
    thens.clear()
    return {
      rules: rules.map((rule) => {
        const js = typeof rule.then === "function"
        if (js) thens.set(rule.id, rule.then as Function)
        return {
          id: rule.id,
          on: rule.on,
          ...(rule.when && { when: rule.when(field() as never) }),
          then: js ? "js" : rule.then,
          ...(rule.background && { background: true }),
        }
      }),
      matchers: [...matchers.keys()],
    }
  },

  async then(id: string, event: unknown, matches: unknown, call: string) {
    const outcome = await thens.get(id)!(event, matches, ctx(call))
    return outcome === undefined ? [] : [outcome].flat()
  },

  async matcher(name: string, value: never, args: never) {
    return Boolean(await matchers.get(name)!(value, args))
  },
}
