import { describe, expect, it } from "vitest"

import { dailyActivity } from "@/features/dashboard/activity"

import { formatBytes, formatListTime, retentionLabel } from "./format"

describe("formatBytes", () => {
  it("uses binary units", () => {
    expect(formatBytes(0)).toBe("0 B")
    expect(formatBytes(-5)).toBe("0 B")
    expect(formatBytes(1023)).toBe("1023 B")
    expect(formatBytes(1536)).toBe("1.5 KB")
    expect(formatBytes(25 * 1024 * 1024)).toBe("25.0 MB")
    expect(formatBytes(250 * 1024 * 1024)).toBe("250 MB")
  })
})

describe("formatListTime", () => {
  const now = new Date(2026, 4, 10, 15, 0)
  const at = (date: Date) => formatListTime(date.toISOString(), now)

  it("is relative within the hour", () => {
    expect(at(new Date(2026, 4, 10, 15, 0))).toBe("now")
    expect(at(new Date(2026, 4, 10, 14, 15))).toBe("45m ago")
  })

  it("includes the year only for older years", () => {
    expect(at(new Date(2026, 0, 2))).not.toContain("2026")
    expect(at(new Date(2025, 0, 2))).toContain("2025")
  })
})

describe("retentionLabel", () => {
  it("names the never option", () => {
    expect(retentionLabel(0)).toBe("Never expire")
    expect(retentionLabel(1)).toBe("1 day")
    expect(retentionLabel(14)).toBe("14 days")
  })
})

describe("dailyActivity", () => {
  it("fills quiet days and sums hours into local days", () => {
    const now = new Date(2026, 4, 10, 12, 0)
    const hour = (day: number, h: number, count: number) => ({
      hourStart: new Date(2026, 4, day, h).toISOString(),
      count,
      bytes: 0,
    })
    const result = dailyActivity(
      [hour(10, 0, 2), hour(10, 11, 3), hour(8, 23, 1), hour(1, 0, 99)],
      3,
      now
    )
    expect(result.map((r) => r.count)).toEqual([1, 0, 5])
    expect(result[2]?.day).toBe(new Date(2026, 4, 10).getTime())
  })
})
