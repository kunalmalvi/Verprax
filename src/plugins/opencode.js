// verprax: stop hook for OpenCode and Kilo Code. Written by `verprax init`.
import { spawn } from "node:child_process"

// Runs verprax and resolves to the reason the agent has to carry on, or nothing.
// A failure here must never get in the agent's way.
function verprax(flag, sessionID, cwd) {
  return new Promise((resolve) => {
    let out = ""
    try {
      const child = spawn("verprax", [flag, "--for", "opencode"], { cwd, stdio: ["pipe", "pipe", "ignore"] })
      child.on("error", () => resolve())
      child.stdout.on("data", (chunk) => (out += chunk))
      child.on("close", () => {
        try {
          const answer = JSON.parse(out)
          resolve(answer.decision === "block" ? answer.reason : undefined)
        } catch {
          resolve()
        }
      })
      child.stdin.on("error", () => {})
      child.stdin.end(JSON.stringify({ session_id: sessionID, cwd }))
    } catch {
      resolve()
    }
  })
}

// OpenCode 2
async function setup(ctx) {
  const cwd = ctx.location?.directory || process.cwd()
  const subagents = new Set()
  await ctx.session.hook("prompt", async (event) => {
    await verprax("--mark", event.sessionID, cwd)
  })
  await ctx.session.hook("experimental.idle", async (event) => {
    if (subagents.has(event.sessionID)) return
    const reason = await verprax("--hook", event.sessionID, cwd)
    if (!reason) return
    try {
      await ctx.session.synthetic({ sessionID: event.sessionID, text: reason, delivery: "steer" })
    } catch {}
  })
  ;(async () => {
    try {
      for await (const event of ctx.event.subscribe({})) {
        if (event.type === "session.created" && (event.data.info?.parentID || event.data.parentID)) {
          subagents.add(event.data.sessionID)
        }
      }
    } catch {}
  })()
}

// OpenCode 1 and Kilo Code
async function server({ directory, client }) {
  const cwd = directory || process.cwd()
  const subagents = new Set()
  return {
    "chat.message": async ({ sessionID }) => {
      await verprax("--mark", sessionID, cwd)
    },
    event: async ({ event }) => {
      const properties = event.properties || {}
      if (event.type === "session.created" && properties.info?.parentID) subagents.add(properties.info.id)
      if (event.type !== "session.idle" || subagents.has(properties.sessionID)) return
      const reason = await verprax("--hook", properties.sessionID, cwd)
      if (!reason) return
      try {
        await client.session.prompt({
          path: { id: properties.sessionID },
          body: { parts: [{ type: "text", text: reason }] },
        })
      } catch {}
    },
  }
}

export default { id: "verprax", setup, server }
