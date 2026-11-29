import { HugeiconsIcon } from "@hugeicons/react"
import { Calendar03Icon, FilterIcon } from "@hugeicons/core-free-icons"
import { format, parse } from "date-fns"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Calendar } from "@/components/ui/calendar"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { formatDate } from "@/lib/format"
import { useProjects } from "@/lib/queries"

import { activeFilterCount, CLEARED_FILTERS, type InboxFilters } from "./search-params"
import { useDebouncedInput } from "./use-debounced-input"

const ALL_PROJECTS = "all"
const DAY_FORMAT = "yyyy-MM-dd"

const toDate = (day: string) => (day ? parse(day, DAY_FORMAT, new Date()) : undefined)

function DateRangeField({
  filters,
  onChange,
}: {
  filters: InboxFilters
  onChange: (changes: Partial<InboxFilters>) => void
}) {
  const from = toDate(filters.from)
  const to = toDate(filters.to)
  const label =
    from && to
      ? `${formatDate(from.toISOString())} – ${formatDate(to.toISOString())}`
      : from
        ? `From ${formatDate(from.toISOString())}`
        : "Any date"
  return (
    <Field>
      <FieldLabel htmlFor="filter-date">Received</FieldLabel>
      <Popover>
        <PopoverTrigger asChild>
          <Button id="filter-date" variant="outline" className="justify-start">
            <HugeiconsIcon
              icon={Calendar03Icon}
              strokeWidth={2}
              data-icon="inline-start"
            />
            {label}
          </Button>
        </PopoverTrigger>
        <PopoverContent className="w-auto p-0" align="start">
          <Calendar
            mode="range"
            defaultMonth={from}
            selected={{ from, to }}
            onSelect={(range) =>
              onChange({
                from: range?.from ? format(range.from, DAY_FORMAT) : "",
                to: range?.to ? format(range.to, DAY_FORMAT) : "",
              })
            }
          />
        </PopoverContent>
      </Popover>
    </Field>
  )
}

function TextFilter({
  id,
  label,
  value,
  onCommit,
}: {
  id: string
  label: string
  value: string
  onCommit: (value: string) => void
}) {
  const [draft, setDraft] = useDebouncedInput(value, onCommit)
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Input
        id={id}
        value={draft}
        maxLength={200}
        placeholder="Name or address"
        autoComplete="off"
        onChange={(event) => setDraft(event.target.value)}
      />
    </Field>
  )
}

export function InboxFiltersPopover({
  filters,
  showProject,
  onChange,
}: {
  filters: InboxFilters
  showProject: boolean
  onChange: (changes: Partial<InboxFilters>) => void
}) {
  const projects = useProjects().data ?? []
  const count = activeFilterCount(showProject ? filters : { ...filters, projectId: "" })

  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="outline">
          <HugeiconsIcon icon={FilterIcon} strokeWidth={2} data-icon="inline-start" />
          Filters
          {count > 0 && <Badge variant="secondary">{count}</Badge>}
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-72" align="end">
        <FieldGroup className="gap-3">
          {showProject && (
            <Field>
              <FieldLabel htmlFor="filter-project">Project</FieldLabel>
              <Select
                value={filters.projectId || ALL_PROJECTS}
                onValueChange={(value) =>
                  onChange({ projectId: value === ALL_PROJECTS ? "" : value })
                }
              >
                <SelectTrigger id="filter-project" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    <SelectItem value={ALL_PROJECTS}>All projects</SelectItem>
                    {projects.map((project) => (
                      <SelectItem key={project.id} value={project.id}>
                        {project.name}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </SelectContent>
              </Select>
            </Field>
          )}
          <TextFilter
            id="filter-sender"
            label="Sender"
            value={filters.sender}
            onCommit={(sender) => onChange({ sender })}
          />
          <TextFilter
            id="filter-recipient"
            label="Recipient"
            value={filters.recipient}
            onCommit={(recipient) => onChange({ recipient })}
          />
          <DateRangeField filters={filters} onChange={onChange} />
          <Field orientation="horizontal">
            <FieldLabel htmlFor="filter-attachments">Has attachments</FieldLabel>
            <Switch
              id="filter-attachments"
              checked={filters.hasAttachments}
              onCheckedChange={(hasAttachments) => onChange({ hasAttachments })}
            />
          </Field>
          <Field orientation="horizontal">
            <FieldLabel htmlFor="filter-unread">Unread only</FieldLabel>
            <Switch
              id="filter-unread"
              checked={filters.unread}
              onCheckedChange={(unread) => onChange({ unread })}
            />
          </Field>
          <Button
            variant="ghost"
            disabled={count === 0}
            onClick={() => onChange(CLEARED_FILTERS)}
          >
            Clear filters
          </Button>
        </FieldGroup>
      </PopoverContent>
    </Popover>
  )
}
