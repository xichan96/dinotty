#!/usr/bin/env node
// Report which English/Chinese documentation pages lack a counterpart.
//
// The docs site keeps parallel trees (docs/zh, docs/en). This is the rule the
// roadmap asked for: the difference is printed instead of remembered. A page
// whose translation is not written yet can opt out by listing its path in
// docs/scripts/translation-pending.txt (one repo-relative path per line).
//
// Usage: node docs/scripts/check-bilingual-docs.mjs [--strict]
//   --strict exits 1 when any difference is found; without it, the report is
//   informational (the docs build can call it either way).

import { readdirSync, readFileSync, statSync, existsSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../..', import.meta.url))
const pendingFile = join(root, 'docs/scripts/translation-pending.txt')
const pending = existsSync(pendingFile)
  ? readFileSync(pendingFile, 'utf8')
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line && !line.startsWith('#'))
  : []

function pages(dir, base) {
  const out = new Set()
  const walk = (current) => {
    for (const entry of readdirSync(current)) {
      const path = join(current, entry)
      if (statSync(path).isDirectory()) walk(path)
      else if (entry.endsWith('.md')) out.add(relative(base, path))
    }
  }
  if (existsSync(dir)) walk(dir)
  return out
}

const zh = pages(join(root, 'docs/zh'), join(root, 'docs/zh'))
const en = pages(join(root, 'docs/en'), join(root, 'docs/en'))

const missingEn = [...zh].filter((page) => !en.has(page) && !pending.includes(`zh/${page}`))
const missingZh = [...en].filter((page) => !zh.has(page) && !pending.includes(`en/${page}`))

if (missingEn.length === 0 && missingZh.length === 0) {
  console.log('docs/zh and docs/en have matching page sets')
  process.exit(0)
}

for (const page of missingEn.sort()) console.log(`missing en/docs: ${page}`)
for (const page of missingZh.sort()) console.log(`missing zh/docs: ${page}`)
if (pending.length > 0) console.log(`(${pending.length} page(s) listed as translation-pending)`)

if (process.argv.includes('--strict')) process.exit(1)
