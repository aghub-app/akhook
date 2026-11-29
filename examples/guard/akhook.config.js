// Fixed outcomes only: these rules never reach JS once loaded.
import { defineConfig } from "akhook"
import { ask, context, deny } from "akhook/then"
import { all, argv, glob, oneOf, regex } from "akhook/when"

export default defineConfig([
  {
    id: "no-force-push",
    on: "tool.before",
    when: ({ command }) => argv(command, ["git", "push", oneOf("-f", "--force")]),
    then: deny("check the remote branch before force-pushing"),
  },
  {
    id: "no-env-writes",
    on: "tool.before",
    when: ({ file }) => all(glob(file.path, "**/.env*"), oneOf(file.action, ["write", "delete"])),
    then: deny("env files hold secrets; edit them by hand"),
  },
  {
    id: "pipe-to-shell",
    on: "tool.before",
    when: ({ command }) => regex(command, /curl[^|]*\|\s*(ba)?sh\b/),
    then: ask("this pipes a download into a shell"),
  },
  {
    id: "release-checklist",
    on: "turn.before",
    when: ({ turn }) => regex(turn.prompt, /\bdeploy\b/i),
    then: context("deploys follow the release checklist in docs/release.md"),
  },
])
