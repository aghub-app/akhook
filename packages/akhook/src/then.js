// Outcomes: what a rule's `then` is, or what its function returns.

export const deny = (reason) => ({ deny: reason })
export const ask = (reason) => ({ ask: reason })
export const allow = () => "allow"
export const context = (text) => ({ context: text })
export const replace = (value) => ({ replace: value })
