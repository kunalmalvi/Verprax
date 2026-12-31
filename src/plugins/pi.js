// verprax: stop hook for Pi. Written by `verprax init`.
import { spawn } from "node:child_process"

// Runs verprax and resolves to the reason the agent has to carry on, or nothing.
// A failure here must never get in the agent's way.
function verprax(flag, ctx) {
  return new Promise((resolve) => {
    let out = ""
    try {
      const child = spawn("verprax", [flag, "--for", "pi"], { cwd: ctx.cwd, stdio: ["pipe", "pipe", "ignore"] })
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
      child.stdin.end(JSON.stringify({ session_id: ctx.sessionManager.getSessionId(), cwd: ctx.cwd }))
    } catch {
      resolve()
    }
  })
}

export default function (pi) {
  pi.on("before_agent_start", async (_event, ctx) => {
    await verprax("--mark", ctx)
  })

  pi.on("agent_before_settle", async (event, ctx) => {
    if (event.outcome !== "completed") return
    const reason = await verprax("--hook", ctx)
    if (!reason) return
    const reminder = { type: "custom_message", customType: "verprax", content: reason, display: true }
    return { entries: [...event.entries, reminder], continue: true }
  })
}
