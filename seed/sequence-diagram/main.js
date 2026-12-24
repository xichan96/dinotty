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

function agentLabel(id) {
  if (!id || id === 'unknown') return '当前 Agent'
  return String(id)
}

function formatTime(value) {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return String(value)
  try {
    return date.toLocaleString('zh-CN', {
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
        let unsubscribe = null
        let unsubscribeTabClosed = null
        let unsubscribeTabCreated = null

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
          const ok = await ctx.ui.confirm(`删除历史时序图「${item.title || item.run_id}」？`)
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
            ctx.ui.notify(`删除失败：${e?.message || e}`, 'error', '时序图')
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
        })
        ctx.onUnmounted(() => {
          if (unsubscribe) unsubscribe.dispose()
          if (unsubscribeTabClosed) unsubscribeTabClosed.dispose()
          if (unsubscribeTabCreated) unsubscribeTabCreated.dispose()
        })

        function participants(r) {
          const list = [
            { id: 'user', label: '你', sub: '用户', paneId: null, closed: false },
            {
              id: 'manager',
              label: 'Manager',
              sub: agentLabel(r.manager?.agent),
              paneId: r.manager?.pane_id || null,
              closed: r.manager?.tab_open === false,
            },
          ]
          for (const w of r.workers || []) {
            list.push({
              id: w.id,
              label: w.id,
              sub: agentLabel(w.agent),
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
                sub: '未注册',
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
              `无法跳转到 ${p.label} 的 tab: ${e?.message || e}`,
              'warn',
              '时序图'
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
                `无法重新打开 ${p.label} 的 tab: ${e?.message || e}`,
                'warn',
                '时序图'
              )
            })
        }

        function buildSvg(r, actors) {
          const W = 640
          const left = 58
          const right = 582
          const n = actors.length
          const xOf = (id) => {
            const idx = actors.findIndex((p) => p.id === id)
            const safe = idx < 0 ? 0 : idx
            return n <= 1 ? left : left + ((right - left) * safe) / (n - 1)
          }
          const msgs = r.sequence || []
          const startY = 66
          const rowH = 42
          const H = startY + Math.max(1, msgs.length) * rowH + 14
          const boxW = Math.min(108, Math.max(72, (right - left) / Math.max(1, n - 1) - 12))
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
                      ? `${p.label} · 未注册的参与者（没有对应的 Agent tab）`
                      : p.background
                        ? `${p.label} · 后台运行`
                        : p.closed
                          ? `${p.label} 的 tab 已关闭，点击重新打开`
                          : `${p.label} · 点击跳转到对应 Agent tab`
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
                      ? `后台 · ${truncate(p.sub, 10)}`
                      : p.closed
                        ? '已关闭 · 点击重开'
                        : truncate(p.sub, 14)
                  ),
                  h('line', {
                    class: 'wf-lifeline',
                    x1: x.toFixed(1),
                    y1: 42,
                    x2: x.toFixed(1),
                    y2: H - 8,
                  }),
                ]
              )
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
              class: 'wf-svg',
              viewBox: `0 0 ${W} ${H}`,
              role: 'img',
              'aria-label': 'Agent 协作时序图',
            },
            children
          )
        }

        return () => {
          const r = run.value
          const isHistory = viewRunId.value !== currentRunId.value
          const head = h('div', { class: 'wf-head' }, [
            h('div', { class: 'wf-head-left' }, [
              h('span', { class: 'wf-title' }, '协作时序'),
              isHistory ? h('span', { class: 'wf-badge' }, '历史任务') : null,
              h(
                'span',
                { class: 'wf-sub' },
                isHistory
                  ? r?.run_id || viewRunId.value
                  : '由 /dinotty skill 自动创建 · 点击顶部节点跳转 tab · 虚线 = tab 已关闭'
              ),
            ].filter(Boolean)),
            h('div', { class: 'wf-head-actions' }, [
              isHistory && currentRunId.value
                ? h('button', { class: 'wf-btn', type: 'button', onClick: backToCurrent }, '返回当前')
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
                `历史 (${runs.value.length})`
              ),
            ].filter(Boolean)),
          ])

          const historyPanel = historyOpen.value
            ? h('div', { class: 'wf-history' }, [
                h('div', { class: 'wf-history-head' }, [
                  h('span', { class: 'wf-history-title' }, '历史任务'),
                  h(
                    'button',
                    { class: 'wf-btn', type: 'button', onClick: () => void loadHistory() },
                    '刷新'
                  ),
                ]),
                historyError.value
                  ? h('div', { class: 'wf-history-state wf-error' }, `加载失败：${historyError.value}`)
                  : historyLoading.value && runs.value.length === 0
                    ? h('div', { class: 'wf-history-state' }, '加载历史任务…')
                    : runs.value.length === 0
                      ? h('div', { class: 'wf-history-state' }, '暂无历史任务')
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
                                        item.status || 'unknown'
                                      ),
                                    ]),
                                    h(
                                      'div',
                                      { class: 'wf-history-meta' },
                                      `${agentLabel(item.manager_agent)} · ${item.worker_count} worker · ${item.sequence_count} 条消息 · ${formatTime(item.updated_at)}`
                                    ),
                                  ]
                                ),
                                item.run_id !== currentRunId.value
                                  ? h(
                                      'button',
                                      {
                                        type: 'button',
                                        class: 'wf-history-delete',
                                        title: '删除历史时序图',
                                        onClick: () => void deleteRun(item),
                                      },
                                      '删除'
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
              h('div', { class: 'wf-state wf-grow' }, '加载时序图…'),
            ])
          }
          if (error.value && !r) {
            return h('div', { class: 'wf-root' }, [
              head,
              historyPanel,
              h('div', { class: 'wf-state wf-grow wf-error' }, `加载失败：${error.value}`),
            ])
          }
          if (!r) {
            const emptyText =
              currentRunId.value || runs.value.length
                ? '请选择要查看的任务'
                : '使用 /dinotty skill 后会自动生成时序图'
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
            : '点击最上方参与者节点跳转到对应 Agent 的 tab；虚线节点表示 tab 已关闭，点击可重新打开。点击消息可查看完整内容。'
          return h('div', { class: 'wf-root' }, [
            head,
            historyPanel,
            msgs.length === 0
              ? h('div', { class: 'wf-state' }, '暂无协作消息')
              : h('div', { class: 'wf-scroll' }, [buildSvg(r, actors)]),
            h('div', { class: 'wf-detail' }, detail),
            h('div', { class: 'wf-hint' }, '蓝色 = 你发给 Manager，黄色 = 审批，绿色 = 完成汇报。'),
          ])
        }
      },
    },
  }
}
