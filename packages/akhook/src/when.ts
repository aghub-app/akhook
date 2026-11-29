// akhook/when: conditions, the built-in tests, and tests written in JS. What
// `when` returns is the generated Cond the core matches with. A test takes
// the field first, then what to test it with.

import type { Cond } from "../generated/Cond"
import type { Fields as Held, JsonFields } from "../generated/Fields"
import type { JsonValue } from "../generated/serde_json/JsonValue"
import { isField, pathOf, register } from "./runtime.ts"

export type { Cond }

declare const holds: unique symbol

/// A reference to a field that holds a T.
export type Field<T> = { readonly [holds]: T }

/// A JSON field, and paths into it: `tool.input.to`.
export type JsonField = Field<JsonValue> & { readonly [key: string]: JsonField }

type Nest<K extends string, V> = K extends `${infer Head}.${infer Rest}` ? { [P in Head]: Nest<Rest, V> } : { [P in K]: V }
type Both<U> = (U extends unknown ? (u: U) => void : never) extends (all: infer I) => void ? I : never

/// What `when` gets: every field of the event, as references.
export type Fields = Both<
  { [K in keyof Held & string]: Nest<K, K extends JsonFields ? JsonField : Field<Held[K]>> }[keyof Held & string]
>

/// One word of an argv test: exactly this word, or one of these.
export type Word = string | { one_of: string[] }

const match = (ref: unknown, test: object): Cond => ({ match: { field: pathOf(ref), test: test as Record<string, unknown> } })

export const all = (...conds: Cond[]): Cond => ({ all: conds })
export const any = (...conds: Cond[]): Cond => ({ any: conds })
export const not = (cond: Cond): Cond => ({ not: cond })

export const eq = <T>(ref: Field<T>, value: NoInfer<T>): Cond => match(ref, { eq: value })
export const glob = (ref: Field<string>, pattern: string): Cond => match(ref, { glob: pattern })
export const argv = (ref: Field<string>, words: Word[]): Cond => match(ref, { argv: words })

/// A JS regex keeps its i, m and s flags, as inline flags.
export const regex = (ref: Field<string>, pattern: RegExp | string): Cond =>
  match(ref, { regex: pattern instanceof RegExp ? flags(pattern) + pattern.source : pattern })

/// oneOf(field, values) tests a field; oneOf(...words) is one word of argv.
export function oneOf<T>(ref: Field<T>, values: NoInfer<T>[]): Cond
export function oneOf(...words: string[]): Word
export function oneOf(first: unknown, ...rest: unknown[]): Cond | Word {
  return isField(first) ? match(first, { one_of: rest.flat() }) : { one_of: [first, ...rest] as string[] }
}

/// A test written in JS. Gives the function rules use in `when`, like the
/// built-in tests.
export const matcher = <V, A>(name: string, test: (value: V, args: A) => boolean | Promise<boolean>) => {
  register(name, test as never)
  return (ref: Field<V>, args: A): Cond => match(ref, { [name]: args ?? null })
}

const flags = (re: RegExp) => {
  const inline = [...re.flags].filter((f) => "ims".includes(f)).join("")
  return inline ? `(?${inline})` : ""
}
