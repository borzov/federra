// Локальный макет. Данные живут только до перезагрузки.
const $ = s => document.querySelector(s)
const icon = name => `<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${icons[name]}</svg>`
const safe = s => String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;')
const photo = n => `<img alt="" src="img/${n}.jpg">`
const button = (go, label, cls='') => `<button class="${cls}" data-go="${go}">${label}</button>`
const row = (go, name, label, cls='') => button(go, icon(name)+'<span>'+label+'</span>'+icon('chevron-right'), 'row '+cls)
const group = html => '<div class="group">'+html+'</div>'
const panel=$('#panel'), popup=$('#popup'), dialog=$('dialog'), main=$('main'), draft=$('#draft')
const rooms=[
 ['Июль в Альпах','Тогда беру билеты на девять!','peak','14:32'],
 ['Анна Рид','Фотографии пришлю вечером',44,'14:20',2],
 ['Студия дизайна','Майя: Можно смотреть макет','pine','13:48',3],
 ['Леонид Белов','Голосовое сообщение',33,'12:50'],
 ['Семья','Кто приедет на выходных?','camp','11:04'],
 ['Майя Ким','Отлично, спасибо!',32,'Вчера'],
 ['Книжный клуб','Список на следующий месяц','trail','Вчера'],
 ['Нора Ли','До завтра!',46,'Пн']
].map(([name,last,pic,time,unread],i)=>({name,pic,time,unread,draft:'',topic:'Планы и фотографии',messages:i?[[0,last,time]]:[
 [0,'Как насчёт поездки в июле?','14:21'],[1,'Я за! Какие даты подойдут?','14:23'],
 [0,'С 9 по 16 июля. Сначала остановимся у озера.','14:26','lake'],
 [0,'Оттуда до тропы всего десять минут.','14:27'],[1,last,time]
]}))
const people=[['Анна Рид',44,'Организатор'],['Леонид Белов',33,'Участник'],['Саша Ким',12,'Вы'],['Майя Ким',32,'Участница']]
const contacts=[['Нора Ли',46,'@nora:example.org'],['Иван Серов',68,'@ivan:example.org'],['Алекс Орлов',75,'@alex:example.org']]
const scenarios={
 chat:['Чат','Список и переписка','Нажмите имя чата или откройте меню сообщения правой кнопкой.'],
 menu:['Меню','Команды чата','Частые действия вверху, настройки отделены. Проверьте стрелки и Esc.'],
 search:['Поиск','Поиск в чате','Введите «озера», выберите автора или сегодняшнюю дату. Черновик останется на месте.'],
 members:['Участники','Приглашение','Внизу списка откройте «Приглашение», найдите Нору и подтвердите выбор.'],
 room:['Комната','Настройки комнаты','Измените название и описание в обзоре. Откройте настройки уведомлений.'],
 settings:['Настройки','Настройки Federra','Попробуйте крупный текст и тёмную тему. Изменения действуют только в макете.']
}
let current=0, tab=0, selected=0, candidate, opener, timer
const room=()=>rooms[current]
for(const r of rooms)r.members=[...people]
const emojis=['👍','❤️','😂','🔥','👏','🎉','😮','🥰','🤝','✨','🤔','🙌','😊','😎','💪','👀','🚀','💯']
const prefs={size:'15',sound:'Системный',alerts:'Все сообщения',lock:'5 минут',theme:'Светлая',preview:true,contrast:false}
function hint(key){
 const [_,title,detail]=scenarios[key]
 $('footer b').textContent=title
 $('footer span').textContent=detail
 document.querySelectorAll('nav button').forEach(b=>b.setAttribute('aria-pressed',b.dataset.go===key))
}
function notify(text){
 clearTimeout(timer)
 $('#notice').textContent=text
 $('#notice').hidden=false
 timer=setTimeout(()=>$('#notice').hidden=true,2400)
}
function list(){
 $('#tabs').innerHTML=['Все','Личные','Группы','Новые'].map((t,i)=>button('tab'+i,t).replace('<button',`<button aria-pressed="${tab===i}"`)).join('')
 $('#rooms').innerHTML=rooms.map((r,i)=>{
  if(!r.name.toLowerCase().includes($('#filter').value.toLowerCase())||![true,i%2,!(i%2),r.unread][tab])return ''
  const preview=r.draft?'Черновик: '+r.draft:r.messages.at(-1)?.[1]||'Нет сообщений'
  return button('open'+i,photo(r.pic)+`<span><time>${r.time}</time><b>${r.star?'★ ':''}${safe(r.name)}</b>${r.unread?'<em>'+r.unread+'</em>':''}<small>${prefs.preview?safe(preview):'Сообщение'}</small></span>`,'room'+(current===i?' active':''))
 }).join('')||'<p>Ничего не найдено</p>'
}
function historyView(){
 const r=room(), search=!$('#search').hidden
 $('.title img').src='img/'+r.pic+'.jpg'
 $('.title b').innerHTML=safe(r.name)+' '+icon('lock-keyhole')
 $('.title small').textContent=current%2?'Личный чат':r.members.filter(m=>m[2]!=='Приглашение отправлено').length+' участника · 2 в сети'
 $('#sender').options[1].textContent=current%2?r.name:'Анна'
 const results=r.messages.map(([mine,text,time,img,reaction],i)=>{
  if(search&&(!text.toLowerCase().includes($('#query').value.toLowerCase())||($('#sender').selectedIndex&&$('#sender').selectedIndex!==mine+1)||($('#date').value&&$('#date').value!==new Date().toLocaleDateString('sv-SE'))))return ''
  const more=button('msg'+i,icon('ellipsis'),'react').replace('<button','<button aria-label="Действия сообщения"')
  return `<div class="message ${mine?'mine':''}" data-index="${i}">${mine?more:photo(current%2?r.pic:44)}<div class="bubble">${mine||current%2?'':'<b>Анна Рид</b>'}${img?photo(img):''}${safe(text)}${reaction?' '+reaction:''}<time>${time}${mine?' ✓✓':''}</time></div>${mine?'':more}</div>`
 }).join('')
 $('#history').innerHTML='<div class="day">'+(results?'Сегодня':'Нет сообщений по этим условиям')+'</div>'+results
 $('#history').scrollTop=$('#history').scrollHeight
}
function showPanel(title,content,back){
 panel.hidden=false
 panel.innerHTML=`<div class="bar">${back?button(back,icon('arrow-left')).replace('<button','<button aria-label="Назад"'):''}<b>${title}</b><button data-go="chat" aria-label="Закрыть">${icon('x')}</button></div><div class="scroll">${content}</div>`
 panel.querySelector('input,button')?.focus()
}
function sheet(title,content){
 dialog.innerHTML=`<div class="bar"><b id="sheetTitle">${title}</b><button data-go="close" aria-label="Закрыть">${icon('x')}</button></div>${content}`
 dialog.setAttribute('aria-labelledby','sheetTitle')
 if(!dialog.open)dialog.showModal()
}
function menu(content,anchor){
 popup.hidden=false
 popup.innerHTML=content
 const a=anchor.getBoundingClientRect(), m=main.getBoundingClientRect()
 popup.style.left=Math.max(6,Math.min(m.width-popup.offsetWidth-6,a.left-m.left+(a.left>m.left+m.width/2?a.width-popup.offsetWidth:0)))+'px'
 popup.style.top=Math.max(6,a.bottom+popup.offsetHeight+10>m.bottom?a.top-m.top-popup.offsetHeight-5:a.bottom-m.top+5)+'px'
 popup.querySelector('button').focus()
}
function closeMenu(){
 popup.hidden=true
 opener?.focus()
}
function choice(label,key,values){
 return `<label class="line">${label}<select data-pref="${key}">${values.map(v=>`<option ${v===prefs[key]?'selected':''}>${v}</option>`).join('')}</select></label>`
}
function toggle(label,key){
 return `<label class="line">${label}<input type="checkbox" data-pref="${key}" ${prefs[key]?'checked':''}></label>`
}
function appearance(){
 document.documentElement.classList.toggle('dark',prefs.theme==='Тёмная')
 document.documentElement.classList.toggle('contrast',prefs.contrast)
 document.documentElement.style.setProperty('--size',prefs.size+'px')
 $('#theme').innerHTML=icon(prefs.theme==='Тёмная'?'sun':'moon')
 list()
}
function settings(key){
 const personal=['settings','privacy'].includes(key)
 const tabs=personal?{settings:'Оформление',privacy:'Безопасность'}:{room:'Обзор',alerts:'Уведомления'}
 let body='<div class="segment">'+Object.entries(tabs).map(([k,t])=>button(k,t).replace('<button',`<button aria-pressed="${key===k}"`)).join('')+'</div>'
 if(key==='room')body+=group(`<div class="line">${photo(room().pic)}<span><b>${safe(room().name)}</b><small>${safe(room().topic)}</small></span>${button('edit','Изменить…','action')}</div>`)+group(row('members','users','Участники и роли'))+'<p>Изменения видны всем участникам комнаты.</p>'
 if(key==='alerts')body+=group(choice('Уведомлять','alerts',['Все сообщения','Упоминания','Никогда'])+choice('Звук','sound',['Системный','Тихий','Без звука']))
 if(key==='settings')body+=group(choice('Тема','theme',['Светлая','Тёмная'])+choice('Размер текста','size',['13','15','17','19'])+toggle('Показывать текст в списке','preview')+toggle('Повысить контраст','contrast'))+'<p>Предпросмотр</p><div class="message mine"><div class="bubble" style="font-size:var(--size)">До встречи у озера!</div></div>'
 if(key==='privacy')body+=group(choice('Автоблокировка','lock',['1 минута','5 минут','15 минут'])+row('devices','shield-check','Устройства'))+'<p>Эти настройки относятся только к демонстрации.</p>'
 sheet(personal?'Настройки Federra':'Настройки комнаты',body)
 hint(personal?'settings':'room')
}
function matches(){
 const q=$('#person').value.toLowerCase().trim()
 $('#hits').innerHTML=contacts.map(([name,pic,id],i)=>!room().members.some(m=>m[0]===name)&&(name+' '+id).toLowerCase().includes(q)?button('person'+i,photo(pic)+'<span><b>'+name+'</b><small>'+id+'</small></span>','row'):'').join('')||'<p>Нет совпадений</p>'
}
function go(k,anchor){
 if(anchor?.closest('nav')){main.classList.remove('list');panel.hidden=true}
 if(anchor&&!popup.contains(anchor))opener=anchor
 popup.hidden=true
 if(['room','alerts','settings','privacy'].includes(k))return settings(k)
 if(k==='close'){dialog.close();hint(panel.hidden?'chat':'members');return}
 if(k==='edit'){
  sheet('Изменить комнату',`<label>Название<input id="name" maxlength="60" value="${safe(room().name)}"></label><label>Описание<input id="topic" value="${safe(room().topic)}"></label><div class="line">${button('room','Отмена')}${button('save','Сохранить','primary')}</div>`)
  $('#name').focus();return
 }
 if(k==='save'){
  if(!$('#name').value.trim())return $('#name').focus()
  room().name=$('#name').value.trim();room().topic=$('#topic').value.trim()
  list();historyView();panel.hidden=true;return settings('room')
 }
 if(k==='devices'){sheet('Устройства',group(row('privacy','laptop','Этот Mac · подтверждён'))+button('privacy','Назад'));return}
 if(dialog.open)dialog.close()
 if(k==='new'){
  sheet('Новый чат',group(rooms.map((r,i)=>i%2?button('open'+i,photo(r.pic)+safe(r.name),'row'):'').join('')))
  return
 }
 if(k.startsWith('tab')){tab=Number(k.at(-1));return list()}
 if(k.startsWith('open')){
  current=Number(k.at(-1));room().unread=0;draft.value=room().draft;list();k='chat'
 }
 if(k==='menu'){
  if(anchor.closest('nav')){$('#search').hidden=true;historyView()}
  hint('menu')
  return menu(row('info','info','Информация о чате')+row('star','star',room().star?'Убрать из избранного':'В избранное')+row('alerts','bell','Уведомления…')+'<hr>'+row('room','settings','Настройки комнаты…'),anchor.closest('nav')?$('.tools button:last-child'):anchor)
 }
 if(k.startsWith('star')){
  const target=k==='star'?room():rooms[Number(k.at(-1))]
  target.star=!target.star;list();notify(target.star?'Добавлено в избранное':'Удалено из избранного');hint('chat');return}
 if(k==='attach')return menu(row('sample','image','Фото, видео или файл…')+row('sample','chart-column','Опрос…')+row('sample','map-pin','Геопозиция…')+'<hr>'+row('media','layers','Медиа и файлы'),anchor)
 if(k==='sample')return notify('Выбор файла или данных в макете отключён')
 if(k.startsWith('msg')||k==='emoji'){
  selected=k==='emoji'?-1:Number(k.slice(3))
  const grid='<div class="emoji">'+emojis.slice(0,selected<0?18:6).map((e,i)=>button('react'+i,e)).join('')+'</div>'
  return menu(grid+(selected<0?'':'<hr>'+row('reply','reply','Ответить')+row('details','info','О сообщении')+(room().messages[selected][0]?'<hr>'+row('delete','trash-2','Удалить…','danger'):'')),anchor)
 }
 if(k.startsWith('react')){
  const e=emojis[Number(k.slice(5))]
  if(selected<0){draft.setRangeText(e,draft.selectionStart,draft.selectionEnd,'end');room().draft=draft.value;draft.focus()}
  else {const msg=room().messages[selected];msg[4]=msg[4]===e?'':e;historyView()}
  return
 }
 if(k==='reply'){draft.value='> '+room().messages[selected][1]+'\n'+draft.value;room().draft=draft.value;return draft.focus()}
 if(k==='details')return sheet('О сообщении','<p>Сегодня, '+room().messages[selected][2]+'</p>'+group('<div class="line">'+safe(room().messages[selected][1])+'</div>'))
 if(k==='delete')return sheet('Удалить сообщение?', '<p>Удаление изменит только макет.</p><div class="line">'+button('close','Отмена')+button('remove','Удалить','danger')+'</div>')
 if(k==='remove'){room().messages.splice(selected,1);list();historyView();return}
 main.classList.remove('list')
 panel.hidden=true
 $('#search').hidden=k!=='search'
 hint(scenarios[k]?k:['invite','members'].includes(k)?'members':'chat')
 if(k==='search')$('#query').focus()
 if(k==='info')showPanel('Информация о чате','<div class="profile">'+photo(room().pic)+'<h2>'+safe(room().name)+'</h2><p>'+safe(room().topic)+'</p></div>'+group(row('room','settings','Настройки комнаты')+row('members','users','Участники и роли')+row('media','layers','Медиа и файлы')))
 if(k==='media')showPanel('Медиа и файлы',room().messages.some(m=>m[3])?'<img style="width:100%;height:auto;border-radius:12px" alt="Озеро" src="img/lake.jpg">':'<p>Пока нет вложений</p>','info')
 if(k==='members'){
  showPanel('Участники и роли','<label class="field">'+icon('search')+'<input type="search" id="member" placeholder="Найти участника" aria-label="Найти участника"></label>'+group(room().members.map(([name,pic,role])=>`<div class="row">${photo(pic)}<span><b>${name}</b><small>${role}</small></span></div>`).join(''))+button('invite',icon('user-plus')+'Приглашение','row action'),'info')
  $('#member').oninput=e=>panel.querySelectorAll('.group .row').forEach(el=>el.hidden=!el.textContent.toLowerCase().includes(e.target.value.toLowerCase()))
 }
 if(k==='invite'){
  showPanel('Приглашение','<label class="field">'+icon('search')+'<input type="search" id="person" placeholder="Имя или Matrix ID" aria-label="Имя или Matrix ID"></label><div class="group" id="hits"></div><p>Демонстрационные контакты. Сетевых запросов нет.</p>','members')
  $('#person').oninput=matches;matches();$('#person').focus()
 }
 if(k.startsWith('person')){
  candidate=contacts[Number(k.at(-1))]
  panel.hidden=false;hint('members')
  sheet('Пригласить в «'+safe(room().name)+'»?',group('<div class="line">'+photo(candidate[1])+'<span>'+candidate[0]+'<small>'+candidate[2]+'</small></span></div>')+'<div class="line">'+button('close','Отмена')+button('confirm','Пригласить','primary')+'</div>')
 }
 if(k==='confirm'){
  if(!room().members.some(p=>p[0]===candidate[0]))room().members.push([candidate[0],candidate[1],'Приглашение отправлено'])
  go('members');return notify('Приглашение показано в макете')
 }
 historyView()
}
$('nav').innerHTML=Object.entries(scenarios).map(([key,[title]])=>button(key,title)).join('')
document.querySelectorAll('[data-icon]').forEach(i=>i.innerHTML=icon(i.dataset.icon))
document.querySelectorAll('button[title]').forEach(b=>b.setAttribute('aria-label',b.title))
$('#theme').onclick=()=>{prefs.theme=prefs.theme==='Светлая'?'Тёмная':'Светлая';appearance()}
$('#filter').oninput=list
$('#back').onclick=()=>main.classList.add('list')
$('#search').oninput=historyView
$('#rooms').oncontextmenu=e=>{
 const b=e.target.closest('.room')
 if(!b)return
 e.preventDefault()
 opener=b
 const i=Number(b.dataset.go.at(-1))
 menu(row('open'+i,'message-circle','Открыть чат')+row('star'+i,'star',rooms[i].star?'Убрать из избранного':'В избранное'),b)
}
$('#history').oncontextmenu=e=>{
 const msg=e.target.closest('.message')
 if(msg){e.preventDefault();go('msg'+msg.dataset.index,msg.querySelector('button'))}
}
draft.oninput=()=>room().draft=draft.value
$('#composer').onsubmit=e=>{
 e.preventDefault()
 if(!draft.value.trim())return
 room().messages.push([1,draft.value.trim(),new Date().toLocaleTimeString('ru',{hour:'2-digit',minute:'2-digit'})])
 room().draft=draft.value='';go('chat');list();draft.focus()
}
dialog.onchange=e=>{
 const p=e.target.dataset.pref
 if(p){prefs[p]=e.target.type==='checkbox'?e.target.checked:e.target.value;appearance()}
}
dialog.oncancel=()=>hint(panel.hidden?'chat':'members')
document.onclick=e=>{
 const b=e.target.closest('[data-go]')
 if(b)go(b.dataset.go,b)
 else if(!popup.contains(e.target))popup.hidden=true
}
document.onkeydown=e=>{
 if(dialog.open)return
 if(e.key==='Escape'){
  if(!popup.hidden){closeMenu();hint('chat')}
  else if(!panel.hidden&&panel.querySelector('[aria-label="Назад"]'))panel.querySelector('[aria-label="Назад"]').click()
  else go('chat')
 }
 if(!popup.hidden&&['ArrowDown','ArrowUp'].includes(e.key)){
  e.preventDefault()
  const items=[...popup.querySelectorAll('button')]
  items[(items.indexOf(document.activeElement)+(e.key==='ArrowDown'?1:-1)+items.length)%items.length].focus()
 }
 if((e.metaKey||e.ctrlKey)&&['f',','].includes(e.key)){e.preventDefault();go(e.key==='f'?'search':'settings')}
}
appearance();go('chat')
