// NODE_PATH=$(npm root -g) node prototype/settings.test.cjs [../target/Federra-Settings.html]
const { chromium } = require('@playwright/test')
const assert = require('node:assert/strict')
const { pathToFileURL } = require('node:url')
const path = require('node:path')

async function test() {
  const browser = await chromium.launch({channel:'chrome'})
  try {
    const page = await browser.newPage({viewport:{width:1140,height:840}})
    const errors = []
    page.on('pageerror',e=>errors.push(e.message))
    page.on('requestfailed',r=>errors.push(r.url().slice(0,80)))
    page.on('request',r=>{if(/^https?:/.test(r.url())) errors.push('external request')})
    page.setDefaultTimeout(2500)
    await page.goto(pathToFileURL(path.resolve(__dirname,process.argv[2] || 'settings.html')).href)
    const click = selector=>page.click(selector)
    const heading = ()=>page.textContent('h1')
    assert.equal(await heading(),'Оформление')
    await click('[data-choice=theme][value="2"]')
    assert.equal(await page.locator('body.dark').count(),1)
    await click('#theme')
    await page.fill('input[type=search]','звук')
    await page.press('input[type=search]','Enter')
    assert.equal(await heading(),'Уведомления')
    await click('[data-toggle=sound]')
    await click('#back')
    assert.equal(await heading(),'Оформление')
    await click('#next')
    assert.equal(await page.getAttribute('[data-toggle=sound]','aria-checked'),'false')
    await click('[data-scope=room]')
    for(const action of ['cancel','confirm']) {
      await click('input[name=join][value="2"]')
      await click('#'+action)
      await page.waitForSelector('input[name=join][value="'+(action==='cancel'?0:2)+'"]:checked')
    }
    await click('[data-mode=b]')
    assert.match(await page.textContent('.jump[data-page=security]'),/Любой/)
    await click('[data-scope=app]')
    assert.equal(await page.getAttribute('[data-toggle=sound]','aria-checked'),'false')
    await click('#reset')
    assert.equal(await page.getAttribute('[data-toggle=sound]','aria-checked'),'true')
    for(const mode of ['a','b']) {
      await click('[data-mode='+mode+']')
      for(const scope of ['app','room']) {
        await click('[data-scope='+scope+']')
        for(const link of await page.locator('nav button').all()) {
          await link.click()
          assert.ok(await heading())
          assert.ok(await page.locator('#body section').count())
          assert.ok(await page.evaluate(()=>[...document.images].every(i=>i.naturalWidth>0)))
          await page.setViewportSize({width:320,height:568})
          assert.ok(await page.evaluate(()=>['body','header','#body','.bar'].every(s=>{
            const el = document.querySelector(s)
            return el.scrollWidth <= el.clientWidth+1
          })),await heading())
          await page.setViewportSize({width:1140,height:840})
        }
      }
    }
    await page.setViewportSize({width:390,height:720})
    await click('#side')
    await click('nav [data-page=security]')
    await click('input[name=history][value="2"]')
    await page.keyboard.press('Escape')
    await page.waitForSelector('input[name=history][value="1"]:checked')
    assert.deepEqual(errors,[])
  } finally {await browser.close()}
}
test().catch(error=>{console.error(error);process.exitCode=1})
