// ctx.state: what rules keep, by scope. `run` is shared by the rules of one
// event's answer; `turn`, `session`, `project` and `global` outlive it. The
// host stores it; `call` tells the host which answer an operation is for.

import { host } from "./host.js"

export const SCOPES = ["run", "turn", "session", "project", "global"]

export const state = (call) => Object.fromEntries(SCOPES.map((scope) => [scope, store(call, scope)]))

/// One scope. A missing value is undefined; setting undefined deletes.
/// `update` retries `fn` until no one else wrote in between.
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
