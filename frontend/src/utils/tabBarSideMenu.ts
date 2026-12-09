/** Whether a sideways menu of `width` would leave the viewport for this bar. */
export function sideMenuOverflows(
  wrap: HTMLElement,
  width: number,
  dockRight: boolean,
  viewportWidth: number
): boolean {
  const bar = wrap.closest('#tab-bar')
  const rect = (bar ?? wrap).getBoundingClientRect()
  return dockRight ? rect.left - width < 0 : rect.right + width > viewportWidth
}
