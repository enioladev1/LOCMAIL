import { describe, expect, it } from "vitest"

import { activeFilterCount, parseFilters, toQuery, withFilters } from "./search-params"

const filters = (query: string) => parseFilters(new URLSearchParams(query))

describe("parseFilters", () => {
  it("defaults to the newest messages on the first page", () => {
    expect(filters("")).toMatchObject({ search: "", sort: "newest", page: 1 })
  })

  it("ignores values it does not understand", () => {
    const parsed = filters("sort=__proto__&page=-3&from=yesterday&unread=maybe")
    expect(parsed).toMatchObject({ sort: "newest", page: 1, from: "", unread: false })
    expect(filters("sort=toString").sort).toBe("newest")
  })
})

describe("withFilters", () => {
  it("returns to the first page when a filter changes", () => {
    const next = withFilters(new URLSearchParams("page=4&q=a"), { sender: "ann" })
    expect(next.toString()).toBe("q=a&sender=ann")
  })

  it("keeps the page when only paging", () => {
    const next = withFilters(new URLSearchParams("q=a"), { page: 3 })
    expect(next.toString()).toBe("q=a&page=3")
  })

  it("leaves defaults out of the address", () => {
    const next = withFilters(new URLSearchParams("q=a&unread=1&sort=oldest&page=2"), {
      search: "",
      unread: false,
      sort: "newest",
    })
    expect(next.toString()).toBe("")
  })
})

describe("toQuery", () => {
  it("covers whole local days, with an exclusive upper bound", () => {
    const query = toQuery(filters("from=2026-03-01&to=2026-03-01"))
    expect(query.receivedAfter).toBe(new Date(2026, 2, 1).toISOString())
    expect(query.receivedBefore).toBe(new Date(2026, 2, 2).toISOString())
  })

  it("omits unset filters and maps the sort order", () => {
    const query = toQuery(filters("sort=largest"))
    expect(query).toMatchObject({ sort: "size", order: "desc", page: 1 })
    expect(query.search).toBeUndefined()
    expect(query.hasAttachments).toBeUndefined()
  })

  it("never lets the address override a fixed project", () => {
    expect(toQuery(filters("project=other"), "mine").projectId).toBe("mine")
  })
})

describe("activeFilterCount", () => {
  it("counts a date range once and ignores search and sort", () => {
    expect(activeFilterCount(filters("q=x&sort=oldest"))).toBe(0)
    expect(activeFilterCount(filters("from=2026-01-01&to=2026-01-02&unread=1"))).toBe(2)
  })
})
