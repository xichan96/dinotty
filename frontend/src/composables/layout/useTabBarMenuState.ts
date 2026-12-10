// Open/alignment/overflow state for TabBar's two sideways menus.
import { ref } from 'vue'
import { singleElRef } from '../../utils/singleElRef'

export const NEW_MENU_WIDTH = 220
export const PLUGIN_MENU_WIDTH = 260

export function useTabBarMenuState() {
  const pluginMenuOpen = ref(false)
  const pluginWrapRef = ref<HTMLElement | null>(null)
  const setPluginWrap = singleElRef(pluginWrapRef)
  const newMenuOpen = ref(false)
  const newMenuAlignRight = ref(false)
  const newMenuWrapRef = ref<HTMLElement | null>(null)
  const setNewMenuWrap = singleElRef(newMenuWrapRef)
  // Vertical only: sideways menu must overlap the sidebar instead of hanging
  // off the viewport edge.
  const newMenuOverflowFlip = ref(false)
  const pluginMenuOverflowFlip = ref(false)
  return {
    pluginMenuOpen,
    pluginWrapRef,
    setPluginWrap,
    newMenuOpen,
    newMenuAlignRight,
    newMenuWrapRef,
    setNewMenuWrap,
    newMenuOverflowFlip,
    pluginMenuOverflowFlip,
  }
}
