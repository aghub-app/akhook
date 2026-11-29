// Plugins written for Claude Code, as rules: each command hook in a
// plugin's hooks/hooks.json becomes one rule, whose `then` runs the command
// the way Claude Code would (its input on stdin, its exit code and output
// read by Claude Code's hook protocol), for any agent.

import { Buffer } from "node:buffer"
import process from "node:process"
import { execFileSync, spawn } from "node:child_process"
import { createHash } from "node:crypto"
import { existsSync, readFileSync, renameSync, rmSync } from "node:fs"
import { homedir } from "node:os"
import { basename, join, resolve } from "node:path"
import { fileURLToPath } from "node:url"

import { allow, ask, context, deny, replace } from "./then.js"
import { regex } from "./when.js"

/// Claude Code's hooks, by the moment they are.
const MOMENTS = {
  PreToolUse: "tool.before",
  PostToolUse: "tool.after",
  PostToolUseFailure: "tool.after",
  UserPromptSubmit: "turn.before",
  Stop: "turn.after",
  SubagentStop: "turn.after",
  SessionStart: "session.before",
  SubagentStart: "session.before",
  SessionEnd: "session.after",
  PreCompact: "compact.before",
  PostCompact: "compact.after",
}

const TOOLS = new Set(["PreToolUse", "PostToolUse", "PostToolUseFailure"])
/// Where exit code 2 or `decision: "block"` holds Claude Code back.
const BLOCKS = new Set(["PreToolUse", "PostToolUse", "UserPromptSubmit", "Stop", "SubagentStop", "PreCompact"])
/// Where plain stdout is context.
const PLAIN = new Set(["UserPromptSubmit", "SessionStart", "SubagentStart"])

/// { dir } (a path or a file: URL, e.g. new URL("./p", import.meta.url)),
/// or { git, rev, path? } with rev a full commit SHA.
export async function plugin(source) {
  const root = source.git ? fetch(source) : path(source.dir)
  const manifest = read(join(root, ".claude-plugin", "plugin.json")) ?? {}
  const name = manifest.name ?? basename(root)
  const { hooks = {} } = read(join(root, typeof manifest.hooks === "string" ? manifest.hooks : "hooks/hooks.json")) ?? {}
  const rules = []
  for (const [hook, groups] of Object.entries(hooks)) {
    const on = MOMENTS[hook]
    if (!on) {
      console.warn(`akhook: plugin ${name}: ${hook} hooks are not supported`)
      continue
    }
    let index = 0
    for (const group of groups) {
      const matcher = TOOLS.has(hook) && group.matcher && group.matcher !== "*" ? group.matcher : undefined
      for (const { type, command, timeout } of group.hooks ?? []) {
        if (type !== "command") continue
        rules.push({
          id: uuid5(`${name}/${hook}/${index++}`),
          on,
          ...(matcher && { when: ({ tool }) => regex(tool.name, `^(?:${matcher})$`) }),
          then: (event) => run({ name, root, hook, command, timeout, event }),
        })
      }
    }
  }
  return rules
}

async function run({ name, root, hook, command, timeout = 60, event }) {
  if (!fires(hook, event)) return
  const { code, stdout, stderr } = await sh(command.replaceAll("${CLAUDE_PLUGIN_ROOT}", root), {
    cwd: event.cwd,
    input: JSON.stringify(input(hook, event)),
    env: { ...process.env, CLAUDE_PLUGIN_ROOT: root, CLAUDE_PROJECT_DIR: event.cwd },
    timeout: timeout * 1000,
  })
  const why = (text) => `${name}: ${text}`
  if (code === 2) return BLOCKS.has(hook) ? deny(why(stderr.trim() || "blocked")) : undefined
  if (code !== 0) return
  let out
  try {
    out = JSON.parse(stdout)
  } catch {
    return PLAIN.has(hook) && stdout.trim() ? context(stdout.trim()) : undefined
  }
  if (!out || typeof out !== "object") return
  const specific = out.hookSpecificOutput ?? {}
  const outcomes = []
  if (out.decision === "block") outcomes.push(deny(why(out.reason ?? "blocked")))
  if (out.decision === "approve" || specific.permissionDecision === "allow") outcomes.push(allow())
  if (specific.permissionDecision === "ask") outcomes.push(ask(why(specific.permissionDecisionReason ?? "asks")))
  if (specific.permissionDecision === "deny") outcomes.push(deny(why(specific.permissionDecisionReason ?? "denied")))
  const replaced = specific.updatedInput ?? specific.updatedToolOutput
  if (replaced !== undefined) outcomes.push(replace(replaced))
  if (specific.additionalContext) outcomes.push(context(specific.additionalContext))
  return outcomes
}

/// Runs a command through sh with `input` on its stdin: { code, stdout,
/// stderr }, `code` null when it was killed for running past `timeout` ms.
function sh(command, { cwd, input, env, timeout }) {
  return new Promise((resolve, reject) => {
    const child = spawn("sh", ["-c", command], { cwd, env })
    let stdout = ""
    let stderr = ""
    child.stdout.on("data", (chunk) => (stdout += chunk))
    child.stderr.on("data", (chunk) => (stderr += chunk))
    const timer = setTimeout(() => {
      try {
        child.kill()
      } catch {
        // It is gone already.
      }
    }, timeout)
    child.on("error", (error) => {
      clearTimeout(timer)
      reject(error)
    })
    child.on("close", (code) => {
      clearTimeout(timer)
      resolve({ code, stdout, stderr })
    })
    child.stdin.end(input)
  })
}

/// Whether Claude Code would fire the hook on the event: the moments some
/// hooks share are told apart by subagent and by failure.
function fires(hook, { scope, tool }) {
  switch (hook) {
    case "Stop":
    case "SessionStart":
      return !scope.subagent
    case "SubagentStop":
    case "SubagentStart":
      return !!scope.subagent
    case "PostToolUse":
      return !tool?.error
    case "PostToolUseFailure":
      return !!tool?.error
    default:
      return true
  }
}

/// The event as Claude Code gives it to a hook.
function input(hook, { cwd, scope, tool, turn }) {
  return {
    hook_event_name: hook,
    session_id: scope.session,
    cwd,
    ...(scope.subagent && { agent_id: scope.subagent.id, agent_type: scope.subagent.type }),
    ...(tool && {
      tool_name: tool.name,
      tool_input: tool.input,
      tool_use_id: tool.id,
      ...(tool.output !== undefined && { tool_response: tool.output }),
      ...(tool.error && { error: tool.error }),
    }),
    ...(turn?.prompt !== undefined && { prompt: turn.prompt }),
    ...((hook === "Stop" || hook === "SubagentStop") && {
      stop_hook_active: !!turn?.continued,
      last_assistant_message: turn?.message ?? null,
    }),
  }
}

/// A plugin from git, cloned once per commit under $XDG_CACHE_HOME (or
/// ~/.cache)/akhook/plugins.
function fetch({ git, rev, path: inside = "" }) {
  if (!/^[0-9a-f]{40}$/.test(rev ?? "")) throw new Error(`plugin ${git}: rev must be a full commit SHA`)
  const dir = join(process.env.XDG_CACHE_HOME || join(homedir(), ".cache"), "akhook", "plugins", rev)
  if (!existsSync(dir)) {
    // Realms load a config at once: each clones aside, and the first to
    // move its clone into place wins.
    const aside = `${dir}.${process.pid}.${Math.random().toString(36).slice(2)}`
    execFileSync("git", ["clone", "--quiet", git, aside])
    execFileSync("git", ["-C", aside, "checkout", "--quiet", rev])
    try {
      renameSync(aside, dir)
    } catch (error) {
      rmSync(aside, { recursive: true, force: true })
      if (!existsSync(dir)) throw error
    }
  }
  return join(dir, inside)
}

const path = (dir) => resolve(dir instanceof URL || String(dir).startsWith("file:") ? fileURLToPath(dir) : String(dir))

const read = (file) => (existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : undefined)

/// A name-based UUID (version 5, RFC 4122's URL namespace): the same plugin
/// gets the same ids every time it is loaded.
function uuid5(name) {
  const namespace = Buffer.from("6ba7b8119dad11d180b400c04fd430c8", "hex")
  const hash = createHash("sha1").update(Buffer.concat([namespace, Buffer.from(name)])).digest()
  hash[6] = (hash[6] & 0x0f) | 0x50
  hash[8] = (hash[8] & 0x3f) | 0x80
  const hex = hash.subarray(0, 16).toString("hex")
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
}
