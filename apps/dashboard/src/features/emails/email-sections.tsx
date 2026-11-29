/** The plain-text, headers, source and attachment views of a message. */
import { HugeiconsIcon } from "@hugeicons/react"
import {
  Download01Icon,
  File01Icon,
  InformationCircleIcon,
} from "@hugeicons/core-free-icons"

import { CopyButton } from "@/components/copy-button"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty"
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { EmailDetail } from "@/lib/api/types"
import { formatBytes } from "@/lib/format"
import { useRawSource } from "@/lib/queries"

import { download } from "./downloads"
import { linkify } from "./linkify"

function Notice({ title, children }: { title: string; children: string }) {
  return (
    <Alert>
      <HugeiconsIcon icon={InformationCircleIcon} strokeWidth={2} />
      <AlertTitle>{title}</AlertTitle>
      <AlertDescription>{children}</AlertDescription>
    </Alert>
  )
}

const CODE_BLOCK =
  "rounded-lg border bg-muted/40 p-3 text-xs/relaxed whitespace-pre-wrap break-words"

export function TextView({ email }: { email: EmailDetail }) {
  if (!email.textBody) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyTitle>No text content</EmptyTitle>
          <EmptyDescription>This message has no readable text.</EmptyDescription>
        </EmptyHeader>
      </Empty>
    )
  }
  return (
    <div className="flex flex-col gap-2">
      {!email.hasText && (
        <Notice title="Converted from HTML">
          This message has no plain-text part. Recipients using a text-only client would
          not see it like this.
        </Notice>
      )}
      {email.textTruncated && (
        <Notice title="Shortened">
          Only the beginning is shown. Download the message to see all of it.
        </Notice>
      )}
      <pre className={`${CODE_BLOCK} font-sans`}>{linkify(email.textBody)}</pre>
    </div>
  )
}

export function HeadersView({ email }: { email: EmailDetail }) {
  const all = email.headers.map((h) => `${h.name}: ${h.value}`).join("\n")
  return (
    <div className="flex flex-col gap-2">
      <div className="flex justify-end">
        <CopyButton value={all} label="Copy all headers" variant="outline" />
      </div>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead className="w-48">Header</TableHead>
            <TableHead>Value</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {email.headers.map((header, index) => (
            <TableRow key={`${header.name}-${index}`}>
              <TableCell className="align-top font-mono font-medium">
                {header.name}
              </TableCell>
              <TableCell className="font-mono break-all whitespace-normal">
                {header.value}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

export function RawView({ emailId }: { emailId: string }) {
  const raw = useRawSource(emailId)
  if (raw.isPending) return <LoadingRows />
  if (raw.isError) {
    return <QueryError error={raw.error} onRetry={() => void raw.refetch()} />
  }
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs text-muted-foreground">
          {formatBytes(raw.data.size)}
        </span>
        <div className="flex gap-1">
          <CopyButton value={raw.data.content} label="Copy source" variant="outline" />
          <Button variant="outline" size="sm" onClick={() => void download({ emailId })}>
            <HugeiconsIcon
              icon={Download01Icon}
              strokeWidth={2}
              data-icon="inline-start"
            />
            Download .eml
          </Button>
        </div>
      </div>
      {raw.data.truncated && (
        <Notice title="Shortened">
          Only the first megabyte is shown. Download the message to see all of it.
        </Notice>
      )}
      <pre className={`${CODE_BLOCK} font-mono`}>{raw.data.content}</pre>
    </div>
  )
}

export function AttachmentsView({ email }: { email: EmailDetail }) {
  if (email.attachments.length === 0) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyTitle>No attachments</EmptyTitle>
          <EmptyDescription>
            {email.attachmentsCleared
              ? "Attachment data was removed from this message by a storage cleanup."
              : "This message has none."}
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    )
  }
  return (
    <ItemGroup>
      {email.attachments.map((attachment) => (
        <Item key={attachment.id} variant="outline" role="listitem">
          <ItemMedia variant="icon">
            <HugeiconsIcon icon={File01Icon} strokeWidth={2} />
          </ItemMedia>
          <ItemContent className="min-w-0">
            <ItemTitle className="break-all">
              {attachment.filename}
              {attachment.isInline && <Badge variant="outline">Inline</Badge>}
            </ItemTitle>
            <ItemDescription>
              {attachment.contentType} · {formatBytes(attachment.size)}
              {attachment.contentId && ` · cid:${attachment.contentId}`}
            </ItemDescription>
          </ItemContent>
          <ItemActions>
            <Button
              variant="outline"
              size="sm"
              aria-label={`Download ${attachment.filename}`}
              onClick={() =>
                void download({ emailId: email.id, attachmentId: attachment.id })
              }
            >
              <HugeiconsIcon
                icon={Download01Icon}
                strokeWidth={2}
                data-icon="inline-start"
              />
              Download
            </Button>
          </ItemActions>
        </Item>
      ))}
    </ItemGroup>
  )
}
