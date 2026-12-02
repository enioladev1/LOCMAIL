// Gives a release the version of the tag that was pushed, so nobody has to edit
// version numbers by hand. The release workflow runs this before building; the
// versions committed in the repository are only placeholders for local builds.
//
// Usage: node set-version.mjs <major.minor.patch> [repository-root]
import { readFileSync, writeFileSync } from "node:fs"
import path from "node:path"

const version = process.argv[2] ?? ""
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error("usage: set-version.mjs <major.minor.patch> [repository-root]")
}
const root = path.resolve(process.argv[3] ?? path.join(import.meta.dirname, "../../.."))

// The engine's crates share the first, and the desktop app has its own.
for (const manifest of ["Cargo.toml", "apps/desktop/src-tauri/Cargo.toml"]) {
  const file = path.join(root, manifest)
  const text = readFileSync(file, "utf8")
  const line = /^version = ".*"$/m
  if (!line.test(text)) throw new Error(`${manifest} has no version line`)
  writeFileSync(file, text.replace(line, `version = "${version}"`))
}
console.log(`version ${version}`)
