// Run with Node and Playwright installed. No Matrix account or server required.
const { chromium } = require('@playwright/test')
const assert = require('node:assert/strict')
const { pathToFileURL } = require('node:url')
const path = require('node:path')

async function test() {
  const browser = await chromium.launch({ channel: 'chrome' })
  try {
    const page = await browser.newPage()
    const errors = []
    page.on('pageerror', (e) => errors.push(e.message))
    page.on('request', (r) => {
      if (/^https?:/.test(r.url())) errors.push(r.url())
    })
    await page.goto(pathToFileURL(path.resolve(__dirname, process.argv[2] || 'index.html')).href)
    for (const width of [1366, 390]) {
      await page.setViewportSize({ width, height: 844 })
      const result = await page.evaluate(() => {
        const ids = Object.keys(screens)
        const overflow = []
        for (const id of ids) {
          stack = []
          go(id)
          const body = document.querySelector('.sheet .body') || app
          if (body.scrollWidth > body.clientWidth + 1) overflow.push(id)
        }
        stack = []
        go('room')
        return { count: ids.length, overflow }
      })
      assert(result.count > 0)
      assert.deepEqual(result.overflow, [])
      console.log(width, result.count)
    }
    await page.fill('#draft', 'Пример <b>текста</b>')
    await page.press('#draft', 'Enter')
    assert((await page.textContent('#history')).includes('Пример <b>текста</b>'))
    const click = (a) =>
      page
        .locator('[data-a="' + a + '"]:visible')
        .last()
        .click()
    await click('comment')
    await page.fill('#body', 'Проверка замечания')
    await click('saveNote')
    await click('approve')
    await page.reload()
    await click('comment')
    assert.equal(await page.inputValue('#body'), 'Проверка замечания')
    await click('dismiss')
    await click('map')
    const download = page.waitForEvent('download')
    await click('export')
    const text = require('node:fs').readFileSync(await (await download).path(), 'utf8')
    assert(text.includes('[✓] Переписка (#room) Телефон\n  Проверка замечания'))
    assert.deepEqual(errors, [])
  } finally {
    await browser.close()
  }
}
test().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
