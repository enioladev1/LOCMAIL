import { Link, useRouteError } from "react-router"

import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"

export function NotFound() {
  return (
    <Empty className="min-h-[60svh]">
      <EmptyHeader>
        <EmptyTitle>Page not found</EmptyTitle>
        <EmptyDescription>There is nothing at this address.</EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button asChild>
          <Link to="/">Go to the dashboard</Link>
        </Button>
      </EmptyContent>
    </Empty>
  )
}

/** Shown if rendering a page fails, instead of a blank screen. */
export function RouteError() {
  const error = useRouteError()
  console.error(error)
  return (
    <Empty className="min-h-svh">
      <EmptyHeader>
        <EmptyTitle>Something broke on this page</EmptyTitle>
        <EmptyDescription>
          {error instanceof Error ? error.message : "An unexpected error occurred."}
        </EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button onClick={() => window.location.reload()}>Reload</Button>
      </EmptyContent>
    </Empty>
  )
}
