import { lazy, Suspense } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import { Folder01Icon, Mail01Icon } from "@hugeicons/core-free-icons"
import { Link } from "react-router"

import { Page, PageHeader, Stat } from "@/components/page"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemTitle,
} from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { senderName } from "@/features/emails/sender"
import { NewProjectButton } from "@/features/projects/new-project-button"
import { StorageBreakdown } from "@/features/storage/storage-breakdown"
import type { Overview } from "@/lib/api/types"
import { formatBytes, formatListTime, formatNumber, plural } from "@/lib/format"
import { useOverview, useProjects } from "@/lib/queries"

// The charting library is large and only this page needs it.
const ActivityChart = lazy(() => import("./activity-chart"))

const ACTIVITY_DAYS = 14

export default function DashboardPage() {
  const overview = useOverview()
  return (
    <Page>
      <PageHeader
        title="Dashboard"
        description="Everything your applications have sent to this machine."
      />
      {overview.isPending ? (
        <LoadingRows rows={6} />
      ) : overview.isError ? (
        <QueryError error={overview.error} onRetry={() => void overview.refetch()} />
      ) : overview.data.projectCount === 0 ? (
        <Empty className="border border-dashed">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <HugeiconsIcon icon={Folder01Icon} />
            </EmptyMedia>
            <EmptyTitle>Start by creating a project</EmptyTitle>
            <EmptyDescription>
              A project gives your application SMTP credentials. Mail sent with them is
              captured here and never delivered.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <NewProjectButton label="Create your first project" />
          </EmptyContent>
        </Empty>
      ) : (
        <Summary data={overview.data} />
      )}
    </Page>
  )
}

function Summary({ data }: { data: Overview }) {
  const { storage } = data
  return (
    <>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Stat
          label="Emails received"
          value={formatNumber(data.totalReceived)}
          hint={`${formatNumber(storage.emailCount)} currently stored`}
        />
        <Stat label="Unread" value={formatNumber(data.unreadCount)} />
        <Stat label="Projects" value={formatNumber(data.projectCount)} />
        <Stat
          label="Storage used"
          value={formatBytes(storage.totalBytes)}
          hint={plural(storage.attachmentCount, "attachment")}
        />
      </div>
      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader>
            <CardTitle>Email activity</CardTitle>
            <CardDescription>
              Received per day over the last {ACTIVITY_DAYS} days
            </CardDescription>
          </CardHeader>
          <CardContent>
            <Suspense fallback={<Skeleton className="h-52 w-full" />}>
              <ActivityChart points={data.activity} days={ACTIVITY_DAYS} />
            </Suspense>
          </CardContent>
        </Card>
        <Card>
          <CardHeader>
            <CardTitle>Storage</CardTitle>
            <CardAction>
              <Button asChild variant="ghost" size="sm">
                <Link to="/storage">Manage</Link>
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <StorageBreakdown report={storage} />
          </CardContent>
        </Card>
      </div>
      <RecentEmails data={data} />
    </>
  )
}

function RecentEmails({ data }: { data: Overview }) {
  const firstProject = useProjects().data?.[0]
  return (
    <Card>
      <CardHeader>
        <CardTitle>Recent emails</CardTitle>
        <CardAction>
          <Button asChild variant="ghost" size="sm">
            <Link to="/emails">View all</Link>
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent>
        {data.recent.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <HugeiconsIcon icon={Mail01Icon} />
              </EmptyMedia>
              <EmptyTitle>Waiting for the first email</EmptyTitle>
              <EmptyDescription>
                Configure your application with a project&apos;s SMTP credentials and send
                a message.
              </EmptyDescription>
            </EmptyHeader>
            {firstProject && (
              <EmptyContent>
                <Button asChild variant="outline">
                  <Link to={`/projects/${firstProject.id}/setup`}>View SMTP setup</Link>
                </Button>
              </EmptyContent>
            )}
          </Empty>
        ) : (
          <ItemGroup className="gap-0 has-data-[size=xs]:gap-0">
            {data.recent.map((email) => (
              <Item key={email.id} asChild size="xs" role="listitem">
                <Link to={`/emails/${email.id}`}>
                  <ItemContent className="min-w-0">
                    <ItemTitle className="max-w-full">
                      <span className="truncate">{email.subject || "(no subject)"}</span>
                      {!email.isRead && <Badge>New</Badge>}
                    </ItemTitle>
                    <ItemDescription className="line-clamp-1">
                      {senderName(email)} → {email.toSummary}
                    </ItemDescription>
                  </ItemContent>
                  <ItemActions>
                    <Badge variant="outline">{email.projectName}</Badge>
                    <time
                      dateTime={email.receivedAt}
                      className="w-16 text-right text-[0.625rem] text-muted-foreground"
                    >
                      {formatListTime(email.receivedAt)}
                    </time>
                  </ItemActions>
                </Link>
              </Item>
            ))}
          </ItemGroup>
        )}
      </CardContent>
    </Card>
  )
}
