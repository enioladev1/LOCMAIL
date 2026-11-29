/** Desktop only: waits for a running engine before showing the dashboard. */
import type { ReactNode } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { HugeiconsIcon } from "@hugeicons/react"
import { PlayIcon, ServerStack01Icon } from "@hugeicons/core-free-icons"

import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Spinner } from "@/components/ui/spinner"
import { errorMessage } from "@/lib/api/client"
import { desktop } from "@/lib/platform"

import { useEngineStatus } from "./use-engine-status"

export function EngineGate({ children }: { children: ReactNode }) {
  const client = useQueryClient()
  const status = useEngineStatus()
  const start = useMutation({
    mutationFn: desktop.start,
    onSuccess: () => client.invalidateQueries(),
  })

  if (status.data?.running) return children

  return (
    <main className="flex min-h-svh items-center justify-center p-4">
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon">
            {status.isPending ? <Spinner /> : <HugeiconsIcon icon={ServerStack01Icon} />}
          </EmptyMedia>
          <EmptyTitle>
            {status.isPending ? "Connecting to the engine" : "The engine is stopped"}
          </EmptyTitle>
          <EmptyDescription>
            {start.error
              ? errorMessage(start.error)
              : status.error
                ? errorMessage(status.error)
                : "No email is being captured while the engine is not running."}
          </EmptyDescription>
        </EmptyHeader>
        {!status.isPending && (
          <EmptyContent>
            <Button onClick={() => start.mutate()} disabled={start.isPending}>
              {start.isPending ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <HugeiconsIcon icon={PlayIcon} strokeWidth={2} data-icon="inline-start" />
              )}
              Start engine
            </Button>
          </EmptyContent>
        )}
      </Empty>
    </main>
  )
}
