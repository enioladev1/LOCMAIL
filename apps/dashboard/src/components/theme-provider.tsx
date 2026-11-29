/*
 * Theme provider from the shadcn/ui Vite dark-mode guide, limited to light and
 * dark, and tolerating unavailable storage.
 * https://ui.shadcn.com/docs/dark-mode/vite
 */
import { createContext, useContext, useEffect, useState } from "react"

import { readStored, writeStored } from "@/lib/storage"

export type Theme = "dark" | "light"

interface ThemeProviderState {
  theme: Theme
  setTheme: (theme: Theme) => void
}

/** Must match the key read by `public/theme.js`. */
const STORAGE_KEY = "locmail.theme"

const ThemeProviderContext = createContext<ThemeProviderState | null>(null)

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [theme, setTheme] = useState<Theme>(() =>
    readStored(STORAGE_KEY) === "dark" ? "dark" : "light"
  )

  useEffect(() => {
    const root = window.document.documentElement
    root.classList.remove("light", "dark")
    root.classList.add(theme)
  }, [theme])

  const value = {
    theme,
    setTheme: (next: Theme) => {
      writeStored(STORAGE_KEY, next)
      setTheme(next)
    },
  }

  return (
    <ThemeProviderContext.Provider value={value}>
      {children}
    </ThemeProviderContext.Provider>
  )
}

export const useTheme = () => {
  const context = useContext(ThemeProviderContext)
  if (!context) throw new Error("useTheme must be used within a ThemeProvider")
  return context
}
