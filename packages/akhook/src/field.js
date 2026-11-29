// Field references: what `when` gets instead of the event. `file.path` is a
// reference to the field "file.path", not its value.

const PATH = Symbol("akhook.field")

export const field = (path = "") =>
  new Proxy({}, {
    get: (_, key) => (key === PATH ? path : field(path ? `${path}.${String(key)}` : String(key))),
  })

export const isField = (value) => typeof value?.[PATH] === "string"

export const pathOf = (ref) => {
  if (!isField(ref)) throw new TypeError("expected a field, such as file.path")
  return ref[PATH]
}
