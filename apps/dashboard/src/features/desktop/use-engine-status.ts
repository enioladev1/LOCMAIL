import { useQuery } from "@tanstack/react-query"

import { desktop } from "@/lib/platform"

export const engineStatusKey = ["desktop", "engine"] as const

export const useEngineStatus = () =>
  useQuery({
    queryKey: engineStatusKey,
    queryFn: desktop.status,
    // The engine can be stopped from the tray or a terminal at any time.
    refetchInterval: 3_000,
  })
