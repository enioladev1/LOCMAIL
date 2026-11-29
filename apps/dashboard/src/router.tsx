import type { ComponentType } from "react"
import { createBrowserRouter, type RouteObject } from "react-router"

import { LoadingRows } from "@/components/query-state"
import AppLayout from "@/features/layout/app-layout"
import { NotFound, RouteError } from "@/features/layout/not-found"

/** Pages load on demand. */
const page = (load: () => Promise<{ default: ComponentType }>) => async () => ({
  Component: (await load()).default,
})

/** Shown while the first page's code is fetched. */
const hydrateFallback = (
  <div className="p-6">
    <LoadingRows />
  </div>
)

const project = page(() => import("@/features/projects/project-page"))
const emails = page(() => import("@/features/emails/emails-page"))

export const routes: RouteObject[] = [
  {
    path: "/",
    element: <AppLayout />,
    errorElement: <RouteError />,
    hydrateFallbackElement: hydrateFallback,
    children: [
      { index: true, lazy: page(() => import("@/features/dashboard/dashboard-page")) },
      { path: "projects", lazy: page(() => import("@/features/projects/projects-page")) },
      { path: "projects/:projectId", lazy: project },
      { path: "projects/:projectId/emails/:emailId", lazy: project },
      { path: "projects/:projectId/setup", lazy: project },
      { path: "projects/:projectId/storage", lazy: project },
      { path: "projects/:projectId/settings", lazy: project },
      { path: "emails", lazy: emails },
      { path: "emails/:emailId", lazy: emails },
      { path: "storage", lazy: page(() => import("@/features/storage/storage-page")) },
      { path: "settings", lazy: page(() => import("@/features/settings/settings-page")) },
      { path: "*", element: <NotFound /> },
    ],
  },
]

export const createRouter = () => createBrowserRouter(routes)
