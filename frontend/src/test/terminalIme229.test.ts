import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TerminalIme229 } from '../composables/terminal/terminalIme229'

function textarea(value = '', start = value.length, end = start): HTMLTextAreaElement {
  const el = document.createElement('textarea')
  el.value = value
  el.setSelectionRange(start, end)
  return el
}

function host(el: HTMLTextAreaElement | null) {
  const emit = vi.fn()
  const state = { composing: false, cursorKeys: false, drop: false }
  const ime = new TerminalIme229({
    textarea: () => el,
    isComposing: () => state.composing,
    applicationCursorKeysMode: () => state.cursorKeys,
    shouldDropEmptyKeyEdit: () => state.drop,
    emit,
  })
  return { ime, emit, state }
}

describe('TerminalIme229', () => {
  beforeEach(() => {
    vi.useRealTimers()
  })

  it('emits the snapshot diff after a key cycle', () => {
    const el = textarea()
    const { ime, emit } = host(el)

    ime.start()
    el.value = 'a'
    el.setSelectionRange(1, 1)
    ime.flush(false)

    expect(emit).toHaveBeenCalledWith('a')
    expect(ime.baselineActive).toBe(false)
  })

  it('falls back to the observed input data when the diff is empty', () => {
    const el = textarea()
    const { ime, emit } = host(el)

    ime.start()
    ime.inputData = '你'
    el.value = ''
    el.setSelectionRange(0, 0)
    ime.flush(true)

    expect(emit).toHaveBeenCalledWith('你')
  })

  it('drops a key-owned edit without text when the host asks', () => {
    const el = textarea('abc')
    const { ime, emit, state } = host(el)
    state.drop = true

    ime.start()
    el.value = ''
    el.setSelectionRange(0, 0)
    ime.flush(true)

    expect(emit).not.toHaveBeenCalled()
    expect(ime.baselineActive).toBe(false)
  })

  it('clears without emitting while composition is in flight', () => {
    const el = textarea()
    const { ime, emit, state } = host(el)
    ime.start()
    state.composing = true
    el.value = 'x'
    ime.flush(true)
    expect(emit).not.toHaveBeenCalled()
    expect(ime.baselineActive).toBe(false)
  })

  it('flushes through the fallback timer', () => {
    vi.useFakeTimers()
    const el = textarea()
    const { ime, emit } = host(el)
    ime.start()
    el.value = 'z'
    el.setSelectionRange(1, 1)
    vi.advanceTimersByTime(80)
    expect(emit).toHaveBeenCalledWith('z')
  })

  it('clears all state, including a tail replacement', () => {
    const el = textarea()
    const { ime } = host(el)
    ime.start('tail-replacement')
    ime.inputData = 'x'
    ime.tailReplacement = { data: 'x', value: 'x', sawRaw: false }
    ime.clear()
    expect(ime.baselineActive).toBe(false)
    expect(ime.owner).toBeNull()
    expect(ime.inputData).toBeNull()
    expect(ime.tailReplacement).toBeNull()
  })

  it('does nothing without a textarea', () => {
    const { ime } = host(null)
    ime.start()
    expect(ime.baselineActive).toBe(false)
  })
})
