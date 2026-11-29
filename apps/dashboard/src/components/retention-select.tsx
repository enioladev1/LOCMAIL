import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { RETENTION_OPTIONS, retentionLabel } from "@/lib/format"

const INHERIT = "inherit"

interface CommonProps {
  id?: string
  disabled?: boolean
  className?: string
  "aria-label"?: string
}

function BaseSelect({
  value,
  onChange,
  inheritLabel,
  id,
  className,
  disabled,
  "aria-label": ariaLabel,
}: CommonProps & {
  value: string
  onChange: (value: string) => void
  inheritLabel?: string
}) {
  return (
    <Select value={value} disabled={disabled} onValueChange={onChange}>
      <SelectTrigger id={id} className={className} aria-label={ariaLabel}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectGroup>
          {inheritLabel && <SelectItem value={INHERIT}>{inheritLabel}</SelectItem>}
          {RETENTION_OPTIONS.map((days) => (
            <SelectItem key={days} value={String(days)}>
              {retentionLabel(days)}
            </SelectItem>
          ))}
        </SelectGroup>
      </SelectContent>
    </Select>
  )
}

/** The global retention period. */
export function RetentionSelect({
  value,
  onChange,
  ...props
}: CommonProps & { value: number; onChange: (days: number) => void }) {
  return (
    <BaseSelect
      {...props}
      value={String(value)}
      onChange={(next) => onChange(Number(next))}
    />
  )
}

/** A project's period, which may defer to the global one (`null`). */
export function ProjectRetentionSelect({
  value,
  inherited,
  onChange,
  ...props
}: CommonProps & {
  value: number | null
  /** The global period, shown on the inherit option. */
  inherited: number | undefined
  onChange: (days: number | null) => void
}) {
  const suffix =
    inherited === undefined ? "" : ` (${retentionLabel(inherited).toLowerCase()})`
  return (
    <BaseSelect
      {...props}
      value={value === null ? INHERIT : String(value)}
      inheritLabel={`Global${suffix}`}
      onChange={(next) => onChange(next === INHERIT ? null : Number(next))}
    />
  )
}
