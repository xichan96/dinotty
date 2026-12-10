import type { TerminalTab, DropPosition, SplitPane } from '../../types/pane'
import {
  findLeaf,
  findParentSplit,
  removeLeaf,
  replaceNode,
  redistributeRatios,
  genSplitId,
} from '../../types/pane'

/**
 * Reorder a pane by dragging: move source to the indicated edge of target
 * (iTerm2-style). Only the layout tree is touched; `commit` persists, syncs
 * and fits the panes once the new shape is in place.
 */
export function reorderPaneInLayout(
  tab: TerminalTab,
  sourcePaneId: string,
  targetPaneId: string,
  position: DropPosition,
  commit: (tab: TerminalTab) => void
): void {
  const sourceLeaf = findLeaf(tab.layout, sourcePaneId)
  if (!sourceLeaf) return

  const direction: 'horizontal' | 'vertical' =
    position === 'left' || position === 'right' ? 'horizontal' : 'vertical'
  const before = position === 'left' || position === 'top'

  const sourceParent = findParentSplit(tab.layout, sourcePaneId)
  const targetParent = findParentSplit(tab.layout, targetPaneId)

  // Both must be in some split (headers only show in split mode)
  if (!sourceParent || !targetParent) return

  const sameParent = sourceParent === targetParent

  // Special case: same split, same direction → simple reorder
  if (sameParent && sourceParent.direction === direction) {
    const sourceIdx = sourceParent.children.findIndex(
      (c) => c.type === 'leaf' && c.paneId === sourcePaneId
    )
    const targetIdx = sourceParent.children.findIndex(
      (c) => c.type === 'leaf' && c.paneId === targetPaneId
    )
    if (sourceIdx === -1 || targetIdx === -1) return

    const [moved] = sourceParent.children.splice(sourceIdx, 1)
    sourceParent.ratios.splice(sourceIdx, 1)
    const insertIdx = before ? targetIdx : targetIdx + 1
    const adjustedIdx = sourceIdx < targetIdx ? insertIdx - 1 : insertIdx
    sourceParent.children.splice(adjustedIdx, 0, moved)
    redistributeRatios(sourceParent)
    commit(tab)
    return
  }

  // Special case: same 2-child split, different direction → replace parent directly
  if (sameParent && sourceParent.children.length === 2) {
    const newSplit: SplitPane = {
      type: 'split',
      id: genSplitId(),
      direction,
      children: before
        ? [
            sourceParent.children.find((c) => c.type === 'leaf' && c.paneId === sourcePaneId)!,
            sourceParent.children.find((c) => c.type === 'leaf' && c.paneId === targetPaneId)!,
          ]
        : [
            sourceParent.children.find((c) => c.type === 'leaf' && c.paneId === targetPaneId)!,
            sourceParent.children.find((c) => c.type === 'leaf' && c.paneId === sourcePaneId)!,
          ],
      ratios: [0.5, 0.5],
    }
    if (sourceParent === tab.layout) {
      tab.layout = newSplit
    } else {
      replaceNode(tab.layout, sourceParent, newSplit)
    }
    redistributeRatios(newSplit)
    commit(tab)
    return
  }

  // General case: remove source, then insert into/around target
  const removed = removeLeaf(tab.layout, sourcePaneId)
  if (!removed) return

  // After removal, target may have become the root leaf (parent collapsed)
  if (tab.layout.type === 'leaf' && tab.layout.paneId === targetPaneId) {
    const newSplit: SplitPane = {
      type: 'split',
      id: genSplitId(),
      direction,
      children: before ? [removed, tab.layout] : [tab.layout, removed],
      ratios: [0.5, 0.5],
    }
    tab.layout = newSplit
    commit(tab)
    return
  }

  // Re-find target parent after tree restructuring
  const effectiveTargetParent = findParentSplit(tab.layout, targetPaneId)
  if (!effectiveTargetParent) return

  const targetIdx = effectiveTargetParent.children.findIndex(
    (c) => c.type === 'leaf' && c.paneId === targetPaneId
  )

  if (targetIdx !== -1) {
    // Target is a leaf in a split
    if (effectiveTargetParent.direction === direction) {
      // Same direction: insert as sibling
      const insertIdx = before ? targetIdx : targetIdx + 1
      effectiveTargetParent.children.splice(insertIdx, 0, removed)
      redistributeRatios(effectiveTargetParent)
    } else {
      // Different direction: wrap target in a new split
      const newSplit: SplitPane = {
        type: 'split',
        id: genSplitId(),
        direction,
        children: before
          ? [removed, effectiveTargetParent.children[targetIdx]]
          : [effectiveTargetParent.children[targetIdx], removed],
        ratios: [0.5, 0.5],
      }
      effectiveTargetParent.children[targetIdx] = newSplit
    }
  } else {
    // Target might be a split node — find it as a child
    const targetAsChildIdx = effectiveTargetParent.children.findIndex((c) => {
      if (c.type !== 'split') return false
      return !!findLeaf(c, targetPaneId)
    })
    if (targetAsChildIdx !== -1) {
      const targetNode = effectiveTargetParent.children[targetAsChildIdx]
      if (targetNode.type === 'split' && targetNode.direction === direction) {
        // Same direction: insert into the split
        if (before) targetNode.children.unshift(removed)
        else targetNode.children.push(removed)
        redistributeRatios(targetNode)
      } else if (targetNode.type === 'split') {
        // Different direction: wrap the split in a new split
        const newSplit: SplitPane = {
          type: 'split',
          id: genSplitId(),
          direction,
          children: before ? [removed, targetNode] : [targetNode, removed],
          ratios: [0.5, 0.5],
        }
        effectiveTargetParent.children[targetAsChildIdx] = newSplit
      }
    }
  }

  commit(tab)
}
