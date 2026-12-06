import { describe, expect, it } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// ts-rs writes one file per type; the barrel next to them is hand-written, so
// nothing else notices when the two lists drift apart.
const generatedDir = resolve(process.cwd(), 'src/types/generated')

function generatedNames(): string[] {
  return readdirSync(generatedDir)
    .filter((file) => file.endsWith('.ts') && file !== 'index.ts')
    .map((file) => file.replace(/\.ts$/, ''))
    .sort()
}

function barrelNames(): string[] {
  const barrel = readFileSync(resolve(generatedDir, 'index.ts'), 'utf8')
  return [...barrel.matchAll(/from '\.\/(\w+)'/g)].map((match) => match[1]).sort()
}

describe('generated type barrel', () => {
  it('re-exports every generated binding exactly once', () => {
    const generated = generatedNames()
    expect(generated.length).toBeGreaterThan(0)

    const exported = barrelNames()
    const missing = generated.filter((name) => !exported.includes(name))
    const dangling = exported.filter((name) => !generated.includes(name))
    const duplicated = exported.filter((name, index) => exported.indexOf(name) !== index)

    expect(missing, 'generated but not re-exported from index.ts').toEqual([])
    expect(dangling, 're-exported from index.ts but no such generated file').toEqual([])
    expect(duplicated, 're-exported more than once').toEqual([])
  })
})
