/**
 * Makes web links in plain-text mail clickable. The text is untrusted, so it is
 * only ever rendered as React text nodes and `http(s)` anchors.
 */
import type { MouseEvent, ReactNode } from "react"

import { desktop, isDesktop } from "@/lib/platform"

const URL_PATTERN = /\bhttps?:\/\/[^\s<>"'`]+/gi
/** Punctuation that usually belongs to the sentence, not the address. */
const TRAILING = /[.,;:!?)\]}]+$/

export interface Segment {
  text: string
  href?: string
}

/** `URL.canParse` is not available in older webviews. */
function isUrl(candidate: string): boolean {
  try {
    new URL(candidate)
    return true
  } catch {
    return false
  }
}

export function splitLinks(text: string): Segment[] {
  const segments: Segment[] = []
  let cursor = 0
  for (const match of text.matchAll(URL_PATTERN)) {
    const candidate = match[0].replace(TRAILING, "")
    if (!isUrl(candidate)) continue
    if (match.index > cursor) segments.push({ text: text.slice(cursor, match.index) })
    segments.push({ text: candidate, href: candidate })
    cursor = match.index + candidate.length
  }
  if (cursor < text.length) segments.push({ text: text.slice(cursor) })
  return segments
}

const openInDesktop = (href: string) => (event: MouseEvent) => {
  if (!isDesktop) return
  event.preventDefault()
  void desktop.openExternal(href)
}

export function linkify(text: string): ReactNode[] {
  return splitLinks(text).map((segment, index) =>
    segment.href ? (
      <a
        key={index}
        href={segment.href}
        target="_blank"
        rel="noopener noreferrer"
        className="underline decoration-primary decoration-2 underline-offset-4"
        onClick={openInDesktop(segment.href)}
      >
        {segment.text}
      </a>
    ) : (
      segment.text
    )
  )
}
