#!/usr/bin/env node
// Build the `dinotty` CLI and stage it for Tauri's `bundle.externalBin`.
//
// Tauri expects sidecars as `binaries/<name>-<target-triple>[.exe]` next to
// `tauri.conf.json`. The same binary is installed with the desktop app:
//   - macOS:   Dinotty.app/Contents/MacOS/dinotty
//   - Windows: <install dir>\dinotty.exe (next to Dinotty.exe)
//   - Linux:   /usr/bin/dinotty in the deb
//
// Invoked from `beforeBuildCommand`; build scripts that disable that hook must
// call it explicitly before `tauri build`.
//
// Pass `--debug` to stage a debug build instead of the release one. CI uses it
// before clippy/tests: `tauri-build` refuses to compile while the sidecar is
// missing, but those jobs never bundle the app.

import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const rustcVersion = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
const hostTriple = rustcVersion.match(/^host:\s*(\S+)$/m)?.[1];
if (!hostTriple) {
  throw new Error("could not determine the host target triple from `rustc -vV`");
}

// Tauri exports the target it is bundling for. Fall back to the host for a
// plain `cargo build`/local run.
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple;
const exeSuffix = triple.includes("windows") ? ".exe" : "";

const debug = process.argv.includes("--debug");
const profile = debug ? "debug" : "release";

const cargoArgs = ["build", "--locked", "-p", "dinotty-cli"];
if (!debug) {
  cargoArgs.push("--release");
}
if (triple !== hostTriple) {
  cargoArgs.push("--target", triple);
}
execFileSync("cargo", cargoArgs, { cwd: repoRoot, stdio: "inherit" });

const source =
  triple === hostTriple
    ? join(repoRoot, "target", profile, `dinotty${exeSuffix}`)
    : join(repoRoot, "target", triple, profile, `dinotty${exeSuffix}`);
const destinationDir = join(repoRoot, "src-tauri", "binaries");
const destination = join(destinationDir, `dinotty-${triple}${exeSuffix}`);

mkdirSync(destinationDir, { recursive: true });
copyFileSync(source, destination);
if (process.platform !== "win32") {
  chmodSync(destination, 0o755);
}

console.log(`CLI sidecar staged: ${destination}`);