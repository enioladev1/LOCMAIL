/** Readable names for the types generated from the engine's OpenAPI document. */
import type { components, operations } from "./schema"

type Schemas = components["schemas"]

export type Project = Schemas["ProjectView"]
export type ProjectDetails = Schemas["ProjectDetails"]
export type ProjectSettings = Schemas["ProjectSettings"]
export type EmailSummary = Schemas["EmailSummary"]
export type EmailDetail = Schemas["EmailDetail"]
export type EmailRecipient = Schemas["EmailRecipient"]
export type Attachment = Schemas["Attachment"]
export type EmailPage = Schemas["EmailPage"]
export type EmailQuery = NonNullable<operations["list_emails"]["parameters"]["query"]>
export type Overview = Schemas["Overview"]
export type ActivityPoint = Schemas["ActivityPoint"]
export type StorageReport = Schemas["StorageReport"]
export type ProjectStorage = Schemas["ProjectStorage"]
export type Settings = Schemas["Settings"]
export type NotificationSettings = Schemas["NotificationSettings"]
export type SystemInfo = Schemas["SystemInfo"]
export type EngineEvent = Schemas["Event"] | { type: "resync" }
export type EngineNotification = Schemas["Notification"]
