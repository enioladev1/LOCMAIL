import path from "node:path"
import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig, type ProxyOptions } from "vite"

const ENGINE = process.env.LOCMAIL_ENGINE_URL ?? "http://127.0.0.1:8025"
const DEV_PORT = 5173
const DEV_ORIGINS = [`http://localhost:${DEV_PORT}`, `http://127.0.0.1:${DEV_PORT}`]

/**
 * Forwards API calls to a running engine during development. Only requests from
 * the dev server's own origin are presented to the engine as same-origin; any
 * other origin is passed through unchanged and rejected by the engine.
 */
const engineProxy: ProxyOptions = {
  target: ENGINE,
  changeOrigin: true,
  ws: true,
  configure(proxy) {
    const adopt = (
      outgoing: { setHeader: (name: string, value: string) => void },
      origin: string | undefined
    ) => {
      if (origin && DEV_ORIGINS.includes(origin)) {
        outgoing.setHeader("origin", new URL(ENGINE).origin)
      }
    }
    proxy.on("proxyReq", (outgoing, incoming) => adopt(outgoing, incoming.headers.origin))
    proxy.on("proxyReqWs", (outgoing, incoming) => adopt(outgoing, incoming.headers.origin))
  },
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  server: {
    port: DEV_PORT,
    strictPort: true,
    proxy: { "/api": engineProxy, "/content": engineProxy },
  },
  build: {
    // The desktop app renders in the operating system's webview, which can lag
    // behind the installed browser: macOS 12 provides Safari 15.6's engine.
    target: ["chrome107", "edge107", "firefox104", "safari15.4"],
    // The engine's Content-Security-Policy does not allow `data:` fonts.
    assetsInlineLimit: 0,
  },
})
