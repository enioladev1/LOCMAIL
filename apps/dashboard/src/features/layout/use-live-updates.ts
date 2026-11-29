import { useEffect, useRef, useState } from "react"
import { useQueryClient, type QueryKey } from "@tanstack/react-query"
import { useNavigate } from "react-router"

import type { EngineEvent } from "@/lib/api/types"
import { showBrowserNotification } from "@/lib/browser-notifications"
import { openEventStream, type StreamStatus } from "@/lib/events"
import { keys } from "@/lib/queries"

/** A burst of mail refreshes the screen once per window, not once per message. */
const REFRESH_WINDOW_MS = 300

export function affectedQueries(event: EngineEvent): QueryKey[] | "all" {
  switch (event.type) {
    case "emailReceived":
      return [keys.emails, keys.overview, keys.projects, keys.storage]
    case "emailsChanged":
      return [keys.emails, ["email"], keys.overview, keys.projects, keys.storage]
    case "projectsChanged":
      return [keys.projects, keys.overview, keys.storage]
    case "settingsChanged":
      return [keys.settings, keys.storage, keys.projects]
    case "resync":
      return "all"
    default:
      return []
  }
}

/** Keeps cached data current from the engine's event stream. */
export function useLiveUpdates(): StreamStatus {
  const client = useQueryClient()
  const navigate = useNavigate()
  const [status, setStatus] = useState<StreamStatus>("connecting")
  // The stream must not restart just because the router's function changes.
  const navigateRef = useRef(navigate)
  useEffect(() => {
    navigateRef.current = navigate
  }, [navigate])

  useEffect(() => {
    const pending = new Map<string, QueryKey>()
    let timer: ReturnType<typeof setTimeout> | undefined

    const flush = () => {
      timer = undefined
      for (const queryKey of pending.values()) {
        void client.invalidateQueries({ queryKey })
      }
      pending.clear()
    }

    const stop = openEventStream({
      onStatus: setStatus,
      onEvent(event) {
        if (event.type === "notification") {
          showBrowserNotification(event.notification, (emailId) => {
            void navigateRef.current(emailId ? `/emails/${emailId}` : "/emails")
          })
          return
        }
        const affected = affectedQueries(event)
        if (affected === "all") {
          void client.invalidateQueries()
          return
        }
        for (const queryKey of affected) pending.set(JSON.stringify(queryKey), queryKey)
        if (pending.size > 0) timer ??= setTimeout(flush, REFRESH_WINDOW_MS)
      },
    })

    return () => {
      clearTimeout(timer)
      stop()
    }
  }, [client])

  return status
}
