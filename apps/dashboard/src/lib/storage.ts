/**
 * Browser storage that never throws: private windows and blocked site data make
 * the accessors fail, in which case values live for the page's lifetime only.
 */
const fallback = new Map<string, string>()

export function readStored(key: string): string | null {
  try {
    return window.localStorage.getItem(key) ?? fallback.get(key) ?? null
  } catch {
    return fallback.get(key) ?? null
  }
}

export function writeStored(key: string, value: string | null): void {
  if (value === null) fallback.delete(key)
  else fallback.set(key, value)
  try {
    if (value === null) window.localStorage.removeItem(key)
    else window.localStorage.setItem(key, value)
  } catch (error) {
    console.warn(`Could not persist "${key}"; it will be forgotten on reload.`, error)
  }
}
