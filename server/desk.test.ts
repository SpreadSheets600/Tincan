import { expect, test } from "bun:test"

const HOME = process.env.TINCAN_SERVER ?? "http://127.0.0.1:8787"
const hex = (bytes: ArrayBuffer) => Buffer.from(bytes).toString("hex")

class Person {
  notes: any[] = []
  waiting: ((note: any) => void)[] = []
  closed = false
  constructor(readonly key: string, readonly socket: WebSocket) {
    socket.onmessage = ({ data }) => {
      const note = data === "pong" ? { t: "pong" } : JSON.parse(data as string)
      const next = this.waiting.shift()
      next ? next(note) : this.notes.push(note)
    }
    socket.onclose = () => (this.closed = true)
  }

  static async arrive({ skew = 0, host = new URL(HOME).host, pair = null as CryptoKeyPair | null } = {}) {
    pair ??= (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair
    const key = hex(await crypto.subtle.exportKey("raw", pair.publicKey))
    const at = Date.now() + skew
    const said = new TextEncoder().encode(`tincan-desk/1 ${host} ${key} ${at}`)
    const signature = hex(await crypto.subtle.sign("Ed25519", pair.privateKey, said))
    const socket = new WebSocket(`${HOME.replace("http", "ws")}/desk`, {
      headers: { Authorization: `Tincan ${key} ${at} ${signature}` },
    } as any)
    return new Person(key, socket)
  }

  next(): Promise<any> {
    const note = this.notes.shift()
    if (note) return Promise.resolve(note)
    return new Promise((done, failed) => {
      this.waiting.push(done)
      setTimeout(() => failed(new Error("nothing came")), 8000)
    })
  }

  say(value: object | string) {
    this.socket.send(typeof value === "string" ? value : JSON.stringify(value))
  }
}

const some = () => `test_${Math.random().toString(36).slice(2, 12)}`

test("a username belongs to one person", async () => {
  const [asha, ben] = [await Person.arrive(), await Person.arrive()]
  expect(await asha.next()).toEqual({ t: "in", name: null })
  expect(await ben.next()).toEqual({ t: "in", name: null })
  const name = some()
  asha.say({ t: "claim", name })
  expect(await asha.next()).toEqual({ t: "claimed", name })
  for (const bad of [name, "tincan", "Ab", "1abc", "a b c", "x".repeat(21), "a'; DROP TABLE users;"]) {
    ben.say({ t: "claim", name: bad })
    expect(await ben.next()).toEqual({ t: "taken", name: bad })
  }
})

test("knocking shows who knocks and answering shows who answers", async () => {
  const [asha, ben] = [await Person.arrive(), await Person.arrive()]
  await Promise.all([asha.next(), ben.next()])
  const [hers, theirs] = [some(), some()]
  asha.say({ t: "claim", name: hers })
  ben.say({ t: "claim", name: theirs })
  await Promise.all([asha.next(), ben.next()])
  asha.say({ t: "knock", to: theirs, key: "f".repeat(64), name: "someone_else" })
  expect(await asha.next()).toEqual({ t: "knocked", to: theirs })
  expect(await ben.next()).toEqual({ t: "knock", key: asha.key, name: hers })
  ben.say({ t: "answer", to: asha.key, relay: "https://relay.example/" })
  expect(await asha.next()).toEqual({ t: "answered", key: ben.key, name: theirs, relay: "https://relay.example/" })
  asha.say({ t: "knock", to: some() })
  expect((await asha.next()).t).toBe("nobody")
  asha.say("ping")
  expect(await asha.next()).toEqual({ t: "pong" })
})

test("nobody sees whether a stranger is there", async () => {
  const [asha, ben] = [await Person.arrive(), await Person.arrive()]
  await Promise.all([asha.next(), ben.next()])
  const name = some()
  ben.say({ t: "claim", name })
  await ben.next()
  ben.socket.close()
  await Bun.sleep(500)
  asha.say({ t: "knock", to: name })
  expect(await asha.next()).toEqual({ t: "knocked", to: name })
})

test("a proof for another server or by another key opens nothing", async () => {
  const wrong = await Person.arrive({ host: "elsewhere.example" })
  await Bun.sleep(1500)
  expect(wrong.closed).toBe(true)
  expect(wrong.notes).toEqual([])
  const late = await Person.arrive({ skew: -3_600_000 })
  expect((await late.next()).t).toBe("now")
})

test("what is not understood ends the connection", async () => {
  const asha = await Person.arrive()
  await asha.next()
  asha.say("{")
  await Bun.sleep(1000)
  expect(asha.closed).toBe(true)
})
