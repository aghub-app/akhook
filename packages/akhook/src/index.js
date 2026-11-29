// akhook: rules for coding agents' hooks.

import "./runtime.js"

export { defineConfig } from "./config.js"
export { matcher } from "./matcher.js"
export { allow, ask, context, deny, replace } from "./then.js"
export { all, any, argv, eq, glob, not, oneOf, regex } from "./when.js"
