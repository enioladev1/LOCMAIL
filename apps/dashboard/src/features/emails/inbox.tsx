/**
 * The mail client view: a filterable list beside the open message. Used for all
 * mail and, with a fixed project, inside a project.
 */
import { useEffect, useState, useSyncExternalStore } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  Delete02Icon,
  Mail01Icon,
  MailOpen01Icon,
  Search01Icon,
} from "@hugeicons/core-free-icons"
import { useNavigate, useParams, useSearchParams } from "react-router"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group"
import {
  Pagination,
  PaginationContent,
  PaginationItem,
  PaginationNext,
  PaginationPrevious,
} from "@/components/ui/pagination"
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@/components/ui/resizable"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { formatNumber, plural } from "@/lib/format"
import { useDeleteEmails, useEmails } from "@/lib/queries"
import { cn } from "@/lib/utils"

import { EmailDetailPane } from "./email-detail"
import { EmailList } from "./email-list"
import { InboxFiltersPopover } from "./inbox-filters"
import {
  activeFilterCount,
  CLEARED_FILTERS,
  PAGE_SIZE,
  parseFilters,
  SORT_OPTIONS,
  toQuery,
  withFilters,
  type InboxFilters,
  type SortKey,
} from "./search-params"
import { useDebouncedInput } from "./use-debounced-input"

const SPLIT_VIEW = "(min-width: 1024px)"

function useSplitView() {
  return useSyncExternalStore(
    (onChange) => {
      const query = window.matchMedia(SPLIT_VIEW)
      query.addEventListener("change", onChange)
      return () => query.removeEventListener("change", onChange)
    },
    () => window.matchMedia(SPLIT_VIEW).matches
  )
}

export function Inbox({
  projectId,
  basePath,
}: {
  /** Restricts the inbox to one project. */
  projectId?: string
  /** Messages open at `<basePath>/emails/:emailId`, or `/emails/:emailId`. */
  basePath: string
}) {
  const { emailId } = useParams()
  const [params, setParams] = useSearchParams()
  const navigate = useNavigate()
  const split = useSplitView()
  const search = params.toString()
  const suffix = search ? `?${search}` : ""
  const listPath = basePath || "/emails"
  const linkTo = (id: string) => `${basePath}/emails/${id}${suffix}`
  const backToList = () => void navigate(`${listPath}${suffix}`, { replace: true })

  const list = (
    <EmailListPane
      projectId={projectId}
      activeId={emailId}
      filters={parseFilters(params)}
      onChange={(changes) =>
        setParams((current) => withFilters(current, changes), { replace: true })
      }
      linkTo={linkTo}
      onDeleted={(ids) => {
        if (emailId && ids.includes(emailId)) backToList()
      }}
    />
  )
  const detail = emailId ? (
    <EmailDetailPane
      key={emailId}
      emailId={emailId}
      showBack={!split}
      onBack={backToList}
      onDeleted={backToList}
    />
  ) : (
    <Empty className="h-full">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <HugeiconsIcon icon={MailOpen01Icon} />
        </EmptyMedia>
        <EmptyTitle>No email selected</EmptyTitle>
        <EmptyDescription>
          Choose a message to inspect its content, headers and source.
        </EmptyDescription>
      </EmptyHeader>
    </Empty>
  )

  if (!split) return <div className="h-full min-h-0">{emailId ? detail : list}</div>

  return (
    <ResizablePanelGroup orientation="horizontal">
      <ResizablePanel id="list" defaultSize="36%" minSize="280px" maxSize="55%">
        {list}
      </ResizablePanel>
      <ResizableHandle withHandle />
      <ResizablePanel id="detail">{detail}</ResizablePanel>
    </ResizablePanelGroup>
  )
}

function EmailListPane({
  projectId,
  activeId,
  filters,
  onChange,
  linkTo,
  onDeleted,
}: {
  projectId: string | undefined
  activeId: string | undefined
  filters: InboxFilters
  onChange: (changes: Partial<InboxFilters>) => void
  linkTo: (emailId: string) => string
  onDeleted: (ids: string[]) => void
}) {
  const query = toQuery(filters, projectId)
  const emails = useEmails(query)
  const remove = useDeleteEmails()
  const [search, setSearch] = useDebouncedInput(filters.search, (value) =>
    onChange({ search: value })
  )
  const [selection, setSelection] = useState<ReadonlySet<string>>(new Set())

  const items = emails.data?.items ?? []
  // Only messages on screen can be acted on.
  const selectedIds = items.filter((email) => selection.has(email.id)).map((e) => e.id)
  const selected: ReadonlySet<string> = new Set(selectedIds)
  const total = emails.data?.total ?? 0
  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE))
  const narrowed = Boolean(filters.search) || activeFilterCount(filters) > 0

  // Deleting the last page's messages must not leave an empty page behind.
  const stranded =
    emails.data !== undefined && !emails.isPlaceholderData && filters.page > pages
  useEffect(() => {
    if (stranded) onChange({ page: pages })
  }, [stranded, pages, onChange])

  const goToPage = (page: number) => (event: React.MouseEvent) => {
    event.preventDefault()
    if (page >= 1 && page <= pages) onChange({ page })
  }

  return (
    <section className="flex h-full min-h-0 flex-col" aria-label="Email list">
      <div className="flex flex-col gap-2 border-b p-3">
        <InputGroup>
          <InputGroupInput
            type="search"
            value={search}
            maxLength={200}
            placeholder="Search subject, addresses and text"
            aria-label="Search emails"
            onChange={(event) => setSearch(event.target.value)}
          />
          <InputGroupAddon>
            <HugeiconsIcon icon={Search01Icon} strokeWidth={2} />
          </InputGroupAddon>
          {emails.isFetching && (
            <InputGroupAddon align="inline-end">
              <Spinner />
            </InputGroupAddon>
          )}
        </InputGroup>
        <div className="flex items-center gap-2">
          <Checkbox
            checked={
              selectedIds.length === 0
                ? false
                : selectedIds.length === items.length
                  ? true
                  : "indeterminate"
            }
            disabled={items.length === 0}
            onCheckedChange={(checked) =>
              setSelection(new Set(checked === true ? items.map((e) => e.id) : []))
            }
            aria-label="Select all emails on this page"
          />
          {selectedIds.length > 0 ? (
            <ConfirmDialog
              trigger={
                <Button variant="destructive">
                  <HugeiconsIcon
                    icon={Delete02Icon}
                    strokeWidth={2}
                    data-icon="inline-start"
                  />
                  Delete {formatNumber(selectedIds.length)}
                </Button>
              }
              title={`Delete ${plural(selectedIds.length, "email")}?`}
              description="The selected messages and their attachments are permanently removed."
              confirmLabel="Delete"
              destructive
              onConfirm={async () => {
                await remove.mutateAsync(selectedIds)
                setSelection(new Set())
                onDeleted(selectedIds)
              }}
            />
          ) : (
            <span className="text-xs text-muted-foreground" aria-live="polite">
              {emails.data ? plural(total, "email") : ""}
            </span>
          )}
          <div className="ml-auto flex items-center gap-2">
            <Select
              value={filters.sort}
              onValueChange={(sort) => onChange({ sort: sort as SortKey })}
            >
              <SelectTrigger aria-label="Sort emails">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {Object.entries(SORT_OPTIONS).map(([value, option]) => (
                    <SelectItem key={value} value={value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
            <InboxFiltersPopover
              filters={filters}
              showProject={!projectId}
              onChange={onChange}
            />
          </div>
        </div>
      </div>

      <div
        className={cn(
          "min-h-0 flex-1 overflow-y-auto",
          emails.isPlaceholderData && "opacity-60"
        )}
      >
        {emails.isPending ? (
          <div className="p-3">
            <LoadingRows rows={6} />
          </div>
        ) : emails.isError ? (
          <div className="p-3">
            <QueryError error={emails.error} onRetry={() => void emails.refetch()} />
          </div>
        ) : items.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <HugeiconsIcon icon={narrowed ? Search01Icon : Mail01Icon} />
              </EmptyMedia>
              <EmptyTitle>{narrowed ? "No matches" : "No emails yet"}</EmptyTitle>
              <EmptyDescription>
                {narrowed
                  ? "Try different words or remove some filters."
                  : "Messages appear here as soon as your application sends them."}
              </EmptyDescription>
            </EmptyHeader>
            {narrowed && (
              <EmptyContent>
                <Button
                  variant="outline"
                  onClick={() => {
                    setSearch("")
                    onChange({ ...CLEARED_FILTERS, search: "" })
                  }}
                >
                  Clear search and filters
                </Button>
              </EmptyContent>
            )}
          </Empty>
        ) : (
          <EmailList
            emails={items}
            activeId={activeId}
            selected={selected}
            showProject={!projectId}
            linkTo={linkTo}
            onSelect={(id, checked) => {
              const next = new Set(selected)
              if (checked) next.add(id)
              else next.delete(id)
              setSelection(next)
            }}
          />
        )}
      </div>

      {pages > 1 && (
        <div className="flex items-center justify-between gap-2 border-t px-3 py-2">
          <span className="text-xs tabular-nums text-muted-foreground">
            Page {formatNumber(filters.page)} of {formatNumber(pages)}
          </span>
          <Pagination className="mx-0 w-auto">
            <PaginationContent>
              <PaginationItem>
                <PaginationPrevious
                  href="#previous"
                  aria-disabled={filters.page <= 1}
                  className={cn(filters.page <= 1 && "pointer-events-none opacity-50")}
                  onClick={goToPage(filters.page - 1)}
                />
              </PaginationItem>
              <PaginationItem>
                <PaginationNext
                  href="#next"
                  aria-disabled={filters.page >= pages}
                  className={cn(
                    filters.page >= pages && "pointer-events-none opacity-50"
                  )}
                  onClick={goToPage(filters.page + 1)}
                />
              </PaginationItem>
            </PaginationContent>
          </Pagination>
        </div>
      )}
    </section>
  )
}
