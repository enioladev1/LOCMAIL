import { describe, expect, it } from "vitest"

import { splitLinks } from "./linkify"

const links = (text: string) => splitLinks(text).flatMap((s) => (s.href ? [s.href] : []))

describe("splitLinks", () => {
  it("finds web links without trailing punctuation", () => {
    expect(
      links("See https://a.test/x?y=1, or (http://b.test/z). Then https://c.test!")
    ).toEqual(["https://a.test/x?y=1", "http://b.test/z", "https://c.test"])
  })

  it("preserves the text exactly", () => {
    const text = "a https://a.test/path. b\n<https://b.test> c"
    expect(
      splitLinks(text)
        .map((s) => s.text)
        .join("")
    ).toBe(text)
  })

  it("never links other schemes or markup", () => {
    expect(
      links("javascript:alert(1) data:text/html,x file:///etc/passwd ftp://x.test")
    ).toEqual([])
    expect(links('<a href="https://ok.test">x</a>')).toEqual(["https://ok.test"])
  })
})
