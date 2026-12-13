<template>
  <div class="csv-preview">
    <div class="csv-preview-toolbar">
      <div class="csv-preview-summary">
        <TableProperties :size="15" aria-hidden="true" />
        <span>{{ filteredRows.length }} {{ t('csvPreview.rows') }}</span>
        <span class="csv-preview-separator">·</span>
        <span>
          {{ visibleColumnIndexes.length
          }}<template v-if="hiddenColumnIndexes.length > 0"> / {{ columnCount }}</template>
          {{ t('csvPreview.columns') }}
        </span>
      </div>

      <label class="csv-preview-search">
        <Search :size="14" aria-hidden="true" />
        <span class="sr-only">{{ t('csvPreview.search') }}</span>
        <input
          v-model="searchText"
          type="search"
          :placeholder="t('csvPreview.search')"
          @input="resetPage"
        />
      </label>

      <button
        type="button"
        class="csv-preview-icon-button"
        :class="{ active: filterPanelOpen || filterIsActive }"
        data-testid="csv-filter-toggle"
        :title="t('csvPreview.filter')"
        :aria-label="t('csvPreview.filter')"
        :aria-pressed="filterPanelOpen"
        aria-controls="csv-preview-filter-panel"
        @click="toggleFilterPanel"
      >
        <ListFilter :size="16" aria-hidden="true" />
        <span v-if="activeFilterCount > 0" class="csv-preview-filter-count">
          {{ activeFilterCount }}
        </span>
      </button>

      <CsvColumnDialog
        v-model="hiddenColumnIndexes"
        :column-count="columnCount"
        :header-text="headerText"
      />

      <label class="csv-preview-header-toggle">
        <input v-model="firstRowIsHeader" type="checkbox" @change="resetPage" />
        <span>{{ t('csvPreview.firstRowHeader') }}</span>
      </label>

      <label v-if="encodingAvailable" class="csv-preview-encoding">
        <span class="sr-only">{{ t('csvPreview.encoding') }}</span>
        <select
          v-model="selectedEncoding"
          data-testid="csv-encoding-select"
          :title="t('csvPreview.encoding')"
          :aria-label="t('csvPreview.encoding')"
          @change="changeEncoding"
        >
          <option value="utf-8">UTF-8</option>
          <option value="gbk">GBK</option>
        </select>
      </label>

      <button
        v-if="sourceAvailable"
        type="button"
        class="csv-preview-icon-button"
        data-testid="csv-source-button"
        :title="t('filePreview.source')"
        :aria-label="t('filePreview.source')"
        @click="emitShowSource"
      >
        <Code2 :size="16" aria-hidden="true" />
      </button>
    </div>

    <div
      v-if="filterPanelOpen"
      id="csv-preview-filter-panel"
      class="csv-preview-filter-panel"
      data-testid="csv-filter-panel"
    >
      <div class="csv-preview-filter-header">
        <div
          class="csv-preview-logic-switch"
          role="group"
          :aria-label="t('csvPreview.combineMode')"
        >
          <button
            type="button"
            :class="{ active: filterLogicMode === 'and' }"
            data-testid="csv-filter-logic-and"
            :aria-pressed="filterLogicMode === 'and'"
            @click="setFilterLogicMode('and')"
          >
            {{ t('csvPreview.matchAll') }}
          </button>
          <button
            type="button"
            :class="{ active: filterLogicMode === 'or' }"
            data-testid="csv-filter-logic-or"
            :aria-pressed="filterLogicMode === 'or'"
            @click="setFilterLogicMode('or')"
          >
            {{ t('csvPreview.matchAny') }}
          </button>
        </div>

        <button
          type="button"
          class="csv-preview-text-button"
          data-testid="csv-filter-add"
          @click="addFilterCondition"
        >
          <Plus :size="14" aria-hidden="true" />
          {{ t('csvPreview.addCondition') }}
        </button>

        <button
          type="button"
          class="csv-preview-icon-button"
          data-testid="csv-filter-clear"
          :disabled="!filterIsActive"
          :title="t('csvPreview.clearFilter')"
          :aria-label="t('csvPreview.clearFilter')"
          @click="clearFilter"
        >
          <X :size="15" aria-hidden="true" />
        </button>
      </div>

      <div class="csv-preview-filter-conditions">
        <div
          v-for="(condition, conditionIndex) in filterConditions"
          :key="condition.id"
          class="csv-preview-filter-condition"
          :data-testid="`csv-filter-condition-${conditionIndex}`"
        >
          <span class="csv-preview-condition-number">{{ conditionIndex + 1 }}</span>

          <label class="csv-preview-filter-negate">
            <input
              v-model="condition.negated"
              type="checkbox"
              :data-testid="`csv-filter-negate-${conditionIndex}`"
              @change="resetPage"
            />
            <span>{{ t('csvPreview.negate') }}</span>
          </label>

          <label>
            <span class="sr-only">{{ t('csvPreview.filterColumn') }}</span>
            <select
              v-model.number="condition.columnIndex"
              :data-testid="`csv-filter-column-${conditionIndex}`"
              :aria-label="t('csvPreview.filterColumn')"
              @change="resetPage"
            >
              <option :value="-1">{{ t('csvPreview.allColumns') }}</option>
              <option
                v-for="columnIndex in columnCount"
                :key="columnIndex"
                :value="columnIndex - 1"
              >
                {{ headerText(columnIndex - 1) }}
              </option>
            </select>
          </label>

          <label>
            <span class="sr-only">{{ t('csvPreview.filterOperator') }}</span>
            <select
              v-model="condition.operator"
              :data-testid="`csv-filter-operator-${conditionIndex}`"
              :aria-label="t('csvPreview.filterOperator')"
              @change="resetPage"
            >
              <option value="contains">{{ t('csvPreview.contains') }}</option>
              <option value="notContains">{{ t('csvPreview.notContains') }}</option>
              <option value="equals">{{ t('csvPreview.equals') }}</option>
              <option value="notEquals">{{ t('csvPreview.notEquals') }}</option>
              <option value="startsWith">{{ t('csvPreview.startsWith') }}</option>
              <option value="endsWith">{{ t('csvPreview.endsWith') }}</option>
              <option value="isEmpty">{{ t('csvPreview.isEmpty') }}</option>
              <option value="isNotEmpty">{{ t('csvPreview.isNotEmpty') }}</option>
              <optgroup :label="t('csvPreview.numberOperators')">
                <option value="numberEquals">{{ t('csvPreview.numberEquals') }}</option>
                <option value="numberGreaterThan">
                  {{ t('csvPreview.numberGreaterThan') }}
                </option>
                <option value="numberGreaterThanOrEqual">
                  {{ t('csvPreview.numberGreaterThanOrEqual') }}
                </option>
                <option value="numberLessThan">{{ t('csvPreview.numberLessThan') }}</option>
                <option value="numberLessThanOrEqual">
                  {{ t('csvPreview.numberLessThanOrEqual') }}
                </option>
              </optgroup>
              <optgroup :label="t('csvPreview.dateOperators')">
                <option value="dateEquals">{{ t('csvPreview.dateEquals') }}</option>
                <option value="dateBefore">{{ t('csvPreview.dateBefore') }}</option>
                <option value="dateBeforeOrEqual">
                  {{ t('csvPreview.dateBeforeOrEqual') }}
                </option>
                <option value="dateAfter">{{ t('csvPreview.dateAfter') }}</option>
                <option value="dateAfterOrEqual">
                  {{ t('csvPreview.dateAfterOrEqual') }}
                </option>
              </optgroup>
            </select>
          </label>

          <label v-if="conditionNeedsValue(condition)" class="csv-preview-filter-value">
            <span class="sr-only">{{ t('csvPreview.filterValue') }}</span>
            <input
              v-model="condition.value"
              :data-testid="`csv-filter-value-${conditionIndex}`"
              :type="conditionInputType(condition)"
              :step="conditionInputType(condition) === 'number' ? 'any' : undefined"
              :placeholder="t('csvPreview.filterValue')"
              @input="resetPage"
            />
          </label>
          <span v-else class="csv-preview-filter-value-placeholder"></span>

          <button
            type="button"
            class="csv-preview-icon-button"
            :disabled="filterConditions.length <= 1"
            :title="t('csvPreview.removeCondition')"
            :aria-label="t('csvPreview.removeCondition')"
            :data-testid="`csv-filter-remove-${conditionIndex}`"
            @click="removeFilterCondition(conditionIndex)"
          >
            <Trash2 :size="14" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>

    <div v-if="displayedContentIsTruncated" class="csv-preview-notice" role="status">
      {{ truncatedMessage || t('csvPreview.truncated') }}
    </div>

    <div v-if="encodingLoading" class="csv-preview-notice" role="status">
      {{ t('csvPreview.encodingLoading') }}
    </div>

    <div v-if="encodingError" class="csv-preview-notice error" role="alert">
      {{ encodingError }}
    </div>

    <div v-if="parsedRows.length === 0" class="csv-preview-empty">
      {{ t('csvPreview.empty') }}
    </div>

    <div v-else-if="filteredRows.length === 0" class="csv-preview-empty">
      {{ t('csvPreview.noMatches') }}
    </div>

    <div v-else class="csv-preview-table-scroll">
      <table>
        <thead>
          <tr>
            <th class="csv-preview-row-number" scope="col">#</th>
            <th v-for="columnIndex in visibleColumnIndexes" :key="columnIndex" scope="col">
              {{ headerText(columnIndex) }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="visibleRow in visibleRows" :key="visibleRow.sourceIndex">
            <th class="csv-preview-row-number" scope="row">
              {{ visibleRow.sourceIndex + 1 }}
            </th>
            <td
              v-for="columnIndex in visibleColumnIndexes"
              :key="columnIndex"
              :title="cellText(visibleRow.cells, columnIndex)"
            >
              {{ cellText(visibleRow.cells, columnIndex) }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="filteredRows.length > 0" class="csv-preview-footer">
      <span>{{ pageStart + 1 }}–{{ pageEnd }} / {{ filteredRows.length }}</span>
      <div class="csv-preview-pagination">
        <button
          type="button"
          class="csv-preview-icon-button"
          :disabled="currentPage <= 1"
          :title="t('csvPreview.previousPage')"
          :aria-label="t('csvPreview.previousPage')"
          @click="goToPreviousPage"
        >
          <ChevronLeft :size="16" aria-hidden="true" />
        </button>
        <span>{{ currentPage }} / {{ pageCount }}</span>
        <button
          type="button"
          class="csv-preview-icon-button"
          :disabled="currentPage >= pageCount"
          :title="t('csvPreview.nextPage')"
          :aria-label="t('csvPreview.nextPage')"
          @click="goToNextPage"
        >
          <ChevronRight :size="16" aria-hidden="true" />
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, toRef } from 'vue'
import {
  ChevronLeft,
  ChevronRight,
  Code2,
  ListFilter,
  Plus,
  Search,
  TableProperties,
  Trash2,
  X,
} from 'lucide-vue-next'
import { useI18n } from '../../composables/settings/useI18n'
import { useCsvFilter } from '../../composables/workspace/useCsvFilter'
import { useCsvEncoding } from '../../composables/workspace/useCsvEncoding'
import { useCsvTable } from '../../composables/workspace/useCsvTable'
import { useCsvPagination } from '../../composables/workspace/useCsvPagination'
import CsvColumnDialog from './CsvColumnDialog.vue'

const props = withDefaults(
  defineProps<{
    content?: string
    filePath: string
    rawUrl?: string
    sourceAvailable?: boolean
    truncated: boolean
    pageSize?: number
    rows?: string[][]
    encodingAvailable?: boolean
    truncatedMessage?: string
  }>(),
  {
    content: '',
    pageSize: 200,
    rawUrl: '',
    sourceAvailable: true,
    rows: undefined,
    encodingAvailable: true,
    truncatedMessage: '',
  }
)

const emit = defineEmits<{
  showSource: []
}>()

const { t } = useI18n()
const firstRowIsHeader = ref(true)

// Spreadsheet cells arrive as `rows`; without raw-file access the encoding
// selector must not fetch the binary (xlsx) source.
const encodingRawUrl = computed(function computeEncodingRawUrl() {
  return props.encodingAvailable ? props.rawUrl : ''
})

const encoding = useCsvEncoding({
  content: toRef(props, 'content'),
  filePath: toRef(props, 'filePath'),
  rawUrl: encodingRawUrl,
  truncated: toRef(props, 'truncated'),
  t,
  onFileChanged: () => {
    pagination.resetPage()
    filter.reset()
    table.resetColumns()
  },
})
const {
  selectedEncoding,
  encodingLoading,
  encodingError,
  displayedContent,
  displayedContentIsTruncated,
  changeEncoding,
} = encoding

const table = useCsvTable({
  displayedContent,
  filePath: toRef(props, 'filePath'),
  rows: toRef(props, 'rows'),
  firstRowIsHeader,
  t,
})
const { parsedRows, columnCount, visibleColumnIndexes, hiddenColumnIndexes, headerText } = table

const filter = useCsvFilter({
  parsedRows,
  columnCount,
  firstRowIsHeader,
  onFilterChanged: () => {
    pagination.resetPage()
  },
})

const {
  searchText,
  filterPanelOpen,
  filterLogicMode,
  filterConditions,
  activeFilterCount,
  filterIsActive,
  filteredRows,
  cellText,
  conditionNeedsValue,
  conditionInputType,
  toggleFilterPanel,
  setFilterLogicMode,
  addFilterCondition,
  removeFilterCondition,
  clearFilter,
} = filter

const pagination = useCsvPagination({
  filteredRows,
  pageSize: toRef(props, 'pageSize'),
})

const {
  currentPage,
  pageCount,
  pageStart,
  pageEnd,
  visibleRows,
  resetPage,
  goToPreviousPage,
  goToNextPage,
} = pagination

function emitShowSource(): void {
  emit('showSource')
}
</script>

<style scoped src="./CsvPreview.css"></style>
