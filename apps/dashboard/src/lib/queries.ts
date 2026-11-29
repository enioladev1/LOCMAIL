/** Server state: query definitions and the mutations that invalidate them. */
import {
  keepPreviousData,
  QueryClient,
  useMutation,
  useQuery,
  useQueryClient,
  type QueryKey,
} from "@tanstack/react-query"
import { toast } from "sonner"

import { api, ApiError, errorMessage, unwrap } from "@/lib/api/client"
import type {
  EmailQuery,
  ProjectDetails,
  ProjectSettings,
  Settings,
} from "@/lib/api/types"

export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      queries: {
        // Live updates arrive over the event stream; this only limits refetches
        // while navigating around.
        staleTime: 15_000,
        retry: (failures, error) =>
          error instanceof ApiError &&
          (error.status === 0 || error.status >= 500) &&
          failures < 2,
      },
    },
  })
}

export const keys = {
  overview: ["overview"] as const,
  projects: ["projects"] as const,
  project: (id: string) => ["projects", id] as const,
  emails: ["emails"] as const,
  emailList: (query: EmailQuery) => ["emails", query] as const,
  email: (id: string) => ["email", id] as const,
  emailRaw: (id: string) => ["email", id, "raw"] as const,
  storage: ["storage"] as const,
  settings: ["settings"] as const,
  system: ["system"] as const,
}

export const useOverview = () =>
  useQuery({
    queryKey: keys.overview,
    queryFn: ({ signal }) =>
      unwrap(api.GET("/api/v1/overview", { signal, params: { query: { days: 14 } } })),
  })

export const useProjects = () =>
  useQuery({
    queryKey: keys.projects,
    queryFn: ({ signal }) => unwrap(api.GET("/api/v1/projects", { signal })),
  })

export const useProject = (projectId: string) =>
  useQuery({
    queryKey: keys.project(projectId),
    queryFn: ({ signal }) =>
      unwrap(
        api.GET("/api/v1/projects/{projectId}", {
          signal,
          params: { path: { projectId } },
        })
      ),
  })

export const useEmails = (query: EmailQuery) =>
  useQuery({
    queryKey: keys.emailList(query),
    queryFn: ({ signal }) =>
      unwrap(api.GET("/api/v1/emails", { signal, params: { query } })),
    // Keep the current page on screen while the next one loads.
    placeholderData: keepPreviousData,
  })

export const useEmail = (emailId: string, { enabled = true } = {}) =>
  useQuery({
    queryKey: keys.email(emailId),
    enabled,
    queryFn: ({ signal }) =>
      unwrap(
        api.GET("/api/v1/emails/{emailId}", { signal, params: { path: { emailId } } })
      ),
  })

export const useRawSource = (emailId: string) =>
  useQuery({
    queryKey: keys.emailRaw(emailId),
    queryFn: ({ signal }) =>
      unwrap(
        api.GET("/api/v1/emails/{emailId}/raw", {
          signal,
          params: { path: { emailId } },
        })
      ),
  })

export const useStorageReport = () =>
  useQuery({
    queryKey: keys.storage,
    queryFn: ({ signal }) => unwrap(api.GET("/api/v1/storage", { signal })),
  })

export const useSettings = () =>
  useQuery({
    queryKey: keys.settings,
    queryFn: ({ signal }) => unwrap(api.GET("/api/v1/settings", { signal })),
  })

export const useSystemInfo = () =>
  useQuery({
    queryKey: keys.system,
    queryFn: ({ signal }) => unwrap(api.GET("/api/v1/system", { signal })),
    staleTime: Infinity,
  })

/**
 * A mutation that refreshes the affected queries and reports failures. Pass
 * `silent` when the caller shows the error next to the form instead.
 */
function useAction<Variables, Result>(
  action: (variables: Variables) => Promise<Result>,
  invalidates: QueryKey[],
  options: { silent?: boolean } = {}
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: action,
    onSuccess: () =>
      Promise.all(invalidates.map((queryKey) => client.invalidateQueries({ queryKey }))),
    onError: (error) => {
      if (!options.silent) toast.error(errorMessage(error))
    },
  })
}

const AFFECTED_BY_MAIL: QueryKey[] = [
  keys.emails,
  ["email"],
  keys.overview,
  keys.projects,
  keys.storage,
]
const AFFECTED_BY_PROJECTS: QueryKey[] = [keys.projects, keys.overview, keys.storage]

export const useCreateProject = () =>
  useAction(
    (body: ProjectDetails) => unwrap(api.POST("/api/v1/projects", { body })),
    AFFECTED_BY_PROJECTS,
    { silent: true }
  )

export const useUpdateProject = (projectId: string) =>
  useAction(
    (body: ProjectDetails) =>
      unwrap(
        api.PUT("/api/v1/projects/{projectId}", {
          params: { path: { projectId } },
          body,
        })
      ),
    AFFECTED_BY_PROJECTS,
    { silent: true }
  )

export const useUpdateProjectSettings = () =>
  useAction(
    ({ projectId, settings }: { projectId: string; settings: ProjectSettings }) =>
      unwrap(
        api.PUT("/api/v1/projects/{projectId}/settings", {
          params: { path: { projectId } },
          body: settings,
        })
      ),
    AFFECTED_BY_PROJECTS
  )

export const useRotateCredentials = () =>
  useAction(
    (projectId: string) =>
      unwrap(
        api.POST("/api/v1/projects/{projectId}/credentials/rotate", {
          params: { path: { projectId } },
        })
      ),
    [keys.projects]
  )

export function useDeleteProject() {
  const client = useQueryClient()
  return useAction(
    async (projectId: string) => {
      await unwrap(
        api.DELETE("/api/v1/projects/{projectId}", { params: { path: { projectId } } })
      )
      // Refetching it would only produce "not found" on the page being left.
      client.removeQueries({ queryKey: keys.project(projectId) })
    },
    [...AFFECTED_BY_PROJECTS, keys.emails]
  )
}

export const useClearProjectEmails = () =>
  useAction(
    (projectId: string) =>
      unwrap(
        api.DELETE("/api/v1/projects/{projectId}/emails", {
          params: { path: { projectId } },
        })
      ),
    AFFECTED_BY_MAIL
  )

export const useClearProjectAttachments = () =>
  useAction(
    (projectId: string) =>
      unwrap(
        api.DELETE("/api/v1/projects/{projectId}/attachments", {
          params: { path: { projectId } },
        })
      ),
    AFFECTED_BY_MAIL
  )

export const useSetEmailRead = () =>
  useAction(
    ({ emailId, isRead }: { emailId: string; isRead: boolean }) =>
      unwrap(
        api.PATCH("/api/v1/emails/{emailId}", {
          params: { path: { emailId } },
          body: { isRead },
        })
      ),
    [keys.emails, keys.overview, keys.projects]
  )

export const useDeleteEmails = () =>
  useAction(
    (ids: string[]) => unwrap(api.POST("/api/v1/emails/delete", { body: { ids } })),
    // Not the open message's detail query: it is about to be left.
    [keys.emails, keys.overview, keys.projects, keys.storage]
  )

export const useClearAllEmails = () =>
  useAction(() => unwrap(api.DELETE("/api/v1/storage/emails")), AFFECTED_BY_MAIL)

export const useClearAllAttachments = () =>
  useAction(() => unwrap(api.DELETE("/api/v1/storage/attachments")), AFFECTED_BY_MAIL)

export const useCleanUp = () =>
  useAction(() => unwrap(api.POST("/api/v1/storage/cleanup")), AFFECTED_BY_MAIL)

export const useUpdateSettings = () =>
  useAction(
    (body: Settings) => unwrap(api.PUT("/api/v1/settings", { body })),
    [keys.settings, keys.storage, keys.projects]
  )

export const useTestNotification = () =>
  useAction(() => unwrap(api.POST("/api/v1/settings/notifications/test")), [])
