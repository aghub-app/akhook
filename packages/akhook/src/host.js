// What JS asks of the host: one function the runtime installs, JSON both
// ways.

export const host = (op, args) => {
  const settled = JSON.parse(globalThis.__akhook_host(op, JSON.stringify(args)))
  if ("err" in settled) throw new Error(settled.err)
  return settled.ok
}
