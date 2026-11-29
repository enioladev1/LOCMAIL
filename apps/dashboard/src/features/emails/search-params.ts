/**
 * The inbox's filters live in the URL, so they survive reloads, work with the
 * back button and can be shared between tabs.
 */
import type { EmailQuery } from "@/lib/api/types"

export const PAGE_SIZE = 25

export type SortKey = "newest" | "oldest" | "subject" | "sender" | "largest"

export const SORT_OPTIONS: Record<
  SortKey,
  { label: string; sort: EmailQuery["sort"]; order: EmailQuery["order"] }
> = {
  newest: { label: "Newest first", sort: "receivedAt", order: "desc" },
  oldest: { label: "Oldest first", sort: "receivedAt", order: "asc" },
  subject: { label: "Subject", sort: "subject", order: "asc" },
  sender: { label: "Sender", sort: "sender", order: "asc" },
  largest: { label: "Largest first", sort: "size", order: "desc" },
}

export interface InboxFilters {
  search: string
  projectId: string
  sender: string
  recipient: string
  /** `yyyy-mm-dd` in the viewer's time zone, inclusive. */
  from: string
  to: string
  hasAttachments: boolean
  unread: boolean
  sort: SortKey
  page: number
}

const isDay = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value)

export function parseFilters(params: URLSearchParams): InboxFilters {
  const text = (name: string) => params.get(name) ?? ""
  const day = (name: string) => (isDay(text(name)) ? text(name) : "")
  const sort = text("sort")
  const page = Number(params.get("page"))
  return {
    search: text("q"),
    projectId: text("project"),
    sender: text("sender"),
    recipient: text("recipient"),
    from: day("from"),
    to: day("to"),
    hasAttachments: params.get("attachments") === "1",
    unread: params.get("unread") === "1",
    sort: Object.hasOwn(SORT_OPTIONS, sort) ? (sort as SortKey) : "newest",
    page: Number.isInteger(page) && page > 0 ? page : 1,
  }
}

const PARAMS: Record<keyof InboxFilters, string> = {
  search: "q",
  projectId: "project",
  sender: "sender",
  recipient: "recipient",
  from: "from",
  to: "to",
  hasAttachments: "attachments",
  unread: "unread",
  sort: "sort",
  page: "page",
}

/** Returns new parameters with `changes` applied; defaults are left out. */
export function withFilters(
  current: URLSearchParams,
  changes: Partial<InboxFilters>
): URLSearchParams {
  const next = new URLSearchParams(current)
  // Any change other than paging starts again from the first page.
  if (!("page" in changes)) next.delete("page")
  for (const [key, value] of Object.entries(changes) as [
    keyof InboxFilters,
    string | number | boolean,
  ][]) {
    const isDefault =
      value === "" ||
      value === false ||
      (key === "page" && value === 1) ||
      (key === "sort" && value === "newest")
    if (isDefault) next.delete(PARAMS[key])
    else next.set(PARAMS[key], value === true ? "1" : String(value))
  }
  return next
}

/** Start of the given local day, shifted by `addDays`. */
function localMidnight(day: string, addDays = 0): string {
  const [year = 0, month = 1, date = 1] = day.split("-").map(Number)
  return new Date(year, month - 1, date + addDays).toISOString()
}

export function toQuery(filters: InboxFilters, fixedProjectId?: string): EmailQuery {
  const { sort, order } = SORT_OPTIONS[filters.sort]
  return {
    projectId: fixedProjectId ?? (filters.projectId || undefined),
    search: filters.search || undefined,
    sender: filters.sender || undefined,
    recipient: filters.recipient || undefined,
    receivedAfter: filters.from ? localMidnight(filters.from) : undefined,
    // The API's upper bound is exclusive.
    receivedBefore: filters.to ? localMidnight(filters.to, 1) : undefined,
    hasAttachments: filters.hasAttachments || undefined,
    unread: filters.unread || undefined,
    sort,
    order,
    page: filters.page,
    pageSize: PAGE_SIZE,
  }
}

/** How many filters (not search, sort or page) are narrowing the list. */
export function activeFilterCount(filters: InboxFilters): number {
  return [
    filters.projectId,
    filters.sender,
    filters.recipient,
    filters.from || filters.to,
    filters.hasAttachments,
    filters.unread,
  ].filter(Boolean).length
}

export const CLEARED_FILTERS: Partial<InboxFilters> = {
  projectId: "",
  sender: "",
  recipient: "",
  from: "",
  to: "",
  hasAttachments: false,
  unread: false,
}
