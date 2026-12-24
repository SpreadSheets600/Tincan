import { DurableObject } from "cloudflare:workers"

const KEY = /^[0-9a-f]{64}$/
const SIGNATURE = /^[0-9a-f]{128}$/
const NAME = /^[a-z][a-z0-9_]{2,19}$/
const RESERVED = new Set(["admin", "administrator", "help", "official", "root", "security", "support", "system", "tincan"])
const FRESH = 60_000
const LONGEST = 1024
const MINUTE = 60_000
const MOST_ASKED = 60
const MOST_KNOCKS = 60

interface Person {
  key: string
  name: string | null
}

interface Seat extends Person {
  asked: number
  since: number
}

type Ask =
  | { t: "claim"; name: string }
  | { t: "knock"; to: string }
  | { t: "answer"; to: string; relay: string }

export default {
  async fetch(request, env) {
    const { host, pathname } = new URL(request.url)
    if (pathname !== "/desk") return new Response("Tincan", { status: 404 })
    if (request.headers.get("Upgrade") !== "websocket") return new Response(null, { status: 426 })

    const address = request.headers.get("CF-Connecting-IP") ?? ""
    const { success } = await env.DOOR.limit({ key: address })
    if (!success) return new Response(null, { status: 429 })

    const [scheme, key = "", at = "", signature = ""] = (request.headers.get("Authorization") ?? "").split(" ")
    if (scheme !== "Tincan" || !KEY.test(key) || !SIGNATURE.test(signature) || !/^\d{1,15}$/.test(at)) {
      return new Response(null, { status: 401 })
    }
    if (Math.abs(Date.now() - Number(at)) > FRESH) return tellTime()
    if (!(await signed(`tincan-desk/1 ${host} ${key} ${at}`, key, signature))) return new Response(null, { status: 401 })
    return env.DESK.getByName(key).fetch(new Request(request, { headers: { Upgrade: "websocket", "Tincan-Key": key } }))
  },
} satisfies ExportedHandler<Env>

function tellTime(): Response {
  const { 0: client, 1: server } = new WebSocketPair()
  server.accept()
  server.send(JSON.stringify({ t: "now", at: Date.now() }))
  server.close(4002, "your clock is off")
  return new Response(null, { status: 101, webSocket: client })
}

async function signed(text: string, key: string, signature: string): Promise<boolean> {
  try {
    const verifier = await crypto.subtle.importKey("raw", bytes(key), "Ed25519", false, ["verify"])
    return await crypto.subtle.verify("Ed25519", verifier, bytes(signature), new TextEncoder().encode(text))
  } catch {
    return false
  }
}

function bytes(hex: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from({ length: hex.length / 2 }, (_, n) => parseInt(hex.slice(n * 2, n * 2 + 2), 16))
}

function understand(text: string | ArrayBuffer): Ask | null {
  if (typeof text !== "string" || text.length > LONGEST) return null
  let ask: Partial<Record<string, unknown>> | null
  try {
    ask = JSON.parse(text)
  } catch {
    return null
  }
  const { t, name, to, relay } = ask ?? {}
  if (t === "claim" && typeof name === "string") return { t, name }
  if (t === "knock" && typeof to === "string" && (KEY.test(to) || NAME.test(to))) return { t, to }
  if (t === "answer" && typeof to === "string" && KEY.test(to) && typeof relay === "string") return { t, to, relay }
  return null
}

export class Desk extends DurableObject<Env> {
  private knocks = 0
  private since = 0

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"))
  }

  async fetch(request: Request): Promise<Response> {
    const key = request.headers.get("Tincan-Key") ?? ""
    const row = await this.env.DB.prepare("SELECT name FROM users WHERE key = ?").bind(key).first<{ name: string }>()
    const { 0: client, 1: server } = new WebSocketPair()
    for (const old of this.ctx.getWebSockets()) old.close(4000, "opened again")
    this.ctx.acceptWebSocket(server)
    const seat: Seat = { key, name: row?.name ?? null, asked: 0, since: Date.now() }
    server.serializeAttachment(seat)
    server.send(JSON.stringify({ t: "in", name: seat.name }))
    return new Response(null, { status: 101, webSocket: client })
  }

  async webSocketMessage(socket: WebSocket, text: string | ArrayBuffer): Promise<void> {
    const ask = understand(text)
    if (!ask) return socket.close(4001, "not understood")
    const seat = socket.deserializeAttachment() as Seat
    if (Date.now() - seat.since > MINUTE) Object.assign(seat, { asked: 0, since: Date.now() })
    seat.asked += 1
    socket.serializeAttachment(seat)
    const reply = (value: object) => socket.send(JSON.stringify(value))
    if (seat.asked > MOST_ASKED) return reply({ t: "slower" })

    const from: Person = { key: seat.key, name: seat.name }
    if (ask.t === "claim") {
      const taken = !NAME.test(ask.name) || RESERVED.has(ask.name) || !(await this.claim(ask.name, seat.key))
      if (taken) return reply({ t: "taken", name: ask.name })
      socket.serializeAttachment({ ...seat, name: ask.name })
      return reply({ t: "claimed", name: ask.name })
    }
    if (ask.t === "answer") {
      return this.env.DESK.getByName(ask.to).pass({ t: "answered", ...from, relay: ask.relay })
    }
    const key = KEY.test(ask.to) ? ask.to : await this.find(ask.to)
    if (!key) return reply({ t: "nobody", to: ask.to })
    await this.env.DESK.getByName(key).knock(from)
    reply({ t: "knocked", to: ask.to })
  }

  webSocketClose(socket: WebSocket): void {
    socket.close()
  }

  knock(from: Person): void {
    if (Date.now() - this.since > MINUTE) [this.knocks, this.since] = [0, Date.now()]
    this.knocks += 1
    if (this.knocks <= MOST_KNOCKS) this.pass({ t: "knock", ...from })
  }

  pass(note: object): void {
    for (const socket of this.ctx.getWebSockets()) {
      if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify(note))
    }
  }

  private async find(name: string): Promise<string | undefined> {
    const row = await this.env.DB.prepare("SELECT key FROM users WHERE name = ?").bind(name).first<{ key: string }>()
    return row?.key
  }

  private async claim(name: string, key: string): Promise<boolean> {
    try {
      await this.env.DB.prepare(
        "INSERT INTO users (name, key, created) VALUES (?, ?, ?) ON CONFLICT (key) DO UPDATE SET name = excluded.name",
      )
        .bind(name, key, Date.now())
        .run()
      return true
    } catch (error) {
      if (String(error).includes("UNIQUE constraint failed: users.name")) return false
      throw error
    }
  }
}
