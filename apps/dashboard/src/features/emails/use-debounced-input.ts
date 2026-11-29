import { useEffect, useRef, useState } from "react"

const DELAY_MS = 300

/**
 * A text input backed by a slower store (here the URL and the API): typing is
 * immediate, and the value is committed after a pause.
 */
export function useDebouncedInput(
  committed: string,
  commit: (value: string) => void
): [string, (value: string) => void] {
  const [draft, setDraft] = useState(committed)
  const [lastCommitted, setLastCommitted] = useState(committed)
  const commitRef = useRef(commit)
  useEffect(() => {
    commitRef.current = commit
  }, [commit])

  // Reset when the store changes for another reason (back button, "clear").
  if (committed !== lastCommitted) {
    setLastCommitted(committed)
    setDraft(committed)
  }

  useEffect(() => {
    if (draft === committed) return
    const timer = setTimeout(() => commitRef.current(draft), DELAY_MS)
    return () => clearTimeout(timer)
  }, [draft, committed])

  return [draft, setDraft]
}
