// Builds the engine daemon and places it where the Tauri bundler expects a
// sidecar: `src-tauri/binaries/locmaild-<target-triple>`.
//
// Usage: node prepare-sidecar.mjs [--release] [--target <triple>]
import { execFileSync } from "node:child_process"
import { chmodSync, copyFileSync, mkdirSync } from "node:fs"
import path from "node:path"

const desktop = path.resolve(import.meta.dirname, "..")
const repository = path.resolve(desktop, "../..")
const args = process.argv.slice(2)
const release = args.includes("--release")

function hostTriple() {
  const output = execFileSync("rustc", ["-vV"], { encoding: "utf8" })
  const match = /^host: (.+)$/m.exec(output)
  if (!match) throw new Error("cannot determine the host target triple from rustc")
  return match[1].trim()
}

const requested = args.indexOf("--target")
const host = hostTriple()
// Set by the Tauri CLI when cross-compiling.
const target =
  (requested >= 0 ? args[requested + 1] : undefined) ??
  process.env.TAURI_ENV_TARGET_TRIPLE ??
  host
if (!/^[A-Za-z0-9_-]+$/.test(target ?? "")) throw new Error(`invalid target triple: ${target}`)

const extension = target.includes("windows") ? ".exe" : ""
const profile = release ? "release" : "debug"
// Naming the host target explicitly would duplicate the whole build directory.
const crossTarget = target === host ? [] : ["--target", target]
const cargoArgs = ["build", "--locked", "-p", "locmail-engine", "--bin", "locmaild", ...crossTarget]
if (release) cargoArgs.push("--release")

execFileSync("cargo", cargoArgs, { cwd: repository, stdio: "inherit" })

const targetDir = process.env.CARGO_TARGET_DIR
  ? path.resolve(repository, process.env.CARGO_TARGET_DIR)
  : path.join(repository, "target")
const built = path.join(targetDir, ...(target === host ? [] : [target]), profile, `locmaild${extension}`)
const binaries = path.join(desktop, "src-tauri", "binaries")
const destination = path.join(binaries, `locmaild-${target}${extension}`)

mkdirSync(binaries, { recursive: true })
copyFileSync(built, destination)
if (!extension) chmodSync(destination, 0o755)
console.log(`sidecar ready: ${path.relative(repository, destination)}`)
