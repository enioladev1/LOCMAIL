import { describe, expect, it } from "vitest"

import { downloadPath } from "./downloads"

describe("downloadPath", () => {
  it("addresses the message source or an attachment", () => {
    expect(downloadPath({ emailId: "e" })).toBe("/content/emails/e/raw")
    expect(downloadPath({ emailId: "e", attachmentId: "a" })).toBe(
      "/content/emails/e/attachments/a"
    )
  })

  it("cannot be redirected by an identifier", () => {
    expect(downloadPath({ emailId: "../../api" })).toBe(
      "/content/emails/..%2F..%2Fapi/raw"
    )
  })
})
