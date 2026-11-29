import type { ActivityPoint } from "@/lib/api/types"

export interface DayActivity {
  /** Local midnight, as milliseconds. */
  day: number
  count: number
}

/**
 * Groups the engine's hourly (UTC) counters into the viewer's calendar days,
 * including days without mail.
 */
export function dailyActivity(
  points: ActivityPoint[],
  days: number,
  now = new Date()
): DayActivity[] {
  const result: DayActivity[] = []
  const index = new Map<number, DayActivity>()
  for (let offset = days - 1; offset >= 0; offset -= 1) {
    // Calendar arithmetic stays correct across daylight-saving changes.
    const day = new Date(
      now.getFullYear(),
      now.getMonth(),
      now.getDate() - offset
    ).getTime()
    const entry = { day, count: 0 }
    result.push(entry)
    index.set(day, entry)
  }
  for (const point of points) {
    const local = new Date(point.hourStart)
    local.setHours(0, 0, 0, 0)
    const entry = index.get(local.getTime())
    if (entry) entry.count += point.count
  }
  return result
}
