// akhook for OpenCode, installed by `akhook init --agent opencode`.
// It only forwards OpenCode's plugin hooks to `akhook opencode hook <action>`
// and applies the answer; rules and plugin hooks run in akhook.
import { spawn } from "node:child_process"

const run = (action, input) =>
  new Promise((resolve, reject) => {
    const child = spawn(process.env.AKHOOK_BIN || "akhook", ["opencode", "hook", action], {
      stdio: ["pipe", "pipe", "pipe"],
    })
    let stdout = ""
    let stderr = ""
    child.stdout.on("data", (chunk) => (stdout += chunk))
    child.stderr.on("data", (chunk) => (stderr += chunk))
    child.on("error", reject)
    child.on("close", (code) => {
      if (stderr.trim()) console.error(stderr.trim())
      if (code !== 0) return reject(new Error(`akhook ${action} exited ${code}: ${stderr.trim()}`))
      resolve(stdout.trim() ? JSON.parse(stdout) : {})
    })
    child.stdin.end(JSON.stringify(input))
  })

// Lifecycle hooks never hold up the session when akhook itself fails.
const quiet = (action, input) =>
  run(action, input).catch((error) => {
    console.error(`akhook: ${error.message}`)
    return {}
  })

export const Akhook = async ({ directory }) => {
  const sessions = new Map() // sessionID -> { started, session, turn }
  const state = (id) => {
    if (!sessions.has(id)) sessions.set(id, { started: false, session: "", turn: "" })
    return sessions.get(id)
  }
  return {
    // PreToolUse. A tool akhook cannot check does not run.
    "tool.execute.before": async (input, output) => {
      const answer = await run("pre_tool_use", {
        directory,
        sessionID: input.sessionID,
        callID: input.callID,
        tool: input.tool,
        args: output.args,
      })
      if (answer.block !== undefined) throw new Error(answer.block || "blocked by akhook")
      if (answer.args) {
        for (const key of Object.keys(output.args)) delete output.args[key]
        Object.assign(output.args, answer.args)
      }
    },
    // PostToolUse.
    "tool.execute.after": async (input, output) => {
      const answer = await quiet("post_tool_use", {
        directory,
        sessionID: input.sessionID,
        callID: input.callID,
        tool: input.tool,
        args: input.args,
        output: output.output,
      })
      if (answer.output !== undefined) output.output = answer.output
      if (answer.append) output.output = `${output.output ?? ""}\n\n${answer.append}`
    },
    // SessionStart (with a session's first prompt) and UserPromptSubmit.
    "chat.message": async (input, output) => {
      const session = state(input.sessionID)
      if (!session.started) {
        session.started = true
        const answer = await quiet("session_start", { directory, sessionID: input.sessionID })
        session.session = answer.context || ""
      }
      const prompt = output.parts
        .filter((part) => part.type === "text" && !part.synthetic)
        .map((part) => part.text)
        .join("\n")
      const answer = await quiet("prompt_submit", { directory, sessionID: input.sessionID, prompt })
      if (answer.block !== undefined) throw new Error(answer.block || "blocked by akhook")
      session.turn = answer.context || ""
    },
    // Context from SessionStart and UserPromptSubmit reaches the model here.
    "experimental.chat.system.transform": async (input, output) => {
      const session = input.sessionID && sessions.get(input.sessionID)
      if (!session) return
      for (const context of [session.session, session.turn]) if (context) output.system.push(context)
    },
    // PreCompact.
    "experimental.session.compacting": async (input, output) => {
      const answer = await quiet("pre_compact", { directory, sessionID: input.sessionID })
      if (answer.context) output.context.push(answer.context)
    },
    // Stop: the session went idle after a turn.
    event: async ({ event }) => {
      if (event.type !== "session.idle") return
      await quiet("stop", { directory, sessionID: event.properties.sessionID })
    },
  }
}
