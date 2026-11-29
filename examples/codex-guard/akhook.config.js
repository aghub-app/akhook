// The guard for Codex: its cases are Codex hook calls ("agent": "codex").
// Codex never asks, so an ask is dropped (with a diagnostic); an allow
// reaches it at PermissionRequest; a replacement at PreToolUse.
import { defineConfig } from "akhook"
import { allow, ask, context, deny, replace } from "akhook/then"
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
    id: "npm-ci",
    on: "tool.before",
    when: ({ command }) => argv(command, ["npm", oneOf("install", "i")]),
    then: ({ tool }) =>
      replace({ ...tool.input, command: tool.command.replace(/\bnpm (install|i)\b/, "npm ci") }),
  },
  {
    id: "tests-run",
    on: "tool.before",
    when: ({ command }) => argv(command, ["cargo", "test"]),
    then: allow(),
  },
  {
    id: "release-checklist",
    on: "turn.before",
    when: ({ turn }) => regex(turn.prompt, /\bdeploy\b/i),
    then: context("deploys follow the release checklist in docs/release.md"),
  },
])
