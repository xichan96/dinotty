import { computed, ref, type Ref } from 'vue'
import type { VisibleCsvRow } from './useCsvFilter'

export interface CsvPaginationOptions {
  filteredRows: Ref<VisibleCsvRow[]>
  pageSize: Ref<number>
}

export interface CsvPagination {
  currentPage: Ref<number>
  pageCount: Ref<number>
  pageStart: Ref<number>
  pageEnd: Ref<number>
  visibleRows: Ref<VisibleCsvRow[]>
  resetPage: () => void
  goToPreviousPage: () => void
  goToNextPage: () => void
}

/**
 * Slices the filtered CSV rows into the page currently shown by the table.
 */
export function useCsvPagination(opts: CsvPaginationOptions): CsvPagination {
  const { filteredRows, pageSize } = opts

  const currentPage = ref(1)

  const pageCount = computed(function computePageCount() {
    return Math.max(1, Math.ceil(filteredRows.value.length / pageSize.value))
  })

  const pageStart = computed(function computePageStart() {
    return (currentPage.value - 1) * pageSize.value
  })

  const pageEnd = computed(function computePageEnd() {
    return Math.min(pageStart.value + pageSize.value, filteredRows.value.length)
  })

  const visibleRows = computed<VisibleCsvRow[]>(function computeVisibleRows() {
    const currentRows: VisibleCsvRow[] = []
    for (let rowIndex = pageStart.value; rowIndex < pageEnd.value; rowIndex += 1) {
      currentRows.push(filteredRows.value[rowIndex])
    }
    return currentRows
  })

  function resetPage(): void {
    currentPage.value = 1
  }

  function goToPreviousPage(): void {
    if (currentPage.value > 1) currentPage.value -= 1
  }

  function goToNextPage(): void {
    if (currentPage.value < pageCount.value) currentPage.value += 1
  }

  return {
    currentPage,
    pageCount,
    pageStart,
    pageEnd,
    visibleRows,
    resetPage,
    goToPreviousPage,
    goToNextPage,
  }
}
