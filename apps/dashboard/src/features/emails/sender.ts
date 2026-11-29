import type { EmailSummary } from "@/lib/api/types"

export const senderName = (email: EmailSummary) =>
  email.fromName || email.fromAddress || "(unknown sender)"
