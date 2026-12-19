// Optional Chromium test. Set CHROME to an installed browser and make
// playwright-core available on NODE_PATH. Run after cargo build --release.
const {chromium} = require('playwright-core')
const {spawn, execFileSync} = require('node:child_process')
const {mkdtempSync, rmSync} = require('node:fs')
const {tmpdir} = require('node:os')
const {join, resolve} = require('node:path')
const {randomUUID} = require('node:crypto')
const {once} = require('node:events')
const {createServer} = require('node:net')
const {strict: assert} = require('node:assert')

async function check(browser, base, demo) {
  const ctx = await browser.newContext({locale:'en-US', permissions:['clipboard-read','clipboard-write']})
  const page = await ctx.newPage()
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  page.setDefaultTimeout(6000)
  const goto = async path => {
    await page.goto(base + path)
    await page.waitForSelector('html:not(.loading)')
  }
  async function exportCard(target, name) {
    await page.click('#kitShare')
    await page.click('#copyCard')
    const markdown = await page.evaluate(() => navigator.clipboard.readText())
    assert(markdown.endsWith('](./' + name + ')](' + target + ')'))
    const download = page.waitForEvent('download')
    await page.click('#saveCard')
    const file = await download
    assert.equal(await file.failure(), null)
    assert.equal(file.suggestedFilename(), name)
    await page.click('#closeCard')
  }
  await page.goto(demo)
  await page.click('[data-point=faq]')
  const before = await page.innerText('#pv')
  await page.click('#simulate')
  assert.notEqual(before, await page.innerText('#pv'))
  await page.selectOption('#kitFormat', 'Markdown')
  assert.equal(await page.inputValue('#kitCode'), '![](https://stats.example.org/a/manual/faq.gif)')
  await exportCard('https://w-world-labs.github.io/counting-rust/', 'counting-manual-faq.png')
  await page.setViewportSize({width:375,height:780})
  await page.selectOption('#language', 'zh-CN')
  assert.match(await page.innerText('h1'), /教程/)
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))

  await goto('/')
  await page.click('#githubOpen')
  await page.fill('.githubCard [name=repo]','https://evil.example/owner/repo')
  await page.fill('.githubCard [name=project]','manual')
  await page.click('.githubCard [type=submit]')
  assert.equal(await page.isVisible('.githubCard textarea'),false)
  await page.keyboard.press('Escape')
  await page.click('#firstHelp')
  await page.keyboard.press('Escape')
  await page.click('#firstHide')
  await goto('/')
  assert.equal(await page.isVisible('#welcome'), false)
  for (let i=0;i<3;i++) await ctx.request.get(base+'/a/manual/install.gif',{headers:{Referer:'https://example.org/'}})
  await goto('/r/manual')
  await page.selectOption('#kitPoint', 'install')
  await page.click('#kitCopy')
  assert.match(await page.evaluate(() => navigator.clipboard.readText()), /manual\/install\.gif/)
  await page.click('#kitGithub')
  await page.fill('.githubCard [name=repo]', 'https://github.com/W-World-Labs/counting-rust')
  await page.click('.githubCard [type=submit]')
  await page.waitForFunction(()=>document.querySelector('.githubCard img')?.naturalWidth>0)
  assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),
    '[![Counting · W-World-Labs/counting-rust]('+base+'/card/manual.svg?repo=W-World-Labs/counting-rust&point=install)]('+base+'/r/manual?point=install)')
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
  await page.keyboard.press('Escape')
  await exportCard(base+'/r/manual', 'counting-manual.png')
  await page.selectOption('#language','zh-CN')
  assert.equal(await page.innerText('#kitShare'), '分享统计卡片')
  assert.equal(await page.inputValue('#kitPoint'), 'install')
  await goto('/r/manual?point=install')
  await exportCard(base+'/r/manual?point=install', 'counting-manual-install.png')
  await goto('/r/manual?source=example.org')
  assert.equal(await page.locator('#kitShare').count(), 0)

  const password = randomUUID()
  const response = await ctx.request.post(base+'/r/hidden',{headers:{Origin:base},maxRedirects:0,
    form:{action:'create',visibility:'private',password,confirm:password}})
  assert.equal(response.status(),303)
  await goto('/r/hidden')
  assert(await page.isVisible('#kitCopy'))
  assert.equal(await page.locator('#kitShare').count(),0)
  assert.equal(await page.locator('#kitGithub').count(),0)
  const blocked = await ctx.request.get(base+'/card/hidden.svg?repo=owner/repo')
  assert.equal(blocked.status(),404)
  assert(blocked.headers()['x-counting-id'])
  assert.deepEqual(errors,[])
}

async function main() {
  const socket = createServer().listen(0,'127.0.0.1')
  await once(socket,'listening')
  const port = String(socket.address().port)
  await new Promise(done => socket.close(done))
  const dir = mkdtempSync(join(tmpdir(),'counting-test-'))
  let browser, server
  try {
    execFileSync('python3',['scripts/demo.py',join(dir,'site')])
    server = spawn(resolve('target/release/counting-rust'),['standalone'],{cwd:dir,env:{PORT:port}})
    const ready = once(server.stdout,'data')
    browser = await chromium.launch({executablePath:process.env.CHROME})
    await ready
    await check(browser,'http://127.0.0.1:'+port,'file://'+join(dir,'site/index.html'))
  } finally {
    await browser?.close()
    if (server?.pid && server.exitCode === null && server.signalCode === null) {
      const closed = once(server,'exit')
      server.kill()
      await closed
    }
    rmSync(dir,{recursive:true,force:true})
  }
}
main().catch(e=>{console.error(e);process.exitCode=1})
