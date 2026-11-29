import { useEffect, useRef, useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  ArrowLeft01Icon,
  Delete02Icon,
  Download01Icon,
  Mail01Icon,
} from "@hugeicons/core-free-icons"
import { Link } from "react-router"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { useDocumentTitle } from "@/lib/use-document-title"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { ApiError } from "@/lib/api/client"
import type { EmailDetail, EmailRecipient } from "@/lib/api/types"
import { formatBytes, formatDateTime } from "@/lib/format"
import { useDeleteEmails, useEmail, useSetEmailRead } from "@/lib/queries"

import { download } from "./downloads"
import { AttachmentsView, HeadersView, RawView, TextView } from "./email-sections"
import { HtmlPreview } from "./html-preview"

interface DetailProps {
  emailId: string
  showBack: boolean
  onBack: () => void
  onDeleted: () => void
}

export function EmailDetailPane({ emailId, showBack, onBack, onDeleted }: DetailProps) {
  // While this message is being deleted, the "mail changed" event must not
  // trigger a refetch that can only answer "not found".
  const [deleting, setDeleting] = useState(false)
  const email = useEmail(emailId, { enabled: !deleting })
  const backButton = showBack && (
    <Button variant="ghost" size="sm" className="self-start" onClick={onBack}>
      <HugeiconsIcon icon={ArrowLeft01Icon} strokeWidth={2} data-icon="inline-start" />
      Back to list
    </Button>
  )

  if (email.error instanceof ApiError && email.error.status === 404) {
    return (
      <Empty className="h-full">
        <EmptyHeader>
          <EmptyTitle>This email no longer exists</EmptyTitle>
          <EmptyDescription>
            It was deleted, or it expired under the retention policy.
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button variant="outline" onClick={onBack}>
            Back to list
          </Button>
        </EmptyContent>
      </Empty>
    )
  }
  if (email.isPending || email.isError) {
    return (
      <div className="flex flex-col gap-3 p-4">
        {backButton}
        {email.isError ? (
          <QueryError error={email.error} onRetry={() => void email.refetch()} />
        ) : (
          <LoadingRows rows={5} />
        )}
      </div>
    )
  }
  return (
    <EmailContent
      email={email.data}
      back={backButton}
      onDeleting={setDeleting}
      onDeleted={onDeleted}
    />
  )
}

function Recipients({
  label,
  recipients,
}: {
  label: string
  recipients: EmailRecipient[]
}) {
  if (recipients.length === 0) return null
  return (
    <>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-wrap gap-x-2 gap-y-1">
        {recipients.map((recipient, index) => (
          <span key={`${recipient.address}-${index}`} className="break-all">
            {recipient.name
              ? `${recipient.name} <${recipient.address}>`
              : recipient.address}
            {!recipient.inEnvelope && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Badge variant="outline" className="ml-1" tabIndex={0}>
                    Header only
                  </Badge>
                </TooltipTrigger>
                <TooltipContent>
                  Named in the headers but not given to the SMTP server, so a real server
                  would not deliver to this address.
                </TooltipContent>
              </Tooltip>
            )}
          </span>
        ))}
      </dd>
    </>
  )
}

function EmailContent({
  email,
  back,
  onDeleting,
  onDeleted,
}: {
  email: EmailDetail
  back: React.ReactNode
  onDeleting: (deleting: boolean) => void
  onDeleted: () => void
}) {
  useDocumentTitle(email.subject || "(no subject)")
  const setRead = useSetEmailRead()
  const remove = useDeleteEmails()
  const markRead = setRead.mutate

  // Opening marks a message read once; "mark unread" must then stick.
  const opened = useRef(false)
  useEffect(() => {
    if (opened.current) return
    opened.current = true
    if (!email.isRead) markRead({ emailId: email.id, isRead: true })
  }, [email.id, email.isRead, markRead])

  const of = (kind: EmailRecipient["kind"]) =>
    email.recipients.filter((recipient) => recipient.kind === kind)
  const from = email.fromName
    ? `${email.fromName} <${email.fromAddress}>`
    : email.fromAddress

  return (
    <article className="flex h-full min-h-0 flex-col">
      <header className="flex flex-col gap-3 border-b p-4">
        {back}
        <div className="flex flex-wrap items-start justify-between gap-2">
          <h2 className="min-w-0 flex-1 text-base font-semibold break-words">
            {email.subject || "(no subject)"}
          </h2>
          <div className="flex shrink-0 items-center gap-1">
            <Button
              variant="outline"
              size="sm"
              onClick={() => markRead({ emailId: email.id, isRead: !email.isRead })}
              disabled={setRead.isPending}
            >
              <HugeiconsIcon icon={Mail01Icon} strokeWidth={2} data-icon="inline-start" />
              Mark {email.isRead ? "unread" : "read"}
            </Button>
            <Button
              variant="outline"
              size="icon-sm"
              aria-label="Download .eml"
              onClick={() => void download({ emailId: email.id })}
            >
              <HugeiconsIcon icon={Download01Icon} strokeWidth={2} />
            </Button>
            <ConfirmDialog
              trigger={
                <Button variant="destructive" size="icon-sm" aria-label="Delete email">
                  <HugeiconsIcon icon={Delete02Icon} strokeWidth={2} />
                </Button>
              }
              title="Delete this email?"
              description="The message and its attachments are permanently removed."
              confirmLabel="Delete"
              destructive
              onConfirm={async () => {
                onDeleting(true)
                try {
                  await remove.mutateAsync([email.id])
                } catch (error) {
                  onDeleting(false)
                  throw error
                }
                onDeleted()
              }}
            />
          </div>
        </div>
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-muted-foreground">From</dt>
          <dd className="break-all">
            {from}
            {email.envelopeFrom && email.envelopeFrom !== email.fromAddress && (
              <span className="text-muted-foreground">
                {" "}
                (envelope: {email.envelopeFrom})
              </span>
            )}
          </dd>
          <Recipients label="To" recipients={of("to")} />
          <Recipients label="Cc" recipients={of("cc")} />
          <Recipients label="Bcc" recipients={of("bcc")} />
          {email.replyTo.length > 0 && (
            <>
              <dt className="text-muted-foreground">Reply-To</dt>
              <dd className="break-all">
                {email.replyTo.map((mailbox) => mailbox.address).join(", ")}
              </dd>
            </>
          )}
          <dt className="text-muted-foreground">Received</dt>
          <dd>
            {formatDateTime(email.receivedAt)}
            <span className="text-muted-foreground">
              {" "}
              · {formatBytes(email.size)} ·{" "}
              <Link
                to={`/projects/${email.projectId}`}
                className="underline-offset-4 hover:underline"
              >
                {email.projectName}
              </Link>
            </span>
          </dd>
        </dl>
      </header>
      <Tabs
        defaultValue={email.hasHtml ? "html" : "text"}
        className="min-h-0 flex-1 gap-0"
      >
        <div className="overflow-x-auto border-b px-4 py-1.5">
          <TabsList variant="line">
            {email.hasHtml && <TabsTrigger value="html">HTML</TabsTrigger>}
            <TabsTrigger value="text">Text</TabsTrigger>
            <TabsTrigger value="headers">Headers</TabsTrigger>
            <TabsTrigger value="raw">Raw</TabsTrigger>
            <TabsTrigger value="attachments">
              Attachments
              {email.attachments.length > 0 && (
                <Badge variant="secondary">{email.attachments.length}</Badge>
              )}
            </TabsTrigger>
          </TabsList>
        </div>
        {email.hasHtml && (
          <TabsContent value="html" className="min-h-80 overflow-hidden p-4">
            <HtmlPreview emailId={email.id} hasRemoteContent={email.hasRemoteContent} />
          </TabsContent>
        )}
        <TabsContent value="text" className="overflow-y-auto p-4">
          <TextView email={email} />
        </TabsContent>
        <TabsContent value="headers" className="overflow-y-auto p-4">
          <HeadersView email={email} />
        </TabsContent>
        <TabsContent value="raw" className="overflow-y-auto p-4">
          <RawView emailId={email.id} />
        </TabsContent>
        <TabsContent value="attachments" className="overflow-y-auto p-4">
          <AttachmentsView email={email} />
        </TabsContent>
      </Tabs>
    </article>
  )
}
