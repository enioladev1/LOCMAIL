import { createContext } from "react"

/** The element in the top bar that pages may render into. */
export const HeaderSlotContext = createContext<HTMLElement | null>(null)
