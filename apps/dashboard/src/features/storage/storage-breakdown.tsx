import { Progress } from "@/components/ui/progress"
import type { StorageReport } from "@/lib/api/types"
import { formatBytes } from "@/lib/format"

/** What the total on disk is made of. */
export function StorageBreakdown({ report }: { report: StorageReport }) {
  const parts = [
    { label: "Message content", bytes: report.contentBytes },
    { label: "Attachments", bytes: report.attachmentBytes },
    { label: "Database", bytes: report.databaseBytes },
    ...(report.backupBytes > 0
      ? [{ label: "Upgrade backups", bytes: report.backupBytes }]
      : []),
  ]
  const total = Math.max(report.totalBytes, 1)
  return (
    <ul className="flex flex-col gap-3">
      {parts.map((part) => {
        const share = Math.min(100, (part.bytes / total) * 100)
        return (
          <li key={part.label} className="flex flex-col gap-1.5">
            <div className="flex justify-between text-xs">
              <span>{part.label}</span>
              <span className="tabular-nums text-muted-foreground">
                {formatBytes(part.bytes)}
              </span>
            </div>
            <Progress value={share} aria-label={`${part.label} share of storage`} />
          </li>
        )
      })}
    </ul>
  )
}
