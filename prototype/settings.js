const $ = selector => document.querySelector(selector)
const icon = name => '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">'+icons[name]+'</svg>'
const sections = {
  app: {
    account:['Аккаунт','user','#1074df','профиль имя сервер'],
    general:['Основные','settings','#747d87','язык запуск ввод'],
    look:['Оформление','palette','#9852e2','тема шрифт фон обои текст'],
    notifications:['Уведомления','bell','#f24a39','звук показ текст'],
    keys:['Сочетания клавиш','keyboard','#697887','поиск отправить'],
    privacy:['Безопасность','lock','#1a86ee','приватность прочтение'],
    devices:['Устройства','monitor-smartphone','#18a173','сеансы'],
    backup:['Резервная копия','cloud','#258bdf','восстановление ключи']
  },
  room: {
    info:['Обзор','users','#778491','название описание участники'],
    addresses:['Адреса','link','#9952df','ссылка идентификатор'],
    security:['Безопасность','lock','#f0493e','доступ история приглашение шифрование'],
    rights:['Роли и права','shield-check','#169c78','редактирование администратор'],
    alerts:['Уведомления','bell','#2083ef','звук упоминания']
  }
}
const profiles = {app:['44','Алина Ветрова','@alina:example.org'],room:['peak','Походы','18 участников']}
const themes = ['Системная','Светлая','Тёмная']
const access = ['Только по приглашению','Участники пространства','Любой']
const historyOptions = ['С момента вступления','С момента приглашения','Полная история']
const defaults = {theme:1,font:15,bg:0,join:0,history:1,notify:0,roomSound:0,language:0,
  send:0,delivery:0,sound:true,preview:false,read:true,typing:true,wallpaper:true}
let state = {...defaults}, scope = 'app', mode = 'a', pages = [], index = -1
const dark = matchMedia('(prefers-color-scheme: dark)')
const search = $('.search input')
const dialog = $('dialog')
const photo = () => '<img alt="" src="'+(window.embeddedImages?.[profiles[scope][0]] || 'img/'+profiles[scope][0]+'.jpg')+'">'
const tile = (name,color) => '<span class="tile" style="--tile:'+color+'">'+icon(name)+'</span>'
const label = (title,hint) => '<span>'+title+(hint?'<small>'+hint+'</small>':'')+'</span>'
const group = (title,rows,note) => '<section><h2>'+title+'</h2><div class="group">'+rows+'</div>'+(note?'<p class="note">'+note+'</p>':'')+'</section>'
const row = (title,field,hint) => '<div class="row">'+label(title,hint)+field+'</div>'
const toggle = (title,key,hint) => row(title,'<button class="switch" role="switch" aria-label="'+title+'" data-toggle="'+key+'" aria-checked="'+state[key]+'"></button>',hint)
const select = (title,key,items,hint) => row(title,'<select aria-label="'+title+'" data-key="'+key+'">'+items.map((item,i)=>'<option value="'+i+'" '+(i===state[key]?'selected':'')+'>'+item+'</option>').join('')+'</select>',hint)
const picks = (key,items,hints) => items.map((item,i)=>'<label class="row pick"><input type="radio" name="'+key+'" data-key="'+key+'" value="'+i+'" '+(i===state[key]?'checked':'')+'>'+label(item,hints?.[i])+'</label>').join('')
function jump(key,value) {
  const [title,name,color] = sections[scope][key]
  return '<button class="row jump" data-page="'+key+'"><span class="inline">'+tile(name,color)+title+'</span><span class="inline muted">'+value+icon('chevron-right')+'</span></button>'
}
function appearance() {
  const colors = [['Лёд','#d4e7f7'],['Мята','#c7e7dc'],['Песок','#fae2c6'],['Лаванда','#dbd5f7'],['Роза','#f6d5e0'],['Сланец','#47576c']]
  const choice = (key,i) => ' data-choice="'+key+'" value="'+i+'" aria-pressed="'+(state[key]===i)+'"'
  return group('Тема','<div class="previews">'+themes.map((name,i)=>'<button'+choice('theme',i)+'><span class="thumb t'+i+'"><i></i></span>'+name+'</button>').join('')+'</div>')+
    group('Сообщения',row('Размер текста','<label class="range">А<input aria-label="Размер текста" type="range" min="12" max="22" value="'+state.font+'"><output>'+state.font+' пт</output></label>')+
      '<div class="sample" style="font-size:'+state.font+'px;background:'+colors[state.bg][1]+(state.wallpaper?'':' ;--pattern:none')+'"><span>Встречаемся у озера?</span><span>Да, в десять. Беру термос!</span></div>'+
      '<div class="swatches">'+colors.map(([name,color],i)=>'<button'+choice('bg',i)+' aria-label="'+name+'" style="--swatch:'+color+'"></button>').join('')+'</div>'+
      toggle('Узор на фоне','wallpaper'),'Оформление изменится во всех чатах на этом Mac.')
}
function overview() {
  const [,title,subtitle] = profiles[scope]
  return '<div class="hero">'+photo()+'<div><strong>'+title+'</strong><small>'+subtitle+'</small></div>'+icon('shield-check')+'</div>'+
    (scope==='app' ? group('Быстрые настройки',select('Тема','theme',themes)+
      (state.delivery?jump('notifications','Выключены'):toggle('Звук уведомлений','sound')+toggle('Текст в уведомлениях','preview')))+
      group('Мой аккаунт',jump('account','Профиль')+jump('devices','2 устройства')+jump('backup','Включена')+jump('look',state.font+' пт')) :
      group('В этой комнате',select('Уведомления','notify',['Все сообщения','Только упоминания','Выключены'])+
        jump('security',access[state.join])+jump('rights','Администратор'))+
      group('О комнате',jump('info','Описание')+jump('addresses','#hike:example.org')+row('Сквозное шифрование','Включено')))
}
const content = {
  home:overview, look:appearance,
  account:()=>group('Профиль',row('Имя','Алина Ветрова')+row('Matrix ID','@alina:example.org')+row('Сервер','example.org'))+group('Защита аккаунта',jump('devices','2 устройства')+jump('backup','Включена')),
  general:()=>group('Приложение',select('Язык','language',['Русский','English','Deutsch']))+group('Ввод сообщения',select('Отправлять по','send',['Enter','⌘ Enter']))+group('Настроить',jump('look',themes[state.theme])+jump('keys','')),
  notifications:()=>group('На этом Mac',select('Доставка','delivery',['Включена','Выключена'])+(state.delivery?'':toggle('Звук уведомлений','sound')+toggle('Показывать текст','preview')))+
    (state.delivery?'':group('Пример',row('Походы',state.sound?icon('volume-2'):icon('bell-off'),state.preview?'Встречаемся у озера?':'Новое сообщение'))),
  keys:()=>group('Навигация',row('Настройки','⌘ ,')+row('Поиск настроек','⌘ F')+row('Меню чата','⇧ F10'))+group('Сообщения',row('Отправить',state.send?'⌘ Enter':'Enter')+jump('general','Изменить')),
  privacy:()=>group('Конфиденциальность',toggle('Отметки о прочтении','read')+toggle('Показывать, что я печатаю','typing'))+group('Защита аккаунта',jump('devices','Проверены')+jump('backup','Включена')),
  devices:()=>group('Активные сеансы',row('MacBook Pro','Этот Mac','Сейчас')+row('iPhone','Проверено','Сегодня в 10:25'))+group('Восстановление',jump('backup','Включена')),
  backup:()=>group('Резервная копия ключей',row('Состояние','Включена')+row('Синхронизация','Завершена'),'Храните ключ восстановления в надёжном месте. Он понадобится для чтения истории на новом устройстве.')+group('Сеансы',jump('devices','2 устройства')),
  info:()=>group('Профиль комнаты',row('Название','Походы')+row('Описание','Маршруты выходного дня')+row('Участники','18'))+group('Доступ',jump('security',access[state.join])+jump('addresses','1 адрес')+jump('rights','Мои права')),
  addresses:()=>group('Адрес комнаты',row('Основной адрес','#hike:example.org')+row('Сервер','example.org'),'Ссылка на комнату не меняет правила вступления.')+group('Кто может вступить',jump('security',access[state.join])),
  security:()=>group('Шифрование',row('Сквозное шифрование','<span class="inline good">'+icon('lock')+'Включено</span>','Отключить его в этой комнате нельзя.'))+
    group('Кто может вступить',picks('join',access,['Новый участник должен получить приглашение.','Участники «Клуба путешествий» могут войти без приглашения.','Присоединиться сможет любой пользователь по ссылке.']))+
    group('Какая история доступна участникам',picks('history',historyOptions),'Изменение коснётся только новых сообщений. Для чтения зашифрованной истории также нужны ключи.'),
  rights:()=>group('Моя роль',row('Администратор','Уровень 100'))+group('Мои права',row('Редактировать комнату','Название, описание, фото')+row('Менять правила доступа','Можно')+row('Приглашать участников','Можно'))+group('Правила вступления',jump('security',access[state.join])),
  alerts:()=>group('Походы',picks('notify',['Все сообщения','Только упоминания','Выключены']),'Эта настройка действует только для вас.')+
    (state.notify===2?'':group('Звук',select('Сигнал','roomSound',['По умолчанию','Без звука'])))
}

function navigation() {
  const links = Object.entries(sections[scope])
  if(mode==='b') links.unshift(['home',['Сводка','layout-grid','#258bdf','обзор']])
  const filter = search.value.toLowerCase().trim()
  $('nav').innerHTML = links.map(([key,[title,name,color,terms]],i)=>{
    const profile = i===0
    const [,user,subtitle] = profiles[scope]
    if(!(title+' '+terms+(profile?' '+user+' '+subtitle:'')).toLowerCase().includes(filter)) return ''
    return '<button class="nav'+(profile?' profile':'')+'" data-page="'+key+'"'+(key===pages[index]?' aria-current="page"':'')+'>'+
      (profile?photo()+label(user,mode==='b'?title:subtitle):tile(name,color)+title)+'</button>'
  }).join('') || '<p>Разделов не найдено</p>'
}
function render() {
  const key = pages[index]
  document.body.classList.toggle('overview',mode==='b')
  const night = state.theme===2 || (state.theme===0 && dark.matches)
  document.body.classList.toggle('dark',night)
  $('#theme').innerHTML = icon(night?'sun':'moon')
  $('#back').disabled = index===0
  $('#next').disabled = index===pages.length-1
  $('h1').textContent = key==='home' ? 'Сводка' : sections[scope][key][0]
  $('#body').innerHTML = content[key]()
  document.querySelectorAll('header button').forEach(button=>button.setAttribute('aria-pressed',button.dataset.mode===mode || button.dataset.scope===scope))
  $('#hint').textContent = (mode==='a'?'А · Настройки по разделам.':'Б · Сводка и быстрые действия.')+' Изменения видны только в макете.'
  navigation()
}
function visit(page) {
  search.value = ''
  document.body.classList.remove('open')
  if(page && page!==pages[index]) pages.splice(++index,Infinity,page)
  render()
  $('#body').scrollTop = 0
}
function start() {
  index = -1
  pages = []
  visit(mode==='b'?'home':scope==='app'?'look':'security')
}
function change(key,value,control) {
  state[key] = value
  const selector = control.dataset.toggle ? '[data-toggle="'+key+'"]' :
    control.dataset.choice ? '[data-choice="'+key+'"][value="'+value+'"]' :
    control.type==='radio' ? '[name="'+key+'"]:checked' : '[data-key="'+key+'"]'
  render()
  $(selector)?.focus({preventScroll:true})
}
$('.search').insertAdjacentHTML('afterbegin',icon('search'))
search.oninput = navigation
search.onkeydown = e=>{if(e.key==='Enter') $('nav button')?.click()}
$('#back').innerHTML = $('#next').innerHTML = icon('chevron-right')
$('#side').innerHTML = icon('menu')
$('#side').onclick = ()=>document.body.classList.toggle('open')
$('#back').onclick = ()=>{index--;visit()}
$('#next').onclick = ()=>{index++;visit()}
$('#theme').onclick = ()=>{state.theme = document.body.classList.contains('dark')?1:2;render()}
$('#reset').onclick = ()=>{state = {...defaults};start()}
dark.onchange = render
document.addEventListener('keydown',e=>{
  if(dialog.open) return
  if(e.key==='Escape') {
    search.value = ''
    document.body.classList.remove('open')
    navigation()
  }
  if((e.metaKey||e.ctrlKey) && e.key.toLowerCase()==='f') {
    e.preventDefault()
    document.body.classList.add('open')
    search.focus()
    search.select()
  }
})
document.addEventListener('click',e=>{
  if(!e.target.closest('aside, #side')) document.body.classList.remove('open')
  const button = e.target.closest('button')
  if(!button) return
  const {scope:s,mode:m,page,toggle,choice} = button.dataset
  if(s||m) {
    scope = s || scope
    mode = m || mode
    start()
  }
  if(page) visit(page)
  if(toggle) change(toggle,!state[toggle],button)
  if(choice) change(choice,Number(button.value),button)
})
$('#body').oninput = e=>{
  if(e.target.type!=='range') return
  state.font = Number(e.target.value)
  $('output').textContent = state.font+' пт'
  $('.sample').style.fontSize = state.font+'px'
}
$('#cancel').onclick = ()=>dialog.close('cancel')
$('#confirm').onclick = ()=>dialog.close('confirm')
$('#body').onchange = e=>{
  const field = e.target
  const key = field.dataset.key
  if(!key) return
  const value = Number(field.value)
  if(!['join','history'].includes(key)) return change(key,value,field)
  const rule = key==='join'
  $('dialog h2').textContent = rule?'Изменить доступ к «Походам»?':'Изменить видимость истории?'
  $('dialog p').textContent = (rule?access:historyOptions)[value]+'. '+(rule?'Правило изменится для всех, кто захочет вступить.':'Изменение коснётся только новых сообщений.')
  dialog.returnValue = ''
  dialog.onclose = ()=>change(key,dialog.returnValue==='confirm'?value:state[key],field)
  dialog.showModal()
}
start()
