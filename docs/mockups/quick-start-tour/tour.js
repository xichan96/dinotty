(function () {
  'use strict'

  const $ = (id) => document.getElementById(id)

  const windowEl = $('window')
  const terminalView = $('terminal-view')
  const panes = $('panes')
  const leftBody = $('left-body')
  const rightBody = $('right-body')
  const ctxMenu = $('ctx-menu')
  const ctxSplit = $('ctx-split')
  const ctxBookmark = $('ctx-bookmark')
  const newtabMenu = $('newtab-menu')
  const btnNewtab = $('btn-newtab')
  const ntmSsh = $('ntm-ssh')
  const overview = $('overview')
  const mcTerminal = $('mc-terminal')
  const mcDeploy = $('mc-deploy')
  const mcProd = $('mc-prod')
  const mcClose = $('mc-close')
  const bookmarksPanel = $('bookmarks-panel')
  const bmFresh = $('bm-fresh')
  const bmClose = $('bm-close')
  const bookmarkDialog = $('bookmark-dialog')
  const bmSave = $('bm-save')
  const bmCancel = $('bm-cancel')
  const notifPanel = $('notif-panel')
  const btnNotifications = $('btn-notifications')
  const notifClose = $('notif-close')
  const notifAgent = $('notif-agent')
  const sshPanel = $('ssh-panel')
  const sshAdd = $('ssh-add')
  const sshClose = $('ssh-close')
  const sshAddDialog = $('ssh-add-dialog')
  const sshFormSave = $('ssh-form-save')
  const sshFormCancel = $('ssh-form-cancel')
  const monitorPop = $('monitor-pop')
  const metricCpu = $('metric-cpu')
  const mpClose = $('mp-close')
  const settingsPanel = $('settings-panel')
  const settingsNav = $('settings-nav')
  const settingsClose = $('settings-close')
  const accessAddress = $('access-address')
  const mobileDialog = $('mobile-dialog')
  const mobileKnow = $('mobile-know')
  const mobileClose = $('mobile-close')
  const mobileCopy = $('mobile-copy')
  const qr = $('qr')
  const tabTerminal = $('tab-terminal')
  const tabFile = $('tab-file')
  const fileTabClose = $('file-tab-close')
  const fileView = $('file-view')
  const fileLink = $('file-link')
  const statusPanes = $('status-panes')
  const statusTabCount = $('status-tabcount')
  const statusBcast = $('status-bcast')
  const btnBroadcast = $('btn-broadcast')
  const btnMc = $('btn-mc')
  const btnSettings = $('btn-settings')
  const spot = $('tour-spot')
  const tip = $('tour-tip')
  const tipChapter = $('tour-chapter')
  const tipDots = $('tour-dots')
  const tipCount = $('tour-count')
  const tipTitle = $('tour-title')
  const tipDesc = $('tour-desc')
  const tipKbd = $('tour-kbd')
  const tipSkip = $('tour-skip')
  const hand = $('tour-hand')
  const handLabel = $('hand-label')
  const toastEl = $('tour-toast')
  const reopenPill = $('reopen-pill')

  const originalLeft = leftBody.innerHTML
  const originalRight = rightBody.innerHTML

  /* Step index map (18 steps):
   *  0 right-click · 1 split · 2 broadcast
   *  3 Mission Control · 4 return from MC
   *  5 bell + follow-up notification
   *  6 right-click select · 7 bookmark menu · 8 save bookmark
   *  9 file preview
   * 10 new-tab menu · 11 SSH item · 12 add host · 13 save host
   * 14 CPU monitor · 15 settings · 16 mobile access + follow-up · 17 settings nav
   */
  const steps = [
    {
      chapter: '基础',
      target: () => terminalView,
      title: '先右键终端',
      desc: '在终端空白处右键。分屏、广播、收藏命令都藏在这个菜单里。',
      kbd: '右键 / 点击',
      placement: 'center',
      hand: 'center',
      handLabel: '右键'
    },
    {
      chapter: '基础',
      target: () => ctxSplit,
      title: '选择「分屏（左右）」',
      desc: '点这一项，终端会立刻分成两个窗格；之后可以拖动中间的分隔线调整比例。',
      kbd: '点击',
      placement: 'right',
      hand: 'right'
    },
    {
      chapter: '基础',
      target: () => btnBroadcast,
      title: '点工具栏的广播按钮',
      desc: '开启后，一次输入会同时发送到两个窗格。看它们同时收到同一条命令。',
      kbd: '⌘⇧I',
      placement: 'below',
      hand: 'right'
    },
    {
      chapter: '工作区',
      target: () => btnMc,
      title: '打开 Mission Control',
      desc: 'Mission Control 用来干什么：<b>通常一个代码目录就是一个工作区</b>。它把所有工作区和 tab 的实时画面放在一屏，方便在多个项目之间切换。',
      kbd: '⌘⇧M',
      placement: 'below',
      hand: 'right'
    },
    {
      chapter: '工作区',
      target: () => mcTerminal,
      title: '点任意格子回到它',
      desc: '每个格子对应一个 tab；点一下切过去，工作区也会跟着切换。',
      kbd: '点击',
      placement: 'below',
      hand: 'below'
    },
    {
      chapter: '通知',
      target: () => btnNotifications,
      title: '点铃铛看通知',
      desc: 'Agent 需要你确认时，这里会出现角标。点开看一眼。',
      kbd: '点击',
      placement: 'below',
      hand: 'below',
      followUp: {
        target: () => notifAgent,
        title: '点这条通知直接跳转',
        desc: '通知会带上 tab 来源；点一下回到对应的 pane。Agent 等待确认时最常用。',
        kbd: '点击',
        placement: 'left',
        hand: 'below'
      }
    },
    {
      chapter: '命令收藏',
      target: () => terminalView,
      title: '再次右键：选中命令',
      desc: '先在终端里选中一条命令（演示已帮你选中），再右键。菜单里的「收藏为命令」只对选中文本生效。',
      kbd: '右键 / 点击',
      placement: 'center',
      hand: 'center',
      handLabel: '右键'
    },
    {
      chapter: '命令收藏',
      target: () => ctxBookmark,
      title: '点「收藏为命令」',
      desc: '点这一项，会把选中的命令保存成收藏，之后可以一键执行。',
      kbd: '点击',
      placement: 'right',
      hand: 'right'
    },
    {
      chapter: '命令收藏',
      target: () => bmSave,
      title: '保存这条命令',
      desc: '确认名称和命令后保存。命令收藏面板（⌘⇧B）会按分组管理，支持拖拽排序。',
      kbd: '点击',
      placement: 'above',
      hand: 'below'
    },
    {
      chapter: '文件',
      target: () => fileLink,
      title: '点文件路径看预览',
      desc: '文件预览和终端一样是 pane；先从终端里的路径打开它，再拖成并排或拖到别的 tab。',
      kbd: '点击',
      placement: 'below',
      hand: 'below'
    },
    {
      chapter: '远程',
      target: () => btnNewtab,
      title: '点标签栏的「+」',
      desc: '新建 tab 的菜单里还有分屏、广播、SSH 和模板。',
      kbd: '点击',
      placement: 'below',
      hand: 'right'
    },
    {
      chapter: '远程',
      target: () => ntmSsh,
      title: '点「SSH 连接」',
      desc: '打开已保存的远程主机列表；点「连接」就能开出新的 SSH 终端 tab。',
      kbd: '⌘⇧N',
      placement: 'right',
      hand: 'right'
    },
    {
      chapter: '远程',
      target: () => sshAdd,
      title: '点右上角的「+」',
      desc: '添加一台远程服务器：主机、端口、用户名和认证方式。',
      kbd: '点击',
      placement: 'below',
      hand: 'right'
    },
    {
      chapter: '远程',
      target: () => sshFormSave,
      title: '保存并连接',
      desc: '保存后会在列表里多一条主机记录，之后可以随时从这里连接。',
      kbd: '点击',
      placement: 'left',
      hand: 'right'
    },
    {
      chapter: '监控与设置',
      target: () => metricCpu,
      title: '点底部的 CPU',
      desc: '状态栏上的 CPU / 内存 / 网络都是可点的；点开能看到曲线和明细。显示哪些指标在 <b>设置 → 监控</b> 里控制。',
      kbd: '点击',
      placement: 'above',
      hand: 'none'
    },
    {
      chapter: '监控与设置',
      target: () => btnSettings,
      title: '点设置齿轮',
      desc: '设置里包含通用、外观、快捷键、通知、监控、插件和关于。',
      kbd: '点击',
      placement: 'below',
      hand: 'right'
    },
    {
      chapter: '多设备',
      target: () => accessAddress,
      title: '点访问地址，用手机继续',
      desc: '在设置里能看到手机 / 平板的访问方式；扫码或输入地址就能接上同一份会话。',
      kbd: '点击',
      placement: 'below',
      hand: 'right',
      followUp: {
        target: () => mobileKnow,
        title: '扫码在手机继续',
        desc: '同一网络下扫码或输入地址，登录后看到同一份会话；虚拟键盘会自动适配。',
        kbd: '扫码 / 复制',
        placement: 'above',
        hand: 'none'
      }
    },
    {
      chapter: '设置',
      target: () => settingsNav,
      title: '设置分组都在左侧',
      desc: '通用、外观、快捷键、通知、监控、插件、关于；点任意一组看看。',
      kbd: '点击',
      placement: 'right',
      hand: 'below'
    }
  ]

  const state = { step: 0, busy: false, done: false }
  let followUp = false

  /* ── tour positioning ─────────────────────────────────────── */

  function showStep(i) {
    const base = steps[i]
    if (!base) return
    const step = followUp && base.followUp ? base.followUp : base
    const target = step.target()
    if (!target) return

    const wr = windowEl.getBoundingClientRect()
    const tr = target.getBoundingClientRect()
    const pad = 3
    const x = tr.left - wr.left - pad
    const y = tr.top - wr.top - pad
    const w = tr.width + pad * 2
    const h = tr.height + pad * 2

    spot.style.display = 'block'
    spot.style.left = x + 'px'
    spot.style.top = y + 'px'
    spot.style.width = w + 'px'
    spot.style.height = h + 'px'

    tipChapter.textContent = base.chapter
    tipDots.innerHTML = steps
      .map((_, j) => {
        const cls = j < i ? 'done' : j === i ? 'active' : ''
        return '<i class="' + cls + '"></i>'
      })
      .join('')
    tipCount.textContent = (i + 1) + ' / ' + steps.length
    tipTitle.textContent = step.title
    tipDesc.innerHTML = step.desc
    tipKbd.textContent = step.kbd

    tip.style.display = 'block'
    const tw = tip.offsetWidth
    const th = tip.offsetHeight
    let left
    let top
    let arrow

    if (step.placement === 'center') {
      left = x + w / 2 - tw / 2
      top = y + h - th - 28
      arrow = 'none'
    } else if (step.placement === 'right') {
      left = x + w + 14
      top = y + h / 2 - th / 2
      arrow = 'left'
      if (left + tw > wr.width - 12) {
        left = x - tw - 14
        arrow = 'right'
      }
    } else if (step.placement === 'left') {
      left = x - tw - 14
      top = y + h / 2 - th / 2
      arrow = 'right'
      if (left < 12) {
        left = x + w + 14
        arrow = 'left'
      }
    } else if (step.placement === 'above') {
      left = x + w / 2 - tw / 2
      top = y - th - 12
      arrow = 'bottom'
      if (top < 12) {
        top = y + h + 12
        arrow = 'top'
      }
    } else {
      left = x + w / 2 - tw / 2
      top = y + h + 12
      arrow = 'top'
      if (top + th > wr.height - 12) {
        top = y - th - 12
        arrow = 'bottom'
      }
    }

    left = Math.max(12, Math.min(left, wr.width - tw - 12))
    top = Math.max(12, Math.min(top, wr.height - th - 12))
    tip.style.left = left + 'px'
    tip.style.top = top + 'px'
    tip.dataset.arrow = arrow

    if (arrow === 'top' || arrow === 'bottom') {
      const ax = Math.max(18, Math.min(tr.left - wr.left + tr.width / 2 - left, tw - 18))
      tip.style.setProperty('--ax', ax + 'px')
    } else if (arrow === 'left' || arrow === 'right') {
      const ay = Math.max(18, Math.min(tr.top - wr.top + tr.height / 2 - top, th - 18))
      tip.style.setProperty('--ay', ay + 'px')
    }

    if (step.hand === 'none') {
      hand.style.display = 'none'
    } else {
      hand.style.display = 'block'
      handLabel.textContent = step.handLabel || '点这里'
      if (step.hand === 'center') {
        hand.style.left = x + w / 2 - 10 + 'px'
        hand.style.top = y + h / 2 - 6 + 'px'
      } else if (step.hand === 'below') {
        hand.style.left = x + w / 2 - 6 + 'px'
        hand.style.top = y + h + 2 + 'px'
      } else {
        hand.style.left = x + w + 10 + 'px'
        hand.style.top = y + h / 2 - 10 + 'px'
      }
    }
  }

  function setStep(i) {
    followUp = false
    state.step = i
    if (i >= steps.length) {
      finishTour(true)
      return
    }
    if (i === 6) selectCommandText()
    showStep(i)
  }

  function finishTour(completed) {
    state.done = true
    followUp = false
    spot.style.display = 'none'
    tip.style.display = 'none'
    hand.style.display = 'none'
    reopenPill.classList.add('show')
    if (completed) {
      showToast('引导完成 · 之后可在 ⌘K 或 Settings → About 重放')
    }
  }

  let toastTimer = null
  function showToast(message) {
    toastEl.textContent = message
    toastEl.classList.add('show')
    clearTimeout(toastTimer)
    toastTimer = setTimeout(() => toastEl.classList.remove('show'), 3800)
  }

  /* ── terminal effects ─────────────────────────────────────── */

  function selectCommandText() {
    const left = $('type-left')
    const right = $('type-right')
    if (left) left.classList.add('selected-text')
    if (right) right.classList.add('selected-text')
  }

  function openCtxAt(clientX, clientY, nextStep) {
    const vr = terminalView.getBoundingClientRect()
    const mw = 232
    const mh = 290
    let x = clientX - vr.left
    let y = clientY - vr.top
    x = Math.max(8, Math.min(x, vr.width - mw - 8))
    y = Math.max(8, Math.min(y, vr.height - mh - 8))
    ctxMenu.style.left = x + 'px'
    ctxMenu.style.top = y + 'px'
    ctxMenu.style.transform = 'none'
    ctxMenu.classList.add('show')
    if (nextStep != null) setStep(nextStep)
  }

  function doSplit() {
    panes.classList.add('split')
    statusPanes.textContent = '2 panes'
    setTimeout(() => $('divider-hint').classList.add('show'), 420)
  }

  function typeBoth(text, done) {
    const left = $('type-left')
    const right = $('type-right')
    let i = 0
    const timer = setInterval(() => {
      i++
      left.textContent = text.slice(0, i)
      right.textContent = text.slice(0, i)
      if (i >= text.length) {
        clearInterval(timer)
        done()
      }
    }, 52)
  }

  function finishTyping() {
    const cl = $('cursor-left')
    const cr = $('cursor-right')
    if (cl) cl.style.display = 'none'
    if (cr) cr.style.display = 'none'
    leftBody.insertAdjacentHTML(
      'beforeend',
      '<div class="term-line dim">Already up to date.</div>' +
        '<div class="term-line"><span class="prompt-caret">❯</span> <span class="cursor"></span></div>'
    )
    rightBody.insertAdjacentHTML(
      'beforeend',
      '<div class="term-line dim">Already up to date.</div>' +
        '<div class="term-line"><span class="prompt-caret">❯</span> <span class="cursor"></span></div>'
    )
  }

  function enableBroadcast(done) {
    panes.classList.add('broadcast')
    $('broadcast-banner').classList.add('show')
    statusBcast.classList.add('show')
    btnBroadcast.classList.add('on')
    typeBoth('git pull --rebase', () => {
      finishTyping()
      setTimeout(done, 450)
    })
  }

  /* ── panels ───────────────────────────────────────────────── */

  function openNewtabMenu() {
    const tabbar = document.querySelector('.tabbar')
    const br = btnNewtab.getBoundingClientRect()
    const tr = tabbar.getBoundingClientRect()
    let left = br.left - tr.left - 42
    left = Math.max(8, Math.min(left, tr.width - 244))
    newtabMenu.style.left = left + 'px'
    newtabMenu.classList.add('show')
  }

  function openSettings() {
    settingsPanel.classList.add('show')
    switchSettingsTab('general')
  }

  function switchSettingsTab(name) {
    document.querySelectorAll('.s-tab').forEach((t) => {
      t.classList.toggle('active', t.dataset.tab === name)
    })
    document.querySelectorAll('.settings-pane').forEach((p) => {
      p.hidden = p.dataset.pane !== name
    })
  }

  function switchTab(name) {
    const file = name === 'file'
    tabTerminal.classList.toggle('active', !file)
    tabFile.classList.toggle('active', file)
    terminalView.style.display = file ? 'none' : 'flex'
    fileView.classList.toggle('show', file)
  }

  function openFileTab() {
    tabFile.classList.remove('hidden')
    statusTabCount.textContent = '2 tabs'
    switchTab('file')
  }

  function buildQr() {
    if (qr.childElementCount) return
    const size = 21
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const cell = document.createElement('i')
        const inFinder =
          (x < 7 && y < 7) || (x >= size - 7 && y < 7) || (x < 7 && y >= size - 7)
        let on
        if (inFinder) {
          const fx = x < 7 ? x : x - (size - 7)
          const fy = y < 7 ? y : y - (size - 7)
          on =
            fx === 0 || fx === 6 || fy === 0 || fy === 6 ||
            (fx >= 2 && fx <= 4 && fy >= 2 && fy <= 4)
        } else {
          on = (x * 3 + y * 5 + x * y * 7) % 11 < 5
        }
        if (on) cell.className = 'on'
        qr.appendChild(cell)
      }
    }
  }

  /* ── notifications ────────────────────────────────────────── */

  btnNotifications.addEventListener('click', () => {
    const open = !notifPanel.classList.contains('show')
    notifPanel.classList.toggle('show', open)
    if (!state.done && state.step === 5) {
      followUp = open
      showStep(5)
    }
  })

  notifClose.addEventListener('click', () => {
    notifPanel.classList.remove('show')
    if (!state.done && state.step === 5) {
      followUp = false
      showStep(5)
    }
  })

  notifAgent.addEventListener('click', () => {
    notifPanel.classList.remove('show')
    const badge = btnNotifications.querySelector('.badge')
    if (badge) badge.remove()
    switchTab('terminal')
    showToast('已跳转到 claude code')
    if (!state.done && state.step === 5) setStep(6)
  })

  document.querySelectorAll('.np-item').forEach((item) => {
    if (item === notifAgent) return
    item.addEventListener('click', () => notifPanel.classList.remove('show'))
  })

  /* ── terminal / context menu ──────────────────────────────── */

  terminalView.addEventListener('contextmenu', (e) => {
    if (state.done) {
      e.preventDefault()
      openCtxAt(e.clientX, e.clientY, null)
      return
    }
    if (state.step !== 0 && state.step !== 6) return
    e.preventDefault()
    openCtxAt(e.clientX, e.clientY, state.step === 0 ? 1 : 7)
  })

  terminalView.addEventListener('click', (e) => {
    if (e.target.closest('.ctx-menu')) return
    if (state.done) return
    if (state.step !== 0 && state.step !== 6) return
    openCtxAt(e.clientX, e.clientY, state.step === 0 ? 1 : 7)
  })

  ctxSplit.addEventListener('click', () => {
    if (state.done) {
      ctxMenu.classList.remove('show')
      doSplit()
      return
    }
    if (state.step !== 1) return
    ctxMenu.classList.remove('show')
    doSplit()
    setStep(2)
  })

  ctxBookmark.addEventListener('click', () => {
    if (state.done) {
      ctxMenu.classList.remove('show')
      bookmarkDialog.classList.add('show')
      return
    }
    if (state.step !== 7) return
    ctxMenu.classList.remove('show')
    bookmarkDialog.classList.add('show')
    setStep(8)
  })

  btnBroadcast.addEventListener('click', () => {
    if (state.done) return
    if (state.step !== 2 || state.busy) return
    state.busy = true
    tipTitle.textContent = '广播已开启'
    tipDesc.innerHTML = '两个窗格正在同时接收输入。<b>看完后会自动指向下一步。</b>'
    hand.style.display = 'none'
    enableBroadcast(() => {
      state.busy = false
      setStep(3)
    })
  })

  btnMc.addEventListener('click', () => {
    if (state.done) {
      overview.classList.add('show')
      return
    }
    if (state.step !== 3) return
    overview.classList.add('show')
    setStep(4)
  })

  ;[mcTerminal, mcDeploy, mcProd].forEach((card) => {
    card.addEventListener('click', () => {
      overview.classList.remove('show')
      if (state.done) return
      if (state.step === 4) setStep(5)
    })
  })
  mcClose.addEventListener('click', () => {
    overview.classList.remove('show')
    if (!state.done && state.step === 4) setStep(5)
  })

  /* ── bookmarks ────────────────────────────────────────────── */

  bmSave.addEventListener('click', () => {
    bookmarkDialog.classList.remove('show')
    bmFresh.hidden = false
    bmFresh.classList.remove('fresh')
    void bmFresh.offsetWidth
    bmFresh.classList.add('fresh')
    bookmarksPanel.classList.add('show')
    if (!state.done && state.step === 8) setStep(9)
  })
  bmCancel.addEventListener('click', () => {
    bookmarkDialog.classList.remove('show')
    if (!state.done && state.step === 8) setStep(9)
  })
  bmClose.addEventListener('click', () => bookmarksPanel.classList.remove('show'))

  /* ── file preview ─────────────────────────────────────────── */

  fileLink.addEventListener('click', (e) => {
    e.preventDefault()
    e.stopPropagation()
    openFileTab()
    if (!state.done && state.step === 9) setStep(10)
  })

  tabTerminal.addEventListener('click', () => switchTab('terminal'))
  tabFile.addEventListener('click', (e) => {
    if (e.target === fileTabClose) return
    switchTab('file')
  })
  fileTabClose.addEventListener('click', (e) => {
    e.stopPropagation()
    tabFile.classList.add('hidden')
    tabFile.classList.remove('active')
    switchTab('terminal')
    statusTabCount.textContent = '1 tab'
  })

  /* ── new tab / SSH ────────────────────────────────────────── */

  btnNewtab.addEventListener('click', () => {
    openNewtabMenu()
    if (!state.done && state.step === 10) setStep(11)
  })

  ntmSsh.addEventListener('click', () => {
    newtabMenu.classList.remove('show')
    bookmarksPanel.classList.remove('show')
    sshPanel.classList.add('show')
    if (!state.done && state.step === 11) setStep(12)
  })

  sshAdd.addEventListener('click', () => {
    sshAddDialog.classList.add('show')
    if (!state.done && state.step === 12) setStep(13)
  })
  sshClose.addEventListener('click', () => {
    sshPanel.classList.remove('show')
    sshAddDialog.classList.remove('show')
    if (!state.done && (state.step === 12 || state.step === 13)) setStep(14)
  })
  sshFormCancel.addEventListener('click', () => {
    sshAddDialog.classList.remove('show')
    if (!state.done && state.step === 13) setStep(12)
  })
  sshFormSave.addEventListener('click', () => {
    sshAddDialog.classList.remove('show')
    sshPanel.classList.remove('show')
    showToast('正在连接 prod · root@10.0.0.12:22 …')
    if (!state.done && state.step === 13) setStep(14)
  })

  /* ── monitor / settings / mobile ──────────────────────────── */

  metricCpu.addEventListener('click', () => {
    if (!state.done && state.step !== 14) return
    monitorPop.classList.toggle('show')
    if (!state.done && state.step === 14) setStep(15)
  })
  mpClose.addEventListener('click', () => monitorPop.classList.remove('show'))

  btnSettings.addEventListener('click', () => {
    if (!state.done && state.step !== 15) return
    monitorPop.classList.remove('show')
    openSettings()
    if (!state.done && state.step === 15) setStep(16)
  })
  settingsClose.addEventListener('click', () => {
    settingsPanel.classList.remove('show')
    if (!state.done && state.step === 17) finishTour(false)
  })

  accessAddress.addEventListener('click', () => {
    buildQr()
    mobileDialog.classList.add('show')
    if (!state.done && state.step === 16) {
      followUp = true
      showStep(16)
    }
  })

  function closeMobile() {
    mobileDialog.classList.remove('show')
    if (!state.done && state.step === 16) {
      followUp = false
      setStep(17)
    }
  }
  mobileKnow.addEventListener('click', closeMobile)
  mobileClose.addEventListener('click', closeMobile)
  mobileCopy.addEventListener('click', () => {
    try {
      const write = navigator.clipboard && navigator.clipboard.writeText('http://192.168.1.24:8999')
      if (write && typeof write.catch === 'function') write.catch(() => {})
    } catch {
      /* clipboard is not available in the preview iframe */
    }
    showToast('访问地址已复制')
  })

  document.querySelectorAll('.s-tab').forEach((tab) => {
    tab.addEventListener('click', () => {
      switchSettingsTab(tab.dataset.tab)
      if (!state.done && state.step === 17) finishTour(true)
    })
  })

  /* ── reset / init ─────────────────────────────────────────── */

  tipSkip.addEventListener('click', () => finishTour(false))
  reopenPill.addEventListener('click', resetDemo)
  $('reset-demo').addEventListener('click', resetDemo)

  function resetDemo() {
    leftBody.innerHTML = originalLeft
    rightBody.innerHTML = originalRight
    panes.classList.remove('split', 'broadcast')
    ctxMenu.classList.remove('show')
    ctxMenu.style.left = ''
    ctxMenu.style.top = ''
    ctxMenu.style.transform = ''
    newtabMenu.classList.remove('show')
    $('divider-hint').classList.remove('show')
    $('broadcast-banner').classList.remove('show')
    statusBcast.classList.remove('show')
    statusPanes.textContent = '1 pane'
    statusTabCount.textContent = '1 tab'
    btnBroadcast.classList.remove('on')
    overview.classList.remove('show')
    bookmarksPanel.classList.remove('show')
    bookmarkDialog.classList.remove('show')
    bmFresh.hidden = true
    bmFresh.classList.remove('fresh')
    notifPanel.classList.remove('show')
    sshPanel.classList.remove('show')
    sshAddDialog.classList.remove('show')
    monitorPop.classList.remove('show')
    mobileDialog.classList.remove('show')
    settingsPanel.classList.remove('show')
    switchSettingsTab('general')
    tabFile.classList.add('hidden')
    tabFile.classList.remove('active')
    switchTab('terminal')
    toastEl.classList.remove('show')
    reopenPill.classList.remove('show')

    followUp = false
    state.step = 0
    state.busy = false
    state.done = false
    showStep(0)
  }

  btnBroadcast.classList.remove('on')
  requestAnimationFrame(() => showStep(0))
})()