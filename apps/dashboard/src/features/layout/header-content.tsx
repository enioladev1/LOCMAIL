import { useContext, type ReactNode } from "react"
import { createPortal } from "react-dom"

import { HeaderSlotContext } from "./header-slot-context"

/** Shows its children in the top bar, next to the sidebar button. */
export function HeaderContent({ children }: { children: ReactNode }) {
  const slot = useContext(HeaderSlotContext)
  return slot && createPortal(children, slot)
}
