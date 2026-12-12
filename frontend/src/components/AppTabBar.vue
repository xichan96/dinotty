<template>
  <TabBar
    ref="tabBarRef"
    :tabs="visibleTabList"
    :active-pane-id="activePaneId"
    :indicators="tabIndicators"
    :plugins="pluginList"
    :can-broadcast="canBroadcast"
    :broadcast-active="isBroadcastActive"
    :is-mobile="isMobile"
    :current-tab-title="currentTabTitle"
    :current-tab-index="currentTabIndex"
    :active-workspace-abbr="activeWorkspaceAbbr"
    :active-workspace-color="activeWorkspaceColor"
    :toolbar-order="previewToolbarItems.map((item) => item.id)"
    @activate="activateTab"
    @close="requestCloseTab"
    @close-tabs="onCloseTabsBulk"
    @action="onNewMenuAction"
    @reorder="reorderTab"
    @merge-tab-into-pane="onMergeTabIntoPane"
    @open-plugin="onOpenPlugin"
    @rename="onRenameTab"
    @detach-to-window="detachTab"
    @open-overview="openOverview"
    @save-as-template="openSaveTemplateDialog"
    @apply-template="templatePickerVisible = true"
  >
    <template #toolbar-item="{ itemId }">
      <button
        v-if="itemId === 'broadcast' && isBroadcastActive"
        type="button"
        class="tab-bar-icon-btn broadcast-btn"
        :title="t('split.toggleBroadcast')"
        @click="splitPane.toggleBroadcast()"
        @touchend.prevent="splitPane.toggleBroadcast()"
      >
        <Radar :size="16" />
      </button>
      <button
        v-else-if="
          activeTabType === 'terminal' &&
          (itemId === 'files' || itemId === 'web') &&
          isPreviewToolbarItemVisible(itemId)
        "
        type="button"
        class="tab-bar-icon-btn"
        :data-tour="itemId === 'files' ? 'file-preview' : undefined"
        :title="previewToolbarLabel(itemId)"
        @click="openPreview(itemId as 'files' | 'web')"
        @touchend.prevent="openPreview(itemId as 'files' | 'web')"
      >
        <FolderTree v-if="itemId === 'files'" :size="16" />
        <Globe v-else :size="16" />
      </button>
      <button
        v-else-if="itemId === 'reload'"
        type="button"
        class="tab-bar-icon-btn"
        :title="t('app.reload')"
        @click="reloadApp"
        @touchend.prevent="reloadApp"
      >
        <RefreshCw :size="16" />
      </button>
      <template v-else-if="itemId === 'settings'">
        <button
          type="button"
          class="tab-bar-icon-btn"
          data-tour="settings"
          :title="t('app.settings')"
          @click="settingsOpen = true"
          @touchend.prevent="settingsOpen = true"
        >
          <Settings :size="16" />
        </button>
      </template>
      <button
        v-else-if="
          itemId === 'notifications' &&
          (notif.notifications.value.length > 0 || notif.unreadAttentionCount.value > 0)
        "
        type="button"
        class="tab-bar-icon-btn notif-btn"
        data-tour="notifications"
        :title="t('notification.title')"
        @click="notif.togglePanel()"
        @touchend.prevent="notif.togglePanel()"
      >
        <Bell :size="16" />
        <span v-if="notif.unreadAttentionCount.value > 0" class="notif-badge">{{
          notif.unreadAttentionCount.value > 9 ? '9+' : notif.unreadAttentionCount.value
        }}</span>
      </button>
    </template>
    <template #more>
      <div
        v-if="activeTabType === 'terminal' && hiddenPreviewToolbarItems.length"
        ref="previewMenuWrapRef"
        class="preview-menu-wrap"
      >
        <button
          type="button"
          class="tab-bar-icon-btn"
          :class="{ 'is-active': previewMenuOpen }"
          :title="t('previewToolbar.more')"
          @click="previewMenuOpen = !previewMenuOpen"
          @touchend.prevent="previewMenuOpen = !previewMenuOpen"
        >
          <Ellipsis :size="16" />
        </button>
        <div
          v-if="previewMenuOpen"
          class="preview-menu-backdrop"
          @click="previewMenuOpen = false"
          @contextmenu.prevent="previewMenuOpen = false"
        ></div>
        <div
          v-if="previewMenuOpen"
          class="preview-menu-dropdown"
          :class="{ 'overflow-flip': previewMenuOverflowFlip }"
          role="menu"
        >
          <button
            v-for="item in hiddenPreviewToolbarItems"
            :key="item.id"
            type="button"
            class="preview-menu-item"
            role="menuitem"
            @click="((previewMenuOpen = false), openPreview(item.id as 'files' | 'web'))"
          >
            <FolderTree v-if="item.id === 'files'" :size="14" />
            <Globe v-else :size="14" />
            <span>{{ previewToolbarLabel(item.id) }}</span>
          </button>
        </div>
      </div>
    </template>
  </TabBar>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { Bell, Ellipsis, FolderTree, Globe, Radar, RefreshCw, Settings } from 'lucide-vue-next'
import TabBar from './terminal/TabBar.vue'
import type { useAppCore } from '../composables/app/useAppCore'
import {
  normalizePreviewToolbarItems,
  previewToolbarLabel as previewToolbarLabelPure,
  splitPreviewToolbarItems,
  type PreviewToolbarId,
} from '../utils/previewToolbar'
import { useTabPlacement } from '../composables/layout/useTabPlacement'

const props = defineProps<{
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  core: any
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  onNewMenuAction: (...args: any[]) => void
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  notif: any
}>()
const {
  t,
  visibleTabList,
  activePaneId,
  tabIndicators,
  pluginList,
  canBroadcast,
  isBroadcastActive,
  isMobile,
  currentTabTitle,
  currentTabIndex,
  activeWorkspaceAbbr,
  activeWorkspaceColor,
  activeTabType,
  splitPane,
  activateTab,
  requestCloseTab,
  onCloseTabsBulk,
  reorderTab,
  onMergeTabIntoPane,
  openPlugin,
  onRenameTab,
  detachTab,
  openOverview,
  openSaveTemplateDialog,
  templatePickerVisible,
  settingsOpen,
  appSettings,
  openPreview,
  reloadApp,
} = props.core

const tabBarRef = ref<InstanceType<typeof TabBar> | null>(null)

function onOpenPlugin(pluginId: string, title?: string) {
  void openPlugin(pluginId, undefined, title)
}
const previewToolbarItems = computed(() =>
  normalizePreviewToolbarItems(appSettings.preview.toolbar_items)
)
const previewToolbarLayout = computed(() => splitPreviewToolbarItems(previewToolbarItems.value))
const hiddenPreviewToolbarItems = computed(() => previewToolbarLayout.value.hidden)
function isPreviewToolbarItemVisible(id: 'files' | 'web') {
  return previewToolbarLayout.value.visible.some((item) => item.id === id)
}
function previewToolbarLabel(id: PreviewToolbarId) {
  return previewToolbarLabelPure(id, t)
}
const tabPlacement = useTabPlacement()
const PREVIEW_MENU_WIDTH = 180
const previewMenuWrapRef = ref<HTMLElement | null>(null)
const previewMenuOpen = ref(false)
const previewMenuOverflowFlip = ref(false)
watch(previewMenuOpen, (open) => {
  if (!open) return
  void nextTick(() => {
    const wrap = previewMenuWrapRef.value
    if (!wrap || !tabPlacement.isVertical.value) {
      previewMenuOverflowFlip.value = false
      return
    }
    const rect = (wrap.closest('#tab-bar') ?? wrap).getBoundingClientRect()
    previewMenuOverflowFlip.value =
      tabPlacement.mode.value === 'right'
        ? rect.left - PREVIEW_MENU_WIDTH < 0
        : rect.right + PREVIEW_MENU_WIDTH > window.innerWidth
  })
})
watch(hiddenPreviewToolbarItems, (items) => {
  if (items.length === 0) previewMenuOpen.value = false
})
const { notif } = props

defineExpose({
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  scrollTabIntoView: (...args: any[]) => (tabBarRef.value as any)?.scrollTabIntoView(...args),
  hasTab: (paneId: string) => tabBarRef.value?.hasTab(paneId) ?? false,
})
</script>
