/** A typed client for the engine API. */
import createClient from "openapi-fetch"

import { engineUrl, forgetEngineUrl } from "@/lib/connection"

import type { paths } from "./schema"

export class ApiError extends Error {
  readonly status: number
  readonly code: string

  constructor(status: number, code: string, message: string) {
    super(message)
    this.name = "ApiError"
    this.status = status
    this.code = code
  }
}

async function send(request: Request): Promise<Response> {
  const source = new URL(request.url)
  const target = new URL(source.pathname + source.search, await engineUrl())
  const headers = new Headers(request.headers)
  // Browsers will not send a custom header across origins without permission,
  // so the engine requires one on every change.
  headers.set("X-LocMail-Client", "dashboard")
  // Bodies here are small JSON documents, so buffering them is fine and avoids
  // stream-upload support differences between browsers.
  const body = request.body === null ? undefined : await request.clone().text()
  try {
    return await fetch(target, {
      method: request.method,
      headers,
      body,
      signal: request.signal,
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
    })
  } catch (error) {
    forgetEngineUrl()
    throw error
  }
}

export const api = createClient<paths>({
  baseUrl: window.location.origin,
  fetch: (request) => send(request),
})

interface Result<T> {
  data?: T
  error?: unknown
  response: Response
}

function describe(status: number, body: unknown): ApiError {
  if (typeof body === "object" && body !== null && "error" in body) {
    const detail = (body as { error: { code?: unknown; message?: unknown } }).error
    if (typeof detail?.message === "string") {
      return new ApiError(status, String(detail.code), detail.message)
    }
  }
  return new ApiError(status, "unknown", `The engine returned status ${status}.`)
}

/** Resolves with the response body, or rejects with an {@link ApiError}. */
export async function unwrap<T>(request: Promise<Result<T>>): Promise<T> {
  let result: Result<T>
  try {
    result = await request
  } catch (error) {
    if (error instanceof DOMException && error.name === "AbortError") throw error
    throw new ApiError(
      0,
      "unreachable",
      "Cannot reach the LOC MAIL engine. Check that it is running."
    )
  }
  if (!result.response.ok) throw describe(result.response.status, result.error)
  return result.data as T
}

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message
  return typeof error === "string" ? error : "Something went wrong."
}
