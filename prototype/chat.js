const $ = (s) => document.querySelector(s)
const esc = (v) =>
  String(v ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  )
const img = (id) => window.embeddedImages?.[id] || 'img/' + id + '.jpg'
function icon(name) {
  if (!icons[name]) console.warn('Missing icon', name)
  return (
    '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">' +
    (icons[name] || icons.circle) +
    '</svg>'
  )
}
function btn(action, ico, label, cls = 'ic', show = false) {
  return (
    '<button class="' +
    cls +
    '" data-a="' +
    esc(action) +
    '" aria-label="' +
    esc(label) +
    '" title="' +
    esc(label) +
    '">' +
    (ico ? icon(ico) : '') +
    (show ? esc(label) : '') +
    '</button>'
  )
}
const action = (a, t, i = '', cls = 'primary') => btn(a, i, t, cls, true)
const me = { name: 'Михаил Орлов', pic: 46, id: 'misha' }
const people = [
  { name: 'Аня Смирнова', pic: 44, id: 'anya', online: true, color: '#d95876' },
  { name: 'Илья Волков', pic: 32, id: 'ilya', color: '#2279c6' },
  { name: 'Саша Ким', pic: 68, id: 'sasha', online: true, color: '#8b61ca' },
  { name: 'Денис Котов', pic: 75, id: 'denis', color: '#229e85' },
  { name: 'Маша Лебедева', pic: 65, id: 'masha', online: true, color: '#e17f43' },
  { name: 'Вера Новикова', pic: 33, id: 'vera', color: '#c45991' },
  { name: 'Антон Громов', pic: 12, id: 'anton', color: '#2783d6' },
  { name: 'Лиза Миронова', pic: 28, id: 'liza', color: '#875ace' },
]
const chats = [
  {
    name: 'Алтай • Июль',
    pic: 'peak',
    members: 8,
    fav: true,
    pin: true,
    last: 'Отлично, беру билеты! 🙌',
    time: '14:38',
    mine: true,
  },
  { ...people[0], last: 'Скину вечером, как доберусь', time: '14:32', count: 2, pin: true, fav: true },
  {
    name: 'Дизайн-команда',
    ico: 'layers',
    bg: '#8564d9',
    members: 16,
    last: 'Маша: Макеты готовы к ревью',
    time: '14:15',
    count: 5,
    fav: true,
    space: 1,
  },
  { ...people[1], last: 'Голосовое сообщение', time: '13:57', voice: true },
  {
    name: 'Семья',
    pic: 'pine',
    members: 6,
    last: 'Мама: Кто будет на выходных?',
    time: '13:20',
    count: 3,
    fav: true,
  },
  {
    name: 'Фотопрогулки',
    pic: 'trail',
    members: 243,
    last: 'Денис: Фото',
    time: '12:48',
    mute: true,
    space: 2,
  },
  { ...people[2], last: 'Спасибо за встречу ✨', time: '11:05', mine: true },
  {
    name: 'Matrix • Новости',
    ico: 'radio',
    bg: '#23ad99',
    members: 1240,
    last: 'Вышло обновление Element X',
    time: '10:23',
    mute: true,
    space: 1,
  },
  { ...people[3], last: 'Да, увидимся завтра!', time: 'Вчера' },
  {
    name: 'Книжный клуб',
    ico: 'book-open',
    bg: '#d38c57',
    members: 28,
    last: 'Лиза: Что читаем в июле?',
    time: 'Вчера',
    space: 2,
  },
  { ...people[4], last: 'Презентация.pdf', time: 'Пн' },
  { name: 'Избранное', ico: 'bookmark', bg: '#368cee', last: 'Идеи для отпуска', time: 'Пн', fav: true },
  { name: 'Старая группа', pic: 'camp', members: 7, last: 'До следующего лета!', time: 'Май', archive: true },
]
let messages = [
  [
    { from: 1, text: 'Собираемся в пятницу утром, как договаривались?', time: '13:02' },
    { from: 2, text: 'Да! Я уже собрала список вещей.', time: '13:10' },
    {
      from: 0,
      text: 'Ребята, посмотрите, какой вид с нашей стоянки! 😍',
      photo: 'lake',
      time: '14:21',
      reactions: { '❤️': 4, '🔥': 2 },
    },
    { text: 'Вот это красота! А до озера далеко идти?', time: '14:24' },
    { from: 1, voice: true, time: '14:29' },
    { from: 0, text: 'От парковки примерно два часа. Успеем до заката 🌄', time: '14:35' },
    { text: chats[0].last, time: '14:38' },
  ],
]
chats.slice(1).forEach((c, i) =>
  messages.push([
    {
      from: c.mine ? i % people.length : undefined,
      text:
        [
          'Ты ещё в городе?',
          'Можешь посмотреть новые экраны?',
          'Как прошла встреча?',
          'Есть планы на субботу?',
          'Утром был красивый свет',
        ][i] || 'Как дела?',
      time: '10:04',
    },
    {
      from: c.mine ? undefined : [0, 4, 1, 5, 3, 2, 6, 3, 7, 4, 1, 2][i],
      photo: i === 4 ? 'trail' : null,
      voice: c.voice,
      text: c.last,
      file: i === 9 ? 'Презентация.pdf' : null,
      time: c.time,
    },
  ]),
)
let current = 0,
  filter = 'Все',
  chatOpen = true,
  query = '',
  activePost = 2,
  person = 0,
  photo = 'lake',
  context = null,
  recording = false,
  playing = null
let drafts = {},
  pins = { 0: 'Маршрут и список вещей на 12–16 июля' },
  chosenSpace = 0
let state = {},
  stack = [],
  spaceNames = ['Путешествия', 'Работа', 'Сообщества']
const app = $('#app')
messages[0][2].thread = ['Красиво!', 'Возьму с собой фотоаппарат.']
const chat = () => chats[current],
  posts = () => messages[current],
  post = () => posts()[activePost] || posts().at(-1) || { text: 'Сообщение' }
const content = (m) =>
  m.deleted ? 'Сообщение удалено' : m.voice ? 'Голосовое сообщение' : m.file || m.text || m.poll || 'Фото'
const now = () => new Date().toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit' })
function avatar(p, size = 50, online = false) {
  return (
    '<span class="ava ' +
    (online && p.online ? 'online' : '') +
    '" style="--size:' +
    size +
    'px;background:' +
    (p.bg || '#5e9dd9') +
    '">' +
    (p.pic ? '<img alt="" src="' + img(p.pic) + '">' : p.ico ? icon(p.ico) : esc(p.name.slice(0, 1))) +
    '</span>'
  )
}
function wallpaper() {
  const motifs = [
    'mountain-snow',
    'heart',
    'leaf',
    'compass',
    'send',
    'cloud',
    'tent',
    'coffee',
    'trees',
    'sparkles',
    'sun',
    'music',
    'moon',
    'camera',
    'plane',
    'fish',
    'waves',
    'feather',
    'bird',
    'bike',
    'backpack',
    'sailboat',
    'map-pin',
    'smile',
  ]
  const paths = motifs
    .map(
      (n, i) =>
        '<g transform="translate(' +
        ((i % 6) * 62 + 8 + (Math.floor(i / 6) % 2) * 9) +
        ' ' +
        (Math.floor(i / 6) * 63 + 12) +
        ') rotate(' +
        (((i * 29) % 60) - 30) +
        ' 12 12) scale(' +
        (1 + (i % 4) * 0.11) +
        ')">' +
        icons[n] +
        '</g><circle cx="' +
        ((i % 6) * 62 + 8) +
        '" cy="' +
        (Math.floor(i / 6) * 63 + 48) +
        '" r="1"/>',
    )
    .join('')
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="372" height="252" fill="none" stroke="#92b6d2" stroke-width="1" stroke-linecap="round" stroke-linejoin="round" opacity=".54">' +
    paths +
    '</svg>'
  app.style.setProperty('--pattern', 'url("data:image/svg+xml,' + encodeURIComponent(svg) + '")')
}
function matches(c) {
  if (c.archive || c.hidden) return false
  if (query) return (c.name + ' ' + c.last).toLowerCase().includes(query.toLowerCase())
  return (
    filter === 'Все' ||
    (filter === 'Личные' && !c.members) ||
    (filter === 'Группы' && c.members) ||
    (filter === 'Новые' && c.count) ||
    (filter === 'Важные' && c.fav)
  )
}
function item(c, i) {
  return (
    '<button data-a="chat:' +
    i +
    '" class="item ' +
    (i === current && chatOpen ? 'selected' : '') +
    '">' +
    avatar(c, 51, true) +
    '<span class="grow"><span class="spread"><b class="cut">' +
    esc(c.name) +
    (c.mute ? ' ' + icon('bell-off') : '') +
    '</b><time>' +
    (c.mine ? icon('check-check') : '') +
    esc(c.time) +
    '</time></span><span class="spread"><span class="summary cut">' +
    (c.voice ? icon('mic') + ' ' : '') +
    esc(c.last) +
    '</span>' +
    (c.count
      ? '<span class="badge">' + c.count + '</span>'
      : c.pin
        ? '<span class="sub">' + icon('pin') + '</span>'
        : '') +
    '</span></span></button>'
  )
}
function list() {
  const rows = chats
    .map((c, i) => ({ c, i }))
    .sort((a, b) => (state.filters4 ? Number(!!b.c.count) - Number(!!a.c.count) : 0))
    .map(({ c, i }) => (matches(c) ? item(c, i) : ''))
    .join('')
  return (
    rows ||
    '<div class="stack empty">Нет подходящих чатов' +
      action('resetFilter', 'Показать все', '', 'secondary') +
      '</div>'
  )
}
function sidebar() {
  return (
    '<aside class="side"><div class="sidehead row">' +
    btn('menu', 'menu', 'Меню') +
    '<h1>' +
    (state.account ? 'Работа' : 'Чаты') +
    '</h1>' +
    btn('new', 'square-pen', 'Новый чат') +
    '</div><label class="search">' +
    icon('search') +
    '<input id="find" type="search" placeholder="Поиск" aria-label="Поиск чатов" value="' +
    esc(query) +
    '"></label><div class="tabs">' +
    [
      'Все',
      ...(state.filters1 ? ['Личные'] : []),
      ...(state.filters2 ? ['Группы'] : []),
      'Новые',
      ...(state.filters0 ? ['Важные'] : []),
    ]
      .map(
        (t) =>
          '<button class="tab ' +
          (t === filter ? 'chosen' : '') +
          '" data-a="filter:' +
          t +
          '">' +
          t +
          (t === 'Новые' ? '<span class="badge">' + chats.filter((c) => c.count).length + '</span>' : '') +
          '</button>',
      )
      .join('') +
    '</div><div class="grow scroll" id="list">' +
    list() +
    '</div><nav class="navfoot">' +
    [
      ['list', 'messages-square', 'Чаты'],
      ['spaces', 'layers', 'Пространства'],
      ['calls', 'phone', 'Звонки'],
      ['settings', 'settings', 'Настройки'],
    ]
      .map(([a, i, l]) => btn(a, i, l, a === 'list' ? 'active' : '', true))
      .join('') +
    '</nav></aside>'
  )
}
function voice(i) {
  const active = playing === i
  return (
    '<div class="audio">' +
    btn('play:' + i, active ? 'pause' : 'play', active ? 'Пауза' : 'Воспроизвести', 'round') +
    '<div><div class="wave">' +
    Array.from(
      { length: 42 },
      (_, j) =>
        '<i style="height:' +
        (4 + Math.floor(Math.abs(Math.cos(j * 2.7) * Math.sin(j * 0.24)) * 22)) +
        'px"></i>',
    ).join('') +
    '</div><small id="duration' +
    i +
    '">0:12</small></div></div>'
  )
}
function bubble(m, i) {
  const p = people[m.from],
    mine = !p,
    group = p && chat().members
  let body = esc(m.text)
  if (m.deleted) body = '<i class="sub">Сообщение удалено</i>'
  else if (m.voice) body = voice(i)
  else if (m.file) body = action('file:' + i, m.file, 'file-text', 'secondary')
  else if (m.poll)
    body =
      '<b>' +
      esc(m.poll) +
      '</b><div class="stack" style="gap:6px;margin-top:8px">' +
      m.options
        .map(
          (o, j) =>
            '<button class="poll" data-a="vote:' +
            i +
            ',' +
            j +
            '"><i style="width:' +
            (j === m.voted ? 100 : 0) +
            '%"></i>' +
            esc(o) +
            (j === m.voted ? ' ✓' : '') +
            '</button>',
        )
        .join('') +
      '</div>'
  else if (m.photo)
    body =
      '<button class="photo" data-a="photo:' +
      m.photo +
      '"><img src="' +
      img(m.photo) +
      '" alt="Фото из чата"></button>' +
      body
  let reacts = Object.entries(m.reactions || {})
    .filter(([, n]) => n > 0)
    .map(([e, n]) =>
      action('react:' + i + ',' + e, e + ' ' + n, '', 'reaction ' + (m.my?.includes(e) ? 'on' : '')),
    )
    .join('')
  return (
    '<div class="msg ' +
    (mine ? 'mine' : '') +
    '" id="msg' +
    i +
    '">' +
    (group ? '<button data-a="person:' + m.from + '">' + avatar(p, 34) + '</button>' : '') +
    '<div class="bubble ' +
    (m.photo ? 'withPhoto' : '') +
    '" data-post="' +
    i +
    '" tabindex="0" aria-label="Действия с сообщением">' +
    (group
      ? '<button class="author" style="color:' +
        p.color +
        '" data-a="person:' +
        m.from +
        '">' +
        p.name +
        '</button>'
      : '') +
    (m.quote ? '<div class="quote">' + esc(m.quote) + '</div>' : '') +
    body +
    '<span class="meta">' +
    (m.edited ? 'изм. ' : '') +
    esc(m.time) +
    (mine ? icon(m.queued ? 'clock' : 'check-check') : '') +
    '</span>' +
    (reacts ? '<div class="reacts row">' + reacts + '</div>' : '') +
    '</div><div class="msgtools">' +
    btn('message:' + i, 'ellipsis', 'Действия с сообщением') +
    '</div></div>'
  )
}
function room() {
  if (!chatOpen)
    return (
      '<section class="room history idle"><div class="day">Выберите чат или ' +
      action('new', 'начните разговор', '', 'inline') +
      '</div></section>'
    )
  const c = chat()
  return (
    '<section class="room">' +
    (state.offline ? action('online', 'Нет сети · Восстановить связь', 'wifi-off', 'offline') : '') +
    '<div class="roomhead row">' +
    btn('list', 'arrow-left', 'Назад к чатам', 'ic onlySmall') +
    '<button class="grow" data-a="details">' +
    avatar(c, 43) +
    '<div class="grow"><h3><span class="cut">' +
    esc(c.name) +
    '</span>' +
    icon('lock-keyhole') +
    '</h3><div class="sub cut">' +
    (c.members
      ? c.members + ' участников, ' + Math.min(3, c.members) + ' в сети'
      : c.online
        ? 'в сети'
        : 'был(а) недавно') +
    '</div></div></button><div class="tools">' +
    btn('roomSearch', 'search', 'Поиск в чате', 'ic desktop') +
    btn('voiceCall', 'phone', 'Аудиозвонок') +
    btn('videoCall', 'video', 'Видеозвонок', 'ic desktop') +
    btn('more', 'ellipsis-vertical', 'Действия с чатом') +
    '</div></div>' +
    (pins[current]
      ? '<div class="pinbar row"><button class="grow" data-a="pinned"><b>Закреплённое сообщение</b><span class="cut">' +
        esc(pins[current]) +
        '</span></button>' +
        btn('pinned', 'pin', 'Все закреплённые') +
        '</div>'
      : '') +
    '<div class="history"><div id="history" class="scroll"><div class="stream">' +
    (posts().length
      ? '<div class="day">Сегодня</div>' + posts().map(bubble).join('')
      : '<div class="day">Начните разговор</div>') +
    '</div></div></div>' +
    (context
      ? '<div class="row pinbar"><div class="grow cut"><b>' +
        context.mode +
        ' · </b>' +
        esc(context.text) +
        '</div>' +
        btn('cancelContext', 'x', 'Отменить') +
        '</div>'
      : '') +
    '<div class="compose row">' +
    (recording
      ? btn('cancelRecord', 'trash-2', 'Удалить запись') +
        '<b class="grow red">● Запись · <span id="timer">0:00</span></b>' +
        btn('sendRecord', 'send', 'Отправить запись', 'round')
      : btn('attach', 'paperclip', 'Прикрепить') +
        '<textarea id="draft" rows="1" aria-label="Сообщение" placeholder="Сообщение…">' +
        esc(drafts[current]) +
        '</textarea>' +
        btn('emoji', 'smile', 'Эмодзи') +
        '<span id="send">' +
        sendButton() +
        '</span>') +
    '</div></section>'
  )
}
function sendButton() {
  return drafts[current]?.trim()
    ? btn('send', 'send-horizontal', 'Отправить', 'round')
    : btn('record', 'mic', 'Записать голосовое', 'round')
}
function render() {
  const top = $('#list')?.scrollTop || 0
  app.dataset.chat = chatOpen ? 'yes' : 'no'
  app.innerHTML = sidebar() + room() + '<div id="layer"></div>'
  $('#list').scrollTop = top
  if ($('#history')) $('#history').scrollTop = $('#history').scrollHeight
  showLayer()
}
function choose(i) {
  current = Number(i)
  chatOpen = true
  chat().count = 0
  query = ''
  filter = 'Все'
  context = null
  recording = false
  playing = null
  stack = []
  activePost = Math.max(0, posts().length - 1)
  render()
}
function add(m, i = current) {
  m.time = now()
  m.queued = !!state.offline
  messages[i].push(m)
  Object.assign(chats[i], { last: content(m), time: m.time, mine: true, voice: !!m.voice })
  choose(i)
}
