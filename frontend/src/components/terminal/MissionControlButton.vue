<template>
  <button
    class="mc-trigger"
    :class="{ 'desktop-mc': desktop }"
    data-tour="mission-control"
    @click="$emit('open-overview')"
  >
    <WorkspaceBadge
      v-if="showMonogram && workspace.color"
      :abbr="workspace.abbr"
      :color="workspace.color"
      :size="16"
      card-bg-var="--tab-bg"
    />
    <LayoutDashboard v-else :size="16" />
  </button>
</template>

<script setup lang="ts">
import { LayoutDashboard } from 'lucide-vue-next'
import WorkspaceBadge from '../WorkspaceBadge.vue'

withDefaults(
  defineProps<{
    desktop?: boolean
    showMonogram?: boolean
    workspace?: { abbr?: string; color?: string }
  }>(),
  { desktop: false, showMonogram: false, workspace: () => ({}) }
)

defineEmits<{ 'open-overview': [] }>()
</script>
