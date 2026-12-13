import { computed, ref, type Ref } from 'vue'
import { detectCsvDelimiter, parseCsvText, type CsvRow } from '../../utils/csvPreview'

export interface CsvTableOptions {
  displayedContent: Ref<string>
  filePath: Ref<string>
  rows: Ref<string[][] | undefined>
  firstRowIsHeader: Ref<boolean>
  t: (key: string) => string
}

export interface CsvTable {
  parsedRows: Ref<CsvRow[]>
  columnCount: Ref<number>
  hiddenColumnIndexes: Ref<number[]>
  visibleColumnIndexes: Ref<number[]>
  headerText: (columnIndex: number) => string
  resetColumns: () => void
}

/**
 * Parses the displayed CSV text (or takes the supplied spreadsheet rows) and
 * derives the header labels and the visible column set.
 */
export function useCsvTable(opts: CsvTableOptions): CsvTable {
  const { displayedContent, filePath, rows, firstRowIsHeader, t } = opts

  const hiddenColumnIndexes = ref<number[]>([])

  const parsedRows = computed(function computeParsedRows(): CsvRow[] {
    // Spreadsheet previews hand over dense rows directly; CSV/TSV parse content.
    if (rows.value !== undefined) return rows.value
    const delimiter = detectCsvDelimiter(displayedContent.value, filePath.value)
    return parseCsvText(displayedContent.value, delimiter)
  })

  const columnCount = computed(function computeColumnCount() {
    let longestRowLength = 0
    for (let rowIndex = 0; rowIndex < parsedRows.value.length; rowIndex += 1) {
      const currentLength = parsedRows.value[rowIndex].length
      if (currentLength > longestRowLength) longestRowLength = currentLength
    }
    return longestRowLength
  })

  const visibleColumnIndexes = computed(function computeVisibleColumnIndexes() {
    const columnIndexes: number[] = []
    for (let columnIndex = 0; columnIndex < columnCount.value; columnIndex += 1) {
      if (!hiddenColumnIndexes.value.includes(columnIndex)) columnIndexes.push(columnIndex)
    }
    return columnIndexes
  })

  function headerText(columnIndex: number): string {
    if (firstRowIsHeader.value && parsedRows.value[0]?.[columnIndex] !== undefined) {
      return parsedRows.value[0][columnIndex]
    }
    return `${t('csvPreview.column')} ${columnIndex + 1}`
  }

  function resetColumns(): void {
    hiddenColumnIndexes.value = []
  }

  return {
    parsedRows,
    columnCount,
    hiddenColumnIndexes,
    visibleColumnIndexes,
    headerText,
    resetColumns,
  }
}
