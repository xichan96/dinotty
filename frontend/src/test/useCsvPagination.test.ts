import { describe, expect, it } from 'vitest'
import { ref } from 'vue'
import { useCsvPagination } from '../composables/workspace/useCsvPagination'
import type { VisibleCsvRow } from '../composables/workspace/useCsvFilter'

function rows(count: number): VisibleCsvRow[] {
  return Array.from({ length: count }, (_, sourceIndex) => ({
    cells: [`row-${sourceIndex}`],
    sourceIndex,
  }))
}

describe('useCsvPagination', function useCsvPaginationSuite() {
  it('slices the requested page and reports the visible range', function slicesPage() {
    // 步骤1：5 行、每页 2 行，第一页显示前两行。
    const pagination = useCsvPagination({ filteredRows: ref(rows(5)), pageSize: ref(2) })

    expect(pagination.pageCount.value).toBe(3)
    expect(pagination.pageStart.value).toBe(0)
    expect(pagination.pageEnd.value).toBe(2)
    expect(pagination.visibleRows.value.map((row) => row.sourceIndex)).toEqual([0, 1])

    // 步骤2：前进到最后一页时只显示剩余行，且不能继续前进。
    pagination.goToNextPage()
    pagination.goToNextPage()
    expect(pagination.currentPage.value).toBe(3)
    expect(pagination.pageStart.value).toBe(4)
    expect(pagination.pageEnd.value).toBe(5)
    expect(pagination.visibleRows.value.map((row) => row.sourceIndex)).toEqual([4])
    pagination.goToNextPage()
    expect(pagination.currentPage.value).toBe(3)
  })

  it('never moves before the first page', function clampsAtStart() {
    // 步骤1：第一页继续后退保持不动。
    const pagination = useCsvPagination({ filteredRows: ref(rows(3)), pageSize: ref(2) })

    pagination.goToPreviousPage()
    expect(pagination.currentPage.value).toBe(1)

    // 步骤2：resetPage 回到第一页。
    pagination.goToNextPage()
    pagination.resetPage()
    expect(pagination.currentPage.value).toBe(1)
  })

  it('keeps an empty result on a single empty page', function handlesEmptyRows() {
    // 步骤1：无匹配行时页数为 1，可见范围为空。
    const pagination = useCsvPagination({ filteredRows: ref([]), pageSize: ref(20) })

    expect(pagination.pageCount.value).toBe(1)
    expect(pagination.pageStart.value).toBe(0)
    expect(pagination.pageEnd.value).toBe(0)
    expect(pagination.visibleRows.value).toEqual([])
  })
})
