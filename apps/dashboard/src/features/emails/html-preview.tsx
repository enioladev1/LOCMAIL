/**
 * The HTML body, rendered by the engine and loaded into a sandboxed frame.
 *
 * The frame gets no `allow-scripts` and no `allow-same-origin`, and the engine
 * serves the document under its own `default-src 'none'` policy, so nothing in
 * an email can run or reach the dashboard.
 */
import { useState } from "react"
import { useQuery } from "@tanstack/react-query"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  ComputerIcon,
  Image01Icon,
  SmartPhone01Icon,
  Tablet01Icon,
} from "@hugeicons/core-free-icons"

import { QueryError } from "@/components/query-state"
import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { engineUrl } from "@/lib/connection"
import { cn } from "@/lib/utils"

const WIDTHS = {
  phone: { label: "Phone width", icon: SmartPhone01Icon, className: "w-[375px]" },
  tablet: { label: "Tablet width", icon: Tablet01Icon, className: "w-[768px]" },
  full: { label: "Full width", icon: ComputerIcon, className: "w-full" },
} as const

type Width = keyof typeof WIDTHS

export function HtmlPreview({
  emailId,
  hasRemoteContent,
}: {
  emailId: string
  hasRemoteContent: boolean
}) {
  const [allowRemote, setAllowRemote] = useState(false)
  const [width, setWidth] = useState<Width>("full")
  const engine = useQuery({
    queryKey: ["engine-url"],
    queryFn: engineUrl,
    // Ask again for every preview: a restarted desktop engine may have moved.
    gcTime: 0,
  })
  const source =
    engine.data &&
    new URL(
      `/content/emails/${encodeURIComponent(emailId)}/preview${allowRemote ? "?remote=true" : ""}`,
      engine.data
    ).toString()

  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <p className="text-xs text-muted-foreground">
          Sandboxed preview. Scripts never run.
        </p>
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          value={width}
          onValueChange={(value) => value && setWidth(value as Width)}
          aria-label="Preview width"
        >
          {Object.entries(WIDTHS).map(([value, option]) => (
            <ToggleGroupItem key={value} value={value} aria-label={option.label}>
              <HugeiconsIcon icon={option.icon} strokeWidth={2} />
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      {hasRemoteContent && !allowRemote && (
        <Alert>
          <HugeiconsIcon icon={Image01Icon} strokeWidth={2} />
          <AlertTitle>Remote content blocked</AlertTitle>
          <AlertDescription>
            Loading it tells the remote server that this message was opened.
          </AlertDescription>
          <AlertAction>
            <Button variant="outline" size="sm" onClick={() => setAllowRemote(true)}>
              Load images
            </Button>
          </AlertAction>
        </Alert>
      )}
      <div className="min-h-0 flex-1 overflow-auto rounded-lg border bg-muted/40">
        {engine.isError ? (
          <div className="p-3">
            <QueryError error={engine.error} onRetry={() => void engine.refetch()} />
          </div>
        ) : source ? (
          <iframe
            key={source}
            src={source}
            title="Email preview"
            sandbox="allow-popups allow-popups-to-escape-sandbox"
            referrerPolicy="no-referrer"
            // Email designs assume a white page, in either theme.
            className={cn("mx-auto block h-full bg-white", WIDTHS[width].className)}
          />
        ) : (
          <Skeleton className="h-full w-full" />
        )}
      </div>
    </div>
  )
}
