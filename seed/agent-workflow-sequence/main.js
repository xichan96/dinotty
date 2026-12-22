const MARKER_COLORS = {
  default: '#858585',
  user: '#6796e6',
  warn: '#d7a34a',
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

export function activate(ctx) {
  const { h } = ctx
  return {
    component: {
      props: ['api', 'paneId', 'workspaceId', 'isVisible', 'isFocused', 'paneOptions'],
      setup(props) {
        const runId = props.paneOptions?.run_id || props.paneOptions?.runId || ''
        const run = ctx.ref(null)
        const loading = ctx.ref(true)
        const error = ctx.ref('')
        const selectedActor = ctx.ref('manager')
        const selectedMessage = ctx.ref(null)
        let unsubscribe = null

        async function load() {
          if (!runId) {
            loading.value = false
            error.value = ''
            return
          }
          try {
            const data = await ctx.workflow.getRun(runId)
            run.value = data
            error.value = ''
          } catch (e) {
            error.value = e?.message || String(e)
          } finally {
            loading.value = false
          }
        }

        ctx.onMounted(() => {
          void load()
          unsubscribe = ctx.events.subscribe('workflow.updated', (data) => {
            if (!data || data.run_id === runId || data.runId === runId) void load()
          })
        })
        ctx.onUnmounted(() => {
          if (unsubscribe) unsubscribe.dispose()
        })

        function participants(r) {
          const list = [
            { id: 'user', label: '你', sub: '用户', paneId: null },
            {
              id: 'manager',
              label: 'Manager',
              sub: agentLabel(r.manager?.agent),
              paneId: r.manager?.pane_id || null,
            },
          ]
          for (const w of r.workers || []) {
            list.push({
              id: w.id,
              label: w.id,
              sub: agentLabel(w.agent),
              paneId: w.pane_id || null,
            })
          }
          return list
        }

        function focusActor(p) {
          if (!p.paneId || !runId) return
          ctx.workflow.focusPane(runId, p.paneId).catch((e) => {
            ctx.ui.notify(
              `无法跳转到 ${p.label} 的 tab: ${e?.message || e}`,
              'warn',
              'Agent 时序图'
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
                  class: `wf-actor-group${isSelected ? ' selected' : ''}`,
                  style: 'cursor:pointer',
                  onClick: () => {
                    selectedActor.value = p.id
                    selectedMessage.value = null
                    focusActor(p)
                  },
                },
                [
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
                    truncate(p.sub, 14)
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
            const kind = ['user', 'warn', 'ok', 'report'].includes(m.kind) ? m.kind : 'default'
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
          if (loading.value && !run.value) {
            return h('div', { class: 'wf-root wf-state' }, '加载时序图…')
          }
          if (error.value && !run.value) {
            return h('div', { class: 'wf-root wf-state wf-error' }, `加载失败：${error.value}`)
          }
          const r = run.value
          if (!r) {
            return h('div', { class: 'wf-root wf-state' }, '使用 /dinotty skill 后会自动生成时序图')
          }
          const actors = participants(r)
          const msgs = r.sequence || []
          const picked = selectedMessage.value
          const detail = picked
            ? `${picked.from} → ${picked.to} · ${picked.text}`
            : '点击最上方参与者节点跳转到对应 Agent 的 tab；点击消息可查看完整内容。'
          return h('div', { class: 'wf-root' }, [
            h('div', { class: 'wf-head' }, [
              h('span', { class: 'wf-title' }, '协作时序'),
              h('span', { class: 'wf-sub' }, '由 /dinotty skill 自动创建 · 点击顶部节点跳转 tab'),
            ]),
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
