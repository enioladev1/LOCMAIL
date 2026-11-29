import { toast } from "sonner"

import { errorMessage } from "@/lib/api/client"
import { engineUrl } from "@/lib/connection"
import { desktop, isDesktop } from "@/lib/platform"

/** The message source, or one of its attachments. */
export interface DownloadTarget {
  emailId: string
  attachmentId?: string
}

export function downloadPath({ emailId, attachmentId }: DownloadTarget): string {
  const email = `/content/emails/${encodeURIComponent(emailId)}`
  return attachmentId
    ? `${email}/attachments/${encodeURIComponent(attachmentId)}`
    : `${email}/raw`
}

/** Saves a file through the browser's downloader. */
export async function download(target: DownloadTarget): Promise<void> {
  try {
    const url = new URL(downloadPath(target), await engineUrl()).toString()
    if (isDesktop) {
      // The system browser handles downloads for the desktop app.
      await desktop.openExternal(url)
      return
    }
    const link = document.createElement("a")
    link.href = url
    // The engine's Content-Disposition header supplies the file name.
    link.download = ""
    link.rel = "noopener"
    document.body.append(link)
    link.click()
    link.remove()
  } catch (error) {
    toast.error(errorMessage(error))
  }
}
