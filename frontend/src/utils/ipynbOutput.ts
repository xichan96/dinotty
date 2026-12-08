// Pure presentation helpers for notebook outputs, kept out of the component.
import { esc } from './markdownCode'
import { fallbackText, outputText, type IpynbOutput } from './ipynb'

const HIGHLIGHT_ALIASES: Record<string, string> = {
  python: 'python',
  python3: 'python',
  py: 'python',
  ipython: 'python',
  ipython3: 'python',
  javascript: 'javascript',
  js: 'javascript',
  node: 'javascript',
  typescript: 'typescript',
  ts: 'typescript',
  r: 'r',
  ir: 'r',
  sql: 'sql',
  bash: 'bash',
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  ruby: 'ruby',
  rb: 'ruby',
  rust: 'rust',
  rs: 'rust',
  go: 'go',
  golang: 'go',
  java: 'java',
  c: 'c',
  'c++': 'cpp',
  cpp: 'cpp',
  'c#': 'csharp',
  csharp: 'csharp',
  php: 'php',
  swift: 'swift',
  kotlin: 'kotlin',
  scala: 'scala',
  julia: 'julia',
  html: 'xml',
  xml: 'xml',
  css: 'css',
  scss: 'scss',
  json: 'json',
  yaml: 'yaml',
  yml: 'yaml',
  markdown: 'markdown',
  md: 'markdown',
  lua: 'lua',
  perl: 'perl',
  powershell: 'powershell',
  matlab: 'matlab',
  latex: 'latex',
  tex: 'latex',
}

export function highlightLanguage(language: string | undefined): string {
  const name = (language ?? '').trim().toLowerCase()
  if (!name) return ''
  if (HIGHLIGHT_ALIASES[name]) return HIGHLIGHT_ALIASES[name]
  const base = name.split(/[-\s]/)[0]
  return HIGHLIGHT_ALIASES[base] ?? base
}

export function escapeHtml(value: string): string {
  return esc(value)
}

export function outputKey(cellIndex: number, outputIndex: number): string {
  return `${cellIndex}:${outputIndex}`
}

export function isRasterImage(output: IpynbOutput): boolean {
  return output.mime === 'image/png' || output.mime === 'image/jpeg'
}

export function isHtmlOutput(output: IpynbOutput): boolean {
  return output.mime === 'text/html' || output.mime === 'image/svg+xml'
}

export function outputDisplayText(output: IpynbOutput): string {
  if (!isHtmlOutput(output)) return outputText(output)
  return fallbackText(output)
}

export function canExpandOutput(output: IpynbOutput): boolean {
  if (isRasterImage(output) || output.mime === 'image/svg+xml') return false
  const payload = outputDisplayText(output)
  return payload.length > 1200 || payload.split('\n').length > 14
}
