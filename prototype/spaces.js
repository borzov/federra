'use strict'
const $ = s => document.querySelector(s)
const screenView = $('#screen')
const dialog = $('dialog')
const narrow = matchMedia('(max-width:740px)')
const safe = v => String(v).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;')
const icon = key => `<svg aria-hidden="true" viewBox="0 0 24 24">${icons[key]}</svg>`
const photo = key => window.embeddedImages?.[key] || 'img/' + key + '.jpg'
const btn = (key,label,glyph='',style='') => `<button type="button" data-go="${key}" class="${style}">${glyph?icon(glyph):''}${label}</button>`
const tool = (key,label,glyph) => `<button type="button" class="icon" data-go="${key}" title="${label}" aria-label="${label}">${icon(glyph)}</button>`
const primary = (key,label,glyph) => btn(key,label,glyph,'primary')
const avatar = pic => icons[pic] ? `<span class="avatar ${pic}">${icon(pic)}</span>` : `<img class="avatar" alt="" src="${photo(pic)}">`
const row = (key,pic,title,sub='',end=icon('chevron-right'),style='') =>
  btn(key,`${avatar(pic)}<span class="copy"><b>${safe(title)}</b>${sub?`<small>${safe(sub)}</small>`:''}</span>${end}`,'','row '+style)
const note = text => `<p class="note">${text}</p>`
const block = (title,body,action='') => `<div class="section"><h3>${title}${action}</h3><div class="group">${body}</div></div>`
const notice = (title,text,action='',glyph='info') => `<div class="notice" role="status">${icon(glyph)}<div><b>${title}</b><p>${text}</p>${action}</div></div>`
const field = (name,label,value='',placeholder='',extra='') =>
  `<label class="field">${label}<input name="${name}" value="${safe(value)}" placeholder="${safe(placeholder)}" maxlength="60" autocomplete="off" ${extra}></label>`
const submit = title => `<button type="submit" class="primary">${title}</button>`
const home = 'example.org'
const people = {
  anna:['Анна Белова','44'], lev:['Лев Зорин','32'], ira:['Ирина Ланская','65'], mila:['Мила Левина','68'], lisa:['Лиза Волкова','28']
}
const roles = {owner:'Владелец', editor:'Редактор', member:'Участник'}
const modes = {open:'Открытое',closed:'По приглашению',request:'По заявке'}
const access = {open:'Вход свободный',members:'Для участников пространства',closed:'По приглашению'}
let db, me, stack, counter, phone, toastTimer
const page = () => stack.at(-1)
const current = () => db[page().id]
const member = s => s.members[me]
const editor = s => ['owner','editor'].includes(member(s))
const owner = s => member(s)==='owner'
const address = s => (s.alias ? '#'+s.alias : '!'+s.id)+':'+s.server
const shareURL = s => 'https://matrix.to/#/'+address(s)+'?via='+s.server
const count = s => {
  const n = s.base + Object.keys(s.members).length
  const end = n%100>=11 && n%100<=14 ? 'ов' : n%10===1 ? '' : [2,3,4].includes(n%10)?'а':'ов'
  return n+' участник'+end
}
function space(id,name,pic,mode,description,alias='',base=0,items=[],members={},server=home) {
  return {id,name,pic,mode,description,base,items,members,server,alias,published:!!alias,invites:{},requests:{}}
}
function chat(id,name,pic,mode,members={},preview='') {
  return {id,name,pic,mode,members,preview,chat:true,messages:[]}
}
function samples() {
  db = {
    club:space('club','Горный клуб','peak','open','Планируем походы, делимся маршрутами и собираем группы на выходные.','mountains',125,['news','lobby','gear','hikes'],{anna:'owner',ira:'editor',mila:'member'}),
    news:chat('news','Объявления','radio','members',{anna:true},'Встреча в субботу у вокзала в 08:30'),
    lobby:chat('lobby','Общий чат','messages-square','open',{anna:true},'Кто идёт на перевал в выходные?'),
    gear:chat('gear','Снаряжение','backpack','members',{},'Обзоры и обмен снаряжением'),
    hikes:space('hikes','Походы выходного дня','pine','open','Однодневные маршруты для всей семьи.','',34,['trails'],{anna:'editor'}),
    trails:chat('trails','Маршруты','map','open',{},'Начинаем с тропы у озера'),
    studio:space('studio','Дизайн-студия','palette','closed','Референсы и обсуждение макетов.', '',7,['ideas'],{anna:'member',mila:'owner'}),
    ideas:chat('ideas','Идеи','feather','members',{anna:true},'Собираем примеры для выставки'),
    reading:space('reading','Книжный клуб','book-open','open','По средам обсуждаем одну книгу.','books',53,['books'],{anna:'member'}),
    books:chat('books','Что читаем','book-open','open',{anna:true},'В мае читаем рассказы'),
    photo:space('photo','Школа фотографии','lake','open','Фотопрогулки, разборы снимков и плёночные камеры.','photo',242,['walk','lab','team'],{ira:'owner'}),
    walk:chat('walk','Фотопрогулки','camera','members',{},'Встречаемся на рассвете у озера'),
    lab:chat('lab','Тёмная комната','image','open',{},'Проявка и печать'),
    team:chat('team','Кураторы','lock','closed',{},'Отдельное приглашение от куратора'),
    camp:space('camp','Летний лагерь','camp','closed','Координация поездки и дежурства.','',16,['kitchen'],{ira:'owner'}),
    kitchen:chat('kitchen','Походная кухня','coffee','members',{},'Составляем меню на неделю'),
    bike:space('bike','Велогород','bike','request','Городские заезды по вечерам. Заявки проверяет организатор.','velo',84,['road'],{ira:'owner'}),
    road:chat('road','Заезды','bike','members'),
    travel:space('travel','Путешествия','trail','open','Поездки по Исландии и северной Европе.','north',412,['iceland'],{},'north.example'),
    iceland:chat('iceland','Исландия','map-pin','open',{},'Как добраться до водопада'),
    spare:chat('spare','Поездка в Карелию','trees','closed',{anna:true},'Билеты уже в продаже'),
    meetup:chat('meetup','Городские встречи','coffee','open',{anna:true},'Кофе после прогулки')
  }
  db.camp.invites.anna='ira'
  me='anna'
  counter=0
}
function toast(text) {
  clearTimeout(toastTimer)
  $('#toast').textContent=text
  toastTimer=setTimeout(()=>$('#toast').textContent='',3200)
}
function savePosition() {
  page().scroll=$('article')?.scrollTop || 0
  page().focus=document.activeElement?.dataset.go
}
function go(view,id=page().id,params={}) {
  savePosition()
  stack.push({view,id,...params})
  render()
}
function back() {
  if (stack.length>1) stack.pop()
  render(true)
}
function root(id) {
  stack=[{view:'list'}]
  if(id) stack.push({view:'space',id})
  render()
}
function replace(view,id,params={}) {
  stack[stack.length-1]={view,id,...params}
  render()
}
function sidebar() {
  const all=Object.values(db).filter(s=>!s.chat)
  const invites=all.filter(s=>s.invites[me]).length
  const rooms=all.filter(s=>member(s))
  return `<aside>
    <div class="bar">${phone?'':'<span class="lights"><i></i><i></i><i></i></span>'}<h1>Пространства</h1>${tool('create','Создать пространство','square-pen')}</div>
    <div class="sideList">
      ${btn('search', 'Найти пространство','search','find')}
      ${btn('create','Создать пространство','plus','find')}
      ${invites ? btn('invites',`Приглашения <em>${invites}</em>`,'mail','find'):''}
      <h3>Мои пространства</h3>
      ${rooms.map(s=>row('space:'+s.id,s.pic,s.name, count(s),s.mode==='closed'?icon('lock'):'',s.id===page().id?'selected':'')).join('') ||
        note('Создайте пространство для своих чатов или найдите сообщество в каталоге.')}
    </div>
    <div class="account">${btn('chats','Мои чаты','messages-square','find')}${row('account',people[me][1],people[me][0],'@'+me+':'+home,icon('refresh-cw'))}</div>
  </aside>`
}
function hero(s) {
  const img=!icons[s.pic]
  return `<div class="cover ${img?'photo':s.pic}" ${img?`style="background-image:linear-gradient(180deg,#0717250a 15%,#071725bd),url('${photo(s.pic)}')"`:''}>
    ${img?'':icon(s.pic)}<div><h1>${safe(s.name)}</h1><span>${icon(s.mode==='closed'?'lock':'globe')} ${modes[s.mode]} · ${count(s)}</span></div>
  </div>`
}
function roomRow(s) {
  const state=member(s)?s.preview : access[s.mode]
  const end=member(s)?icon('chevron-right'):`<span class="pill">${s.mode==='closed'?'Доступ':'Вступить'}</span>`
  return s.chat ? row('chat:'+s.id,s.pic,s.name,state,end) :
    row('space:'+s.id,s.pic,s.name,count(s)+' · '+modes[s.mode])
}
function pending(s) {
  if (s.sync===me) return notice('Синхронизируем…','Сервер подтвердил действие. Можно вернуться позже или проверить обновления.',btn('sync','Обновить','refresh-cw'),'clock')
  if (page().error==='offline') return notice('Нет соединения','Не удалось загрузить чаты. Проверьте подключение.',btn('retry','Повторить','refresh-cw'),'wifi-off')
  if (page().error==='limited') return notice('Слишком много запросов','Сервер просит немного подождать.',btn('retry','Повторить через 3 с'),'clock')
  return ''
}
function spaceView(s) {
  const invited=s.invites[me]
  const joined=member(s)
  const busy=pending(s)
  const children=s.items.map(k=>db[k])
  const chats=children.filter(c=>c.chat)
  const subs=children.filter(c=>!c.chat)
  const preview=joined || invited || s.mode==='open'
  let actions=''
  if(joined) {
    if(editor(s)) actions=(children.length?primary('add','Добавить','plus'):'')+btn('invite','Пригласить','user-plus','soft')
    actions+=btn('members','Участники','users','soft')
  } else if(invited) {
    actions=primary('join','Принять')+btn('decline','Отклонить','','light danger')
  } else if(s.mode==='open') actions=primary('join','Вступить в пространство')
  else if(s.mode==='request') actions=s.requests[me]?btn('cancelRequest','Отменить заявку'):primary('request','Подать заявку')
  const info=invited?notice('Вас приглашает '+people[invited][0],s.server,'','mail'):
    !joined && s.mode==='closed'?notice('Нужно приглашение','Попросите организатора добавить вас. Сама ссылка не даёт доступа.','','lock'):
    !joined && s.requests[me]?notice('Заявка отправлена','Ожидайте решения организатора.','','clock'):''
  const empty=editor(s)?
    `<div class="empty">${avatar('messages-square')}<h2>Начните с первого чата</h2><p>В пространстве собраны чаты по одной теме. Общение идёт внутри них.</p>
      <div class="start">${primary('newchat','Создать чат','plus')}${btn('existing','Добавить существующий','link','soft')}</div>${btn('sub','Подпространство','layers')}</div>`:
    notice('Нет доступных чатов','Список зависит от прав доступа. Обратитесь к организатору.')
  if(!joined && !invited && s.mode==='closed') return '<div class="content form">'+info+'</div>'
  return hero(s)+`<div class="details">
    ${s.description?`<p>${safe(s.description)}</p>`:''}
    ${info}${busy || `<div class="actions">${actions}</div>`}
    ${owner(s) && !busy && s.mode==='open' ? btn('publish',(s.published?'В каталоге '+home:'Вход открыт · вне каталога '+home)+icon('chevron-right'),'globe','catalogStatus'):''}
    </div>` + (busy ? '' : !preview ? '' : !children.length ? empty :
      `<div class="content">
      ${!joined?note('Вступление в пространство не добавляет вас во все чаты. У каждого свои правила входа.'):''}
      ${chats.length?block('Чаты',chats.map(roomRow).join(''),editor(s)?btn('newchat','Создать чат','plus'): ''):''}
      ${subs.length?block('Подпространства',subs.map(roomRow).join('')):''}
      </div>`)
}
function directory(p) {
  return `<div class="content form">
    <div class="directorySearch">${icon('search')}<input id="query" type="search" aria-label="Поиск по названию или ссылке" placeholder="Название, #адрес или ссылка" value="${safe(p.query||'')}" autocomplete="off"></div>
    <label class="directoryServer">${icon('server')} Каталог <select id="server" aria-label="Сервер каталога">
      ${[home,'north.example','old.example'].map(s=>`<option ${p.server===s?'selected':''}>${s}</option>`).join('')}
    </select></label>
    ${note('Поиск по опубликованным пространствам одного сервера. По ссылке можно открыть и те, которых нет в каталоге.')}
    <div id="results" aria-live="polite"></div></div>`
}
function results(p,delay=0) {
  const target=$('#results')
  target.innerHTML=notice('Ищем пространства…',safe(p.server),'','clock')
  clearTimeout(p.timer)
  const show=()=>{
    if (!target.isConnected) return
    const q=(p.query||'').trim().toLowerCase()
    const direct=/^(?:[#!]|https?:|matrix:)/.test(q)
    const found=Object.values(db).filter(s=>!s.chat && (direct ?
      [address(s),'!'+s.id+':'+s.server,'https://matrix.to/#/'+address(s),'matrix:r/'+address(s).slice(1)].includes(q.split('?')[0]) :
      s.published && s.server===p.server && [s.name,s.description,s.alias].join(' ').toLowerCase().includes(q)))
    if(p.server==='old.example'&&!direct) {
      target.innerHTML=notice('Сервер не различает типы комнат','Поиск пространств здесь недоступен. Попробуйте другой сервер или вставьте ссылку.',btn('changeServer','Выбрать '+home))
    } else if(!found.length) {
      target.innerHTML=notice('Ничего не найдено','Проверьте адрес, смените сервер или попросите ссылку у организатора.',btn('clear','Очистить поиск'),'search')
    } else {
      target.innerHTML=block(direct?'По ссылке':'Пространства',found.map(s=>row('space:'+s.id,s.pic,s.name,count(s)+' · '+(member(s)?'Вы состоите':modes[s.mode]))).join(''))
    }
    if(p.scroll && !delay) $('article').scrollTop=p.scroll
  }
  if(delay) p.timer=setTimeout(show,delay)
  else show()
}
function createView(p) {
  const open=p.mode==='open'
  return `<form class="content form">
    <div class="intro">${avatar('layers')}<p>Соберите связанные чаты в одном месте. После создания можно добавить чаты и пригласить людей.</p></div>
    ${field('title','Название',p.title,'Например, Клуб путешествий','required')}
    ${field('description','Описание',p.description,'Чем занимается сообщество')}
    ${block('Кто может вступить',row('closed','lock','Приватное','Только по приглашению',open?'':icon('circle-check'))+
      row('open','globe','Открытое','Любой, у кого есть адрес или ссылка',open?icon('circle-check'):''))}
    ${open?field('alias','Короткий адрес на '+home,p.alias,'club','maxlength="32"')+note('Необязательно. Латинские буквы, цифры, дефис. Опубликовать пространство в каталоге можно после создания.') : note('Посторонние не смогут войти по ссылке. Доступ и шифрование чатов настраиваются отдельно.')}
    <p class="danger" role="alert"></p>${submit(p.parent?'Создать подпространство':'Создать пространство')}
  </form>`
}
function chatView(s,p) {
  const parent=db[p.parent]
  if(!member(s)) {
    const blocked=s.mode==='closed' || (s.mode==='members'&&!member(parent))
    const line=s.mode==='closed'?'Организатор чата должен пригласить вас отдельно.':'Сначала вступите в пространство «'+safe(parent.name)+'».'
    return `<div class="content form"><div class="intro">${avatar(s.pic)}<h2>${safe(s.name)}</h2><p>${access[s.mode]}</p></div>
    ${blocked?notice('Пока нет доступа',line,btn('back','К пространству'),'lock'):primary('joinChat','Вступить в чат')}</div>`
  }
  return `<div class="chat">
    <div class="thread">${s.preview?`<div class="bubble"><b>Ирина Ланская</b>${safe(s.preview)}<time>10:42</time></div>`:note('Вы создали чат. Напишите первое сообщение.')}
      ${s.messages.map(([user,text])=>`<div class="bubble ${user===me?'mine':''}">${user!==me?'<b>'+people[user][0]+'</b>':''}${safe(text)}</div>`).join('')}
    </div>
    <form class="composer"><input name="message" placeholder="Сообщение" aria-label="Сообщение" autocomplete="off" required><button aria-label="Отправить в макете">${icon('send')}</button></form>
  </div>`
}
function hasChild(node,id,seen=new Set()) {
  if(node.id===id) return true
  if(node.chat || seen.has(node.id)) return false
  seen.add(node.id)
  return node.items.some(k=>hasChild(db[k],id,seen))
}
function pickExisting(s,sub) {
  const options=Object.values(db).filter(c=>member(c) && !!c.chat!==sub && !s.items.includes(c.id) && !hasChild(c,s.id))
  return note(sub?'Можно связать другое пространство без изменения его участников.':'Добавление в пространство не меняет правила входа в чат. Его название может стать видно участникам.')+
    block(sub?'Подпространства':'Ваши чаты',options.map(c=>row('attach:'+c.id,c.pic,c.name,c.chat?access[c.mode]:modes[c.mode])).join('') || note('Нет доступных вариантов.'))+
    btn(sub?'newsub':'newchat',sub?'Создать подпространство':'Создать чат','plus','soft')
}
function formView(p,s) {
  switch(p.view) {
    case 'chats': return note('Выход из пространства не удаляет чаты из этого списка.')+
      block('Ваши чаты',Object.values(db).filter(c=>c.chat && member(c)).map(roomRow).join('')||note('Вы пока не вступили ни в один чат.'))
    case 'invites': return block('Для вас',Object.values(db).filter(c=>c.invites?.[me]).map(c=>row('space:'+c.id,c.pic,c.name,'От '+people[c.invites[me]][0])).join('')||note('Новых приглашений нет.'))
    case 'account': return block('Участники демонстрации',['anna','lev'].map(k=>row('switch:'+k,people[k][1],people[k][0],'@'+k+':'+home,k===me?icon('check'):'')).join(''))+
      note('Анна управляет «Горным клубом». Войдите как Лев, чтобы найти её пространство или принять приглашение. Данные обоих аккаунтов сохраняются до сброса или перезагрузки.')
    case 'add': return block('В пространство «'+safe(s.name)+'»',row('newchat','message-circle','Создать чат','Выберите, кто сможет вступить')+
      row('existing','link','Добавить существующий','Правила входа останутся прежними')+row('sub','layers','Подпространство','Создать или связать другое пространство'))
    case 'newchat': return `<form>
      ${field('title','Название чата','','Например, Встречи','required')}
      ${block('Кто может вступить',Object.entries(access).map(([value,label])=>`<label class="radio"><input name="access" type="radio" value="${value}" ${value==='members'?'checked':''}>${label}</label>`).join(''))}
      ${note('Участники смогут выбрать чат сами. Автоматически их не добавим.')}
      <p class="danger" role="alert"></p>${submit('Создать чат')}</form>`
    case 'existing': return pickExisting(s,false)
    case 'sub': return block('Подпространство',row('newsub','plus','Создать новое')+row('chooseSub','layers','Добавить существующее'))
    case 'chooseSub': return pickExisting(s,true)
    case 'linkFail': return notice('Чат создан, но не добавлен','«'+safe(db[p.child].name)+'» есть в ваших чатах. Повторим только добавление в пространство.',primary('relink','Повторить добавление'),'wifi-off')
    case 'manage': return block(safe(s.name), (owner(s)?row('edit','pencil','Название и описание')+
      row('publish','globe','Каталог сервера',s.published?'Опубликовано · '+home:'Вне каталога · '+home):'')+
      (editor(s)?row('add','plus','Добавить чат или пространство')+row('links','layers','Управление списком')+row('invite','user-plus','Пригласить'):'')+
      row('members','users','Участники и права')+row('share','link','Ссылка на пространство'))+
      (owner(s)?note('Перед выходом передайте управление другому участнику.'):'')+btn('leave','Выйти из пространства','log-out','light danger')
    case 'edit': return `<form>${field('title','Название',s.name,'','required')}${field('description','Описание',s.description)}<p class="danger" role="alert"></p>${submit('Сохранить')}</form>`
    case 'publish': return block('Домашний сервер · '+home,
      `<label class="radio">Показывать в каталоге<input class="switch" type="checkbox" id="publish" ${s.published?'checked':''} ${s.mode==='closed'?'disabled':''}></label>`)+
      (s.mode==='closed'?note('В этом макете приватное пространство не публикуется. Пригласите участников лично.'):
      note('В каталоге будут видны название и описание. Правила входа и видимость чатов не изменятся. Сервер может ограничивать публикацию.'))+
      (p.failed?notice('Сервер отклонил публикацию','Пространство сохранено, вход по ссылке открыт. Проверьте права на публикацию.',btn('retryPublish','Повторить публикацию'),'shield-alert'):'')+
      (s.published?btn('lookup','Проверить в поиске','search','soft'):'')+btn('share','Поделиться ссылкой','link','light')
    case 'share': return `<div class="intro">${avatar(s.pic)}<h2>${safe(s.name)}</h2><p>${s.mode==='closed'?'Ссылка не заменяет приглашение.':'По ссылке откроется карточка пространства.'}</p></div>
      <label class="field">Ссылка Matrix<input id="url" readonly value="${safe(shareURL(s))}"></label>${primary('copy','Скопировать ссылку','copy')}${btn('linkPreview','Проверить ссылку','search','light')}`
    case 'links': return block('Содержимое',s.items.map(k=>row('unlink:'+k,db[k].pic,db[k].name,'Убрать из пространства',icon('x'))).join('')||note('Список пуст.'))+btn('add','Добавить','plus','soft')
    case 'unlink': return notice('Убрать «'+safe(db[p.child].name)+'»?','Исчезнет только связь с пространством. Участники сохранят членство в чате или подпространстве.',btn('remove','Убрать из пространства','','danger')+btn('back','Отмена'),'link')
    case 'invite': return note('Выберите человека для приглашения в «'+safe(s.name)+'». В макете приглашение увидит второй аккаунт при переключении.')+
      block('Контакты',Object.keys(people).filter(k=>!s.members[k]).map(k=>row('sendInvite:'+k,people[k][1],people[k][0],'@'+k+':'+home,s.invites[k]?'<span class="pill">Отозвать</span>':icon('plus'))).join('')||note('Все контакты уже в пространстве.'))+btn('share','Поделиться ссылкой','link','soft')
    case 'members': return (editor(s)?btn('invite','Пригласить','user-plus','soft'):'')+
      block('Участники · примеры',Object.entries(s.members).map(([k,role])=>row('person:'+k,people[k][1],people[k][0]+(k===me?' · Вы':''),roles[role])).join(''))+
      note('Владелец управляет публикацией и ролями. Редактор добавляет чаты и приглашает людей. Участник выбирает доступные ему чаты. В реальном клиенте права определяет сервер.')
    case 'person': {
      const k=p.person, role=s.members[k]
      return `<div class="intro">${avatar(people[k][1])}<h2>${people[k][0]}</h2><p>${roles[role]}</p></div>`+
        (owner(s)&&k!==me?block('Изменить права',row('role:member','user','Участник','',role==='member'?icon('check'):'')+row('role:editor','pencil','Редактор','',role==='editor'?icon('check'):'')+row('transfer','shield','Передать управление')):note('Изменить эту роль может другой пользователь с достаточными правами.'))
    }
    case 'transfer': return notice('Передать управление?','Новым владельцем станет '+people[p.person][0]+'. У вас останутся права редактора.',btn('confirmTransfer','Передать управление','','danger')+btn('back','Отмена'),'shield')
    case 'leave': return owner(s)?notice('Вы единственный владелец','Сначала назначьте другого владельца. Это защитит сообщество от потери управления.',btn('members','К участникам'),'shield'):
      notice('Выйти из «'+safe(s.name)+'»?','Вы останетесь в чатах и подпространствах, куда уже вступили. Для повторного входа в закрытое пространство потребуется приглашение.',btn('confirmLeave','Выйти из пространства','','danger')+btn('back','Отмена'),'log-out')
  }
}
const titles={
  chats:'Мои чаты',
  search:'Найти пространство',create:'Новое пространство',account:'Сменить аккаунт',invites:'Приглашения',manage:'Управление',
  add:'Добавить',newchat:'Новый чат',existing:'Добавить существующий',sub:'Подпространство',chooseSub:'Выбрать пространство',
  publish:'Публикация',edit:'Изменить пространство',invite:'Пригласить',members:'Участники и права',person:'Профиль',transfer:'Владелец',
  share:'Поделиться',links:'Управление списком',unlink:'Убрать из списка',leave:'Выход',linkFail:'Добавление чата'
}
function article(p,s) {
  if(p.view==='list') return `<article class="welcome"><div class="empty">${avatar('layers')}<h1>Пространства</h1><p>Объедините чаты по интересам или присоединитесь к сообществу.</p>${primary('search','Найти пространство','search')}${btn('create','Создать пространство','plus')}</div></article>`
  const viewing=p.view==='space', chatOpen=p.view==='chat'
  const title=viewing?'Пространство':chatOpen?s.name:p.parent && p.view==='create'?'Новое подпространство':titles[p.view]
  const tools=viewing && (member(s) || s.mode!=="closed")?tool('share','Поделиться','share-2')+(member(s)?tool('manage','Управление','ellipsis'):''):''
  const body=viewing?spaceView(s):chatOpen?chatView(s,p):p.view==='search'?directory(p):p.view==='create'?createView(p):
    '<div class="content form">'+formView(p,s)+'</div>'
  return `<article><div class="bar">${tool('back','Назад','arrow-left')}
    ${viewing ? btn('top',title,'','label'):chatOpen?btn('parent',safe(title),'','label'):'<h2>'+title+'</h2>'}
    ${tools}</div>${body}</article>`
}
function render(restore=false) {
  const p=page()
  document.body.classList.toggle('phone',phone)
  for(const b of document.querySelectorAll('nav button')) b.setAttribute('aria-pressed',b.dataset.go===(phone?'ios':'desktop'))
  const top=phone?'<div class="statusbar">9:41<span></span><svg viewBox="0 0 65 14"><path d="M0 12V9h3v3zm4 0V7h3v5zm4 0V5h3v7zm4 0V2h3v10zM18 5q8-8 16 0l-2 2q-6-6-12 0zm3 3q5-5 10 0l-2 2q-3-3-6 0zm3 3q2-2 4 0l-2 2z"/><rect x="39" y="2" width="21" height="10" rx="3" stroke="currentColor" fill="none"/><rect x="41" y="4" width="17" height="6" rx="1"/><path d="M62 5h1v4h-1z"/></svg></div>':''
  const sideOffset=$('.sideList')?.scrollTop || 0
  screenView.innerHTML=top+`<div class="workspace">${!phone||p.view==='list'?sidebar():''}${!phone||p.view!=='list'?article(p,current()):''}</div>`
  if($('.sideList')) $('.sideList').scrollTop=sideOffset
  if(p.view==='search') results(p,restore?0:320)
  if(p.error==='limited') {
    const retry=$('[data-go="retry"]')
    retry.disabled=true
    const start=Date.now()
    const timer=setInterval(()=>{
      const n=3-Math.floor((Date.now()-start)/1000)
      if(!retry.isConnected || n<=0) clearInterval(timer)
      retry.disabled=n>0
      retry.textContent=n>0?'Повторить через '+n+' с':'Повторить'
    },250)
  }
  if(restore && $('article')) $('article').scrollTop=p.scroll||0
  if($('.thread')) $('.thread').scrollTop=$('.thread').scrollHeight
  const focus=restore && p.focus && screenView.querySelector('[data-go="'+p.focus+'"]')
  if(focus) focus.focus({preventScroll:true})
  else if(!phone && !restore && $('article input:not([type="checkbox"]):not([readonly])')) $('article input:not([type="checkbox"]):not([readonly])').focus({preventScroll:true})
  else if($('article .bar')) {
    $('article .bar').tabIndex=-1
    $('article .bar').focus({preventScroll:true})
  }
  $('#hint').textContent=phone?'Назад — от левого края':'Esc — назад на один экран'
}
function link(s,child) {
  if(!s.items.includes(child.id)) s.items.push(child.id)
  const index=stack.findLastIndex(p=>p.view==='space' && p.id===s.id)
  stack.length=index+1
  go(child.chat?'chat':'space',child.id,{parent:s.id})
  toast('Добавлено в «'+s.name+'»')
}
function submitForm(e) {
  e.preventDefault()
  const p=page(), s=current()
  const form=e.target
  const data=Object.fromEntries(new FormData(form))
  if(p.view==='chat') {
    if(!data.message.trim()) return
    s.messages.push([me,data.message.trim()])
    render()
    return
  }
  const title=data.title.trim()
  const error=form.querySelector('[role="alert"]')
  if(!title) { error.textContent='Введите название.'; return }
  if(p.view==='edit') {
    Object.assign(s,{name:title,description:data.description.trim()})
    back()
    return
  }
  if(p.view==='newchat') {
    const id='chat'+(++counter)
    db[id]=chat(id,title,'message-circle',data.access,{[me]:true})
    if(p.fail) replace('linkFail',s.id,{child:id})
    else link(s,db[id])
    return
  }
  const alias=(data.alias||'').trim().toLowerCase()
  if(alias && (!/^[a-z0-9-]{1,32}$/.test(alias) || Object.values(db).some(c=>c.server===home&&c.alias===alias))) {
    error.textContent=/^[a-z0-9-]{1,32}$/.test(alias)?'Этот адрес уже занят. Измените его или оставьте поле пустым.':'До 32 латинских букв, цифр или дефисов.'
    form.elements.alias.focus()
    return
  }
  const id='space'+(++counter)
  const created=space(id,title,'layers',p.mode,data.description.trim(),alias,0,[],{[me]:'owner'})
  created.published=false
  db={[id]:created,...db}
  if(p.parent) link(db[p.parent],created)
  else replace('space',id)
  synchronize(created)
}
function synchronize(s) {
  const user=me
  s.sync=user
  render()
  setTimeout(()=>{
    if(s.sync!==user || db[s.id]!==s) return
    delete s.sync
    if(user===me && page().id===s.id && page().view==='space') render(true)
  },800)
}
function doAction(key) {
  const [action,k]=key.split(':')
  const p=page(), s=current()
  switch(action){
    case 'desktop': case 'ios':
      savePosition()
      phone=action==='ios'
      render(true)
      break
    case 'reset': samples(); root(phone?null:'club'); toast('Макет сброшен'); break
    case 'scenes': case 'audit': case 'voices': case 'plan': review(action); break
    case 'demo': dialog.close(); scenario(k); break
    case 'close': dialog.close(); break
    case 'back': back(); break
    case 'top': $('article').scrollTop=0; break
    case 'parent': back(); break
    case 'account': case 'chats': case 'invites': go(action,null); break
    case 'switch': me=k; root(); toast('Аккаунт · '+people[me][0]); break
    case 'space':
      if(document.activeElement.closest('aside') && !phone) root(k)
      else go('space',k)
      break
    case 'search': go('search',null,{server:home}); break
    case 'lookup': go('search',null,{server:home,query:s.name}); break
    case 'linkPreview': go('search',null,{server:home,query:shareURL(s)}); break
    case 'clear': case 'changeServer':
      if(action==='changeServer') p.server=home
      p.query=''
      render()
      break
    case 'create': go('create',null,{mode:'closed'}); break
    case 'closed': case 'open':
      Object.assign(p,Object.fromEntries(new FormData($('article form'))),{mode:action})
      render()
      $('article [data-go="'+action+'"]').focus()
      break
    case 'newsub': go('create',null,{parent:s.id,mode:'closed'}); break
    case 'chat': go('chat',k,{parent:s?.id}); break
    case 'joinChat': s.members[me]=true; render(); break
    case 'attach': link(s,db[k]); break
    case 'relink': link(s,db[p.child]); break
    case 'join':
      if(member(s)) return
      s.members[me]='member'
      delete s.invites[me]
      synchronize(s)
      break
    case 'request': s.requests[me]=true; render(); break
    case 'cancelRequest': delete s.requests[me]; render(); break
    case 'decline': delete s.invites[me]; back(); toast('Приглашение отклонено'); break
    case 'sync': delete s.sync; render(); break
    case 'retry': delete p.error; render(); break
    case 'retryPublish': s.published=true; p.failed=false; render(); toast('Опубликовано в каталоге'); break
    case 'sendInvite':
      if(s.invites[k]) { delete s.invites[k]; toast('Приглашение отозвано') }
      else { s.invites[k]=me; toast('Приглашение отправлено в макете') }
      render()
      break
    case 'person': go('person',s.id,{person:k}); break
    case 'role': s.members[p.person]=k; back(); toast('Роль изменена'); break
    case 'transfer': go('transfer',s.id,{person:p.person}); break
    case 'confirmTransfer':
      s.members[p.person]='owner'
      s.members[me]='editor'
      root(s.id)
      toast('Управление передано')
      break
    case 'unlink': go('unlink',s.id,{child:k}); break
    case 'remove': s.items=s.items.filter(id=>id!==p.child); back(); toast('Связь удалена'); break
    case 'confirmLeave': delete s.members[me]; root(); toast('Вы вышли из пространства. Чаты сохранены.'); break
    case 'copy':
      $('#url').select()
      navigator.clipboard?.writeText(shareURL(s)).then(()=>toast('Ссылка скопирована')).catch(()=>toast('Скопируйте выделенную ссылку вручную'))
      break
    default: if(Object.hasOwn(titles,action)) go(action)
  }
}
document.addEventListener('click',e=>{
  const b=e.target.closest('[data-go]')
  if(b && !b.disabled) {
    b.focus({preventScroll:true})
    doAction(b.dataset.go)
  }
  if(e.target===dialog) dialog.close()
})
screenView.addEventListener('submit',submitForm)
screenView.addEventListener('input',e=>{
  if(e.target.id==='query') {
    page().query=e.target.value
    results(page(),230)
  }
})
screenView.addEventListener('change',e=>{
  const p=page()
  if(e.target.id==='server') {
    p.server=e.target.value
    results(p,300)
  }
  if(e.target.id==='publish') {
    if(p.fail) { p.failed=true; p.fail=false }
    else {
      current().published=e.target.checked
      p.failed=false
      toast(e.target.checked?'Опубликовано на '+home:'Пространство скрыто из каталога')
    }
    render()
    $('#publish').focus()
  }
})
document.addEventListener('keydown',e=>{
  if(dialog.open) return
  if(e.key==='Escape' && !e.repeat) {e.preventDefault(); back()}
  if(e.key==='Enter' && e.target.id==='query') {
    e.preventDefault()
    results(page())
    const items=document.querySelectorAll('#results .row')
    if(items.length===1) items[0].click()
  }
})
let touch
screenView.addEventListener('touchstart',e=>{
  const t=e.touches[0]
  touch=phone && t.clientX-screenView.getBoundingClientRect().left<32 ? t : null
},{passive:true})
screenView.addEventListener('touchend',e=>{
  const t=e.changedTouches[0]
  if(touch && t.clientX-touch.clientX>75 && Math.abs(touch.clientY-t.clientY)<45) back()
  touch=null
})
function scenario(key) {
  samples()
  stack=[{view:'list'}]
  const open=(id,params={})=>stack.push({view:'space',id,...params})
  const show=(view,id,params={})=>stack.push({view,id,...params})
  switch(key) {
    case 'create': show('create',null,{mode:'closed'}); break
    case 'empty': case 'linkFail': case 'publish': case 'sync':
      db={group:space('group','Клуб путешествий','compass','open','Ищем компанию для новых поездок.','',0,[],{anna:'owner'}),...db}
      open('group')
      if(key==='publish') show('publish','group',{fail:true})
      if(key==='sync') db.group.sync=me
      if(key==='linkFail') show('newchat','group',{fail:true})
      break
    case 'search': case 'nothing': case 'old': case 'link':
      me='lev'
      show('search',null,{server:key==='old'?'old.example':home,query:key==='link'?shareURL(db.club):key==='nothing'?'Полярные станции':''})
      break
    case 'offline': case 'limited': open('club',{error:key}); break
    case 'denied': me='lev'; open('studio'); break
    case 'hidden': me='lev'; db.studio.members.lev='member'; db.studio.items=[]; open('studio'); break
    case 'invite': show('invites'); open('camp'); break
    case 'leave': open('studio'); show('manage','studio'); show('leave','studio'); break
    case 'roles': open('club'); show('members','club'); break
    case 'member': me='lev'; db.club.members.lev='member'; open('club'); break
    case 'home': open('club'); break
    case 'account': show('account'); break
  }
  render()
}
const params=location.hash.slice(1).split('/')
phone=params[0]==='ios' || (params[0]!=='desktop' && narrow.matches)
narrow.addEventListener('change',()=>{phone=narrow.matches; render(true)})
$('[data-go="reset"]').innerHTML=icon('rotate-ccw')
$('[data-go="close"]').innerHTML=icon('x')
scenario(params[1] || (phone?'list':'home'))
