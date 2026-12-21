// Run after npm run build. This test never loads the native bridge or a real client.
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { preview } from 'vite'

const server = await preview({
  root: fileURLToPath(new URL('../', import.meta.url)),
  preview: { host: '127.0.0.1', port: 0, open: false },
})
let browser
try {
  browser = await chromium.launch({ channel: process.env.RELAY_TEST_BROWSER || 'chrome' })
  const page = await browser.newPage({ viewport: { width: 820, height: 580 } })
  page.setDefaultTimeout(4000)
  const errors = []
  page.on('pageerror', (err) => errors.push(err.message))
  await page.addInitScript(() => {
    const provider = {
      name: 'Codex',
      auth: 'Signed in',
      models: [
        { id: 'a', name: 'Alpha', efforts: ['low', 'high'], context_window: 432000 },
        { id: 'b', name: 'Beta', efforts: [] },
        {
          id: 'gpt-6.3-astra',
          name: 'GPT-6.3-Astra',
          efforts: ['low', 'medium', 'high', 'xhigh', 'max', 'ultra', 'persistent'],
        },
      ],
      selected: 0,
      effort: 'low',
      loading: false,
      pending: false,
      limits: [
        { window: '5 hours', remaining: 40, reset: Math.floor(Date.now() / 1000) + 2 * 3600 + 600 },
        { window: 'Weekly', remaining: 80, reset: null },
      ],
    }
    const state = {
      fast: false,
      thread: 0,
      chats: [],
      title: 'New chat',
      history: [],
      measurements: [],
      providers: [
        provider,
        {
          name: 'Claude Code',
          auth: 'Sign in',
          models: [],
          selected: 0,
          effort: '',
          loading: false,
          pending: false,
          limits: [],
        },
      ],
      active: 0,
      ready: true,
      draft: '',
      project: null,
      notes: [],
      auto: false,
      approval: null,
      running: null,
      terminal: '',
      error: null,
      unreadable: 0,
      version: 'test',
    }
    window.calls = []
    window.fixture = state
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: () => 1,
      invoke: async (command, params) => {
        if (command !== 'relay') return 1
        const { action, data } = params
        window.calls.push({ action, data })
        if (action === 'fast') state.fast = data.enabled
        if (action === 'model') {
          provider.selected = provider.models.findIndex((m) => m.id === data.id)
          provider.effort = data.effort ?? provider.models[provider.selected].efforts[0] ?? ''
        }
        if (action === 'draft') state.draft = data.text
        if (action === 'new') {
          state.draft = ''
          state.measurements = []
          state.thread++
        }
        if (action === 'send') {
          state.history.push({ by: 'You', text: data.text, error: false })
          state.draft = ''
          provider.pending = true
          state.approval = { folder: 'Demo', command: 'Get-Date', changed: ['demo.txt'] }
        }
        if (action === 'approve') {
          state.measurements = [
            {
              model: 'Unknown cache',
              input: 120,
              output: 12,
              cached: null,
              thinking: null,
              window: null,
            },
            {
              model: 'Codex',
              input: 16822,
              cached: 11520,
              output: 6,
              thinking: 0,
              window: 432000,
              tier: { requested: 'priority', delivered: ['default'], responses: 1 },
            },
            { model: 'Claude', input: 2277, cached: 1635, output: 6, thinking: 0, window: 1000000 },
            {
              model: 'Antigravity',
              input: 12642,
              cached: 0,
              output: 32,
              thinking: 29,
              window: null,
            },
          ]
          state.approval = null
          state.running = 'Get-Date'
          state.terminal = 'PowerShell fixture'
        }
        if (action === 'stop') {
          provider.pending = false
          state.running = null
          state.history.push({
            by: 'Offline',
            text: '**Stopped** <img src=x onerror=alert(1)>',
            error: false,
            speed: 'downgraded',
          })
        }
        if (action === 'context')
          return {
            system: 'Relay rules',
            tools: '',
            raw: 'Relay rules\n' + JSON.stringify(state.history) + '\n' + state.draft,
            draft: state.draft,
            history: state.history.map((m) => ({ author: m.by, text: m.text })),
            notes: [],
            files: [],
          }
        return structuredClone(state)
      },
    }
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = (name) => page.getByRole('button', { name, exact: true })
  const key = (k) => page.keyboard.press(k)
  const draft = page.getByLabel('Message', { exact: true })
  await draft.fill('Context preview only')
  await button('Context').click()
  const top = page.locator('.ctx-top')
  const samples = page.locator('.ctx-sample')
  const count = (name) =>
    page
      .locator('summary')
      .filter({ has: page.getByText(name, { exact: true }) })
      .locator('strong')
      .innerText()
  await page.getByText('Draft', { exact: true }).click()
  assert.match(await top.innerText(), /Cache hit —/)
  assert.equal(await samples.count(), 0)
  assert.equal(await page.locator('.ctx-tile, .ctx-table strong').count(), 0)
  assert.match(await page.locator('.ctx-entries:visible').innerText(), /Context preview only/)
  await button('Raw').click()
  assert.match(await page.locator('.ctx-raw').innerText(), /Context preview only/)
  await button('Overview').click()
  await button('Chat').click()
  await button('Alpha Low').click()
  const slider = page.getByRole('slider')
  assert.equal(await slider.getAttribute('max'), '1')
  await slider.press('End')
  await page.locator('.effort strong', { hasText: 'High' }).waitFor()
  assert.equal(await page.getByTitle('Persistent effort').count(), 0)
  await button('Fast mode').click()
  await page.locator('.quick[aria-pressed=true]').waitFor()
  assert.equal(await slider.inputValue(), '1')
  await button('Fast mode').click()
  await page.getByTitle('Reset effort').click()
  await page.locator('.effort strong', { hasText: 'Low' }).waitFor()
  await button('Select model').click()
  assert.equal(await button('Alpha').getAttribute('aria-pressed'), 'true')
  await key('Escape')
  await slider.waitFor()
  await button('Select model').click()
  await button('GPT-6.3 Astra').click()
  await page.locator('.model-link', { hasText: 'GPT-6.3 Astra' }).waitFor()
  assert.equal(await slider.getAttribute('max'), '5')
  await page.getByTitle('Persistent effort').click()
  await page.locator('.model-button', { hasText: 'Persistent' }).waitFor()
  await page.getByTitle('Persistent effort').click()
  await page.locator('.model-button', { hasText: 'Ultra' }).waitFor()
  await button('Select model').click()
  await button('Beta').click()
  await page.getByText('Automatic effort').waitFor()
  await slider.waitFor({ state: 'hidden' })
  await key('Escape')
  assert.equal(await page.locator('.model-button').innerText(), 'Beta')
  await draft.fill('Draft before switch')
  await key('Control+n')
  await page.waitForFunction(() => window.calls.some((c) => c.action === 'new'))
  const actions = await page.evaluate(() => window.calls.map((c) => c.action))
  assert.ok(actions.indexOf('draft') >= 0 && actions.indexOf('draft') < actions.indexOf('new'))
  await draft.fill('Test approval')
  await key('Shift+Enter')
  assert.equal(await draft.inputValue(), 'Test approval\n')
  assert.ok(!(await page.evaluate(() => window.calls.some((c) => c.action === 'send'))))
  await key('Control+Enter')
  assert.ok(!(await page.evaluate(() => window.calls.some((c) => c.action === 'send'))))
  await draft.fill('Test approval')
  await key('Enter')
  await page.locator('.approval').waitFor()
  assert.match(await page.locator('.approval').innerText(), /demo.txt/)
  await button('Run once').click()
  assert.equal(await page.locator('.shell pre').innerText(), 'PowerShell fixture')
  await page.locator('.shell button').click()
  await page.locator('.shell pre').waitFor({ state: 'hidden' })
  await button('Context').click()
  await samples.last().waitFor()
  assert.equal(await samples.count(), 4)
  assert.match(await top.innerText(), /12,642 \/ —/)
  assert.match(await top.innerText(), /Cache hit 0\.00%/)
  assert.equal(await count('Cached input'), '0')
  assert.equal(await count('Output'), '32')
  assert.equal(await count('Thinking'), '29')
  assert.equal(await count('Total'), '12,674')
  assert.equal(await button('Inspect Cached input').count(), 0)
  await button('Cache').click()
  assert.match(await samples.first().getAttribute('title'), /Unavailable/)
  assert.match(await samples.last().getAttribute('title'), /0 tokens/)
  await samples.first().click()
  assert.match(await top.innerText(), /Cache hit —/)
  assert.equal(await count('Input'), '120')
  assert.equal(
    await page
      .locator('summary')
      .filter({ hasText: /Thinking|Cached input/ })
      .count(),
    0,
  )
  await samples.nth(1).click()
  assert.match(await top.innerText(), /16,822 \/ 432,000/)
  assert.match(await top.innerText(), /Cache hit 68\.48%/)
  assert.equal(await count('Cached input'), '11,520')
  assert.equal(await count('Other input'), '5,302')
  assert.equal(await count('Thinking'), '0')
  assert.equal(await count('Speed'), 'Fast requested · Default delivered')
  assert.equal(await page.locator('.ctx-table .tier-miss').count(), 1)
  await button('Inspect Cached input').click()
  assert.match(await page.locator('.ctx-entries:visible').innerText(), /read from the prompt cache/)
  await samples.nth(2).click()
  assert.match(await top.innerText(), /2,277 \/ 1,000,000/)
  assert.match(await top.innerText(), /Cache hit 71\.81%/)
  assert.equal(await count('Cached input'), '1,635')
  assert.equal(await count('Other input'), '642')
  assert.equal(await page.locator('.ctx-table .tier').count(), 0)
  await button('Total').click()
  assert.equal(await button('Total').getAttribute('aria-pressed'), 'true')
  assert.match(await samples.nth(2).getAttribute('title'), /2,283 tokens/)
  await button('Raw').click()
  assert.match(await page.locator('.ctx-raw').innerText(), /Test approval/)
  await button('Overview').click()
  assert.equal(await samples.nth(2).getAttribute('aria-pressed'), 'true')
  await samples.last().click()
  await page.evaluate(() => {
    const records = window.fixture.measurements
    records.push(
      ...Array.from({ length: 500 }, (_, i) => ({
        ...records[1],
        model: 'Long model name '.repeat(15) + i,
        input: 123456789,
        cached: 100000000,
        window: 200000000,
      })),
    )
  })
  await samples.nth(503).waitFor()
  assert.equal(await count('Total'), '123,456,795')
  assert.match(await top.innerText(), /123,456,789 \/ 200,000,000/)
  assert.ok(
    await page
      .locator('.ctx-bars')
      .evaluate(
        (bars) =>
          bars.scrollWidth > bars.clientWidth &&
          bars.scrollLeft + bars.clientWidth >= bars.scrollWidth - 1 &&
          [...bars.children].every(
            (b) => b.firstElementChild.offsetWidth > 0 && b.firstElementChild.offsetHeight > 0,
          ),
      ),
  )
  assert.deepEqual(
    await page
      .locator('.context,.ctx-top,.ctx-table,summary,summary strong,.ctx-chart,.ctx-axis')
      .evaluateAll((nodes) =>
        nodes
          .filter((el) => el.scrollWidth > el.clientWidth + 1)
          .map((el) => el.className || el.tagName),
      ),
    [],
  )
  await samples.first().click()
  assert.equal(await count('Input'), '120')
  await button('Stop').click()
  await button('Chat').click()
  assert.equal(await page.locator('.markdown strong').innerText(), 'Stopped')
  assert.equal(await page.locator('.markdown img').count(), 0)
  const badge = page.locator('.speed.downgraded')
  assert.equal(await badge.innerText(), 'Fast not delivered')
  assert.match(await badge.getAttribute('title'), /Fast requested/)
  assert.equal(await page.locator('.speed').count(), 1)
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.action === 'send').length), 1)
  assert.equal(
    await page.evaluate(() => window.calls.find((c) => c.action === 'approve').data.text),
    'once',
  )
  assert.match(
    await page.locator('.usage .limits .reset').first().innerText(),
    /^Resets in 2h 1\dm$/,
  )
  assert.equal(await page.locator('.usage .limits .reset').count(), 1)
  await page.locator('.usage .connect').click()
  assert.deepEqual(
    await page.evaluate(() => window.calls.find((c) => c.action === 'login')?.data.index),
    1,
  )
  assert.equal(await page.locator('header button', { hasText: 'Code' }).count(), 0)
  assert.deepEqual(errors, [])
  console.log('Shared UI smoke test passed at 820 × 580')
} finally {
  await browser?.close()
  await server.close()
}
