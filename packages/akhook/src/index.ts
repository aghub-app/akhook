// akhook: rules for coding agents' hooks. A config default-exports
// defineConfig([...rules]); `when` comes from akhook/when, `then` from
// akhook/then, plugins from akhook/plugin. The contract's types are
// generated from Rust and exported here as they are.

import "./runtime.ts"

import type { Event } from "../generated/Event"
import type { File } from "../generated/File"
import type { Moment } from "../generated/Moment"
import type { Outcome } from "../generated/Outcome"
import type { JsonValue } from "../generated/serde_json/JsonValue"
import type { Cond, Fields } from "./when.ts"

export type { Answer } from "../generated/Answer"
export type { Capabilities } from "../generated/Capabilities"
export type { Decision } from "../generated/Decision"
export type { Effects } from "../generated/Effects"
export type { FileAction } from "../generated/FileAction"
export type { Hit } from "../generated/Hit"
export type { Scope } from "../generated/Scope"
export type { Subagent } from "../generated/Subagent"
export type { Tool } from "../generated/Tool"
export type { ToolKind } from "../generated/ToolKind"
export type { Turn } from "../generated/Turn"
export type { Cond, Event, File, JsonValue, Moment, Outcome }

/// What a rule holds with, one per way: the file it matched, when its
/// `when` reads a file's fields.
export type Match = { file?: File }

/// One scope of state. A missing value is undefined; setting undefined
/// deletes; `update` retries `fn` until no one else wrote in between.
export interface Store {
  get(key: string): Promise<JsonValue | undefined>
  set(key: string, value: JsonValue | undefined, options?: { ttl_ms?: number }): Promise<void>
  delete(key: string): Promise<void>
  update<T extends JsonValue>(
    key: string,
    fn: (current: T | undefined) => T | undefined | Promise<T | undefined>,
    options?: { ttl_ms?: number },
  ): Promise<T | undefined>
}

/// What a `then` function gets besides the event. Commands, files and the
/// rest come from the runtime's own modules (node:child_process, node:fs).
export type Ctx = {
  /// `run` is shared by the rules of one event's answer; the others
  /// outlive it.
  state: Record<"run" | "turn" | "session" | "project" | "global", Store>
}

type Answered = Outcome | Outcome[] | undefined | void

/// A rule as a config writes it; its data is the generated Rule.
export type Rule = {
  id: string
  on: Moment
  when?: (fields: Fields) => Cond
  then: Outcome | ((event: Event, matches: Match[], ctx: Ctx) => Answered | Promise<Answered>)
  /// The function runs without holding the hook up; what it returns is
  /// context, given with the session's next event.
  background?: boolean
}

export const defineConfig = (rules: Rule[]): Rule[] => rules
