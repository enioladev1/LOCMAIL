import { HugeiconsIcon } from "@hugeicons/react"
import { Attachment01Icon } from "@hugeicons/core-free-icons"
import { Link } from "react-router"

import { Badge } from "@/components/ui/badge"
import { Checkbox } from "@/components/ui/checkbox"
import { Item, ItemContent } from "@/components/ui/item"
import type { EmailSummary } from "@/lib/api/types"
import { formatDateTime, formatListTime } from "@/lib/format"
import { cn } from "@/lib/utils"

import { senderName } from "./sender"

export function EmailList({
  emails,
  activeId,
  selected,
  showProject,
  linkTo,
  onSelect,
}: {
  emails: EmailSummary[]
  activeId: string | undefined
  selected: ReadonlySet<string>
  showProject: boolean
  linkTo: (emailId: string) => string
  onSelect: (emailId: string, selected: boolean) => void
}) {
  return (
    <ul aria-label="Emails">
      {emails.map((email) => (
        <li
          key={email.id}
          className={cn(
            "flex items-start gap-2 border-b pl-3",
            email.id === activeId && "bg-muted"
          )}
        >
          <Checkbox
            className="mt-3"
            checked={selected.has(email.id)}
            onCheckedChange={(checked) => onSelect(email.id, checked === true)}
            aria-label={`Select email: ${email.subject || "no subject"}`}
          />
          <Item asChild size="xs" className="min-w-0 flex-1 flex-nowrap rounded-none">
            <Link
              to={linkTo(email.id)}
              aria-current={email.id === activeId ? "page" : undefined}
            >
              <ItemContent className="min-w-0 gap-0.5">
                <span className="flex items-center gap-2">
                  {!email.isRead && (
                    <span className="size-1.5 shrink-0 rounded-full bg-primary">
                      <span className="sr-only">Unread</span>
                    </span>
                  )}
                  <span
                    className={cn(
                      "truncate",
                      email.isRead ? "text-muted-foreground" : "font-semibold"
                    )}
                  >
                    {senderName(email)}
                  </span>
                  <time
                    dateTime={email.receivedAt}
                    title={formatDateTime(email.receivedAt)}
                    className="ml-auto shrink-0 text-[0.625rem] tabular-nums text-muted-foreground"
                  >
                    {formatListTime(email.receivedAt)}
                  </time>
                </span>
                <span className={cn("truncate", !email.isRead && "font-medium")}>
                  {email.subject || "(no subject)"}
                </span>
                <span className="truncate text-muted-foreground">
                  {email.preview || "No text content"}
                </span>
                {(showProject || email.attachmentCount > 0) && (
                  <span className="mt-1 flex items-center gap-1.5">
                    {showProject && (
                      <Badge variant="outline" className="max-w-40">
                        <span className="truncate">{email.projectName}</span>
                      </Badge>
                    )}
                    {email.attachmentCount > 0 && (
                      <Badge variant="secondary">
                        <HugeiconsIcon
                          icon={Attachment01Icon}
                          strokeWidth={2}
                          data-icon="inline-start"
                        />
                        {email.attachmentCount}
                        <span className="sr-only">attachments</span>
                      </Badge>
                    )}
                  </span>
                )}
              </ItemContent>
            </Link>
          </Item>
        </li>
      ))}
    </ul>
  )
}
