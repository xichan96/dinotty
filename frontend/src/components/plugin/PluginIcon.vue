<template>
  <span :style="{ width: `${size}px`, height: `${size}px` }">
    <component :is="resolved" v-if="resolved" :size="glyphSize" />
    <template v-else>{{ initial }}</template>
  </span>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { resolvePluginIcon } from '../../utils/pluginIcons'

const props = withDefaults(
  defineProps<{
    icon?: string | null
    name: string
    size?: number
  }>(),
  { icon: null, size: 30 }
)

const resolved = computed(() => resolvePluginIcon(props.icon))
const glyphSize = computed(() => Math.round(props.size * 0.52))
const initial = computed(() => (props.name.trim()[0] ?? '?').toUpperCase())
</script>
