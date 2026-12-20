import { record, recorderState } from './debugRecorderState'

/** WebGL / socket fault-injection helpers exposed from the debug panel. */

export function webglCanvasCount(): number {
  // The image addon adds an overlay canvas (`.xterm-image-layer`) per terminal
  // that has shown inline images; only the renderer canvases are WebGL.
  return document.querySelectorAll('.xterm canvas:not(.xterm-image-layer)').length
}

export function loseAllWebglContexts(): number {
  const canvases = Array.from(document.querySelectorAll('canvas')) as HTMLCanvasElement[]
  let lost = 0
  for (const canvas of canvases) {
    for (const kind of ['webgl2', 'webgl'] as const) {
      const context = canvas.getContext(kind) as WebGLRenderingContext | null
      if (!context) continue
      context.getExtension('WEBGL_lose_context')?.loseContext()
      lost += 1
      break
    }
  }
  record('kill-webgl', { canvases: canvases.length, lost })
  return lost
}

export function exhaustWebglContexts(count = 32): void {
  const keep: HTMLCanvasElement[] = []
  for (let i = 0; i < count; i += 1) {
    const canvas = document.createElement('canvas')
    canvas.width = 1
    canvas.height = 1
    canvas.getContext('webgl2') ?? canvas.getContext('webgl')
    keep.push(canvas)
  }
  ;(window as unknown as { __dnGlHogs?: HTMLCanvasElement[] }).__dnGlHogs = keep
  record('exhaust-webgl', { created: keep.length })
  window.setTimeout(() => {
    keep.length = 0
    ;(window as unknown as { __dnGlHogs?: HTMLCanvasElement[] }).__dnGlHogs = undefined
    record('exhaust-webgl-release')
  }, 10000)
}

export function dropAllSockets(): void {
  let dropped = 0
  for (const socket of Array.from(recorderState.sockets)) {
    try {
      socket.close(4000, 'debug-drop')
      dropped += 1
    } catch {
      /* already closing */
    }
  }
  record('drop-ws', { dropped })
}
