const MARKER_COLORS = {
  default: '#858585',
  user: '#6796e6',
  warn: '#d7a34a',
  approval: '#d7a34a',
  attention: '#d7a34a',
  ok: '#49cc90',
  report: '#49cc90',
}

function truncate(value, max) {
  const text = String(value == null ? '' : value)
  return text.length > max ? text.slice(0, Math.max(1, max - 1)) + '…' : text
}

const MESSAGES = {
  zh: {
    pluginTitle: '时序图',
    currentAgent: '当前 Agent',
    you: '你',
    userRole: '用户',
    unregistered: '未注册',
    deleteConfirm: '删除历史时序图「{name}」？',
    deleteFailed: '删除失败：{error}',
    focusFailed: '无法跳转到 {label} 的 tab: {error}',
    reopenFailed: '无法重新打开 {label} 的 tab: {error}',
    actorUnknown: '{label} · 未注册的参与者（没有对应的 Agent tab）',
    actorBackground: '{label} · 后台运行',
    actorClosed: '{label} 的 tab 已关闭，点击重新打开',
    actorNormal: '{label} · 点击跳转到对应 Agent tab',
    backgroundSub: '后台 · {sub}',
    closedReopen: '已关闭 · 点击重开',
    actorsAria: '参与者节点',
    diagramAria: 'Agent 协作时序图',
    title: '协作时序',
    historyBadge: '历史任务',
    subtitleAuto: '由 /dinotty skill 自动创建 · 点击顶部节点跳转 tab · 虚线 = tab 已关闭',
    backToCurrent: '返回当前',
    historyButton: '历史 ({count})',
    historyTitle: '历史任务',
    refresh: '刷新',
    loadFailed: '加载失败：{error}',
    historyLoading: '加载历史任务…',
    historyEmpty: '暂无历史任务',
    historyMeta: '{agent} · {workers} worker · {messages} 条消息 · {time}',
    deleteTitle: '删除历史时序图',
    delete: '删除',
    loadingDiagram: '加载时序图…',
    selectRun: '请选择要查看的任务',
    emptyHint: '使用 /dinotty skill 后会自动生成时序图',
    detailHint:
      '点击最上方参与者节点跳转到对应 Agent 的 tab；虚线节点表示 tab 已关闭，点击可重新打开。点击消息可查看完整内容。',
    noMessages: '暂无协作消息',
    legend: '蓝色 = 你发给 Manager，黄色 = 审批，绿色 = 完成汇报。',
    status_discussing: '讨论中',
    status_running: '运行中',
    status_needs_attention: '需要关注',
    status_done: '已完成',
    status_failed: '失败',
    status_unknown: '未知',
  },
  en: {
    pluginTitle: 'Sequence Diagram',
    currentAgent: 'Current Agent',
    you: 'You',
    userRole: 'User',
    unregistered: 'Unregistered',
    deleteConfirm: 'Delete history diagram "{name}"?',
    deleteFailed: 'Delete failed: {error}',
    focusFailed: "Could not focus {label}'s tab: {error}",
    reopenFailed: "Could not reopen {label}'s tab: {error}",
    actorUnknown: '{label} · unregistered participant (no Agent tab)',
    actorBackground: '{label} · background worker',
    actorClosed: "{label}'s tab is closed; click to reopen",
    actorNormal: '{label} · click to focus the Agent tab',
    backgroundSub: 'bg · {sub}',
    closedReopen: 'Closed · click to reopen',
    actorsAria: 'Participants',
    diagramAria: 'Agent collaboration sequence diagram',
    title: 'Sequence',
    historyBadge: 'History',
    subtitleAuto:
      'Created by the /dinotty skill · click a top node to focus its tab · dashed = tab closed',
    backToCurrent: 'Back to current',
    historyButton: 'History ({count})',
    historyTitle: 'History',
    refresh: 'Refresh',
    loadFailed: 'Load failed: {error}',
    historyLoading: 'Loading history…',
    historyEmpty: 'No history yet',
    historyMeta: '{agent} · {workers} worker · {messages} messages · {time}',
    deleteTitle: 'Delete history diagram',
    delete: 'Delete',
    loadingDiagram: 'Loading sequence diagram…',
    selectRun: 'Select a run to view',
    emptyHint: 'Use the /dinotty skill to create a sequence diagram automatically',
    detailHint:
      'Click a top participant node to focus its Agent tab; dashed nodes mean the tab is closed and can be reopened. Click a message to view its full text.',
    noMessages: 'No collaboration messages yet',
    legend: 'Blue = you to Manager, yellow = approval, green = completion report.',
    status_discussing: 'Discussing',
    status_running: 'Running',
    status_needs_attention: 'Needs attention',
    status_done: 'Done',
    status_failed: 'Failed',
    status_unknown: 'Unknown',
  },
}

const DEFAULT_LANG = 'en'

function resolveLang(tag) {
  const primary = String(tag || '')
    .toLowerCase()
    .split('-')[0]
  return Object.prototype.hasOwnProperty.call(MESSAGES, primary) ? primary : DEFAULT_LANG
}

function translate(tag, key, params) {
  const lang = resolveLang(tag)
  let message = MESSAGES[lang][key] ?? MESSAGES[DEFAULT_LANG][key] ?? key
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      message = message.split(`{${name}}`).join(String(value))
    }
  }
  return message
}

function agentLabel(id, t) {
  if (!id || id === 'unknown') return t('currentAgent')
  return String(id)
}

function formatTime(value, localeTag) {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return String(value)
  try {
    return date.toLocaleString(localeTag || DEFAULT_LANG, {
      hour12: false,
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    })
  } catch {
    return String(value)
  }
}

export function activate(ctx) {
  const { h } = ctx
  return {
    component: {
      props: ['api', 'paneId', 'workspaceId', 'isVisible', 'isFocused', 'paneOptions'],
      setup(props) {
        const initialRunId = props.paneOptions?.run_id || props.paneOptions?.runId || ''
        const currentRunId = ctx.ref(initialRunId)
        const run = ctx.ref(null)
        const loading = ctx.ref(true)
        const error = ctx.ref('')
        const selectedActor = ctx.ref('manager')
        const selectedMessage = ctx.ref(null)
        const runs = ctx.ref([])
        const historyOpen = ctx.ref(false)
        const historyLoading = ctx.ref(false)
        const historyError = ctx.ref('')
        const viewRunId = ctx.ref(initialRunId)
        const locale = ctx.ref(ctx.i18n?.getLocale?.() || DEFAULT_LANG)
        let unsubscribe = null
        let unsubscribeTabClosed = null
        let unsubscribeTabCreated = null
        let unsubscribeLocale = null

        const t = (key, params) => translate(locale.value, key, params)

        function statusLabel(status) {
          const raw = status || 'unknown'
          const key = `status_${raw}`
          const label = t(key)
          return label === key ? raw : label
        }

        async function load(targetId = viewRunId.value || currentRunId.value) {
          if (!targetId) {
            run.value = null
            loading.value = false
            error.value = ''
            return
          }
          try {
            const data = await ctx.workflow.getRun(targetId)
            run.value = data
            error.value = ''
          } catch (e) {
            error.value = e?.message || String(e)
          } finally {
            loading.value = false
          }
        }

        async function loadHistory() {
          historyLoading.value = true
          historyError.value = ''
          try {
            const list = await ctx.workflow.listRuns()
            runs.value = Array.isArray(list) ? list : []
          } catch (e) {
            historyError.value = e?.message || String(e)
          } finally {
            historyLoading.value = false
          }
        }

        function refresh() {
          void load()
          void loadHistory()
        }

        function selectRun(id) {
          if (!id) return
          viewRunId.value = id
          selectedActor.value = 'manager'
          selectedMessage.value = null
          historyOpen.value = false
          loading.value = true
          void load(id)
        }

        async function deleteRun(item) {
          const ok = await ctx.ui.confirm(
            t('deleteConfirm', { name: item.title || item.run_id })
          )
          if (!ok) return
          try {
            await ctx.workflow.deleteRun(item.run_id)
            runs.value = runs.value.filter((r) => r.run_id !== item.run_id)
            if (viewRunId.value === item.run_id) {
              if (currentRunId.value) backToCurrent()
              else {
                viewRunId.value = ''
                run.value = null
              }
            }
          } catch (e) {
            ctx.ui.notify(
              t('deleteFailed', { error: e?.message || e }),
              'error',
              t('pluginTitle')
            )
          }
        }

        function backToCurrent() {
          if (currentRunId.value) selectRun(currentRunId.value)
        }

        ctx.watch(
          () => props.paneOptions?.run_id || props.paneOptions?.runId || '',
          (next) => {
            if (!next || next === currentRunId.value) return
            currentRunId.value = next
            viewRunId.value = next
            selectedActor.value = 'manager'
            selectedMessage.value = null
            loading.value = true
            error.value = ''
            void load(next)
          }
        )

        ctx.onMounted(() => {
          void load()
          void loadHistory()
          // Any tab close/open can change a participant's live state.
          unsubscribe = ctx.events.subscribe('workflow.updated', () => refresh())
          unsubscribeTabClosed = ctx.events.subscribe('tab.closed', () => refresh())
          unsubscribeTabCreated = ctx.events.subscribe('tab.created', () => refresh())
          unsubscribeLocale = ctx.i18n?.onDidChangeLocale?.((next) => {
            locale.value = next
          })
        })
        ctx.onUnmounted(() => {
          if (unsubscribe) unsubscribe.dispose()
          if (unsubscribeTabClosed) unsubscribeTabClosed.dispose()
          if (unsubscribeTabCreated) unsubscribeTabCreated.dispose()
          if (unsubscribeLocale) unsubscribeLocale.dispose()
        })

        function participants(r) {
          const list = [
            { id: 'user', label: t('you'), sub: t('userRole'), paneId: null, closed: false },
            {
              id: 'manager',
              label: 'Manager',
              sub: agentLabel(r.manager?.agent, t),
              paneId: r.manager?.pane_id || null,
              closed: r.manager?.tab_open === false,
            },
          ]
          for (const w of r.workers || []) {
            list.push({
              id: w.id,
              label: w.id,
              sub: agentLabel(w.agent, t),
              paneId: w.pane_id || null,
              background: !!w.background,
              closed: !w.background && w.tab_open === false,
            })
          }
          // Older runs may still reference actors that were never registered as
          // workers. Show them as extra participants instead of collapsing
          // every unknown id onto the 'user' column.
          const known = new Set(list.map((p) => p.id))
          for (const m of r.sequence || []) {
            for (const id of [m.from, m.to]) {
              if (typeof id !== 'string' || !id || known.has(id)) continue
              known.add(id)
              list.push({
                id,
                label: id,
                sub: t('unregistered'),
                paneId: null,
                closed: false,
                unknown: true,
              })
            }
          }
          return list
        }

        function activeRunId() {
          return viewRunId.value || currentRunId.value
        }

        function focusActor(p) {
          const targetRun = activeRunId()
          if (!p.paneId || !targetRun) return
          ctx.workflow.focusPane(targetRun, p.paneId).catch((e) => {
            ctx.ui.notify(
              t('focusFailed', { label: p.label, error: e?.message || e }),
              'warn',
              t('pluginTitle')
            )
          })
        }

        function reopenActor(p) {
          const targetRun = activeRunId()
          if (!p.paneId || !targetRun) return
          ctx.workflow
            .reopenPane(targetRun, p.paneId)
            .then(() => refresh())
            .catch((e) => {
              ctx.ui.notify(
                t('reopenFailed', { label: p.label, error: e?.message || e }),
                'warn',
                t('pluginTitle')
              )
            })
        }

        function diagramLayout(actors) {
          const W = 640
          const left = 58
          const right = 582
          const n = actors.length
          const xOf = (id) => {
            const idx = actors.findIndex((p) => p.id === id)
            const safe = idx < 0 ? 0 : idx
            return n <= 1 ? left : left + ((right - left) * safe) / (n - 1)
          }
          const boxW = Math.min(108, Math.max(72, (right - left) / Math.max(1, n - 1) - 12))
          return { W, xOf, boxW }
        }

        function buildActorsSvg(actors) {
          const { W, xOf, boxW } = diagramLayout(actors)
          const H = 46
          const children = []

          for (const p of actors) {
            const x = xOf(p.id)
            const isSelected = selectedActor.value === p.id
            children.push(
              h(
                'g',
                {
                  class: `wf-actor-group${isSelected ? ' selected' : ''}${p.closed ? ' closed' : ''}`,
                  style: 'cursor:pointer',
                  onClick: () => {
                    selectedActor.value = p.id
                    selectedMessage.value = null
                    if (p.id === 'user' || p.background) return
                    if (p.closed) reopenActor(p)
                    else focusActor(p)
                  },
                },
                [
                  h(
                    'title',
                    null,
                    p.unknown
                      ? t('actorUnknown', { label: p.label })
                      : p.background
                        ? t('actorBackground', { label: p.label })
                        : p.closed
                          ? t('actorClosed', { label: p.label })
                          : t('actorNormal', { label: p.label })
                  ),
                  h('rect', {
                    class: 'wf-box',
                    x: (x - boxW / 2).toFixed(1),
                    y: 4,
                    width: boxW,
                    height: 38,
                    rx: 4,
                  }),
                  h(
                    'text',
                    { class: 'wf-actor', x: x.toFixed(1), y: 18, 'text-anchor': 'middle' },
                    p.label
                  ),
                  h(
                    'text',
                    { class: 'wf-actor-sub', x: x.toFixed(1), y: 31, 'text-anchor': 'middle' },
                    p.background
                      ? t('backgroundSub', { sub: truncate(p.sub, 10) })
                      : p.closed
                        ? t('closedReopen')
                        : truncate(p.sub, 14)
                  ),
                  h('line', {
                    class: 'wf-lifeline',
                    x1: x.toFixed(1),
                    y1: 42,
                    x2: x.toFixed(1),
                    y2: H,
                  }),
                ]
              )
            )
          }

          return h(
            'svg',
            {
              class: 'wf-svg wf-svg-actors',
              viewBox: `0 0 ${W} ${H}`,
              role: 'img',
              'aria-label': t('actorsAria'),
            },
            children
          )
        }

        function buildMessagesSvg(r, actors) {
          const { W, xOf } = diagramLayout(actors)
          const msgs = r.sequence || []
          const startY = 22
          const rowH = 42
          const H = startY + Math.max(1, msgs.length) * rowH + 14
          const children = []

          children.push(
            h(
              'defs',
              null,
              Object.entries(MARKER_COLORS).map(([kind, color]) =>
                h(
                  'marker',
                  {
                    id: `wf-arrow-${kind}`,
                    markerWidth: 7,
                    markerHeight: 7,
                    refX: 6.5,
                    refY: 3.5,
                    orient: 'auto',
                  },
                  [h('path', { d: 'M0,0 L7,3.5 L0,7 Z', fill: color })]
                )
              )
            )
          )

          for (const p of actors) {
            const x = xOf(p.id)
            children.push(
              h('line', {
                class: 'wf-lifeline',
                x1: x.toFixed(1),
                y1: 0,
                x2: x.toFixed(1),
                y2: H - 8,
              })
            )
          }

          msgs.forEach((m, idx) => {
            const y = startY + idx * rowH
            const x1 = xOf(m.from)
            const x2 = xOf(m.to)
            if (x1 === x2) return
            const mid = (x1 + x2) / 2
            const kind = Object.prototype.hasOwnProperty.call(MARKER_COLORS, m.kind)
              ? m.kind
              : 'default'
            const maxChars = Math.max(5, Math.floor(Math.abs(x2 - x1) / 11))
            const label = truncate(m.text, maxChars)
            const active =
              selectedMessage.value &&
              selectedMessage.value.from === m.from &&
              selectedMessage.value.to === m.to &&
              selectedMessage.value.text === m.text
            children.push(
              h(
                'g',
                {
                  class: `wf-msg${active ? ' active' : ''}`,
                  style: 'cursor:pointer',
                  onClick: () => {
                    selectedMessage.value = m
                    selectedActor.value = m.to === 'user' ? m.from : m.to
                  },
                },
                [
                  h('line', {
                    class: `wf-arrow ${kind}`,
                    x1: x1.toFixed(1),
                    y1: y,
                    x2: x2.toFixed(1),
                    y2: y,
                    'marker-end': `url(#wf-arrow-${kind})`,
                  }),
                  h(
                    'text',
                    {
                      class: `wf-label ${kind}`,
                      x: mid.toFixed(1),
                      y: y - 7,
                      'text-anchor': 'middle',
                    },
                    label
                  ),
                  h(
                    'text',
                    {
                      class: 'wf-time',
                      x: mid.toFixed(1),
                      y: y + 13,
                      'text-anchor': 'middle',
                    },
                    m.at || ''
                  ),
                ]
              )
            )
          })

          return h(
            'svg',
            {
              class: 'wf-svg wf-svg-messages',
              viewBox: `0 0 ${W} ${H}`,
              role: 'img',
              'aria-label': t('diagramAria'),
            },
            children
          )
        }

        return () => {
          const r = run.value
          const isHistory = viewRunId.value !== currentRunId.value
          const head = h('div', { class: 'wf-head' }, [
            h('div', { class: 'wf-head-left' }, [
              h('span', { class: 'wf-title' }, t('title')),
              isHistory ? h('span', { class: 'wf-badge' }, t('historyBadge')) : null,
              h(
                'span',
                { class: 'wf-sub' },
                isHistory ? r?.run_id || viewRunId.value : t('subtitleAuto')
              ),
            ].filter(Boolean)),
            h('div', { class: 'wf-head-actions' }, [
              isHistory && currentRunId.value
                ? h(
                    'button',
                    { class: 'wf-btn', type: 'button', onClick: backToCurrent },
                    t('backToCurrent')
                  )
                : null,
              h(
                'button',
                {
                  class: `wf-btn${historyOpen.value ? ' active' : ''}`,
                  type: 'button',
                  onClick: () => {
                    historyOpen.value = !historyOpen.value
                    if (historyOpen.value) void loadHistory()
                  },
                },
                t('historyButton', { count: runs.value.length })
              ),
            ].filter(Boolean)),
          ])

          const historyPanel = historyOpen.value
            ? h('div', { class: 'wf-history' }, [
                h('div', { class: 'wf-history-head' }, [
                  h('span', { class: 'wf-history-title' }, t('historyTitle')),
                  h(
                    'button',
                    { class: 'wf-btn', type: 'button', onClick: () => void loadHistory() },
                    t('refresh')
                  ),
                ]),
                historyError.value
                  ? h(
                      'div',
                      { class: 'wf-history-state wf-error' },
                      t('loadFailed', { error: historyError.value })
                    )
                  : historyLoading.value && runs.value.length === 0
                    ? h('div', { class: 'wf-history-state' }, t('historyLoading'))
                    : runs.value.length === 0
                      ? h('div', { class: 'wf-history-state' }, t('historyEmpty'))
                      : h(
                          'div',
                          { class: 'wf-history-list' },
                          runs.value.map((item) =>
                            h(
                              'div',
                              { key: item.run_id, class: 'wf-history-item-row' },
                              [
                                h(
                                  'button',
                                  {
                                    type: 'button',
                                    class: `wf-history-item${item.run_id === viewRunId.value ? ' active' : ''}`,
                                    onClick: () => selectRun(item.run_id),
                                  },
                                  [
                                    h('div', { class: 'wf-history-row' }, [
                                      h(
                                        'span',
                                        { class: 'wf-history-name' },
                                        item.title || item.run_id
                                      ),
                                      h(
                                        'span',
                                        {
                                          class: `wf-history-status wf-status-${item.status || 'unknown'}`,
                                        },
                                        statusLabel(item.status)
                                      ),
                                    ]),
                                    h(
                                      'div',
                                      { class: 'wf-history-meta' },
                                      t('historyMeta', {
                                        agent: agentLabel(item.manager_agent, t),
                                        workers: item.worker_count,
                                        messages: item.sequence_count,
                                        time: formatTime(item.updated_at, locale.value),
                                      })
                                    ),
                                  ]
                                ),
                                item.run_id !== currentRunId.value
                                  ? h(
                                      'button',
                                      {
                                        type: 'button',
                                        class: 'wf-history-delete',
                                        title: t('deleteTitle'),
                                        onClick: () => void deleteRun(item),
                                      },
                                      t('delete')
                                    )
                                  : null,
                              ].filter(Boolean)
                            )
                          )
                        ),
              ])
            : null

          if (loading.value && !r) {
            return h('div', { class: 'wf-root' }, [
              head,
              historyPanel,
              h('div', { class: 'wf-state wf-grow' }, t('loadingDiagram')),
            ])
          }
          if (error.value && !r) {
            return h('div', { class: 'wf-root' }, [
              head,
              historyPanel,
              h(
                'div',
                { class: 'wf-state wf-grow wf-error' },
                t('loadFailed', { error: error.value })
              ),
            ])
          }
          if (!r) {
            const emptyText =
              currentRunId.value || runs.value.length ? t('selectRun') : t('emptyHint')
            return h('div', { class: 'wf-root' }, [
              head,
              historyPanel,
              h('div', { class: 'wf-state wf-grow' }, emptyText),
            ])
          }

          const actors = participants(r)
          const msgs = r.sequence || []
          const picked = selectedMessage.value
          const detail = picked
            ? `${picked.from} → ${picked.to} · ${picked.text}`
            : t('detailHint')
          return h('div', { class: 'wf-root' }, [
            head,
            historyPanel,
            msgs.length === 0
              ? h('div', { class: 'wf-state' }, t('noMessages'))
              : h('div', { class: 'wf-scroll' }, [
                  h('div', { class: 'wf-canvas' }, [
                    h('div', { class: 'wf-actors-sticky' }, [buildActorsSvg(actors)]),
                    buildMessagesSvg(r, actors),
                  ]),
                ]),
            h('div', { class: 'wf-detail' }, detail),
            h('div', { class: 'wf-hint' }, t('legend')),
          ])
        }
      },
    },
  }
}
