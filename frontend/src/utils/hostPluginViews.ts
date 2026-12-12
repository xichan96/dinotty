import { defineAsyncComponent, type Component } from 'vue'
import BuiltinKeyboardInfo from '../components/settings/BuiltinKeyboardInfo.vue'
import { PLUGIN_MARKET_ID } from './systemPluginIds'

/**
 * 宿主为随 app 分发的内置插件 / 系统页面贡献的整页视图。
 *
 * - `builtin-keyboard` 不导出 component（键盘设置属于应用级设置，统一放在
 *   设置 → 键盘），因此 PluginView 在插件无 exports.component 时回退到
 *   宿主的信息卡视图，提供「去设置 → 键盘配置」跳转入口。
 * - `plugin-market` 是宿主页面，不需要真实的 LoadedPlugin；市场页面按需
 *   异步加载，避免把设置里的 PluginsTab 拉进主 bundle。
 */
const PluginCenter = defineAsyncComponent(() => import('../components/plugin/PluginCenter.vue'))

export const HOST_PLUGIN_VIEWS: Record<string, Component> = {
  'builtin-keyboard': BuiltinKeyboardInfo,
  [PLUGIN_MARKET_ID]: PluginCenter,
}

export { hasHostPluginView } from './systemPluginIds'
