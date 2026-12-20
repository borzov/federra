// Each entry is addressable from the review map and by URL fragment.
const screens = {},
  groups = {}
let category = ''
function group(label) {
  category = label
  groups[label] = []
}
function page(id, title, draw, style = 'drawer') {
  screens[id] = { title, draw, style }
  groups[category].push(id)
}
function modal(id, title, draw) {
  page(id, title, draw, '')
}
const listRows = (rows) =>
  '<div class="lines">' + rows.map(([a, i, t, s]) => line(a, i, t, s)).join('') + '</div>'
function line(a, i, t, s = '') {
  const toggle = a.startsWith('toggle:')
  return (
    '<button class="line" data-a="' +
    esc(a) +
    '" ' +
    (toggle ? 'role="switch" aria-checked="' + !!state[a.slice(7)] + '"' : '') +
    '>' +
    (i.startsWith('<') ? i : icon(i)) +
    '<span class="grow">' +
    esc(t) +
    (s ? '<small>' + esc(s) + '</small>' : '') +
    '</span>' +
    (toggle
      ? '<span class="switch ' + (state[a.slice(7)] ? 'on' : '') + '"></span>'
      : icon('chevron-right')) +
    '</button>'
  )
}
const hero = (i, title, sub = '') =>
  '<div class="stack hero">' +
  (i.startsWith('<') ? i : '<div class="tile">' + icon(i) + '</div>') +
  '<h2>' +
  esc(title) +
  '</h2><p>' +
  esc(sub) +
  '</p></div>'
const note = (t) => '<div class="notice">' + esc(t) + '</div>'
const label = (t) => '<div class="section">' + esc(t) + '</div>'
const box = (t) => '<div class="box">' + esc(t) + '</div>'
const input = (t, v = '', id = 'value', type = 'text') =>
  '<label>' +
  esc(t) +
  '<input autocomplete="off" id="' +
  id +
  '" type="' +
  type +
  '" value="' +
  esc(v) +
  '"></label>'
const area = (t, v = '', id = 'body') =>
  '<label>' + esc(t) + '<textarea id="' + id + '">' + esc(v) + '</textarea></label>'
const act = (a, t, i = '') => action(a, t, i)
const alt = (a, t, i = '') => action(a, t, i, 'secondary')
const danger = (a, t) => action(a, t, '', 'danger')
const tiles = (rows) =>
  '<div class="tiles">' + rows.map(([a, i, t]) => btn(a, i, t, '', true)).join('') + '</div>'
const gallery = () =>
  '<div class="gallery">' +
  ['lake', 'trail', 'camp', 'peak', 'pine']
    .map((p) => '<button data-a="photo:' + p + '"><img alt="Открыть фото" src="' + img(p) + '"></button>')
    .join('') +
  '</div>'
const persons = (a = 'person') =>
  '<div class="lines">' +
  people
    .map((p, i) =>
      a === 'member' && chat().removed?.includes(i)
        ? ''
        : line(a + ':' + i, avatar(p, 39, true), p.name, '@' + p.id + ':matrix.org'),
    )
    .join('') +
  '</div>'
const rooms = (a = 'chat', fn = (c) => !c.hidden) =>
  '<div class="lines">' +
  chats.map((c, i) => (fn(c, i) ? line(a + ':' + i, avatar(c, 38), c.name, c.last) : '')).join('') +
  '</div>'
const searchable = (text, rows) =>
  '<input type="search" id="lookup" aria-label="' +
  text +
  '" placeholder="' +
  text +
  '">' +
  rows +
  '<p class="hide" id="nothing">Ничего не найдено</p>'
const emojis = () =>
  '<div class="emojis">' +
  Array.from('😀😆😅😂🥹😊😍🥳😎🙂🙃🤔😴🥰🤩🤝👏👍🔥💙💯🚀🎉🌲⛰🌞🌈🤍🙌👀')
    .map((e) => action('emojiAdd:' + e, e, '', ''))
    .join('') +
  '</div>'
const settings = (id, title, items, extra = () => '') => page(id, title, () => extra() + listRows(items))
const toggles = (id, title, items, extra) =>
  settings(
    id,
    title,
    items.map(([i, t, s], j) => ['toggle:' + id + j, i, t, s]),
    extra,
  )
const authNotice = () => note('Демо без подключения к серверу. Используйте только вымышленные данные.')
const profile = (p) => hero(avatar(p, 86), p.name, '@' + p.id + ':matrix.org')
const start = (id, title) => page(id, title, () => '', 'base')
group('Чаты')
start('home', 'Список чатов')
start('room', 'Переписка')
page(
  'menu',
  'Меню',
  () =>
    profile(me) +
    listRows([
      ['accounts', 'users', 'Сменить аккаунт'],
      ['new', 'square-pen', 'Новый чат'],
      ['contacts', 'contact', 'Контакты'],
      ['chat:11', 'bookmark', 'Избранное'],
      ['favorites', 'star', 'Важные чаты'],
      ['archive', 'archive', 'Архив'],
      ['invites', 'mail', 'Приглашения'],
      ['search', 'search', 'Поиск'],
      ['spaces', 'layers', 'Пространства'],
      ['directory', 'globe', 'Каталог комнат'],
      ['settings', 'settings', 'Настройки'],
      ['theme', 'moon', 'Сменить тему'],
    ]),
  'menu',
)
page('search', 'Глобальный поиск', () =>
  searchable(
    'Люди, чаты и сообщения',
    rooms() +
      listRows(
        messages.flatMap((ms, i) =>
          ms.map((m, j) => ['jump:' + i + ',' + j, 'message-circle', content(m), chats[i].name]),
        ),
      ),
  ),
)
page(
  'favorites',
  'Важные чаты',
  () => rooms('chat', (c) => c.fav && !c.hidden) + alt('filters', 'Настроить фильтры'),
)
page(
  'archive',
  'Архив',
  () => rooms('restore', (c) => c.archive) + note('Выберите чат, чтобы вернуть его в список.'),
)
page('contacts', 'Контакты', () => searchable('Имя или Matrix ID', persons()))
page(
  'new',
  'Новый чат',
  () =>
    listRows([
      ['create', 'users', 'Создать группу'],
      ['directory', 'globe', 'Найти комнату'],
      ['direct', 'at-sign', 'Написать по Matrix ID'],
    ]) + searchable('Поиск контактов', persons('directTo')),
)
modal('direct', 'Личный чат', () => input('Matrix ID', '@anya:matrix.org') + act('directId', 'Начать чат'))
modal(
  'create',
  'Создать группу',
  () =>
    input('Название комнаты', 'Летний поход') +
    area('Описание', 'Планы на выходные') +
    listRows([
      ['toggle:private', 'lock', 'По приглашению'],
      ['toggle:encrypt', 'shield-check', 'Сквозное шифрование'],
    ]) +
    act('createRoom', 'Создать и пригласить'),
)
page('directory', 'Каталог комнат', () =>
  searchable(
    'Поиск на matrix.org',
    listRows([
      ['preview', 'mountain', 'Горы и маршруты', '1 824 участника · #hiking:matrix.org'],
      ['knock', 'camera', 'Плёночная фотография', 'Вступление по заявке'],
      ['join', 'link', 'Войти по ссылке или адресу'],
      ['server', 'server', 'Сменить сервер каталога', state.server || 'matrix.org'],
    ]),
  ),
)
modal(
  'join',
  'Войти в комнату',
  () => input('Адрес или ссылка', '#hiking:matrix.org') + act('preview', 'Просмотреть'),
)
modal(
  'preview',
  'Предпросмотр комнаты',
  () =>
    hero(avatar({ pic: 'trail' }, 84), 'Горы и маршруты', '1 824 участника · Публичная комната') +
    box('Обсуждаем пешие маршруты и снаряжение. Перед публикацией прочитайте правила.') +
    act('joinRoom', 'Вступить'),
)
modal(
  'knock',
  'Заявка на вступление',
  () =>
    hero('camera', 'Плёночная фотография', 'Расскажите о себе модераторам') +
    area('Сообщение', 'Снимаю пейзажи на плёнку') +
    act('request', 'Отправить заявку'),
)
page('invites', 'Приглашения', () =>
  state.inviteDone
    ? note('Нет новых приглашений')
    : hero('mail', 'Вечерние велопрогулки', 'Аня Смирнова приглашает вас в группу') +
      act('acceptInvite', 'Принять') +
      danger('decline', 'Отклонить'),
)
modal(
  'decline',
  'Отклонить приглашение?',
  () =>
    listRows([['toggle:blockInvite', 'ban', 'Заблокировать отправителя']]) +
    danger('rejectInvite', 'Отклонить'),
)
group('Сообщения и вложения')
modal('more', 'Действия с чатом', () =>
  listRows([
    ['details', 'info', 'О чате'],
    ['roomSearch', 'search', 'Поиск в чате'],
    ['videoCall', 'video', 'Видеозвонок'],
    ['threads', 'messages-square', 'Обсуждения'],
    ['media', 'image', 'Медиа и файлы'],
    ['mute', 'bell', chat().mute ? 'Включить уведомления' : 'Отключить звук'],
    ['fav', 'star', chat().fav ? 'Убрать из важных' : 'Добавить в важные'],
    ['archiveRoom', 'archive', 'В архив'],
    ['roomSettings', 'settings', 'Управление'],
    ['leave', 'log-out', 'Покинуть чат'],
  ]),
)
page('roomSearch', 'Поиск в чате', () =>
  searchable(
    'Текст сообщения',
    listRows(posts().map((m, i) => ['jump:' + current + ',' + i, 'message-circle', content(m), m.time])),
  ),
)
page('pinned', 'Закреплённые сообщения', () =>
  pins[current]
    ? box(pins[current]) + alt('unpin', 'Открепить', 'pin-off')
    : note('Нет закреплённых сообщений'),
)
modal(
  'message',
  'Сообщение',
  () =>
    box(content(post())) +
    '<div class="spread">' +
    ['❤️', '🔥', '👏', '👍', '😂', '🤔']
      .map((e) => action('react:' + activePost + ',' + e, e, '', 'bigReact'))
      .join('') +
    '</div>' +
    listRows([
      ['reply', 'reply', 'Ответить'],
      ['thread', 'messages-square', 'Обсудить в ветке'],
      ['forward', 'forward', 'Переслать'],
      ['copy', 'copy', 'Скопировать текст'],
      ['pin', 'pin', 'Закрепить'],
      ['savePost', 'bookmark', 'Сохранить в избранное'],
      ...(post().from === undefined
        ? [['edit', 'pencil', 'Изменить']]
        : [['report', 'flag', 'Пожаловаться']]),
      ['event', 'code-xml', 'Данные события'],
      ['delete', 'trash-2', 'Удалить'],
    ]),
)
modal('delete', 'Удалить сообщение?', () => box(content(post())) + danger('deletePost', 'Удалить для всех'))
page('forward', 'Переслать в…', () => searchable('Получатель', rooms('forwardTo')))
page('threads', 'Обсуждения', () =>
  listRows(
    posts()
      .slice(0, 4)
      .map((m, i) => [
        'threadAt:' + i,
        'message-square-text',
        content(m),
        (m.thread?.length || 0) + ' ответов',
      ]),
  ),
)
page(
  'thread',
  'Ветка обсуждения',
  () =>
    box(content(post())) +
    (post().thread || [])
      .map(
        (t, i) =>
          '<div class="stack"><b class="blue">' +
          (typeof t === 'string' ? people[i].name : 'Вы') +
          '</b><div>' +
          esc(t.text || t) +
          '</div></div>',
      )
      .join('') +
    input('Ответ в ветке') +
    act('answer', 'Ответить', 'send'),
)
modal('attach', 'Вложение', () =>
  tiles([
    ['picker', 'image', 'Фото'],
    ['file', 'file-text', 'Файл'],
    ['location', 'map-pin', 'Геопозиция'],
    ['poll', 'chart-column', 'Опрос'],
    ['recordDemo', 'mic', 'Голосовое'],
    ['stickers', 'sticker', 'Стикеры'],
  ]),
)
modal(
  'picker',
  'Выберите фото',
  () => gallery() + note('Демонстрационная галерея. Доступ к устройству не требуется.'),
)
modal(
  'upload',
  'Предпросмотр',
  () =>
    '<img class="full" src="' +
    img(photo) +
    '" alt="Вложение">' +
    input('Подпись') +
    act('uploadPhoto', 'Отправить', 'send'),
)
page(
  'media',
  'Медиа и файлы',
  () =>
    gallery() +
    listRows([
      ['file', 'file-text', 'Маршрут.pdf', '2,4 МБ'],
      ['links', 'link', 'Ссылки'],
      ['pollHistory', 'chart-column', 'Опросы'],
    ]),
)
page(
  'viewer',
  'Просмотр фото',
  () =>
    '<img class="full" src="' +
    img(photo) +
    '" alt="Фото в полном размере">' +
    tiles([
      ['prevPhoto', 'arrow-left', 'Назад'],
      ['download', 'download', 'Сохранить'],
      ['nextPhoto', 'arrow-right', 'Вперёд'],
    ]),
  'media',
)
modal(
  'file',
  'Файл',
  () =>
    hero('file-text', post().file || 'Маршрут.pdf', 'PDF · 2,4 МБ') +
    box('День 1. Встреча у вокзала, переезд до начала маршрута. Пеший переход к озеру, ночёвка в палатках.') +
    act('sendFile', 'Отправить в чат', 'send') +
    alt('forward', 'Переслать'),
)
page('links', 'Ссылки', () =>
  listRows([
    ['preview', 'link', '#hiking:matrix.org', 'Горы и маршруты'],
    ['permalink', 'link', 'matrix.to/#/!altai:matrix.org', 'Ссылка на сообщение'],
  ]),
)
modal(
  'location',
  'Отправить геопозицию',
  () =>
    '<div class="location">' +
    icon('map-pin') +
    '</div>' +
    input('Место встречи', 'У начала тропы · 50.63, 86.20') +
    act('sendLocation', 'Отправить точку'),
)
modal('emoji', 'Эмодзи', () => emojis() + alt('stickers', 'Стикеры', 'sticker'))
modal(
  'stickers',
  'Стикеры',
  () =>
    '<div class="tiles">' +
    ['🏕️', '🐈', '🌲', '🚲', '🦊', '🐻'].map((e) => action('sticker:' + e, e, '', 'bigIcon')).join('') +
    '</div>' +
    alt('packs', 'Наборы стикеров'),
)
toggles('packs', 'Наборы стикеров', [
  ['trees', 'На природе'],
  ['heart', 'Эмоции'],
  ['users', 'Наборы комнаты'],
])
modal(
  'poll',
  'Создать опрос',
  () =>
    input('Вопрос', 'Во сколько выезжаем?') +
    '<div class="stack" id="options">' +
    input('Вариант 1', '08:00', 'opt1') +
    input('Вариант 2', '10:00', 'opt2') +
    '</div>' +
    alt('addOption', 'Добавить вариант', 'plus') +
    act('sendPoll', 'Опубликовать'),
)
page(
  'pollHistory',
  'Опросы',
  () =>
    listRows(
      posts().flatMap((m, i) => (m.poll ? [['jump:' + current + ',' + i, 'chart-column', m.poll]] : [])),
    ) +
    box('Завершён · Где встречаемся?\nУ вокзала — 6 голосов') +
    act('poll', 'Создать опрос'),
)
group('Комната и модерация')
page(
  'details',
  'Информация о чате',
  () =>
    hero(
      avatar(chat(), 84),
      chat().name,
      chat().members ? chat().members + ' участников' : '@' + chat().id + ':matrix.org',
    ) +
    tiles([
      ['voiceCall', 'phone', 'Звонок'],
      ['mute', chat().mute ? 'bell-off' : 'bell', chat().mute ? 'Вкл. звук' : 'Без звука'],
      ['roomSearch', 'search', 'Поиск'],
    ]) +
    listRows([
      ['securityInfo', 'lock', 'Сквозное шифрование'],
      ['members', 'users', 'Участники'],
      ['invite', 'user-plus', 'Пригласить'],
      ['pinned', 'pin', 'Закреплённые'],
      ['threads', 'messages-square', 'Обсуждения'],
      ['roomSettings', 'settings', 'Настройки чата'],
      ['share', 'share-2', 'Поделиться'],
      ['media', 'image', 'Медиа и файлы'],
    ]) +
    gallery() +
    danger('leave', 'Покинуть чат'),
)
page(
  'members',
  'Участники',
  () => alt('invite', 'Пригласить', 'user-plus') + searchable('Имя или Matrix ID', persons('member')),
)
page(
  'member',
  'Участник',
  () =>
    profile(people[person]) +
    listRows([
      ['directTo:' + person, 'message-circle', 'Написать'],
      ['verify', 'shield-check', 'Проверить пользователя'],
      ['roles', 'user-cog', 'Изменить роль', state.role || 'Участник'],
      ['kick', 'user-minus', 'Исключить из комнаты'],
      ['block', 'ban', 'Заблокировать'],
      ['report', 'flag', 'Пожаловаться'],
    ]),
)
page(
  'profile',
  'Профиль пользователя',
  () =>
    profile(people[person]) +
    tiles([
      ['directTo:' + person, 'message-circle', 'Написать'],
      ['callTo:' + person, 'phone', 'Позвонить'],
      ['verify', 'shield-check', 'Проверить'],
    ]) +
    listRows([
      ['member', 'users', 'Участие в группе'],
      ['share', 'share-2', 'Поделиться'],
      ['block', 'ban', 'Заблокировать'],
    ]),
)
modal(
  'invite',
  'Пригласить людей',
  () => searchable('Имя или Matrix ID', persons('invitePerson')) + alt('share', 'Ссылка на комнату', 'link'),
)
modal(
  'share',
  'Поделиться',
  () =>
    box('https://matrix.to/#/!altai:matrix.org') +
    act('copyLink', 'Скопировать ссылку', 'copy') +
    alt('qr', 'Показать QR-код'),
)
settings('roomSettings', 'Управление комнатой', [
  ['roomEdit', 'pencil', 'Название и описание'],
  ['address', 'at-sign', 'Адрес комнаты'],
  ['members', 'users', 'Участники'],
  ['requests', 'mail', 'Заявки на вступление'],
  ['permissions', 'shield', 'Роли и права'],
  ['roomSecurity', 'lock', 'Доступ и история'],
  ['roomNotify', 'bell', 'Уведомления'],
  ['roomVoice', 'video', 'Звонки'],
  ['packs', 'sticker', 'Стикеры'],
  ['bridges', 'cable', 'Мосты и виджеты'],
  ['advanced', 'settings-2', 'Дополнительно'],
  ['report', 'flag', 'Пожаловаться на комнату'],
  ['leave', 'log-out', 'Покинуть комнату'],
])
modal(
  'roomEdit',
  'Редактирование',
  () =>
    input('Название', chat().name) +
    area('Описание', chat().description || 'Планируем летний поход') +
    act('saveRoom', 'Сохранить'),
)
modal(
  'address',
  'Адрес комнаты',
  () => input('Публичный адрес', chat().address || '#altai:matrix.org') + act('saveAddress', 'Сохранить'),
)
page('requests', 'Заявки', () =>
  state.requestDone
    ? note('Нет новых заявок')
    : profile(people[6]) +
      box('Хочу присоединиться к походу!') +
      act('approveRequest', 'Принять') +
      danger('denyRequest', 'Отклонить'),
)
page('permissions', 'Роли и права', () =>
  listRows([
    ['roles', 'user-cog', 'Назначить роль'],
    ['rights', 'shield', 'Права участников'],
    ['authorized', 'layers', 'Разрешённые пространства'],
  ]),
)
modal(
  'roles',
  'Роль пользователя',
  () =>
    profile(people[person]) +
    listRows(
      ['Участник', 'Модератор', 'Администратор'].map((t) => [
        'role:' + t,
        (state.role || 'Участник') === t ? 'check' : 'user',
        t,
      ]),
    ),
)
toggles('rights', 'Права участников', [
  ['send', 'Писать сообщения'],
  ['pin', 'Закреплять сообщения'],
  ['user-plus', 'Приглашать людей'],
  ['trash-2', 'Удалять чужие сообщения'],
])
toggles('authorized', 'Разрешённые пространства', [
  ['mountain', 'Путешествия'],
  ['briefcase', 'Работа'],
  ['users', 'Сообщества'],
])
toggles(
  'roomSecurity',
  'Доступ и история',
  [
    ['lock', 'Вход по приглашению'],
    ['hand', 'Разрешить заявки'],
    ['history', 'История до вступления'],
    ['globe', 'Показать в каталоге'],
  ],
  () => note('Шифрование включено. Отключить его в существующей комнате нельзя.'),
)
page('roomNotify', 'Уведомления чата', () =>
  listRows(
    ['Все сообщения', 'Только упоминания', 'Без звука'].map((t) => [
      'notify:' + t,
      (chat().notify || 'Все сообщения') === t ? 'circle-check' : 'circle',
      t,
    ]),
  ),
)
toggles('roomVoice', 'Звонки в комнате', [
  ['phone', 'Групповые звонки'],
  ['screen-share', 'Демонстрация экрана'],
])
toggles('bridges', 'Мосты и виджеты', [
  ['calendar-days', 'Общий календарь'],
  ['cable', 'Мост в IRC'],
  ['map', 'Карта маршрута'],
])
page(
  'advanced',
  'Дополнительно',
  () =>
    box('ID комнаты · !altai:matrix.org\nВерсия комнаты · 11') +
    alt('copyId', 'Скопировать ID') +
    danger('leave', 'Покинуть комнату'),
)
modal(
  'report',
  'Жалоба',
  () =>
    area('Что произошло?') +
    listRows([['toggle:blockReport', 'ban', 'Заблокировать отправителя']]) +
    act('reportSent', 'Отправить жалобу'),
)
for (const [id, title, what] of [
  ['leave', 'Покинуть чат', 'Доступ к новым сообщениям будет закрыт.'],
  ['kick', 'Исключить участника', 'Вернуться можно будет по приглашению.'],
  ['block', 'Заблокировать', 'Сообщения этого человека будут скрыты.'],
])
  modal(id, title, () => box(what) + danger('confirm:' + id, title))
group('Пространства')
page(
  'spaces',
  'Пространства',
  () =>
    listRows(
      spaceNames.flatMap((s, i) =>
        s ? [['spaceAt:' + i, ['mountain', 'briefcase', 'users'][i] || 'layers', s]] : [],
      ),
    ) +
    act('createSpace', 'Создать пространство', 'plus') +
    alt('join', 'Войти по ссылке'),
)
page(
  'space',
  'Пространство',
  () =>
    hero('layers', spaceNames[chosenSpace] || 'Пространство', 'Комнаты пространства') +
    rooms('chat', (c) => c.members && (c.space || 0) === chosenSpace) +
    listRows([
      ['addSpaceRoom', 'plus', 'Добавить комнату'],
      ['invite', 'user-plus', 'Пригласить людей'],
      ['spaceSettings', 'settings', 'Управление пространством'],
    ]),
)
modal(
  'createSpace',
  'Новое пространство',
  () =>
    input('Название', 'Друзья') +
    listRows([['toggle:spacePublic', 'globe', 'Открытое пространство']]) +
    act('newSpace', 'Создать'),
)
page(
  'addSpaceRoom',
  'Добавить комнату',
  () => alt('create', 'Новая комната') + rooms('move', (c) => c.members),
)
page(
  'spaceSettings',
  'Управление пространством',
  () =>
    input('Название', spaceNames[chosenSpace]) +
    act('renameSpace', 'Сохранить') +
    listRows([
      ['authorized', 'lock', 'Доступ'],
      ['permissions', 'shield', 'Права'],
      ['filters', 'list-filter', 'Фильтры'],
      ['leaveSpace', 'log-out', 'Покинуть пространство'],
    ]),
)
group('Звонки')
page(
  'calls',
  'Звонки',
  () =>
    act('startCall', 'Новый звонок', 'phone') +
    label('Недавние') +
    listRows(
      people
        .slice(0, 6)
        .map((p, i) => [
          'callTo:' + i,
          avatar(p, 42),
          p.name,
          ['Входящий · 12:45', 'Пропущен · Вчера', 'Исходящий · Вчера'][i % 3],
        ]),
    ),
)
page('startCall', 'Кому позвонить?', () => searchable('Поиск контактов', persons('callTo')))
page(
  'incoming',
  'Входящий звонок',
  () =>
    profile(people[0]) +
    note('Демонстрация входящего вызова') +
    act('callTo:0', 'Ответить', 'phone') +
    danger('hang', 'Отклонить'),
  'call',
)
function call(video) {
  const group = chat().members && state.caller === undefined
  const persons = group ? [people[0], people[1], people[2], me] : [people[state.caller] || chat(), me]
  return (
    '<div class="center sub">Демо · <span id="timer">00:00</span></div>' +
    (video || group
      ? '<div class="callgrid">' +
        persons
          .map(
            (p) =>
              '<div class="person">' +
              (state.camOff && p === me ? icon('video-off') : avatar(p, 68)) +
              esc(p.name) +
              '</div>',
          )
          .join('') +
        '</div>'
      : hero(avatar(persons[0], 112), persons[0].name, 'Аудиозвонок')) +
    (state.shareOn ? note('Идёт демонстрация экрана') : '') +
    '<div class="avatarRow">' +
    btn(
      'toggle:micOff',
      state.micOff ? 'mic-off' : 'mic',
      'Микрофон',
      'round ' + (state.micOff ? 'off' : ''),
    ) +
    btn(
      'camera',
      video && !state.camOff ? 'video' : 'video-off',
      'Камера',
      'round ' + (state.camOff ? 'off' : ''),
    ) +
    btn('toggle:shareOn', 'screen-share', 'Экран', 'round ' + (state.shareOn ? 'off' : '')) +
    btn('callPeople', 'users', 'Участники', 'round') +
    btn('hang', 'phone-off', 'Завершить', 'round hang') +
    '</div>' +
    note('Камера, экран и микрофон устройства не используются.')
  )
}
page('voiceCall', 'Аудиозвонок', () => call(false), 'call')
page('videoCall', 'Видеозвонок', () => call(true), 'call')
page('callPeople', 'Участники звонка', () => persons('invitePerson') + alt('share', 'Поделиться ссылкой'))
modal(
  'ended',
  'Звонок завершён',
  () =>
    hero('phone-off', 'Звонок завершён', 'Демонстрация') +
    act('voiceCall', 'Перезвонить') +
    alt('close', 'Закрыть'),
)
group('Вход и аккаунты')
modal(
  'welcome',
  'Добро пожаловать',
  () =>
    hero('messages-square', 'Federra', 'Общайтесь через Matrix на любом устройстве') +
    act('login', 'Войти') +
    alt('register', 'Создать аккаунт') +
    alt('qr', 'Войти по QR-коду', 'qr-code'),
)
modal(
  'login',
  'Вход в Matrix',
  () =>
    authNotice() +
    input('Matrix ID', '@misha:matrix.org') +
    input('Демо-пароль', '12345678', 'demo', 'password') +
    act('loginDemo', 'Войти') +
    alt('sso', 'Вход через организацию') +
    alt('server', 'Сервер · ' + (state.server || 'matrix.org')) +
    alt('forgot', 'Забыли пароль?'),
)
modal(
  'server',
  'Домашний сервер',
  () => input('Домен сервера', state.server || 'matrix.org') + act('saveServer', 'Продолжить'),
)
modal(
  'register',
  'Регистрация',
  () =>
    authNotice() +
    input('Имя пользователя', 'putnik') +
    input('Почта', 'user@example.org', 'mail') +
    input('Демо-пароль', 'demo12345', 'demo', 'password') +
    act('email', 'Создать аккаунт'),
)
modal(
  'sso',
  'Вход через организацию',
  () =>
    hero('globe', 'Подтверждение входа', 'Пример разрешений OIDC') +
    box('Federra запрашивает доступ к профилю и сообщениям тестового аккаунта.') +
    act('verify', 'Разрешить') +
    alt('login', 'Отмена'),
)
modal(
  'forgot',
  'Сброс пароля',
  () => authNotice() + input('Почта', 'user@example.org') + act('email', 'Получить ссылку'),
)
modal(
  'email',
  'Подтверждение почты',
  () =>
    hero('mail', 'Проверьте почту', 'В деморежиме письмо не отправляется') +
    act('login', 'Почта подтверждена') +
    alt('resend', 'Отправить ещё раз'),
)
modal(
  'qr',
  'Связать устройство',
  () =>
    '<div class="qr">' +
    icon('qr-code') +
    '</div>' +
    note('Макет QR-кода. Сканирование имитируется.') +
    act('verify', 'Имитировать сканирование'),
)
page('accounts', 'Аккаунты', () =>
  listRows([
    ['switch:0', avatar(me, 44), me.name, '@misha:matrix.org'],
    ['switch:1', 'briefcase', 'Рабочий аккаунт', '@m.orlov:example.org'],
    ['login', 'plus', 'Добавить аккаунт'],
    ['accountLimit', 'info', 'Лимит аккаунтов'],
  ]),
)
modal(
  'accountLimit',
  'Лимит аккаунтов',
  () =>
    note('Пример состояния при достижении лимита. Выйдите из одного аккаунта, чтобы добавить новый.') +
    act('accounts', 'Управлять аккаунтами'),
)
modal(
  'permalink',
  'Открыть ссылку',
  () =>
    box('matrix.to/#/!altai:matrix.org') +
    listRows([
      ['chat:0', 'user', 'Открыть в личном аккаунте'],
      ['preview', 'briefcase', 'Открыть в рабочем аккаунте'],
    ]),
)
modal(
  'logout',
  'Выйти из аккаунта?',
  () =>
    note('Проверьте резервную копию ключей перед выходом.') +
    alt('backup', 'Проверить копию') +
    danger('welcome', 'Выйти'),
)
group('Безопасность')
page('security', 'Безопасность', () =>
  listRows([
    ['sessions', 'monitor-smartphone', 'Устройства'],
    ['backup', 'key-round', 'Резервная копия'],
    ['verify', 'shield-check', 'Проверить сессию'],
    ['qr', 'qr-code', 'Связать устройство'],
    ['appLock', 'lock', 'Блокировка приложения'],
    ['password', 'key-round', 'Сменить пароль'],
    ['blocked', 'ban', 'Заблокированные'],
    ['resetKeys', 'rotate-ccw', 'Сбросить идентификацию'],
  ]),
)
modal(
  'verify',
  'Проверка сессии',
  () =>
    hero(
      'shield-check',
      'Это ваше устройство?',
      'Откройте Element на другом устройстве, которому вы доверяете.',
    ) +
    act('compare', 'Сравнить эмодзи') +
    alt('recover', 'Использовать ключ восстановления'),
)
modal(
  'compare',
  'Сравнение эмодзи',
  () =>
    note('Проверьте, что символы и порядок совпадают на обоих устройствах.') +
    '<div class="avatarRow" style="font-size:30px">🐶 🌳 ✈️ 🐟 🎧 🌵 ⚽</div>' +
    act('verified', 'Совпадают') +
    danger('mismatch', 'Не совпадают'),
)
modal(
  'verified',
  'Проверка завершена',
  () =>
    hero('shield-check', 'Устройство проверено', 'Демонстрация успешной проверки') + act('close', 'К чатам'),
)
modal(
  'mismatch',
  'Проверка остановлена',
  () =>
    hero('shield-alert', 'Символы не совпали', 'В этом примере сессия осталась непроверенной.') +
    act('verify', 'Повторить проверку') +
    alt('sessions', 'Просмотреть устройства'),
)
page(
  'sessions',
  'Устройства',
  () =>
    label('Это устройство') +
    line('thisDevice', 'laptop', 'MacBook Pro', 'Сейчас · Москва') +
    label('Другие сессии') +
    (state.revoked
      ? note('Других сессий нет')
      : line('session', 'smartphone', 'iPhone 16', 'Вчера · 21:14')) +
    act('qr', 'Связать устройство'),
)
modal(
  'session',
  'Сведения об устройстве',
  () =>
    hero('smartphone', 'iPhone 16', 'Сессия DEMO42 · Вчера в 21:14') +
    act('verify', 'Проверить') +
    danger('revoke', 'Завершить сессию'),
)
modal(
  'remoteLogout',
  'Сессия завершена',
  () =>
    hero('log-out', 'Вы вышли на другом устройстве', 'Войдите снова, чтобы продолжить.') +
    act('login', 'Войти заново'),
)
page(
  'backup',
  'Резервная копия',
  () =>
    hero(
      'key-round',
      state.backup ? 'Копия создана' : 'Сохраните доступ к истории',
      'Демонстрация резервирования ключей',
    ) +
    act('recoveryKey', 'Настроить копию') +
    alt('recover', 'Восстановить историю') +
    danger('resetKeys', 'Сбросить ключи'),
)
modal(
  'recoveryKey',
  'Ключ восстановления',
  () =>
    note('Вымышленный ключ для прототипа') +
    box('DEMO-ONLY-1234-5678') +
    act('savedKey', 'Я сохранил ключ') +
    alt('copyKey', 'Скопировать'),
)
modal(
  'recover',
  'Восстановить историю',
  () => authNotice() + input('Тестовый ключ', 'DEMO-ONLY-1234-5678') + act('restoreKey', 'Восстановить'),
)
modal(
  'resetKeys',
  'Сброс идентификации',
  () =>
    box(
      'В реальном приложении можно потерять доступ к зашифрованной истории. Здесь меняется только состояние макета.',
    ) + danger('resetDemo', 'Подтвердить сброс'),
)
modal(
  'securityInfo',
  'Шифрование',
  () =>
    hero('shield-check', 'Сквозное шифрование', 'В этой демонстрации содержимое не отправляется в сеть.') +
    act('verify', 'Проверить устройство') +
    alt('backup', 'Ключи и восстановление'),
)
modal(
  'sendFailed',
  'Не удалось отправить',
  () =>
    hero('shield-alert', 'Непроверенное устройство', 'Получатель начал новую сессию.') +
    act('verify', 'Проверить') +
    alt('close', 'Оставить в черновиках'),
)
modal(
  'appLock',
  'Блокировка приложения',
  () =>
    listRows([['toggle:biometry', 'fingerprint', 'Face ID / Touch ID']]) +
    input('Демо-код из четырёх цифр', '1234', 'pin', 'password') +
    act('lockDemo', 'Заблокировать'),
)
modal(
  'locked',
  'Приложение заблокировано',
  () =>
    hero('lock', 'Введите код', 'Демо-код по умолчанию — 1234') +
    input('Код', '', 'pin', 'password') +
    act('unlock', 'Открыть'),
)
modal(
  'password',
  'Смена пароля',
  () =>
    authNotice() +
    input('Текущий демо-пароль', '', 'old', 'password') +
    input('Новый демо-пароль', '', 'value', 'password') +
    act('changePassword', 'Изменить'),
)
page('blocked', 'Заблокированные', () =>
  state.blocked === undefined
    ? note('Список пуст')
    : profile(people[state.blocked]) + act('unblock', 'Разблокировать'),
)
group('Настройки')
page(
  'settings',
  'Настройки',
  () =>
    profile(me) +
    alt('editProfile', 'Изменить профиль', 'pencil') +
    listRows([
      ['account', 'user', 'Учётная запись'],
      ['accounts', 'users', 'Аккаунты'],
      ['security', 'shield-check', 'Безопасность и устройства'],
      ['privacy', 'lock', 'Конфиденциальность'],
      ['moderation', 'shield', 'Модерация и безопасность'],
      ['notifications', 'bell', 'Уведомления'],
      ['appearance', 'palette', 'Оформление'],
      ['filters', 'list-filter', 'Папки и фильтры'],
      ['preferences', 'sliders-horizontal', 'Поведение чата'],
      ['audio', 'headphones', 'Голос и видео'],
      ['storage', 'database', 'Данные и память'],
      ['language', 'languages', 'Язык', state.language || 'Русский'],
      ['shortcuts', 'keyboard', 'Горячие клавиши'],
      ['labs', 'flask-conical', 'Эксперименты'],
      ['help', 'circle-help', 'Помощь'],
      ['logout', 'log-out', 'Выйти'],
    ]),
)
modal(
  'editProfile',
  'Мой профиль',
  () =>
    profile(me) +
    input('Имя', me.name) +
    area('О себе', me.bio || 'В пути') +
    act('saveProfile', 'Сохранить'),
)
toggles('privacy', 'Конфиденциальность', [
  ['eye', 'Отчёты о прочтении'],
  ['pencil', 'Показывать набор текста'],
  ['globe', 'Предпросмотр ссылок'],
  ['image', 'Показывать медиа незнакомцев'],
  ['mail', 'Приглашения от незнакомцев'],
  ['shield', 'Фильтровать спам'],
])
toggles(
  'notifications',
  'Уведомления',
  [
    ['bell', 'Push-уведомления'],
    ['volume-2', 'Звук сообщений'],
    ['at-sign', 'Упоминания'],
    ['message-circle', 'Личные сообщения'],
    ['users', 'Группы'],
    ['eye', 'Текст сообщения на экране'],
    ['phone', 'Входящие звонки'],
  ],
  () => alt('push', 'Проверить уведомления'),
)
modal(
  'push',
  'Разрешить уведомления?',
  () =>
    hero('bell', 'Новые сообщения', 'Демонстрация системного запроса') +
    act('allow', 'Разрешить') +
    alt('deny', 'Не сейчас'),
)
page(
  'appearance',
  'Оформление',
  () =>
    tiles([
      ['light', 'sun', 'Светлая'],
      ['dark', 'moon', 'Тёмная'],
      ['auto', 'monitor', 'Системная'],
    ]) +
    label('Размер текста') +
    '<input type="range" min="13" max="22" aria-label="Размер текста" id="font" value="' +
    (state.font || 15) +
    '"><div class="box" style="font-size:var(--message,15px)">Увидимся в горах! 🏔️</div>' +
    label('Фон переписки') +
    tiles([
      ['wall:blue', 'cloud', 'Небо'],
      ['wall:green', 'trees', 'Лес'],
      ['wall:sand', 'sun', 'Песок'],
    ]) +
    line('toggle:plain', 'wallpaper', 'Убрать узор'),
)
toggles('filters', 'Папки и фильтры', [
  ['star', 'Важные'],
  ['users', 'Группы'],
  ['user', 'Личные'],
  ['layers', 'По пространствам'],
  ['inbox', 'Непрочитанные сверху'],
])
toggles('preferences', 'Поведение чата', [
  ['send', 'Enter отправляет сообщение'],
  ['smile', 'Предлагать эмодзи'],
  ['accessibility', 'Уменьшить движение'],
  ['image', 'Анимация GIF'],
])
toggles(
  'audio',
  'Голос и видео',
  [
    ['mic', 'Подавление шума'],
    ['headphones', 'Подавление эха'],
    ['video', 'HD-видео'],
    ['camera', 'Размывать фон'],
  ],
  () => alt('videoCall', 'Тестовый звонок'),
)
page(
  'storage',
  'Данные и память',
  () =>
    hero('hard-drive', state.cleared ? '0 МБ' : '428 МБ', 'Демонстрационный кэш') +
    listRows([
      ['quality', 'image', 'Качество загрузки'],
      ['geoSettings', 'map-pin', 'Геопозиция'],
      ['toggle:autoPhoto', 'image', 'Автозагрузка фото'],
      ['toggle:autoFiles', 'file', 'Автозагрузка файлов'],
    ]) +
    alt('clear', 'Очистить кэш'),
)
page(
  'language',
  'Язык',
  () =>
    note('Демонстрация выбора. Тексты прототипа на русском.') +
    listRows(
      ['Русский', 'English', 'Deutsch', 'Français'].map((t) => [
        'lang:' + t,
        (state.language || 'Русский') === t ? 'check' : 'globe',
        t,
      ]),
    ),
)
modal('shortcuts', 'Горячие клавиши', () =>
  box(
    'Enter — отправить\nShift + Enter — новая строка\nEsc — назад\n⌘ / Ctrl + K — поиск\n⌘ / Ctrl + M — карта экранов',
  ),
)
toggles('labs', 'Эксперименты', [
  ['flask-conical', 'Предпросмотр новых функций'],
  ['message-square', 'Сводки обсуждений'],
])
settings('help', 'Помощь', [
  ['bug', 'bug', 'Сообщить о проблеме'],
  ['logs', 'scroll-text', 'Журнал'],
  ['legal', 'scroll-text', 'Правовая информация'],
  ['developer', 'code-xml', 'Для разработчиков'],
  ['about', 'info', 'О приложении'],
])
modal(
  'bug',
  'Сообщить о проблеме',
  () =>
    area('Что произошло?') +
    line('toggle:logs', 'file-text', 'Приложить деможурнал') +
    act('reportSent', 'Отправить'),
)
modal(
  'logs',
  'Журнал',
  () =>
    box('14:20 · Demo started\n14:21 · Rooms loaded\n14:38 · Local message added') +
    alt('bug', 'Сообщить о проблеме'),
)
modal(
  'about',
  'О приложении',
  () =>
    hero('messages-square', 'Federra', 'Интерактивный прототип · Matrix') +
    note('Данные вымышлены. Отправка сообщений, шифрование, звонки и вход имитируются локально.'),
)
group('Состояния приложения')
modal(
  'offline',
  'Нет сети',
  () =>
    hero('wifi-off', 'Ожидание сети', 'В деморежиме сообщения получат значок часов.') +
    act('offlineOn', 'Открыть без сети') +
    alt('online', 'Восстановить связь'),
)
modal(
  'loading',
  'Синхронизация',
  () =>
    hero('refresh-cw', 'Загружаем чаты…', 'Первичная синхронизация') +
    '<progress style="width:100%"></progress>' +
    act('close', 'Завершить загрузку') +
    alt('offline', 'Ошибка сети'),
)
modal(
  'empty',
  'Пока нет чатов',
  () =>
    hero('messages-square', 'Начните общение', 'Найдите собеседника или присоединитесь к комнате.') +
    act('new', 'Написать') +
    alt('directory', 'Найти комнату'),
)
modal(
  'noKeys',
  'Нет ключей',
  () =>
    hero('lock', 'Не удалось расшифровать сообщение', 'На этом устройстве пока нет ключей.') +
    act('recover', 'Восстановить ключи') +
    alt('verify', 'Проверить сессию'),
)
group('Настройка аккаунта')
modal(
  'analytics',
  'Анонимная статистика',
  () =>
    hero('chart-column', 'Помочь улучшить Element?', 'Демонстрация запроса согласия. Данные не собираются.') +
    act('analyticsYes', 'Разрешить') +
    alt('analyticsNo', 'Пропустить'),
)
page(
  'account',
  'Учётная запись',
  () =>
    profile(me) +
    listRows([
      ['editProfile', 'pencil', 'Изменить профиль'],
      ['password', 'key-round', 'Сменить пароль'],
      ['emails', 'mail', 'Адреса электронной почты'],
      ['analytics', 'chart-column', 'Статистика использования'],
      ['deactivate', 'user-x', 'Деактивировать аккаунт'],
    ]),
)
modal(
  'emails',
  'Адреса электронной почты',
  () => input('Адрес', 'user@example.org') + act('email', 'Подтвердить адрес'),
)
modal(
  'deactivate',
  'Деактивация аккаунта',
  () =>
    note('Демо. Настоящий аккаунт и его данные не изменятся.') +
    box('При деактивации закрывается доступ к аккаунту и его комнатам.') +
    line('toggle:erase', 'trash-2', 'Удалить профиль') +
    danger('deactivateConfirm', 'Продолжить'),
)
modal(
  'deactivateConfirm',
  'Подтверждение деактивации',
  () => input('Введите УДАЛИТЬ') + danger('deactivateDemo', 'Деактивировать демоаккаунт'),
)
page(
  'legal',
  'Правовая информация',
  () =>
    box(
      'Интерактивный макет для согласования. Никакие данные не передаются в Matrix. Отметки согласования и текст комментариев сохраняются в браузере.',
    ) +
    box(
      'Иконки Lucide · ISC\nФотографии Unsplash и Random User\nПример интерфейса, без юридических условий релизной версии.',
    ),
)
toggles(
  'developer',
  'Для разработчиков',
  [
    ['code-xml', 'Показывать ID событий'],
    ['scroll-text', 'Подробный журнал'],
    ['wifi-off', 'Имитировать сбои сети'],
  ],
  () => alt('logs', 'Открыть журнал'),
)
toggles(
  'geoSettings',
  'Передача геопозиции',
  [
    ['map-pin', 'Разрешить выбор точки'],
    ['navigation', 'Точное местоположение'],
  ],
  () => note('Браузер не запрашивает доступ к геопозиции.'),
)
page('quality', 'Качество загрузки', () =>
  listRows(
    ['Экономия трафика', 'Оптимальное', 'Оригинал'].map((t) => [
      'qualitySet:' + t,
      (state.quality || 'Оптимальное') === t ? 'check' : 'image',
      t,
    ]),
  ),
)
settings('moderation', 'Модерация и безопасность', [
  ['blocked', 'ban', 'Заблокированные пользователи'],
  ['inviteRules', 'mail', 'Правила приглашений'],
  ['toggle:spam', 'shield', 'Защита от спама'],
  ['toggle:blurMedia', 'image', 'Скрывать подозрительные медиа'],
])
toggles('inviteRules', 'Правила приглашений', [
  ['user-check', 'Только от контактов'],
  ['globe', 'Разрешить другие серверы'],
  ['users', 'От участников общих комнат'],
])
modal(
  'leaveSpace',
  'Покинуть пространство?',
  () =>
    hero('layers', spaceNames[chosenSpace] || 'Пространство', 'Выберите, сохранить ли участие в комнатах.') +
    line('toggle:leaveAll', 'log-out', 'Также выйти из комнат') +
    danger('spaceLeft', 'Покинуть пространство'),
)
modal(
  'recordDemo',
  'Голосовое сообщение',
  () =>
    hero('mic', 'Запись голосового сообщения', 'Сценарий без доступа к микрофону') +
    act('record', 'Начать запись'),
)
modal(
  'event',
  'Данные события',
  () =>
    box(
      JSON.stringify(
        {
          type: 'm.room.message',
          event_id: '$demo' + activePost,
          sender: '@' + (people[post().from] || me).id + ':matrix.org',
          content: { body: content(post()) },
        },
        null,
        2,
      ),
    ) + alt('copy', 'Скопировать текст'),
)
modal(
  'thisDevice',
  'Текущее устройство',
  () =>
    hero('laptop', 'MacBook Pro', 'Сеанс DEMO01 · Сейчас') +
    act('securityInfo', 'Проверить шифрование') +
    danger('logout', 'Выйти'),
)
