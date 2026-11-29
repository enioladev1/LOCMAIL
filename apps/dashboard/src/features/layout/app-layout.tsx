import { Suspense, useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import { Alert02Icon } from "@hugeicons/core-free-icons"
import { Outlet } from "react-router"

import { ModeToggle } from "@/components/mode-toggle"
import { LoadingRows } from "@/components/query-state"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Separator } from "@/components/ui/separator"
import { SidebarInset, SidebarProvider, SidebarTrigger } from "@/components/ui/sidebar"
import { EngineGate } from "@/features/desktop/engine-gate"
import { useSystemInfo } from "@/lib/queries"
import { isDesktop } from "@/lib/platform"

import { AppSidebar } from "./app-sidebar"
import { HeaderSlotContext } from "./header-slot-context"
import { useLiveUpdates } from "./use-live-updates"

/** The frame around every page. */
export default function AppLayout() {
  return isDesktop ? (
    <EngineGate>
      <Shell />
    </EngineGate>
  ) : (
    <Shell />
  )
}

/** The sidebar remembers its state in this cookie (shadcn/ui behaviour). */
const sidebarWasCollapsed = () => document.cookie.includes("sidebar_state=false")

function Shell() {
  const status = useLiveUpdates()
  const system = useSystemInfo().data
  const [headerSlot, setHeaderSlot] = useState<HTMLElement | null>(null)

  return (
    <SidebarProvider defaultOpen={!sidebarWasCollapsed()}>
      <AppSidebar status={status} />
      <SidebarInset className="min-w-0">
        <header className="sticky top-0 z-10 flex h-12 shrink-0 items-center gap-2 border-b bg-background/95 px-3 backdrop-blur">
          <SidebarTrigger />
          <Separator orientation="vertical" className="my-auto h-4" />
          <div ref={setHeaderSlot} className="flex min-w-0 flex-1 items-center gap-2" />
          <ModeToggle />
        </header>
        {system?.exposedToNetwork && (
          <div className="p-3 pb-0">
            <Alert variant="destructive">
              <HugeiconsIcon icon={Alert02Icon} strokeWidth={2} />
              <AlertTitle>The SMTP server is reachable from your network</AlertTitle>
              <AlertDescription>
                The SMTP server listens on a non-loopback address, so credentials and
                messages sent to it travel unencrypted.
              </AlertDescription>
            </Alert>
          </div>
        )}
        <HeaderSlotContext value={headerSlot}>
          <Suspense
            fallback={
              <div className="p-6">
                <LoadingRows />
              </div>
            }
          >
            <Outlet />
          </Suspense>
        </HeaderSlotContext>
      </SidebarInset>
    </SidebarProvider>
  )
}
