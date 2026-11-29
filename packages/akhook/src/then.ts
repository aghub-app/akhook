// akhook/then: outcomes, the generated Outcome a rule's `then` is or its
// function returns.

import type { Outcome } from "../generated/Outcome"
import type { JsonValue } from "../generated/serde_json/JsonValue"

export type { Outcome }

export const deny = (reason: string): Outcome => ({ deny: reason })
export const ask = (reason: string): Outcome => ({ ask: reason })
export const allow = (): Outcome => "allow"
export const context = (text: string): Outcome => ({ context: text })
export const replace = (value: JsonValue): Outcome => ({ replace: value })
