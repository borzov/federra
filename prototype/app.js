const inspector = $('#inspector'),
  review = $('#review')
const get = (id) => $('#' + id)?.value.trim() || ''
const pageId = () => stack.at(-1) || (chatOpen ? 'room' : 'home')
const deviceKey = () => (phone || base() ? 'mobile' : 'desktop')
const reviewKey = (id = pageId()) => deviceKey() + '-' + id
const currentName = () => screens[pageId()].title
const base = () => app.clientWidth <= 740
let reviews = {},
  timer,
  toastTimer,
  voiceTimer,
  tickStart,
  phone = false
Object.assign(state, {
  private: true,
  encrypt: true,
  rights0: true,
  preferences0: true,
  notifications0: true,
  notifications1: true,
  privacy0: true,
  roomSecurity0: true,
  filters1: true,
  filters2: true,
})
try {
  reviews = JSON.parse(localStorage.getItem('element.review.1')) || {}
} catch {}
function toast(t) {
  const el = $('#toast')
  el.textContent = t
  el.classList.add('live')
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => el.classList.remove('live'), 2500)
}
const logo =
  '<svg viewBox="0 0 32 32" fill="none" stroke="#52dbbb" stroke-width="4" stroke-linecap="round"><path d="M4 16A12 12 0 0 1 16 4h4m8 12a12 12 0 0 1-12 12h-4M4 23h3c6 0 5-14 12-14h7M6 9h3m14 14h3M12 23c6 0 5-7 10-7h4"/></svg>'
function header() {
  const r = reviews[reviewKey()] || {}
  review.innerHTML =
    '<div class="row"><span class="row brand">' +
    logo +
    'Federra</span><span class="sep"></span><button data-a="map">' +
    icon('layout-grid') +
    ' Экраны <span class="reviewCount">' +
    Object.keys(screens).length +
    '</span>' +
    icon('chevron-down') +
    '</button></div><div class="devices row">' +
    btn('desktop', 'monitor', 'Компьютер', phone ? '' : 'picked', true) +
    btn('phone', 'smartphone', 'Телефон', phone ? 'picked' : '', true) +
    '</div><div class="tools">' +
    btn('comment', 'message-square-text', r.note ? 'Замечание •' : 'Комментарий', '', true) +
    '<button class="' +
    (r.ok ? 'approved' : 'approve') +
    '" data-a="approve">' +
    icon('check') +
    (r.ok ? 'Согласовано' : 'Согласовать') +
    '</button></div>'
}
function saveReview(data) {
  const id = pageId()
  reviews[reviewKey(id)] = {
    ...reviews[reviewKey(id)],
    ...data,
    platform: phone || base() ? 'Телефон' : 'Компьютер',
  }
  try {
    localStorage.setItem('element.review.1', JSON.stringify(reviews))
  } catch {
    toast('Память браузера недоступна. Экспортируйте отзыв перед закрытием.')
  }
  header()
}
function inspect(title, body, cls = '') {
  inspector.className = cls
  inspector.innerHTML =
    '<div class="head"><h2>' +
    esc(title) +
    '</h2>' +
    btn('dismiss', 'x', 'Закрыть') +
    '</div><div class="body stack">' +
    body +
    '</div>'
  if (!inspector.open) inspector.showModal()
}
function catalog() {
  const count = Object.keys(screens).filter((id) => reviews[reviewKey(id)]?.ok).length
  inspect(
    'Карта экранов',
    '<div class="spread wrap"><small>Согласовано ' +
      count +
      ' из ' +
      Object.keys(screens).length +
      ' · ' +
      (deviceKey() === 'mobile' ? 'Телефон' : 'Компьютер') +
      ' · Данные демонстрационные</small>' +
      alt('export', 'Скачать отзыв', 'download') +
      '</div><input id="mapfind" type="search" placeholder="Найти экран" aria-label="Найти экран"><div class="catalog">' +
      Object.entries(groups)
        .map(
          ([name, ids]) =>
            '<section class="group">' +
            label(name) +
            ids
              .map(
                (id) =>
                  '<button class="line ' +
                  (pageId() === id ? 'here' : '') +
                  '" data-a="goto:' +
                  id +
                  '"><span class="grow">' +
                  screens[id].title +
                  '</span>' +
                  (reviews[reviewKey(id)]?.note ? icon('message-square-text') : '') +
                  (reviews[reviewKey(id)]?.ok ? icon('check') : '') +
                  '</button>',
              )
              .join('') +
            '</section>',
        )
        .join('') +
      '</div>',
    'map',
  )
}
function download(url, name) {
  const a = document.createElement('a')
  a.href = url
  a.download = name
  a.click()
}
function exportNotes() {
  const text = ['desktop', 'mobile']
    .map(
      (platform) =>
        (platform === 'desktop' ? 'КОМПЬЮТЕР' : 'ТЕЛЕФОН') +
        '\n' +
        Object.entries(screens)
          .map(([k, s]) => {
            const r = reviews[platform + '-' + k] || {}
            return (
              '[' +
              (r.ok ? '✓' : ' ') +
              '] ' +
              s.title +
              ' (#' +
              k +
              ') ' +
              (r.platform || '') +
              (r.note ? '\n  ' + r.note : '')
            )
          })
          .join('\n'),
    )
    .join('\n\n')
  const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
  download(url, 'Federra-review.txt')
  setTimeout(() => URL.revokeObjectURL(url), 2000)
}
function showLayer() {
  const id = pageId(),
    s = screens[id]
  header()
  const layer = $('#layer')
  if (!stack.length) layer.innerHTML = ''
  else
    layer.innerHTML =
      '<div class="scrim"><section role="dialog" aria-modal="true" aria-label="' +
      esc(s.title) +
      '" class="sheet ' +
      s.style +
      '"><div class="head">' +
      (stack.length > 1 ? btn('back', 'arrow-left', 'Назад') : '') +
      '<h2 class="cut">' +
      s.title +
      '</h2>' +
      btn('close', 'x', 'Закрыть') +
      '</div><div class="body stack">' +
      s.draw() +
      '</div></section></div>'
  app.querySelectorAll('.side,.room').forEach((el) => (el.inert = !!stack.length))
  if (stack.length) layer.querySelector('.head button')?.focus({ preventScroll: true })
  if (location.hash !== '#' + id) {
    try {
      history.replaceState(null, '', '#' + id)
    } catch {
      location.hash = id
    }
  }
  clearInterval(timer)
  if ($('#timer')) {
    if (!tickStart) tickStart = Date.now()
    timer = setInterval(() => {
      let n = Math.floor((Date.now() - tickStart) / 1000)
      if ($('#timer')) $('#timer').textContent = Math.floor(n / 60) + ':' + String(n % 60).padStart(2, '0')
    }, 500)
  } else tickStart = null
}
function go(id, replace = false) {
  if (!screens[id]) throw Error('Unknown screen ' + id)
  if (id === 'home' || id === 'room') {
    chatOpen = id === 'room'
    stack = []
    render()
    return
  }
  if (replace) stack.pop()
  if (stack.at(-1) !== id) stack.push(id)
  showLayer()
}
function closeAll() {
  stack = []
  render()
}
function back() {
  stack.pop()
  showLayer()
}
function done(t) {
  closeAll()
  toast(t)
}
function toggle(key) {
  state[key] = !state[key]
  if (key === 'preferences2') app.classList.toggle('reduce', state[key])
  if (key.startsWith('filters')) {
    filter = 'Все'
    render()
    return
  }
  const el = document.querySelector('[data-a="toggle:' + key + '"]')
  if (el?.querySelector('.switch')) {
    el.setAttribute('aria-checked', String(state[key]))
    el.querySelector('.switch').classList.toggle('on', state[key])
  } else showLayer()
}
function jump(i, j) {
  choose(i)
  const el = $('#msg' + j)
  el?.scrollIntoView({ block: 'center' })
  el?.animate([{ opacity: 0.3 }, { opacity: 1 }], { duration: 600 })
}
function draft(t) {
  drafts[current] = t
  closeAll()
  $('#draft').focus()
}
function send() {
  const t = drafts[current]
  if (!t?.trim()) return
  drafts[current] = ''
  const c = context
  context = null
  if (c?.mode === 'Изменение') {
    Object.assign(posts()[c.index], { text: t, edited: true })
    if (c.index === posts().length - 1) chat().last = t
    render()
  } else add({ text: t, quote: c?.text })
  $('#draft').focus()
}
function createChat(c) {
  chats.push({ ...c, last: 'Новый чат', time: now() })
  messages.push([])
  choose(chats.length - 1)
}
function direct(p) {
  const i = chats.findIndex((c) => c.id === p.id)
  if (i >= 0) {
    chats[i].hidden = false
    chats[i].archive = false
    choose(i)
  } else createChat(p)
}
function play(i) {
  clearInterval(voiceTimer)
  if (playing === i) {
    playing = null
    render()
    return
  }
  playing = i
  render()
  let elapsed = 0
  toast('Демо воспроизведения без звука')
  voiceTimer = setInterval(() => {
    const el = $('#duration' + i)
    if (!el || ++elapsed >= 12) {
      clearInterval(voiceTimer)
      playing = null
      if (el) el.textContent = '0:12'
      if (!stack.length) render()
      return
    }
    el.textContent = '0:' + String(elapsed).padStart(2, '0')
    el.previousElementSibling
      .querySelectorAll('i')
      .forEach((bar, j) => (bar.style.opacity = j < elapsed * 3.5 ? 1 : 0.4))
  }, 1000)
}
async function copyText(t) {
  try {
    await navigator.clipboard.writeText(t)
    toast('Скопировано')
  } catch {
    inspect('Скопируйте текст', area('Текст', t))
  }
}
function handle(key) {
  if (screens[key]) return go(key)
  const [a, ...rest] = key.split(':'),
    v = rest.join(':'),
    n = Number(v),
    [i, j] = v.split(',')
  const value = get('value'),
    body = get('body')
  switch (a) {
    case 'analyticsYes':
    case 'analyticsNo':
      state.analytics = a === 'analyticsYes'
      return go('push', true)
    case 'deactivateDemo':
      if (value !== 'УДАЛИТЬ') return toast('Введите УДАЛИТЬ')
      stack = []
      return go('welcome')
    case 'qualitySet':
      state.quality = v
      return showLayer()
    case 'spaceLeft':
      spaceNames[chosenSpace] = null
      chats
        .filter((c) => c.space === chosenSpace)
        .forEach((c) => {
          if (state.leaveAll) c.hidden = true
          delete c.space
        })
      chosenSpace = Math.max(0, spaceNames.findIndex(Boolean))
      stack = []
      return go('spaces')
    case 'map':
      return catalog()
    case 'export':
      return exportNotes()
    case 'dismiss':
      return inspector.close()
    case 'goto':
      inspector.close()
      stack = []
      state.caller = undefined
      recording = false
      context = null
      render()
      if (!posts().length) choose(0)
      if (!['home', 'room'].includes(v) && !chatOpen) {
        chatOpen = true
        render()
      }
      if (v === 'thread' || v === 'message') activePost = Math.min(posts().length - 1, 2)
      return go(v)
    case 'approve':
      saveReview({ ok: !reviews[reviewKey()]?.ok })
      return toast(currentName() + (reviews[reviewKey()].ok ? ' · согласовано' : ' · отметка снята'))
    case 'comment':
      return inspect(
        currentName(),
        area('Что изменить на этом экране?', reviews[reviewKey()]?.note || '') +
          note('Замечания и отметки хранятся в этом браузере. Для передачи скачайте отзыв.') +
          act('saveNote', 'Сохранить') +
          alt('export', 'Скачать сохранённые отзывы', 'download'),
      )
    case 'saveNote':
      inspector.close()
      saveReview({ note: body })
      return toast('Замечание сохранено')
    case 'phone':
    case 'desktop':
      phone = a === 'phone'
      document.body.classList.toggle('phone', phone)
      header()
      return
    case 'close':
      return closeAll()
    case 'back':
      return back()
    case 'toggle':
      if (v === 'plain') app.classList.toggle('plain', !state.plain)
      return toggle(v)
    case 'list':
      return go('home')
    case 'filter':
      filter = v
      query = ''
      return render()
    case 'resetFilter':
      filter = 'Все'
      query = ''
      return render()
    case 'chat':
      return choose(n)
    case 'directTo':
      return direct(people[n])
    case 'directId':
      if (!/^@[^: ]+:[^ ]+$/.test(value)) return toast('Введите Matrix ID вида @имя:сервер')
      return direct(
        people.find((p) => p.id === value.slice(1).split(':')[0]) || {
          id: value.slice(1).split(':')[0],
          name: value,
        },
      )
    case 'jump':
      return jump(+i, +j)
    case 'play':
      return play(n)
    case 'message':
      activePost = n
      return go('message')
    case 'member':
    case 'person':
      person = n
      return go(a === 'member' ? 'member' : 'profile')
    case 'threadAt':
      activePost = n
      return go('thread')
    case 'answer':
      if (value) {
        ;(post().thread ??= []).push({ text: value })
        showLayer()
        $('.sheet .body').scrollTop = 99999
      }
      return
    case 'reply':
    case 'edit':
      context = { mode: a === 'edit' ? 'Изменение' : 'Ответ', text: content(post()), index: activePost }
      return draft(a === 'edit' ? post().text || '' : drafts[current] || '')
    case 'cancelContext':
      if (context?.mode === 'Изменение') drafts[current] = ''
      context = null
      return render()
    case 'send':
      return send()
    case 'record':
      recording = true
      return closeAll()
    case 'cancelRecord':
      recording = false
      return render()
    case 'sendRecord':
      recording = false
      return add({ voice: true })
    case 'photo':
      photo = v
      return go(pageId() === 'picker' ? 'upload' : 'viewer')
    case 'prevPhoto':
    case 'nextPhoto': {
      const pics = ['lake', 'trail', 'camp', 'peak', 'pine']
      photo = pics[(pics.indexOf(photo) + (a === 'nextPhoto' ? 1 : 4)) % 5]
      return showLayer()
    }
    case 'download':
      return download(img(photo), photo + '.jpg')
    case 'uploadPhoto':
      return add({ photo, text: value })
    case 'file':
      activePost = n
      return go('file')
    case 'sendFile':
      return add({ file: post().file || 'Маршрут.pdf' })
    case 'sendLocation':
      if (value) return add({ text: '📍 ' + value })
      return
    case 'emojiAdd':
      return draft((drafts[current] || '') + v)
    case 'sticker':
      return add({ text: v })
    case 'addOption': {
      const k = $('#options').children.length + 1
      $('#options').insertAdjacentHTML('beforeend', input('Вариант ' + k, '', 'opt' + k))
      $('#opt' + k).focus()
      return
    }
    case 'sendPoll': {
      const options = Array.from(document.querySelectorAll('#options input'), (el) => el.value.trim()).filter(
        Boolean,
      )
      if (!value || options.length < 2) return toast('Укажите вопрос и два варианта')
      return add({ poll: value, options })
    }
    case 'vote':
      posts()[i].voted = +j
      return render()
    case 'react': {
      const m = posts()[i]
      m.my ??= []
      m.reactions ??= {}
      const has = m.my.includes(j)
      m.my = has ? m.my.filter((e) => e !== j) : [...m.my, j]
      m.reactions[j] = (m.reactions[j] || 0) + (has ? -1 : 1)
      return closeAll()
    }
    case 'deletePost':
      posts()[activePost] = { deleted: true, time: post().time, from: post().from }
      chat().last = content(posts().at(-1))
      return closeAll()
    case 'forwardTo':
      return add({ text: 'Переслано · ' + content(post()), photo: post().photo }, n)
    case 'savePost':
      messages[11].push({ text: content(post()), time: now() })
      chats[11].last = content(post())
      return done('Сохранено в избранном')
    case 'copy':
      return copyText(content(post()))
    case 'copyKey':
      return copyText('DEMO-ONLY-1234-5678')
    case 'copyLink':
      return copyText('https://matrix.to/#/!altai:matrix.org')
    case 'copyId':
      return copyText('!altai:matrix.org')
    case 'pin':
      pins[current] = content(post())
      return closeAll()
    case 'unpin':
      delete pins[current]
      return closeAll()
    case 'mute':
      chat().mute = !chat().mute
      chat().notify = chat().mute ? 'Без звука' : 'Все сообщения'
      return done(chat().mute ? 'Уведомления отключены' : 'Уведомления включены')
    case 'notify':
      chat().notify = v
      chat().mute = v === 'Без звука'
      return render()
    case 'fav':
      chat().fav = !chat().fav
      return done(chat().fav ? 'Добавлено в важные' : 'Убрано из важных')
    case 'archiveRoom':
      chat().archive = true
      return choose(Math.max(0, chats.findIndex(matches)))
    case 'restore':
      chats[n].archive = false
      return choose(n)
    case 'createRoom':
      if (!value) return toast('Введите название')
      createChat({ name: value, members: 1, description: body, space: chosenSpace })
      return go('invite')
    case 'saveRoom':
      if (!value) return toast('Введите название')
      Object.assign(chat(), { name: value, description: body })
      return done('Комната обновлена')
    case 'saveAddress':
      if (!value.startsWith('#')) return toast('Адрес начинается с #')
      chat().address = value
      return done('Адрес сохранён')
    case 'invitePerson':
      return done('Демо · приглашение для ' + people[n].name)
    case 'joinRoom':
      return createChat({ name: 'Горы и маршруты', pic: 'trail', members: 1825 })
    case 'acceptInvite':
      state.inviteDone = true
      return createChat({ name: 'Вечерние велопрогулки', ico: 'bike', members: 12 })
    case 'rejectInvite':
      state.inviteDone = true
      if (state.blockInvite) state.blocked = 0
      return done('Приглашение отклонено')
    case 'request':
      return done('Заявка на рассмотрении')
    case 'approveRequest':
    case 'denyRequest':
      state.requestDone = true
      return done(a === 'approveRequest' ? 'Заявка принята' : 'Заявка отклонена')
    case 'role':
      state.role = v
      return done('Новая роль · ' + v)
    case 'confirm':
      if (v === 'leave') {
        chat().hidden = true
        return choose(Math.max(0, chats.findIndex(matches)))
      }
      if (v === 'block') state.blocked = person
      if (v === 'kick' && chat().members > 1) {
        chat().members--
        ;(chat().removed ??= []).push(person)
      }
      return done(v === 'block' ? 'Пользователь заблокирован' : 'Участник исключён')
    case 'unblock':
      delete state.blocked
      return showLayer()
    case 'reportSent':
      if (!body) return toast('Добавьте описание')
      if (state.blockReport) state.blocked = person
      return done('Демо · обращение принято')
    case 'spaceAt':
      chosenSpace = n
      return go('space')
    case 'move':
      chats[n].space = chosenSpace
      return go('space', true)
    case 'newSpace':
      if (!value) return toast('Введите название')
      chosenSpace = spaceNames.push(value) - 1
      return go('space', true)
    case 'renameSpace':
      if (!value) return toast('Введите название')
      spaceNames[chosenSpace] = value
      return go('space', true)
    case 'callTo':
      state.caller = n
      return go('voiceCall')
    case 'camera':
      if (pageId() === 'voiceCall') {
        state.camOff = false
        return go('videoCall', true)
      }
      return toggle('camOff')
    case 'hang':
      state.caller = undefined
      state.micOff = state.camOff = state.shareOn = false
      stack = []
      return go('ended')
    case 'loginDemo':
      if (!value.startsWith('@') || !value.includes(':') || !get('demo'))
        return toast('Проверьте Matrix ID и демо-пароль')
      return go('verify')
    case 'saveServer':
      if (!value) return toast('Введите домен')
      state.server = value
      return back()
    case 'resend':
      return toast('Демо · новое письмо готово')
    case 'switch':
      state.account = n
      return done(n ? 'Рабочий аккаунт' : 'Личный аккаунт')
    case 'revoke':
      state.revoked = true
      return go('sessions', true)
    case 'savedKey':
      state.backup = true
      return done('Демо · резервная копия создана')
    case 'restoreKey':
      return value === 'DEMO-ONLY-1234-5678' ? go('verified') : toast('Демоключ не совпадает')
    case 'resetDemo':
      state.backup = false
      return go('recoveryKey', true)
    case 'lockDemo':
      if (!/^\d{4}$/.test(get('pin'))) return toast('Нужны четыре цифры')
      state.pin = get('pin')
      return go('locked', true)
    case 'unlock':
      return get('pin') === (state.pin || '1234') ? closeAll() : toast('Код не совпадает')
    case 'changePassword':
      return value && get('old') ? done('Демо · пароль изменён') : toast('Заполните оба поля')
    case 'saveProfile':
      if (!value) return toast('Укажите имя')
      me.name = value
      me.bio = body
      return done('Профиль обновлён')
    case 'theme':
    case 'dark':
    case 'light':
    case 'auto':
      document.documentElement.classList.toggle(
        'dark',
        a === 'theme'
          ? !document.documentElement.classList.contains('dark')
          : a === 'auto'
            ? matchMedia('(prefers-color-scheme: dark)').matches
            : a === 'dark',
      )
      return
    case 'wall':
      app.style.setProperty('--wall', { green: '#d7ebe3', sand: '#f5e8d1', blue: '#deecf6' }[v])
      return
    case 'allow':
    case 'deny':
      state.notifications0 = a === 'allow'
      return done(a === 'allow' ? 'Уведомления включены' : 'Уведомления отключены')
    case 'clear':
      state.cleared = true
      return showLayer()
    case 'lang':
      state.language = v
      return go('settings', true)
    case 'offlineOn':
      state.offline = true
      return closeAll()
    case 'online':
      state.offline = false
      messages.flat().forEach((m) => (m.queued = false))
      return done('Связь восстановлена')
    default:
      throw Error('Unknown action ' + key)
  }
}
document.addEventListener('click', (e) => {
  const target = e.target.closest('[data-a]')
  if (target) return handle(target.dataset.a)
  if (e.target.classList.contains('scrim')) return closeAll()
  const m = e.target.closest('[data-post]')
  if (m && !getSelection().toString()) handle('message:' + m.dataset.post)
})
document.addEventListener('contextmenu', (e) => {
  const m = e.target.closest('[data-post]')
  if (m) {
    e.preventDefault()
    handle('message:' + m.dataset.post)
  }
})
document.addEventListener('input', (e) => {
  const t = e.target,
    q = t.value.trim().toLowerCase()
  if (t.id === 'find') {
    query = q
    $('#list').innerHTML = list()
  }
  if (t.id === 'mapfind' || t.id === 'lookup') {
    const root = t.closest('.body')
    root
      .querySelectorAll('.line')
      .forEach((el) => el.classList.toggle('hide', !el.textContent.toLowerCase().includes(q)))
    root
      .querySelectorAll('.group')
      .forEach((el) => el.classList.toggle('hide', !el.querySelector('.line:not(.hide)')))
    $('#nothing')?.classList.toggle('hide', !!root.querySelector('.line:not(.hide)'))
  }
  if (t.id === 'draft') {
    drafts[current] = t.value
    t.style.height = 'auto'
    t.style.height = t.scrollHeight + 'px'
    $('#send').innerHTML = sendButton()
  }
  if (t.id === 'font') {
    state.font = t.value
    app.style.setProperty('--message', t.value + 'px')
  }
})
document.addEventListener('keydown', (e) => {
  if (inspector.open) return
  if (e.key === 'Enter' && e.target.id === 'value' && pageId() === 'thread') {
    e.preventDefault()
    return handle('answer')
  }
  if (e.key === 'Escape') {
    if (stack.length) back()
    else if (context) handle('cancelContext')
    else if (base()) go('home')
  }
  if ((e.metaKey || e.ctrlKey) && ['k', 'm'].includes(e.key)) {
    e.preventDefault()
    handle(e.key === 'm' ? 'map' : 'search')
  }
  if (e.key === 'Enter' && !e.isComposing) {
    if (e.target.id === 'draft' && ((!e.shiftKey && state.preferences0) || e.metaKey || e.ctrlKey)) {
      e.preventDefault()
      send()
    } else if (e.target.dataset.post) handle('message:' + e.target.dataset.post)
  }
})
window.addEventListener('resize', header)
window.addEventListener('hashchange', () => {
  const id = location.hash.slice(1)
  if (screens[id] && id !== pageId()) {
    stack = []
    go(id)
  }
})
wallpaper()
const initial = location.hash.slice(1)
chatOpen = !base()
if (initial === 'room' || initial === 'home') chatOpen = initial === 'room'
else if (screens[initial]) stack = [initial]
render()
