import type { Component } from 'vue'
import {
  Bell,
  Bot,
  Braces,
  Bug,
  Calculator,
  Calendar,
  Camera,
  ChartLine,
  Clock,
  Cloud,
  Code,
  Database,
  FileText,
  Folder,
  GitBranch,
  Globe,
  Image,
  Keyboard,
  Link,
  List,
  Monitor,
  Music,
  Network,
  Package,
  Palette,
  Puzzle,
  Repeat,
  Search,
  Server,
  Settings,
  Shield,
  Sparkles,
  Table,
  Terminal,
  Zap,
} from 'lucide-vue-next'

/**
 * Plugin manifests and marketplace entries declare `icon` as a short icon
 * identifier (e.g. `terminal`, `braces`). There is no image URL and no
 * validation, so resolution is lenient: unknown values return null and the
 * caller falls back to the plugin name's initial.
 */
const PLUGIN_ICONS: Record<string, Component> = {
  terminal: Terminal,
  console: Terminal,
  braces: Braces,
  code: Code,
  repeat: Repeat,
  keyboard: Keyboard,
  puzzle: Puzzle,
  plugin: Puzzle,
  'file-text': FileText,
  text: FileText,
  file: FileText,
  globe: Globe,
  web: Globe,
  network: Network,
  server: Server,
  monitor: Monitor,
  search: Search,
  database: Database,
  db: Database,
  table: Table,
  list: List,
  calculator: Calculator,
  sparkles: Sparkles,
  wand: Sparkles,
  bot: Bot,
  robot: Bot,
  calendar: Calendar,
  clock: Clock,
  time: Clock,
  'chart-line': ChartLine,
  chart: ChartLine,
  image: Image,
  photo: Image,
  music: Music,
  settings: Settings,
  gear: Settings,
  palette: Palette,
  bell: Bell,
  notification: Bell,
  camera: Camera,
  package: Package,
  git: GitBranch,
  'git-branch': GitBranch,
  cloud: Cloud,
  bug: Bug,
  debug: Bug,
  zap: Zap,
  lightning: Zap,
  folder: Folder,
  shield: Shield,
  link: Link,
}

/** Resolve a manifest icon identifier to a host icon component. */
export function resolvePluginIcon(icon?: string | null): Component | null {
  if (!icon) return null
  const key = icon
    .trim()
    .toLowerCase()
    .replace(/[_\s]+/g, '-')
  return PLUGIN_ICONS[key] ?? null
}
