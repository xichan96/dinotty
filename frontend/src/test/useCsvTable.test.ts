import { describe, expect, it } from 'vitest'
import { ref } from 'vue'
import { useCsvTable } from '../composables/workspace/useCsvTable'

const t = (key: string) => ({ 'csvPreview.column': 'Column' })[key] ?? key

describe('useCsvTable', function useCsvTableSuite() {
  it('parses content with the delimiter inferred from the file path', function parsesContent() {
    // 步骤1：分号分隔的 CSV 按文件后缀推断出分隔符。
    const table = useCsvTable({
      displayedContent: ref('name;city\nAlice;Shanghai'),
      filePath: ref('people.csv'),
      rows: ref(undefined),
      firstRowIsHeader: ref(true),
      t,
    })

    // 步骤2：行、列数与表头都来自解析结果。
    expect(table.parsedRows.value).toEqual([
      ['name', 'city'],
      ['Alice', 'Shanghai'],
    ])
    expect(table.columnCount.value).toBe(2)
    expect(table.headerText(0)).toBe('name')
  })

  it('uses supplied spreadsheet rows without parsing content', function usesSuppliedRows() {
    // 步骤1：传入 rows 时忽略 content。
    const table = useCsvTable({
      displayedContent: ref('name,city\nAlice,Shanghai'),
      filePath: ref('people.csv'),
      rows: ref([
        ['Name', 'City'],
        ['Bob', 'Beijing'],
      ]),
      firstRowIsHeader: ref(true),
      t,
    })

    // 步骤2：表格数据与表头来自 rows。
    expect(table.parsedRows.value).toEqual([
      ['Name', 'City'],
      ['Bob', 'Beijing'],
    ])
    expect(table.headerText(1)).toBe('City')
  })

  it('falls back to generated column labels when the first row is data', function generatesLabels() {
    // 步骤1：关闭首行表头后不再使用第一行作为列名。
    const table = useCsvTable({
      displayedContent: ref('Alice,Shanghai\nBob,Beijing'),
      filePath: ref('people.csv'),
      rows: ref(undefined),
      firstRowIsHeader: ref(false),
      t,
    })

    // 步骤2：列名回退到带序号的通用标签。
    expect(table.headerText(0)).toBe('Column 1')
    expect(table.headerText(1)).toBe('Column 2')
  })

  it('uses the longest row for the column count and hides columns on request', function hidesColumns() {
    // 步骤1：最后一列只有部分行有值，列数取最长行。
    const table = useCsvTable({
      displayedContent: ref('a,b,c\n1,2\n3,4,5,6'),
      filePath: ref('people.csv'),
      rows: ref(undefined),
      firstRowIsHeader: ref(true),
      t,
    })
    expect(table.columnCount.value).toBe(4)

    // 步骤2：隐藏列后可见列减少，重置后恢复。
    table.hiddenColumnIndexes.value = [1, 3]
    expect(table.visibleColumnIndexes.value).toEqual([0, 2])
    table.resetColumns()
    expect(table.visibleColumnIndexes.value).toEqual([0, 1, 2, 3])
  })
})
