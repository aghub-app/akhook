// A plugin written for Claude Code's hooks, run as akhook rules. Its rules
// are an array like any other: filter them, add to them.
import { defineConfig } from "akhook"
import { plugin } from "akhook/plugin"

const guard = await plugin({ dir: new URL("./guard", import.meta.url) })

export default defineConfig([...guard])
