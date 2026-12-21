import { describe, expect, it } from 'vitest'
import { webglCanvasCount } from '../composables/debug/debugRecorderWebgl'

describe('webglCanvasCount', () => {
  it('counts renderer canvases but not the inline image overlay layer', () => {
    document.body.innerHTML =
      '<div class="xterm"><canvas></canvas><canvas class="xterm-image-layer"></canvas></div>'
    expect(webglCanvasCount()).toBe(1)
  })
})
