import { defineComponent, ref, h, onMounted, nextTick, watch } from 'vue'

/**
 * Inline rename/create input used inside tree rows. Enter commits, Escape
 * cancels, and IME composition suppresses both until the candidate window
 * closes. A failed async commit re-arms the input when `error` changes.
 */
export const TreeInlineInput = defineComponent({
  name: 'TreeInlineInput',
  props: {
    placeholder: { type: String, default: '' },
    /** Prefilled text (rename starts with the current name). */
    initialValue: { type: String, default: '' },
    /** Commit failed: keep the row mounted and show this next to the input. */
    error: { type: String, default: '' },
  },
  emits: ['commit', 'cancel'],
  setup(props, { emit }) {
    const model = ref(props.initialValue)
    const inputRef = ref<HTMLInputElement | null>(null)
    const composing = ref(false)
    // Once a decision is made the input is about to unmount; a trailing blur
    // must not emit a second commit/cancel pair.
    let finished = false
    // A failed async commit re-arms the input so Enter/blur can retry.
    watch(
      () => props.error,
      (err) => {
        if (err) finished = false
      }
    )
    onMounted(() =>
      nextTick(() => {
        const el = inputRef.value
        if (!el) return
        el.focus()
        el.setSelectionRange(el.value.length, el.value.length)
      })
    )

    function commit() {
      if (finished) return
      finished = true
      const name = model.value.trim()
      if (name) emit('commit', name)
      else emit('cancel')
    }

    function cancel() {
      if (finished) return
      finished = true
      emit('cancel')
    }

    return () =>
      h('span', { class: 'tree-inline-field' }, [
        h('input', {
          ref: inputRef,
          class: 'tree-inline-input',
          type: 'text',
          autocomplete: 'off',
          spellcheck: false,
          placeholder: props.placeholder,
          value: model.value,
          onInput: (e: Event) => {
            model.value = (e.target as HTMLInputElement).value
          },
          onCompositionstart: () => {
            composing.value = true
          },
          onCompositionend: (e: CompositionEvent) => {
            composing.value = false
            model.value = (e.target as HTMLInputElement).value
          },
          onKeydown: (e: KeyboardEvent) => {
            // Enter/Escape while an IME candidate window is open belongs to the
            // IME, not to us — committing here would submit a half-typed name.
            if (composing.value || e.isComposing) return
            if (e.key === 'Enter') {
              e.preventDefault()
              commit()
            }
            if (e.key === 'Escape') {
              e.preventDefault()
              cancel()
            }
          },
          onBlur: () => {
            if (composing.value) return
            commit()
          },
        }),
        props.error
          ? h('span', { class: 'tree-inline-error', title: props.error }, props.error)
          : null,
      ])
  },
})
