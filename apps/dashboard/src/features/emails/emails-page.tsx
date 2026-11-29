import { useDocumentTitle } from "@/lib/use-document-title"

import { Inbox } from "./inbox"

export default function EmailsPage() {
  useDocumentTitle("All Emails")
  return (
    <div className="h-[calc(100svh-3rem)] min-w-0">
      <h1 className="sr-only">All Emails</h1>
      <Inbox basePath="" />
    </div>
  )
}
