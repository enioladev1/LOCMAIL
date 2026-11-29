import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import { affectedQueries } from "@/features/layout/use-live-updates"

import type { EngineEvent } from "./api/types"
import { openEventStream, parseEvent, type StreamStatus } from "./events"

class FakeSocket {
  static instances: FakeSocket[] = []
  onopen: (() => void) | null = null
  onclose: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  closed = false
  readonly url: URL
  constructor(url: URL) {
    this.url = url
    FakeSocket.instances.push(this)
  }
  close() {
    this.closed = true
  }
}

beforeEach(() => {
  FakeSocket.instances = []
  vi.useFakeTimers()
  vi.stubGlobal("WebSocket", FakeSocket)
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe("openEventStream", () => {
  it("connects, reconnects, and asks for a resync", async () => {
    const events: EngineEvent[] = []
    const statuses: StreamStatus[] = []
    const stop = openEventStream({
      onEvent: (event) => events.push(event),
      onStatus: (status) => statuses.push(status),
    })
    await vi.waitFor(() => expect(FakeSocket.instances).toHaveLength(1))
    const first = FakeSocket.instances[0]!
    expect(first.url.toString()).toBe("ws://localhost:8025/api/v1/events")

    first.onopen?.()
    first.onmessage?.({ data: '{"type":"projectsChanged"}' })
    first.onclose?.()
    await vi.advanceTimersByTimeAsync(1_000)
    await vi.waitFor(() => expect(FakeSocket.instances).toHaveLength(2))
    FakeSocket.instances[1]!.onopen?.()

    expect(events.map((e) => e.type)).toEqual(["projectsChanged", "resync"])
    expect(statuses).toContain("disconnected")
    expect(statuses.at(-1)).toBe("connected")

    stop()
    expect(FakeSocket.instances[1]!.closed).toBe(true)
    await vi.advanceTimersByTimeAsync(60_000)
    expect(FakeSocket.instances).toHaveLength(2)
  })
})

describe("parseEvent", () => {
  it("rejects anything that is not an event object", () => {
    for (const data of ["", "nope", "null", "[1]", '{"type":5}', 42]) {
      expect(parseEvent(data)).toBeNull()
    }
  })
})

describe("affectedQueries", () => {
  it("refreshes everything after missed events and nothing for notifications", () => {
    expect(affectedQueries({ type: "resync" })).toBe("all")
    expect(
      affectedQueries({
        type: "notification",
        notification: {
          id: "1",
          title: "t",
          body: "b",
          sound: true,
          desktop: true,
          count: 1,
        },
      })
    ).toEqual([])
  })
})
