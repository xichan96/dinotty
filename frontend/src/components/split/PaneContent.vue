<template>
  <TerminalPane
    v-if="kind === 'terminal'"
    :ref="(el: any) => emit('register', leaf.paneId, el)"
    :pane-id="leaf.paneId"
    :ssh-host="leaf.shell_type === 'ssh' ? leaf.title : undefined"
    :force-web-socket="forceWebSocket"
    @title-change="(title: string) => emit('titleChange', leaf.paneId, title)"
    @shell-info="(shell: string) => emit('shellInfo', leaf.paneId, shell)"
    @input="(data: string) => emit('input', leaf.paneId, data)"
    @file-click="
      (path: string, line?: number, column?: number) =>
        emit('fileClick', path, line, column, leaf.paneId)
    "
    @preview-link="(url: string) => emit('previewLink', leaf.paneId, url)"
    @link-activate="emit('linkActivate')"
    @reconnect="emit('reconnect', leaf.paneId)"
    @split-horizontal="emit('splitHorizontal')"
    @split-vertical="emit('splitVertical')"
    @toggle-broadcast="emit('toggleBroadcast')"
    @new-local-terminal="emit('newLocalTerminal')"
  />
  <PluginView
    v-else-if="kind === 'plugin' && plugin && api"
    :data-plugin-pane-id="leaf.paneId"
    :plugin="plugin"
    :api="api"
    :pane-id="leaf.paneId"
    :workspace-id="workspaceId"
    :is-visible="isVisible"
    :is-focused="isFocused"
    :pane-options="paneOptions"
  />
  <!-- Host-owned system pages (e.g. the plugin market) have no installed
       plugin behind them, so there is no LoadedPlugin to hand to PluginView. -->
  <component
    :is="hostView"
    v-else-if="kind === 'plugin' && hostView && !plugin"
    :data-plugin-pane-id="leaf.paneId"
  />
  <FileWorkspacePreview
    v-else-if="kind === 'files'"
    :ref="(el: any) => emit('register', leaf.paneId, el)"
    :visible="true"
    :pane-id="leaf.paneId"
    :shell-type="leaf.shell_type"
    :initial-path="leaf.path"
    :source-pane-id="leaf.sourcePaneId"
    @close="emit('close', leaf.paneId)"
  />
  <WebPreview
    v-else-if="kind === 'web'"
    :ref="(el: any) => emit('register', leaf.paneId, el)"
    :visible="true"
    :url="leaf.url || ''"
    :source-pane-id="leaf.sourcePaneId"
    :is-active="isFocused"
    @focus="emit('focus', leaf.paneId)"
    @close="emit('close', leaf.paneId)"
  />
  <div v-else class="pane-content-empty">
    <p>{{ t('split.unknownPaneKind', { kind: leaf.kind ?? '(none)' }) }}</p>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { LeafPane } from '../../types/pane'
import { paneKind } from '../../types/pane'
import TerminalPane from '../terminal/TerminalPane.vue'
import PluginView from '../plugin/PluginView.vue'
import FileWorkspacePreview from '../preview/FileWorkspacePreview.vue'
import WebPreview from '../preview/WebPreview.vue'
import { usePluginLoader } from '../../composables/plugin/usePluginLoader'
import { useI18n } from '../../composables/settings/useI18n'
import { HOST_PLUGIN_VIEWS } from '../../utils/hostPluginViews'
import { workspaceIdFromPaneId } from '../../utils/pluginPaneId'

const props = defineProps<{
  leaf: LeafPane
  isVisible: boolean
  isFocused: boolean
  /** Workspace of the owning terminal tab; overrides pane-id derivation for
   *  split panes whose uuid pane ids do not encode a workspace. */
  workspaceId?: string
  /** Detached windows force WebSocket for every terminal (see TerminalPane). */
  forceWebSocket?: boolean
}>()

const emit = defineEmits<{
  register: [paneId: string, el: any]
  focus: [paneId: string]
  titleChange: [paneId: string, title: string]
  shellInfo: [paneId: string, shell: string]
  input: [paneId: string, data: string]
  fileClick: [path: string, line?: number, column?: number, paneId?: string]
  previewLink: [paneId: string, url: string]
  linkActivate: []
  close: [paneId: string]
  reconnect: [paneId: string]
  splitHorizontal: []
  splitVertical: []
  toggleBroadcast: []
  newLocalTerminal: []
}>()

const { t } = useI18n()
const { loadedPlugins, getPluginContext } = usePluginLoader()

const kind = computed(() => paneKind(props.leaf))
const plugin = computed(() =>
  kind.value === 'plugin' && props.leaf.pluginId
    ? loadedPlugins.get(props.leaf.pluginId)
    : undefined
)
const hostView = computed(() =>
  kind.value === 'plugin' && props.leaf.pluginId
    ? HOST_PLUGIN_VIEWS[props.leaf.pluginId]
    : undefined
)
const api = computed(() =>
  props.leaf.pluginId ? getPluginContext(props.leaf.pluginId) : undefined
)
const workspaceId = computed(() => props.workspaceId ?? workspaceIdFromPaneId(props.leaf.paneId))
const paneOptions = computed(() => props.leaf.plugin_options)
</script>

<style scoped>
.pane-content-empty {
  padding: 1rem;
  color: var(--text-muted, #858585);
}
</style>
