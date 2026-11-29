/**
 * Where the engine is. In a browser the engine serves this page; in the desktop
 * app the shell supplies its address.
 */
import { desktop, isDesktop } from "@/lib/platform"

let desktopAddress: Promise<string> | null = null

export function engineUrl(): Promise<string> {
  if (!isDesktop) return Promise.resolve(window.location.origin)
  desktopAddress ??= desktop.connect().then(
    ({ baseUrl }) => baseUrl,
    (error: unknown) => {
      desktopAddress = null
      throw error
    }
  )
  return desktopAddress
}

/** Asks the shell again next time: a restarted engine may have moved. */
export function forgetEngineUrl(): void {
  desktopAddress = null
}
