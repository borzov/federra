'use strict'
const $ = selector => document.querySelector(selector)
const screenView = $('#screen')
const scenario = $('select')
const narrow = matchMedia('(max-width:710px)')
const icon = name => `<svg aria-hidden="true" viewBox="0 0 24 24">${icons[name]}</svg>`
const image = key => window.embeddedImages?.[key] || 'img/' + key + '.jpg'
const safe = value => String(value).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;')
const avatar = pic => pic === 'compass'
  ? `<span class="avatar color">${icon('compass')}</span>`
  : `<span class="avatar" style="background-image:url('${image(pic)}')"></span>`
const btn = (key, label, glyph) => `<button class="icon" data-go="${key}" aria-label="${label}" title="${label}">${icon(glyph)}</button>`
const action = (key, label, glyph, style='') => `<button data-go="${key}" class="action ${style}">${icon(glyph)}${label}</button>`
const badge = n => n ? `<span class="count">${n}</span>` : ''
const lights = '<span class="lights"><i></i><i></i><i></i></span>'
const statusBar = '<div class="statusbar">9:41<svg viewBox="0 0 61 14"><path d="M0 12V9h3v3zm4 0V7h3v5zm4 0V5h3v7zm4 0V2h3v10zM18 5q8-8 16 0l-2 2q-6-6-12 0zm3 3q5-5 10 0l-2 2q-3-3-6 0zm3 3q2-2 4 0l-2 2z"/><rect x="38" y="2" width="21" height="10" rx="3" stroke="currentColor" fill="none"/><rect x="40" y="4" width="17" height="6" rx="1"/><path d="M60 5h1v4h-1z"/></svg></div>'

function room(name, pic, summary, time, unread=0, group=false) {
  return {name,pic,summary,time,unread,group,draft:'',messages:[[summary]]}
}
function account(id, name, mxid, pic, rooms, muted=false) {
  return {id,name,mxid,pic,rooms,muted,selected:0,tab:0,query:'',expired:false}
}
function samples() {
  const trip = room('Июль в Альпах','peak','Отлично, беру билеты!', '14:32',0,true)
  trip.messages = [
    ['Давайте встретимся в субботу у вокзала в Церматте?','Анна Рид',44,'14:23'],
    ['Да! А куда пойдём в первый день?',null,null,'14:24'],
    ['К озеру. Вот вид с тропы в прошлом июле.','Леонид Белов',32,'14:26','lake'],
    ['Тогда выезжаем в 9 утра. Всем удобно?','Анна Рид',44,'14:31'],
    [trip.summary,null,null,'14:32']
  ]
  const shared = () => {
    const club = room('Дизайн-клуб','camp','Майя: До встречи в пятницу!', '12:48',0,true)
    club.messages = [
      ['В пятницу в шесть встречаемся в студии. Кто будет?','Майя Ким',12,'12:32'],
      ['Мы с Анной придём, захватим образцы.','Леонид Белов',32,'12:39'],
      ['До встречи в пятницу!','Майя Ким',12,'12:48']
    ]
    return club
  }
  const personal = account('home','Личный','@sasha:matrix.org',28,[
    trip, room('Анна Рид',44,'Фотографии пришлю вечером','14:25',2),
    room('Семья','pine','Мама: Кто приедет к ужину?', '14:06',1,true),
    room('Леонид Белов',32,'Забронировал столик','13:49'), shared(),
    room('Майя Ким',12,'Отлично, спасибо!', 'Вчера'),
    room('Нора Ли',33,'До завтра!', 'Вчера'), room('Книжный клуб','trail','Начнём с первой главы?', 'Вт',0,true)
  ])
  const work = account('work','Работа','@s.kim:studio.example',12,[
    room('Дизайн-студия','trail','Антон: Готово, можно смотреть','14:34',0,true),
    room('Марк Левин',46,'Зайду после встречи','14:28',4),
    room('Команда продукта','pine','Уточним сроки в четверг','13:57',8,true),
    shared(),room('Вера Миронова',65,'Жду ваши комментарии', 'Вчера')
  ])
  work.rooms[0].messages = [
    ['Саша, покажем заказчику оба варианта?','Антон Громов',75,'14:06'],
    ['Да, сначала светлую тему.',null,null,'14:10'],
    ['Добавила обложку в презентацию.','Вера Миронова',65,'14:18','trail'],
    ['Готово, можно смотреть.','Антон Громов',75,'14:34']
  ]
  personal.rooms[4].draft='Я принесу кофе'
  work.rooms[3].draft='От студии будет три человека'
  const club = account('club','Сообщество','@kim:club.example','compass',[
    room('Походы выходного дня','pine','Где собираемся в этот раз?', 'Ср',0,true),
    room('Катя Орлова',68,'Отправила координаты', 'Вт'),
    room('Маршруты','peak','Карта обновлена', 'Пн',0,true)
  ],true)
  return [personal,work,club]
}
let ios = location.hash ? location.hash === '#ios' : narrow.matches
let accounts, active, panel, target, calling, notice, inChat, serial, timer, hold
const total = a => a.rooms.reduce((n,r) => n+r.unread,0)
const otherCount = () => accounts.reduce((n,a) => n+(a===active || a.muted || a.expired ? 0 : total(a)),0)
function announce(text) {
  clearTimeout(timer)
  $('#status').textContent = text
  timer = setTimeout(()=>$('#status').textContent='',1900)
}
function reset(mode='picker') {
  accounts = samples()
  serial = 1
  active = accounts[0]
  target = accounts[1]
  inChat = false
  calling = mode==='call'
  notice = mode==='notice'
  target.expired = mode==='expired'
  panel = ['list','notice'].includes(mode) ? '' : ['add','manage'].includes(mode) ? mode : 'picker'
  announce('')
  render()
}
function chatRows() {
  const list = active.rooms.map((r,i)=>{
    if (!r.name.toLowerCase().includes(active.query.trim().toLowerCase())) return ''
    if ([false,r.group,!r.group,!r.unread][active.tab]) return ''
    const selected = !ios && !narrow.matches && i===active.selected
    return `<button class="row ${selected?'active':''}" data-go="chat:${i}">
      ${avatar(r.pic)}<span class="copy"><b>${r.name}</b><small>${r.draft?'<span class="draft">Черновик</span> · '+safe(r.draft):safe(r.summary)}</small></span>
      <span class="end"><time>${r.time}</time>${badge(r.unread)}</span></button>`
  }).join('')
  return list || '<p class="empty">Чаты не найдены</p>'
}
function sidebar() {
  const thumb = avatar(active.pic)
  const count = badge(otherCount())
  const name = safe(active.name)
  const top = ios ? `<h1>Чаты</h1><button data-go="picker" aria-label="Сменить аккаунт, ${name}">${thumb}${count}</button>` : lights+'<h1>Чаты</h1>'
  const foot = ios ? `<div class="mobiletabs"><button data-go="chats">${icon('messages-square')}Чаты</button>
    <button data-go="manage" id="settings">${thumb}Настройки${count}</button></div>`
    : `<div class="foot"><button class="row" data-go="picker" aria-label="Сменить аккаунт, ${name}">${thumb}
      <span class="copy"><b>${name}</b><small>${active.mxid}</small></span>${count}${icon('chevron-down')}</button>
      ${btn('manage','Управление аккаунтами','settings')}</div>`
  return `<aside><div class="top">${top}</div>
    <label class="search">${icon('search')}<input type="search" aria-label="Поиск чатов" placeholder="Поиск чатов" value="${safe(active.query)}"></label>
    <div class="tabs">${['Все','Личные','Группы','Новые'].map((tab,i)=>`<button data-go="tab:${i}" class="${active.tab===i?'chosen':''}">${tab}</button>`).join('')}</div>
    <div class="rooms">${chatRows()}</div>${foot}</aside>`
}
function chat() {
  const r = active.rooms[active.selected]
  const messages = r.messages.map(([text,author=r.name,pic=r.pic,time=r.time,photo])=>
    `<div class="line ${author?'':'mine'}">${author?avatar(pic):''}<div class="bubble ${photo?'photo':''}">
    ${author && r.group?`<b>${author}</b>`:''}${photo?`<img alt="Пейзаж" src="${image(photo)}">`:''}
    <p>${safe(text)}<time>${time} ${author?'':icon('check-check')}</time></p></div></div>`).join('')
  return `<article><div class="top">${ios||narrow.matches?btn('chats','К чатам','arrow-left'):''}${avatar(r.pic)}
    <div class="copy"><b>${r.name} ${icon('lock')}</b><small>${safe(active.name)} · ${r.group?'8 участников':'в сети'}</small></div>
    ${btn('call','Демонстрация звонка','phone')}
    ${ios||narrow.matches?`<button class="quick" data-go="picker" aria-label="Сменить аккаунт, ${safe(active.name)}">${avatar(active.pic)}</button>`:''}</div>
    <div class="flow"><div class="date">Сегодня</div>${messages}</div>
    <div class="compose"><input aria-label="Сообщение" id="draft" placeholder="Сообщение" value="${safe(r.draft)}">
    <button data-go="send" aria-label="Отправить в макете" ${r.draft.trim()?'':'disabled'}>${icon('send-horizontal')}</button></div></article>`
}
function profileRow(a,edit=false) {
  const current = active===a
  const mark = a.expired?icon('shield-alert'):a.muted?'<span class="silent" aria-label="Уведомления выключены" title="Уведомления выключены">'+icon('bell-off')+'</span>':badge(total(a))
  return `<button class="row account ${current && !edit?'selected':''}" data-go="${edit?'edit':'switch'}:${a.id}" ${current?'aria-current="true"':''}>
    ${avatar(a.pic)}<span class="copy"><b>${safe(a.name)}</b><small>${a.mxid}</small>
    ${a.expired?'<small class="error">Войти снова</small>':''}</span>
    ${current?icon('check'):mark}</button>`
}
function content() {
  const name = safe(target.name)
  const person = `<div class="hero">${avatar(target.pic)}</div><strong>${name}</strong><p class="hint">${target.mxid}</p>`
  switch (panel) {
    case 'picker':
      return ['Аккаунты',accounts.map(a=>profileRow(a)).join('')+'<hr>'+
        action('add','Добавить аккаунт','plus','accent')+action('manage','Управление аккаунтами','settings')]
    case 'manage':
      return ['Аккаунты',accounts.map((a,i)=>`<div class="order">${profileRow(a,true)}
        <button class="icon" data-go="up:${a.id}" aria-label="Выше" ${i?'':'disabled'}>${icon('chevron-right')}</button>
        <button class="icon" data-go="down:${a.id}" aria-label="Ниже" ${i===accounts.length-1?'disabled':''}>${icon('chevron-right')}</button></div>`).join('')+
        '<hr>'+action('add','Добавить аккаунт','user-plus','accent')+'<p>Выберите профиль, чтобы изменить название и уведомления. Стрелки меняют порядок аккаунтов.</p>']
    case 'edit':
      return ['Профиль',person+`<label>Название на этом устройстве<input class="entry" id="alias" maxlength="42" value="${name}"></label>
        <button class="toggle" role="switch" aria-checked="${!target.muted}" data-go="toggle">Уведомления<span class="knob"></span></button>
        <button class="primary" data-go="save">Сохранить</button><hr>`+
        (accounts.length>1?action('leave','Выйти из аккаунта','log-out','danger'):'<p>Это последний аккаунт в макете.</p>'),'manage']
    case 'leave':
      return ['Выйти из аккаунта?',person+'<p>Локальные данные этого профиля будут удалены с устройства. Остальные аккаунты останутся. Проверьте резервную копию ключей.</p><button class="primary danger" data-go="remove">Выйти</button><button class="action" data-go="back">Отмена</button>','edit']
    case 'add':
      return ['Добавить аккаунт',`<div class="hero">${avatar(68)}</div><strong>Новый профиль</strong>
        <p class="hint">@demo${serial}:example.org</p>
        <p>В макете используется вымышленный аккаунт. Пароль и ключ восстановления не нужны.</p>
        <button class="primary" data-go="connect">Войти в деморежиме</button>
        <button class="action" data-go="close">Отмена</button>`]
    case 'expired':
      return ['Сессия истекла',person+'<p>Войдите снова, чтобы продолжить. Текущий аккаунт останется открытым до завершения входа.</p><button class="primary" data-go="renew">Войти в деморежиме</button><button class="action" data-go="close">Отмена</button>']
    case 'blocked':
      return ['Идёт звонок',person+'<p>Чтобы сменить аккаунт, сначала завершите звонок. При отмене разговор продолжится.</p><button class="primary danger" data-go="finish-switch">Завершить и переключиться</button><button class="action" data-go="close">Остаться на линии</button>']
    case 'notice':
      return ['Открыть сообщение?',person+'<p>Переключиться в этот профиль и открыть чат «Дизайн-клуб»?</p><button class="primary" data-go="open-notice">Открыть чат</button><button class="action" data-go="close">Отмена</button>']
  }
}
function overlay() {
  const [title,body,back] = content()
  return `<div class="layer ${panel}">
    <div class="dismiss" data-go="close"></div>
    <section class="sheet" role="dialog" aria-modal="true" aria-label="${title}">
      <div class="grip"></div>
      ${back?`<button class="back" data-go="back" aria-label="Назад">${icon('arrow-left')}</button>`:''}
      <h2>${title}</h2>
      ${panel!=='picker'||ios?`<button class="close" data-go="close" aria-label="Закрыть">${icon('x')}</button>`:''}
      ${body}</section></div>`
}
function render() {
  clearTimeout(hold)
  document.body.classList.toggle('ios',ios)
  document.body.classList.toggle('inchat',inChat)
  $('nav button').setAttribute('aria-pressed',!ios)
  $('[data-go=ios]').setAttribute('aria-pressed',ios)
  $('[data-go=theme]').innerHTML=icon(document.body.classList.contains('dark')?'sun':'moon')
  scenario.value = calling?'call':notice?'notice':panel==='expired'||(panel==='picker'&&accounts.some(a=>a.expired))?'expired':
    panel==='picker'?'picker':panel==='add'?'add':panel?'manage':'list'
  const callBar = calling ? `<div class="call">${icon('phone')} ${safe(active.name)} · 03:24<button data-go="hangup">Завершить</button></div>` : ''
  const banner = notice && !panel ? `<div class="notice"><button class="row" data-go="notice">
    ${avatar('camp')}<span class="copy"><small>Federra · Работа</small><b>Дизайн-клуб</b><span>Майя: До встречи в пятницу!</span></span></button>
    <button class="close" data-go="dismiss" aria-label="Скрыть уведомление">${icon('x')}</button></div>` : ''
  screenView.innerHTML = (ios?statusBar:'')+`<div class="workspace" ${panel?'inert':''}>${sidebar()}${ios&&!inChat?'':chat()}</div>`+banner+(panel?overlay():'')
  if(calling) {
    $('.workspace').insertAdjacentHTML('beforebegin',callBar)
    $('.call').inert=!!panel
  }
  if(ios && inChat) $('aside').remove()
  if($('.flow')) $('.flow').scrollTop=$('.flow').scrollHeight
  if(panel==='picker') {
    const current=$('.selected')
    if(current.offsetTop+current.offsetHeight>$('.sheet').clientHeight) current.scrollIntoView({block:'nearest'})
  }
  const settings = $('#settings')
  if(settings) {
    settings.onpointerdown = () => { hold=setTimeout(()=>go('picker'),500) }
    settings.onpointerup = settings.onpointercancel = settings.onpointerleave = () => clearTimeout(hold)
    settings.oncontextmenu = e => { e.preventDefault(); clearTimeout(hold); go('picker') }
  }
  if(ios && panel) {
    const grip=$('.grip')
    let start
    grip.onpointerdown=e=>{ start=e.clientY; grip.setPointerCapture(e.pointerId) }
    grip.onpointerup=e=>{ if(e.clientY-start>44) go('close') }
  }
}
function activate(a,fromNotice=false) {
  target=a
  if(a!==active && calling) { panel='blocked'; return }
  if(a.expired) { panel='expired'; return }
  if(active!==a) {
    active=a
    announce('Активный аккаунт · '+a.name)
    inChat=false
  }
  if(fromNotice) {
    active.selected=active.rooms.findIndex(r=>r.name==='Дизайн-клуб')
    active.rooms[active.selected].unread=0
    inChat=true
  }
  panel=''
}
function go(key) {
  const [op,id] = key.split(':')
  const a=accounts.find(a=>a.id===id)
  const index=accounts.indexOf(a)
  const r=active.rooms[active.selected]
  if(!['notice','theme','ios','desktop'].includes(op)) notice=false
  switch(op) {
    case 'desktop':case 'ios':
      if(ios===(op==='ios'))return
      ios=op==='ios'
      location.hash=op
      break
    case 'theme':
      document.body.classList.toggle('dark')
      $('[data-go=theme]').innerHTML=icon(document.body.classList.contains('dark')?'sun':'moon')
      return
    case 'reset':return reset()
    case 'picker':case 'manage':case 'add':case 'notice':case 'leave':panel=op;break
    case 'close':panel='';break
    case 'back':panel=content()[2];break
    case 'switch':activate(a);break
    case 'edit':target=a;panel='edit';break
    case 'up':case 'down': {
      const next=index+(op==='up'?-1:1)
      accounts.splice(index,1)
      accounts.splice(next,0,a)
      break
    }
    case 'toggle': {
      const el=$('.toggle')
      el.setAttribute('aria-checked',el.getAttribute('aria-checked')!=='true')
      return
    }
    case 'save':
      target.name=$('#alias').value.trim() || target.name
      target.muted=$('.toggle').getAttribute('aria-checked')==='false'
      panel='manage'
      break
    case 'remove':
      if(target===active && calling) return announce('Сначала завершите звонок')
      accounts.splice(accounts.indexOf(target),1)
      if(active===target) activate(accounts[0])
      target=active
      panel='manage'
      break
    case 'connect': {
      if(calling) return announce('Сначала завершите звонок')
      const demo=account('demo'+serial, 'Профиль '+serial,'@demo'+serial+':example.org',68,[room('Команда','lake','Добро пожаловать!', 'Сейчас',0,true)])
      serial++
      accounts.push(demo)
      activate(demo)
      break
    }
    case 'call':calling=true;inChat=false;panel='picker';break
    case 'hangup':calling=false;break
    case 'finish-switch':calling=false;activate(target);break
    case 'renew':target.expired=false;activate(target);break
    case 'open-notice':activate(target,true);break
    case 'dismiss':break
    case 'chats':inChat=false;active.tab=0;active.query='';break
    case 'chat':active.selected=Number(id);active.rooms[id].unread=0;inChat=true;break
    case 'tab':active.tab=Number(id);break
    case 'send':
      if(!r.draft.trim())return
      r.summary=r.draft.trim()
      r.time='Сейчас'
      r.messages.push([r.summary,null,null,r.time])
      r.draft=''
      break
  }
  render()
  if(op==='send') $('#draft').focus()
  if(op==='close') ($('.quick') || $('[data-go=picker]'))?.focus({preventScroll:true})
  if(op==='up'||op==='down') $(`[data-go="edit:${id}"]`).focus()
}
document.addEventListener('click',e=>{
  const button=e.target.closest('[data-go]')
  if(button && !button.disabled) go(button.dataset.go)
})
screenView.oninput=e=>{
  if(e.target.id==='draft') {
    active.rooms[active.selected].draft=e.target.value
    if($('.rooms')) $('.rooms').innerHTML=chatRows()
    $('[data-go=send]').disabled=!e.target.value.trim()
  } else if(e.target.type==='search') {
    active.query=e.target.value
    $('.rooms').innerHTML=chatRows()
  }
}
document.onkeydown=e=>{
  if(e.isComposing || e.target===scenario)return
  if(e.key==='Escape' && panel)go('close')
  if(panel==='picker' && ['ArrowDown','ArrowUp'].includes(e.key)) {
    e.preventDefault()
    const rows=[...document.querySelectorAll('.sheet button:not(.close)')]
    const i=rows.indexOf(document.activeElement)
    rows[i<0?0:(i+(e.key==='ArrowDown'?1:-1)+rows.length)%rows.length].focus()
  }
  if(e.key==='Enter' && e.target.id==='draft')go('send')
  if(e.key==='Enter' && e.target.id==='alias')go('save')
  if(e.key==='Tab' && panel) {
    const choices=[...document.querySelectorAll('.sheet button:enabled,.sheet input')]
    const i=choices.indexOf(document.activeElement)
    e.preventDefault()
    choices[(i<0?(e.shiftKey?choices.length-1:0):(i+(e.shiftKey?-1:1)+choices.length)%choices.length)].focus()
  }
  if(!ios && (!panel || panel==='picker') && (e.metaKey||e.ctrlKey) && e.altKey && /^Digit[1-9]$/.test(e.code)) {
    const a=accounts[Number(e.code.slice(-1))-1]
    if(a){e.preventDefault();go('switch:'+a.id)}
  }
}
scenario.onchange=()=>reset(scenario.value)
$('[data-go=reset]').innerHTML=icon('rotate-ccw')
window.onhashchange=()=>{
  const next=location.hash==='#ios'
  if(next!==ios){ios=next;render()}
}
narrow.onchange=render
reset()
