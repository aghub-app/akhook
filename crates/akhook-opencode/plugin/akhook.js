// akhook for OpenCode, with OpenCode 2's plugin API: put it in a project as
// `.opencode/plugins/akhook/index.js`. It forwards OpenCode's plugin hooks to
// akhook and applies the answer; the rules run in akhook. What each hook
// forwards and what each answer means is in the akhook-opencode crate.
import { spawn } from "node:child_process"

// Answers one hook: runs `$AKHOOK_BIN opencode hook <hook>` with the input as
// JSON on stdin, and reads the answer as JSON from stdout (none: nothing to
// apply). `akhook init opencode` installs this plugin; AKHOOK_BIN points it
// at another akhook than the one on PATH.
export const forward = (hook, input) =>
  new Promise((resolve, reject) => {
    const child = spawn(process.env.AKHOOK_BIN || "akhook", ["opencode", "hook", hook], {
      stdio: ["pipe", "pipe", "pipe"],
    })
    let stdout = ""
    let stderr = ""
    child.stdout.on("data", (chunk) => (stdout += chunk))
    child.stderr.on("data", (chunk) => (stderr += chunk))
    child.on("error", reject)
    child.on("close", (code) => {
      // Diagnostics: what of the answer OpenCode cannot carry.
      if (stderr.trim()) console.error(stderr.trim())
      if (code !== 0) return reject(new Error(`akhook ${hook} exited ${code}: ${stderr.trim()}`))
      try {
        resolve(stdout.trim() ? JSON.parse(stdout) : {})
      } catch (error) {
        reject(error)
      }
    })
    child.stdin.end(JSON.stringify(input))
  })

// The permission action the plugin asks the user under.
const ACTION = "akhook"

// Text added to a tool's result, as OpenCode turns a result into what the
// model sees.
const appended = (result, text) => {
  const content =
    typeof result.content === "string"
      ? [{ type: "text", text: result.content }]
      : result.content?.length
        ? [...result.content]
        : [{ type: "text", text: typeof result.output === "string" ? result.output : JSON.stringify(result.output) }]
  return { ...result, content: [...content, { type: "text", text }] }
}

export default {
  id: "akhook",
  async setup(ctx) {
    const directory = ctx.location.directory
    // sessionID -> { parentID, agent }: sessions do not change parents.
    const sessions = new Map()
    // Calls akhook allowed, and calls it asks the user about (id -> message).
    const allowed = new Set()
    const asking = new Map()
    // Sessions the plugin kept from going idle.
    const continued = new Set()

    const session = async (sessionID) => {
      if (!sessions.has(sessionID)) {
        const info = await ctx.session.get({ sessionID })
        sessions.set(sessionID, { parentID: info?.parentID, agent: info?.agent })
      }
      return sessions.get(sessionID)
    }
    const call = async (hook, sessionID, fields) =>
      forward(hook, { directory, sessionID, ...(await session(sessionID)), ...fields })
    // Hooks other than a tool's start never hold OpenCode up when akhook fails.
    const quiet = (hook, sessionID, fields) =>
      call(hook, sessionID, fields).catch((error) => {
        console.error(`akhook: ${error.message}`)
        return {}
      })
    const tool = (event) => ({
      tool: event.tool,
      namespace: event.info?.options?.namespace,
      id: event.id,
      input: event.input,
      agent: event.agent,
      messageID: event.messageID,
      codemode: event.codemode,
    })

    // tool.before. A call akhook cannot check does not run.
    await ctx.tool.hook("execute.before", async (event) => {
      const answer = await call("tool.execute.before", event.sessionID, tool(event))
      if (answer.deny !== undefined) throw new Error(answer.deny)
      if (answer.input !== undefined) event.input = answer.input
      if (answer.allow) allowed.add(event.id)
      if (answer.ask !== undefined) {
        asking.set(event.id, answer.ask)
        try {
          await ctx.permission.assert({
            sessionID: event.sessionID,
            agent: event.agent,
            source: { type: "tool", messageID: event.messageID, id: event.id },
            action: ACTION,
            resources: [event.tool],
          })
        } finally {
          asking.delete(event.id)
        }
      }
    })

    // Ask: the user is asked, whatever the rules say about this action.
    // Allow: the call's own checks pass where they would ask.
    await ctx.permission.hook("evaluate", (event) => {
      const id = event.source?.id
      if (event.action === ACTION && asking.has(id)) {
        event.effect = "ask"
        event.message = asking.get(id)
      } else if (allowed.has(id) && event.effect === "ask") {
        event.effect = "allow"
      }
    })

    // tool.after.
    await ctx.tool.hook("execute.after", async (event) => {
      allowed.delete(event.id)
      const ended =
        event.status === "completed"
          ? { status: "completed", result: event.result }
          : { status: "error", error: { message: event.error.message } }
      const answer = await quiet("tool.execute.after", event.sessionID, { ...tool(event), ...ended })
      if (event.status === "completed") {
        if (answer.result !== undefined) event.result = answer.result
        if (answer.append) event.result = appended(event.result, answer.append)
      } else if (answer.append) {
        event.error.message = `${event.error.message}\n\n${answer.append}`
      }
    })

    // session.before, on a session's first prompt, then turn.before. Their
    // context is kept with the prompt, and goes with every request after it.
    await ctx.session.hook("prompt", async (event) => {
      continued.delete(event.sessionID)
      const context = []
      const started = `started:${event.sessionID}`
      if (!(await ctx.storage.get(started))) {
        await ctx.storage.set(started, true)
        const answer = await quiet("session.start", event.sessionID, {})
        context.push(...(answer.context ?? []))
      }
      const answer = await quiet("session.prompt", event.sessionID, {
        messageID: event.messageID,
        prompt: event.prompt,
      })
      if (answer.deny !== undefined) throw new Error(answer.deny)
      context.push(...(answer.context ?? []))
      if (context.length) event.metadata = { ...event.metadata, akhook: { context } }
    })
    await ctx.session.hook("context", (event) => {
      for (const message of event.messages)
        for (const text of message.metadata?.akhook?.context ?? []) event.system.push({ type: "text", text })
    })

    // compact.before: context goes to the model that summarizes.
    await ctx.session.hook("compaction", async (event) => {
      const answer = await quiet("session.compaction", event.sessionID, { agent: event.agent })
      for (const text of answer.context ?? []) event.system.push({ type: "text", text })
    })

    // The agent's last message: the text of the session's last assistant
    // message (`session.context` lists them oldest first).
    const lastMessage = async (sessionID) => {
      const messages = await ctx.session.context({ sessionID })
      const last = messages.findLast((message) => message.type === "assistant")
      const text = last?.content
        .filter((part) => part.type === "text")
        .map((part) => part.text)
        .join("")
      return text || undefined
    }

    // turn.after. On a deny the session goes on, with the reason as a
    // synthetic message.
    await ctx.session.hook("experimental.idle", async (event) => {
      const message = await lastMessage(event.sessionID).catch((error) => {
        console.error(`akhook: ${error.message}`)
      })
      const answer = await quiet("session.experimental.idle", event.sessionID, {
        message,
        continued: continued.has(event.sessionID),
      })
      continued.delete(event.sessionID)
      if (answer.continue === undefined) return
      continued.add(event.sessionID)
      await ctx.session.synthetic({ sessionID: event.sessionID, text: answer.continue, description: "akhook" })
    })
  },
}
