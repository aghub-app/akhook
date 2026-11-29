// Rules run commands and read files with the runtime's own modules. Here,
// `npm publish` needs a changelog entry for the version being published.
import { spawnSync } from "node:child_process"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import { defineConfig } from "akhook"
import { deny } from "akhook/then"
import { argv } from "akhook/when"

export default defineConfig([
  {
    id: "changelog-before-publish",
    on: "tool.before",
    when: ({ command }) => argv(command, ["npm", "publish"]),
    then: ({ cwd }) => {
      const { version } = JSON.parse(readFileSync(join(cwd, "package.json"), "utf8"))
      const { status } = spawnSync("grep", ["-q", `## ${version}`, "CHANGELOG.md"], { cwd })
      return status === 0 ? undefined : deny(`CHANGELOG.md has no entry for ${version}`)
    },
  },
])
