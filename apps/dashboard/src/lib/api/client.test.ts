import { afterEach, describe, expect, it, vi } from "vitest"

import { api, unwrap } from "./client"

const respond = (status: number, body: unknown) =>
  vi.fn<typeof fetch>(
    async () =>
      new Response(JSON.stringify(body), {
        status,
        headers: { "content-type": "application/json" },
      })
  )

afterEach(() => {
  vi.unstubAllGlobals()
})

describe("api client", () => {
  it("identifies itself and sends no credentials", async () => {
    const fetch = respond(200, [])
    vi.stubGlobal("fetch", fetch)

    await unwrap(api.GET("/api/v1/projects"))

    const [url, init] = fetch.mock.calls[0]!
    expect(String(url)).toBe("http://localhost:8025/api/v1/projects")
    const headers = new Headers(init?.headers)
    // The engine refuses changes without this header.
    expect(headers.get("X-LocMail-Client")).toBe("dashboard")
    expect(headers.has("Authorization")).toBe(false)
    expect(init?.credentials).toBe("omit")
    expect(init?.redirect).toBe("error")
  })

  it("sends the request body", async () => {
    const fetch = respond(201, {})
    vi.stubGlobal("fetch", fetch)

    await unwrap(api.POST("/api/v1/projects", { body: { name: "Shop" } }))

    const [, init] = fetch.mock.calls[0]!
    expect(init?.method).toBe("POST")
    expect(init?.body).toBe('{"name":"Shop"}')
    expect(new Headers(init?.headers).get("content-type")).toBe("application/json")
  })

  it("surfaces the engine's error message", async () => {
    vi.stubGlobal(
      "fetch",
      respond(409, { error: { code: "conflict", message: "name already used" } })
    )
    await expect(
      unwrap(api.POST("/api/v1/projects", { body: { name: "x" } }))
    ).rejects.toMatchObject({ code: "conflict", message: "name already used" })
  })

  it("explains an unreachable engine", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => Promise.reject(new TypeError("failed to fetch")))
    )
    await expect(unwrap(api.GET("/api/v1/projects"))).rejects.toMatchObject({
      code: "unreachable",
      status: 0,
    })
  })
})
