const UNITS = ["B", "KB", "MB", "GB", "TB"]

/** Binary multiples, as operating systems commonly report them. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B"
  const exponent = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    UNITS.length - 1
  )
  const value = bytes / 1024 ** exponent
  const digits = exponent === 0 || value >= 100 ? 0 : 1
  return `${value.toFixed(digits)} ${UNITS[exponent]}`
}

const numbers = new Intl.NumberFormat()
export const formatNumber = (value: number) => numbers.format(value)

export const plural = (count: number, noun: string) =>
  `${formatNumber(count)} ${noun}${count === 1 ? "" : "s"}`

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "medium",
})
const timeOnly = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
})
const monthDay = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" })
const fullDate = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" })

export const formatDateTime = (iso: string) => dateTime.format(new Date(iso))
export const formatDate = (iso: string) => fullDate.format(new Date(iso))

/** Compact list timestamp: relative within the hour, then time, then date. */
export function formatListTime(iso: string, now = new Date()): string {
  const date = new Date(iso)
  const minutes = Math.floor((now.getTime() - date.getTime()) / 60_000)
  if (minutes < 1) return "now"
  if (minutes < 60) return `${minutes}m ago`
  if (date.toDateString() === now.toDateString()) return timeOnly.format(date)
  if (date.getFullYear() === now.getFullYear()) return monthDay.format(date)
  return fullDate.format(date)
}

export function retentionLabel(days: number): string {
  return days === 0 ? "Never expire" : plural(days, "day")
}

export const RETENTION_OPTIONS = [1, 3, 7, 14, 30, 0] as const
