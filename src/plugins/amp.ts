// verprax: stop hook for Amp. Written by `verprax init`.
import { spawn } from "node:child_process"
import { fileURLToPath } from "node:url"

export const description = "Sends the agent back until Verprax accepts its change"

// Runs verprax and resolves to the reason the agent has to carry on, or nothing.
// A failure here must never get in the agent's way.
function verprax(flag: string, id: string, cwd: string): Promise<string | undefined> {
  return new Promise((resolve) => {
    let out = ""
    try {
      const child = spawn("verprax", [flag, "--for", "amp"], { cwd, stdio: ["pipe", "pipe", "ignore"] })
      child.on("error", () => resolve(undefined))
      child.stdout.on("data", (chunk) => (out += chunk))
      child.on("close", () => {
        try {
          const answer = JSON.parse(out)
          resolve(answer.decision === "block" ? answer.reason : undefined)
        } catch {
          resolve(undefined)
        }
      })
      child.stdin.on("error", () => {})
      child.stdin.end(JSON.stringify({ session_id: id, cwd }))
    } catch {
      resolve(undefined)
    }
  })
}

export default function (amp: any) {
  const folder = () => {
    const root = amp.system?.workspaceRoot
    if (!root) return process.cwd()
    return root.fsPath || fileURLToPath(String(root))
  }

  amp.on("agent.start", async (event: any) => {
    await verprax("--mark", event.thread.id, folder())
    return {}
  })

  amp.on("agent.end", async (event: any) => {
    if (event.status !== "done") return
    const reason = await verprax("--hook", event.thread.id, folder())
    if (reason) return { action: "continue", userMessage: reason }
  })
}
