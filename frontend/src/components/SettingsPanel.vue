<template>
  <div class="settings-backdrop" :class="{ open }" @click.self="$emit('close')">
    <div class="settings-panel" :class="{ open }">
      <div class="settings-header">
        <h2>{{ activeHeaderTitle }}</h2>
        <button class="settings-close" @click="$emit('close')"><X :size="14" /></button>
      </div>

      <div class="settings-tabs-wrap" :class="{ 'has-overflow': tabsOverflow }">
        <div ref="tabsRef" class="settings-tabs" role="tablist" @scroll="updateTabsOverflow">
          <button
            v-for="tab in tabs"
            :id="`settings-tab-${tab.id}`"
            :key="tab.id"
            role="tab"
            class="settings-tab"
            :class="{ active: activeTab === tab.id }"
            :aria-selected="activeTab === tab.id"
            :aria-label="tab.label"
            :title="tab.label"
            :aria-controls="`settings-tabpanel-${tab.id}`"
            :tabindex="activeTab === tab.id ? 0 : -1"
            @click="activeTab = tab.id"
            @keydown="onTabKeydown"
          >
            <span class="settings-tab-icon"><component :is="tab.icon" :size="24" /></span>
          </button>
        </div>
      </div>

      <div class="settings-body">
        <GeneralTab
          v-show="activeTab === 'general'"
          id="settings-tabpanel-general"
          role="tabpanel"
          :aria-labelledby="`settings-tab-general`"
          :visible="open && activeTab === 'general'"
          @token-changed="emit('token-changed')"
        />
        <AppearanceTab
          v-show="activeTab === 'appearance'"
          id="settings-tabpanel-appearance"
          role="tabpanel"
          :aria-labelledby="`settings-tab-appearance`"
        />
        <KeyboardTab
          v-show="activeTab === 'keyboard'"
          id="settings-tabpanel-keyboard"
          role="tabpanel"
          :aria-labelledby="`settings-tab-keyboard`"
        />
        <MonitorTab
          v-show="activeTab === 'monitor'"
          id="settings-tabpanel-monitor"
          role="tabpanel"
          :aria-labelledby="`settings-tab-monitor`"
        />
        <NotificationTab
          v-show="activeTab === 'notification'"
          id="settings-tabpanel-notification"
          role="tabpanel"
          :aria-labelledby="`settings-tab-notification`"
        />
        <PluginsTab
          v-show="activeTab === 'plugins'"
          id="settings-tabpanel-plugins"
          role="tabpanel"
          :aria-labelledby="`settings-tab-plugins`"
          @open-plugin="openPlugin"
        />
        <AboutTab
          v-show="activeTab === 'about'"
          id="settings-tabpanel-about"
          role="tabpanel"
          :aria-labelledby="`settings-tab-about`"
          @open-about="openAbout"
        />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, toRef, defineAsyncComponent } from 'vue'
import { useI18n } from '../composables/settings/useI18n'
import { useSettingsTabs } from '../composables/settings/useSettingsTabs'
import {
  Settings as SettingsIcon,
  Palette,
  Keyboard,
  Activity,
  Bell,
  Puzzle,
  Info,
  X,
} from 'lucide-vue-next'
import GeneralTab from './settings/GeneralTab.vue'
import AppearanceTab from './settings/AppearanceTab.vue'
import KeyboardTab from './settings/KeyboardTab.vue'
const MonitorTab = defineAsyncComponent(() => import('./settings/MonitorTab.vue'))
import NotificationTab from './settings/NotificationTab.vue'
import PluginsTab from './settings/PluginsTab.vue'
import AboutTab from './settings/AboutTab.vue'

const props = defineProps<{ open: boolean }>()
const emit = defineEmits<{
  close: []
  'token-changed': []
  'open-plugin': [pluginId: string]
  'open-about': []
}>()

const { t } = useI18n()

function openPlugin(pluginId: string) {
  emit('close')
  emit('open-plugin', pluginId)
}

const tabs = computed(() => [
  {
    id: 'general' as const,
    label: t('settings.tab.general'),
    header: t('settings.header.general'),
    icon: SettingsIcon,
  },
  {
    id: 'appearance' as const,
    label: t('settings.tab.appearance'),
    header: t('settings.header.appearance'),
    icon: Palette,
  },
  {
    id: 'keyboard' as const,
    label: t('settings.tab.keyboard'),
    header: t('settings.header.keyboard'),
    icon: Keyboard,
  },
  {
    id: 'plugins' as const,
    label: t('settings.tab.plugins'),
    header: t('settings.header.plugins'),
    icon: Puzzle,
  },
  {
    id: 'monitor' as const,
    label: t('settings.tab.monitor'),
    header: t('settings.header.monitor'),
    icon: Activity,
  },
  {
    id: 'notification' as const,
    label: t('settings.tab.notification'),
    header: t('settings.header.notification'),
    icon: Bell,
  },
  {
    id: 'about' as const,
    label: t('settings.tab.about'),
    header: t('settings.header.about'),
    icon: Info,
  },
])

const { activeTab, tabsRef, tabsOverflow, updateTabsOverflow, onTabKeydown, openAbout } =
  useSettingsTabs({
    open: toRef(props, 'open'),
    tabIds: () => tabs.value.map((tab) => tab.id),
    onOpenAbout: () => emit('open-about'),
  })

const activeHeaderTitle = computed(
  () => tabs.value.find((tab) => tab.id === activeTab.value)?.header ?? t('settings.title')
)
</script>

<style src="./SettingsPanel.css"></style>
