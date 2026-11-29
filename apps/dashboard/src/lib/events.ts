/** The engine's real-time stream: a WebSocket that reconnects with backoff. */
import type { EngineEvent } from "@/lib/api/types"
import { engineUrl, forgetEngineUrl } from "@/lib/connection"

export type StreamStatus = "connecting" | "connected" | "disconnected"

const MIN_RETRY_MS = 1_000
const MAX_RETRY_MS = 15_000

interface Handlers {
  onEvent: (event: EngineEvent) => void
  onStatus: (status: StreamStatus) => void
}

/** Starts streaming and returns a function that stops it. */
export function openEventStream({ onEvent, onStatus }: Handlers): () => void {
  let socket: WebSocket | null = null
  let timer: ReturnType<typeof setTimeout> | undefined
  let retry = MIN_RETRY_MS
  let stopped = false
  let hasConnected = false

  const schedule = () => {
    if (stopped) return
    forgetEngineUrl()
    onStatus("disconnected")
    clearTimeout(timer)
    timer = setTimeout(() => void connect(), retry)
    retry = Math.min(retry * 2, MAX_RETRY_MS)
  }

  const connect = async () => {
    if (stopped) return
    onStatus("connecting")
    try {
      const url = new URL("/api/v1/events", await engineUrl())
      if (stopped) return
      url.protocol = url.protocol === "https:" ? "wss:" : "ws:"
      socket = new WebSocket(url)
    } catch {
      schedule()
      return
    }
    socket.onopen = () => {
      retry = MIN_RETRY_MS
      onStatus("connected")
      // Events were missed while disconnected.
      if (hasConnected) onEvent({ type: "resync" })
      hasConnected = true
    }
    socket.onmessage = (message: MessageEvent<unknown>) => {
      const event = parseEvent(message.data)
      if (event) onEvent(event)
    }
    socket.onclose = schedule
  }

  void connect()

  return () => {
    stopped = true
    clearTimeout(timer)
    if (socket) {
      socket.onclose = null
      socket.close()
    }
  }
}

export function parseEvent(data: unknown): EngineEvent | null {
  if (typeof data !== "string") return null
  try {
    const value: unknown = JSON.parse(data)
    return typeof value === "object" &&
      value !== null &&
      "type" in value &&
      typeof value.type === "string"
      ? (value as EngineEvent)
      : null
  } catch {
    return null
  }
}
