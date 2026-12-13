import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { TreeRows, type DirEntry } from '../components/workspace/TreeRows'

function dir(name: string, overrides: Partial<DirEntry> = {}): DirEntry {
  return { name, is_dir: true, size: 0, ...overrides }
}

function file(name: string): DirEntry {
  return { name, is_dir: false, size: 1 }
}

function treeMove(src: string) {
  const dt: any = {
    types: ['application/x-tree-move'],
    dropEffect: '',
    effectAllowed: '',
    getData: () => src,
  }
  // Mirror the browser's data store so dragstart assertions can read it back.
  dt.setData = (type: string, value: string) => {
    dt[type] = value
  }
  return dt
}

function mountTree(
  entries: DirEntry[],
  extraProps: Record<string, unknown> = {},
  cacheExtra: Record<string, DirEntry[]> = {}
) {
  return mount(TreeRows, {
    props: {
      paneId: 'p1',
      depth: 0,
      relPath: '',
      workspaceRoot: '/workspace',
      cache: { '': entries, ...cacheExtra },
      expanded: new Set<string>(),
      selectedRel: undefined,
      ...extraProps,
    },
  })
}

describe('TreeRows git badges', () => {
  it('renders the status letter for files and a dot for changed directories', () => {
    const wrapper = mountTree([file('modified.ts'), file('new.ts'), file('gone.ts'), dir('src')], {
      gitStatus: {
        'modified.ts': 'modified',
        'new.ts': 'untracked',
        'gone.ts': 'deleted',
        'src/inner.ts': 'modified',
      },
    })

    const badges = wrapper.findAll('.tree-git-badge').map((b) => b.text())
    expect(badges).toEqual(['M', 'U', 'D'])
    expect(wrapper.find('[data-rel="src"] .tree-dir-dot').exists()).toBe(true)
    expect(wrapper.find('[data-rel="modified.ts"] .tree-label').classes()).toContain('git-modified')
  })
})

describe('TreeRows drag and drop', () => {
  it('starts a tree move drag with the relative and absolute paths', async () => {
    const wrapper = mountTree([file('a.ts')])
    const dataTransfer = treeMove('')

    await wrapper.find('[data-rel="a.ts"]').trigger('dragstart', { dataTransfer })

    expect((dataTransfer as any).effectAllowed).toBe('copyMove')
    expect((dataTransfer as any)['application/x-tree-move']).toBe('a.ts')
    expect((dataTransfer as any)['text/plain']).toBe('/workspace/a.ts')
  })

  it('moves a dragged entry onto a directory row', async () => {
    const wrapper = mountTree([file('a.ts'), dir('docs')])

    await wrapper.find('[data-rel="docs"]').trigger('drop', { dataTransfer: treeMove('a.ts') })

    expect(wrapper.emitted('move-entry')).toEqual([[{ src: 'a.ts', destDir: 'docs' }]])
  })

  it('refuses to move a directory into its own descendant', async () => {
    const wrapper = mountTree([dir('src')], {}, { src: [dir('inner')] })

    await wrapper.find('[data-rel="src"]').trigger('drop', {
      dataTransfer: treeMove('src'),
    })

    expect(wrapper.emitted('move-entry')).toBeUndefined()
  })

  it('moves a nested entry to the workspace root on a background drop', async () => {
    const wrapper = mountTree([dir('src')], {}, { src: [file('a.ts')] })

    await wrapper.findAll('.tree-rows')[0].trigger('drop', { dataTransfer: treeMove('src/a.ts') })

    expect(wrapper.emitted('move-entry')).toEqual([[{ src: 'src/a.ts', destDir: '' }]])
  })
})
