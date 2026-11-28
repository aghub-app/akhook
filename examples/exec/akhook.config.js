// ctx.exec: a rule runs a command to decide. Here, `npm publish` needs a
// changelog entry for the version being published.
import { argv, defineConfig, deny } from "akhook"

export default defineConfig([
  {
    id: "changelog-before-publish",
    on: "tool.before",
    when: ({ command }) => argv(command, ["npm", "publish"]),
    then: async (event, matches, { exec }) => {
      const { version } = JSON.parse((await exec("cat", ["package.json"])).stdout)
      const { code } = await exec("grep", ["-q", `## ${version}`, "CHANGELOG.md"])
      return code === 0 ? undefined : deny(`CHANGELOG.md has no entry for ${version}`)
    },
  },
])
