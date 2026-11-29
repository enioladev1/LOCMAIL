import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react"
import {
  DashboardSquare01Icon,
  Folder01Icon,
  HardDriveIcon,
  Mail01Icon,
  MailOpen01Icon,
  Settings01Icon,
} from "@hugeicons/core-free-icons"
import { Link, useLocation } from "react-router"

import { CopyButton } from "@/components/copy-button"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from "@/components/ui/sidebar"
import type { StreamStatus } from "@/lib/events"
import { useOverview, useSystemInfo } from "@/lib/queries"
import { cn } from "@/lib/utils"

const NAVIGATION: { to: string; label: string; icon: IconSvgElement }[] = [
  { to: "/", label: "Dashboard", icon: DashboardSquare01Icon },
  { to: "/projects", label: "Projects", icon: Folder01Icon },
  { to: "/emails", label: "All Emails", icon: MailOpen01Icon },
  { to: "/storage", label: "Storage Management", icon: HardDriveIcon },
  { to: "/settings", label: "Settings", icon: Settings01Icon },
]

/** The current page is marked in the brand colour. */
const ACTIVE_ITEM =
  "data-active:bg-primary data-active:text-primary-foreground data-active:hover:bg-primary data-active:hover:text-primary-foreground data-active:active:bg-primary data-active:active:text-primary-foreground"

const STATUS: Record<StreamStatus, { label: string; dot: string }> = {
  connected: { label: "Engine running", dot: "bg-primary" },
  connecting: { label: "Connecting…", dot: "animate-pulse bg-muted-foreground" },
  disconnected: { label: "Engine unreachable", dot: "bg-destructive" },
}

export function AppSidebar({ status }: { status: StreamStatus }) {
  const { pathname } = useLocation()
  const { setOpenMobile } = useSidebar()
  const unread = useOverview().data?.unreadCount ?? 0
  const system = useSystemInfo().data
  const smtp = system ? `${system.smtpHost}:${system.smtpPort}` : null

  return (
    <Sidebar variant="floating" collapsible="icon">
      <SidebarHeader>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton size="lg" asChild>
              <Link to="/" onClick={() => setOpenMobile(false)}>
                <span className="flex size-8 shrink-0 items-center justify-center rounded-md bg-primary text-primary-foreground">
                  <HugeiconsIcon icon={Mail01Icon} strokeWidth={2} className="size-4" />
                </span>
                <span className="flex flex-col leading-tight">
                  <span className="text-sm font-semibold tracking-tight">LOC MAIL</span>
                  <span className="text-[0.625rem] text-muted-foreground">
                    Local mail capture
                  </span>
                </span>
              </Link>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup>
          <SidebarGroupContent>
            <SidebarMenu>
              {NAVIGATION.map(({ to, label, icon }) => {
                const active = to === "/" ? pathname === "/" : pathname.startsWith(to)
                return (
                  <SidebarMenuItem key={to}>
                    <SidebarMenuButton
                      asChild
                      isActive={active}
                      tooltip={label}
                      className={ACTIVE_ITEM}
                    >
                      <Link
                        to={to}
                        aria-current={active ? "page" : undefined}
                        onClick={() => setOpenMobile(false)}
                      >
                        <HugeiconsIcon icon={icon} strokeWidth={2} />
                        <span>{label}</span>
                      </Link>
                    </SidebarMenuButton>
                    {to === "/emails" && unread > 0 && (
                      <SidebarMenuBadge
                        aria-label={`${unread} unread`}
                        className="peer-hover/menu-button:peer-data-active/menu-button:text-primary-foreground peer-data-active/menu-button:text-primary-foreground"
                      >
                        {unread > 999 ? "999+" : unread}
                      </SidebarMenuBadge>
                    )}
                  </SidebarMenuItem>
                )
              })}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter className="group-data-[collapsible=icon]:items-center">
        <div className="flex items-center gap-2 px-2 py-1" role="status">
          <span
            className={cn("size-2 shrink-0 rounded-full", STATUS[status].dot)}
            aria-hidden="true"
          />
          <span className="truncate text-xs group-data-[collapsible=icon]:sr-only">
            {STATUS[status].label}
          </span>
        </div>
        {smtp && (
          <div className="flex items-center justify-between gap-2 rounded-md border px-2 py-1 group-data-[collapsible=icon]:hidden">
            <span className="truncate font-mono text-[0.625rem] text-muted-foreground">
              SMTP {smtp}
            </span>
            <CopyButton value={smtp} label="Copy SMTP address" />
          </div>
        )}
      </SidebarFooter>
      <SidebarRail />
    </Sidebar>
  )
}
