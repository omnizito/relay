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
      company: 'OpenAI',
      permission: null,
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
      autoCompact: true,
      autoCompactTokens: 475000,
      thread: 0,
      chats: [],
      title: 'New chat',
      history: [],
      measurements: [],
      providers: [
        provider,
        {
          name: 'Claude Code',
          company: 'Anthropic',
          permission: null,
          auth: 'Sign in',
          models: [],
          selected: 0,
          effort: '',
          loading: false,
          pending: false,
          limits: [],
        },
        {
          name: 'Antigravity',
          company: 'Google',
          permission: null,
          auth: 'Signed in',
          models: [],
          selected: 0,
          effort: '',
          loading: false,
          pending: false,
          limits: [
            { group: 'Gemini Models', window: '5 hours', remaining: 100, reset: null },
            { group: 'Gemini Models', window: 'Weekly', remaining: 75, reset: null },
            { group: 'Claude and GPT models', window: '5 hours', remaining: 100, reset: null },
            { group: 'Claude and GPT models', window: 'Weekly', remaining: 100, reset: null },
          ],
        },
      ],
      active: 0,
      ready: true,
      draft: '',
      project: null,
      mcpServers: [],
      notes: [],
      auto: false,
      approval: null,
      review: null,
      appliedEdits: [],
      partial: '',
      toolRunning: false,
      running: null,
      terminal: '',
      commandRuns: [],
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
        if (command === 'provider_plugins')
          return [{ id: 'docs@example', name: 'Docs', enabled: true }]
        if (command !== 'relay') return 1
        const { action, data } = params
        window.calls.push({ action, data })
        if (action === 'fast') state.fast = data.enabled
        if (action === 'auto_compact') {
          if (data.text === '400k') {
            state.autoCompact = true
            state.autoCompactTokens = 400000
          } else {
            state.autoCompact = data.enabled
          }
        }
        if (action === 'permission') state.providers[data.index].permission = data.mode
        if (action === 'provider_connections')
          state.providers[data.index].profileConnections = data.enabled
        if (action === 'mcp_add') {
          state.mcpServers.push({ provider: data.index, name: data.text, url: data.url })
        }
        if (action === 'mcp_remove') {
          state.mcpServers = state.mcpServers.filter(
            (s) => s.provider !== data.index || s.name !== data.text,
          )
        }
        if (action === 'model') {
          const selected = state.providers[data.index]
          state.active = data.index
          state.auto = selected.permission === 'full_access'
          selected.selected = selected.models.findIndex((m) => m.id === data.id)
          selected.effort = data.effort ?? selected.models[selected.selected].efforts[0] ?? ''
        }
        if (action === 'draft') state.draft = data.text
        if (action === 'new') {
          state.draft = ''
          state.autoCompact = true
          state.autoCompactTokens = 475000
          state.measurements = []
          state.thread++
        }
        if (action === 'open_project' || action === 'project_session') {
          const root =
            action === 'open_project' ? 'C:/Projects/Demo' : state.chats[data.index].project
          state.project = { root, folder: 'notes' }
          for (const agent of state.providers) agent.permission ??= 'ask'
          state.chats.forEach((chat) => chat.index++)
          state.chats.unshift({
            index: 0,
            project: root,
            pinned: false,
            title: 'New chat',
            time: 0,
          })
          state.history = []
          state.autoCompact = true
          state.autoCompactTokens = 475000
          state.thread++
        }
        if (action === 'send') {
          state.history.push({ by: 'You', text: data.text, error: false })
          state.draft = ''
          provider.pending = true
        }
        if (action === 'edit_diff')
          return data.index === 0
            ? { path: 'example.txt', before: 'old line\n', after: 'new line\n' }
            : { path: 'other.txt', before: null, after: 'new file\n' }
        if (action === 'review_edits') {
          if (data.apply) state.appliedEdits = [{ index: 0, path: 'example.txt' }]
          state.review = null
          provider.pending = false
        }
        if (action === 'undo_edit')
          state.appliedEdits = state.appliedEdits.filter((edit) => edit.index !== data.index)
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
          if (state.partial) {
            state.history.push({ by: 'Offline', text: state.partial, error: false })
            state.partial = ''
          }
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
            compaction: state.autoCompact
              ? { chosenTokens: state.autoCompactTokens, effectiveTokens: 388000, modelWindow: 432000 }
              : null,
          }
        return structuredClone(state)
      },
    }
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = (name) => page.getByRole('button', { name, exact: true })
  const key = (k) => page.keyboard.press(k)
  const draft = page.getByLabel('Message', { exact: true })
  const commandMenu = page.getByRole('listbox', { name: 'Relay commands' })
  await draft.fill('/')
  assert.equal(await commandMenu.getByRole('option').count(), 11)
  await key('ArrowDown')
  assert.equal(
    await commandMenu.getByRole('option', { selected: true }).getAttribute('id'),
    '/model',
  )
  await key('Enter')
  await page.getByRole('dialog', { name: 'Model and effort' }).waitFor()
  await key('Escape')
  await draft.fill('/con')
  await commandMenu.getByRole('option', { name: /\/context/ }).click()
  await page.locator('.ctx-top').waitFor()
  await button('Chat').click()
  assert.equal(await draft.inputValue(), '')
  const defaultCompact = page.getByText(/^Auto-compact · 475[,.\s]000$/)
  await defaultCompact.waitFor()
  await draft.fill('/autocompact')
  await key('Enter')
  await defaultCompact.waitFor({ state: 'hidden' })
  await draft.fill('/autocompact')
  await key('Enter')
  await defaultCompact.waitFor()
  assert.deepEqual(
    await page.evaluate(() =>
      window.calls.filter((c) => c.action === 'auto_compact').map((c) => c.data.enabled),
    ),
    [false, true],
  )
  await draft.fill('/autocompact 400k')
  await key('Enter')
  const customCompact = page.getByText(/^Auto-compact · 400[,.\s]000$/)
  await customCompact.waitFor()
  await button('Context').click()
  await page.getByText(/400,000 chosen · 388,000 effective/).waitFor()
  await button('Chat').click()
  await draft.fill('/autocompact')
  await key('Enter')
  await customCompact.waitFor({ state: 'hidden' })
  await draft.fill('/autocompact')
  await key('Enter')
  await customCompact.waitFor()
  await draft.fill('/autocompact')
  await key('Enter')
  await customCompact.waitFor({ state: 'hidden' })
  await draft.fill('/search')
  await commandMenu.waitFor()
  await key('Escape')
  await commandMenu.waitFor({ state: 'hidden' })
  assert.equal(await draft.inputValue(), '/search')
  await draft.fill('/path/to/file')
  assert.equal(await commandMenu.count(), 0)
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.action === 'send').length), 0)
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
  const rail = await slider.boundingBox()
  const moveToStep = (step) =>
    page.mouse.move(rail.x + 14 + ((rail.width - 28) * step) / 5, rail.y + rail.height / 2)
  await moveToStep(0)
  await page.mouse.down()
  for (const [step, text] of [
    [3, 'Extra High'],
    [5, 'Ultra'],
    [2, 'High'],
    [3, 'Extra High'],
  ]) {
    await moveToStep(step)
    assert.equal(await slider.getAttribute('aria-valuetext'), text)
    const label = page.locator('.model-link strong')
    assert.equal(await label.innerText(), text)
    assert.equal(await label.evaluate((el) => getComputedStyle(el).opacity), '1')
    const marker = page.locator('.rail i').nth(step)
    assert.equal(
      await marker.evaluate((el) => getComputedStyle(el, '::after').animationName),
      'effort-ripple',
    )
    if (text === 'Ultra') {
      assert.equal(
        await marker.evaluate((el) => getComputedStyle(el, '::after').borderTopColor),
        'rgb(245, 188, 99)',
      )
    }
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  assert.equal(
    await page.locator('.rail .current').evaluate((el) => getComputedStyle(el, '::after').content),
    'none',
  )
  await page.mouse.up()
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await page.locator('.model-effort', { hasText: 'Extra High' }).waitFor()
  await page.getByTitle('Persistent effort').click()
  await page.locator('.model-button', { hasText: 'Persistent' }).waitFor()
  assert.equal(
    await page
      .locator('.rail .current')
      .evaluate((el) => getComputedStyle(el, '::after').borderTopColor),
    'rgb(201, 171, 255)',
  )
  assert.match(
    await page.locator('.rail').evaluate((el) => getComputedStyle(el).backgroundImage),
    /rgb\(201, 171, 255\)/,
  )
  for (const selector of ['.model-link strong', '.model-effort']) {
    assert.equal(
      await page.locator(selector).evaluate((el) => getComputedStyle(el).color),
      'rgb(201, 171, 255)',
    )
  }
  await page.getByTitle('Persistent effort').click()
  await page.locator('.model-button', { hasText: 'Ultra' }).waitFor()
  assert.match(
    await page.locator('.rail').evaluate((el) => getComputedStyle(el).backgroundImage),
    /rgb\(245, 188, 99\)/,
  )
  for (const selector of ['.model-link strong', '.model-effort']) {
    assert.equal(
      await page.locator(selector).evaluate((el) => getComputedStyle(el).color),
      'rgb(245, 188, 99)',
    )
  }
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
  await page.getByRole('status').filter({ hasText: 'Codex is working' }).waitFor()
  const activity = page.locator('.activity-mark path').first()
  const positions = await activity.evaluate((el) => {
    const [wave] = el.getAnimations()
    wave.pause()
    return [0, 495].map((time) => {
      wave.currentTime = time
      return el.getBoundingClientRect().top
    })
  })
  assert.ok(positions[1] < positions[0])
  await page.evaluate(() => {
    window.fixture.approval = { folder: 'Demo', command: 'Get-Date', changed: ['demo.txt'] }
  })
  await page.locator('.approval').waitFor()
  assert.match(await page.locator('.approval').innerText(), /demo.txt/)
  assert.equal(await page.locator('.activity-mark.paused').count(), 1)
  await button('Run once').click()
  assert.equal(await activity.evaluate((el) => getComputedStyle(el).animationName), 'relay-wave')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  assert.equal(await activity.evaluate((el) => getComputedStyle(el).animationName), 'none')
  await page.emulateMedia({ reducedMotion: 'no-preference' })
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
  await page.locator('.usage .limit-group', { hasText: 'Gemini Models' }).waitFor()
  await page.locator('.usage .limit-group', { hasText: 'Claude and GPT models' }).waitFor()
  const antigravityUsage = page.getByRole('region', { name: 'Antigravity usage' })
  assert.equal(await antigravityUsage.getByRole('meter').count(), 4)
  const weeklyMeter = antigravityUsage.getByRole('meter', { name: 'Weekly remaining' }).first()
  assert.equal(
    await weeklyMeter.getAttribute('aria-valuenow'),
    '75',
  )
  const usageCards = page.locator('.usage-cards')
  assert.equal(await usageCards.evaluate((el) => el.scrollWidth <= el.clientWidth), true)
  await page.evaluate(() => { window.fixture.providers[0].liveReplies = false })
  const liveSetup = page.getByRole('button', { name: 'Enable live replies' })
  await liveSetup.click()
  await page.getByText('Sign in with Codex, then refresh Usage.', { exact: true }).waitFor()
  assert.equal(await page.evaluate(() => window.calls.filter(c=>c.action==='codex_stream_login').length), 1)
  await page.evaluate(() => { window.fixture.providers[0].liveReplies = true })
  await page.getByText('Live replies enabled', { exact: true }).waitFor()
  await page.locator('.usage .connect').click()
  assert.deepEqual(
    await page.evaluate(() => window.calls.find((c) => c.action === 'login')?.data.index),
    1,
  )
  assert.equal(await page.locator('header button', { hasText: 'Code' }).count(), 0)
  assert.equal(await page.locator('.activity-mark').count(), 0)
  await page.getByTitle('Open project folder', { exact: true }).click()
  await page.getByTitle('New session in C:/Projects/Demo').click()
  assert.equal(await page.locator('.project-group').count(), 1)
  assert.equal(await page.locator('.sessions .chat').count(), 2)
  await draft.fill('/permissions')
  await key('Enter')
  const permissions = page.getByRole('dialog', { name: 'Permissions' })
  const openai = permissions.getByRole('group', { name: /OpenAI/ })
  const anthropic = permissions.getByRole('group', { name: /Anthropic/ })
  const google = permissions.getByRole('group', { name: /Google/ })
  await anthropic.getByRole('button', { name: 'Approve for me' }).click()
  await anthropic.getByRole('button', { name: 'Approve for me', pressed: true }).waitFor()
  assert.equal(
    await openai.getByRole('button', { name: 'Ask for approval', pressed: true }).count(),
    1,
  )
  assert.equal(
    await google.getByRole('button', { name: 'Ask for approval', pressed: true }).count(),
    1,
  )
  await google.getByRole('button', { name: 'Full access' }).click()
  await google.getByRole('button', { name: 'Full access', pressed: true }).waitFor()
  await permissions.getByRole('button', { name: 'Done' }).click()
  await page.evaluate(() => {
    const [, claude, antigravity] = window.fixture.providers
    claude.auth = 'Signed in'
    claude.models = [{ id: 'claude-test', name: 'Claude Test', efforts: [] }]
    antigravity.models = [{ id: 'gemini-test', name: 'Gemini Test', efforts: [] }]
  })
  for (const name of ['Claude Test', 'Gemini Test', 'Alpha']) {
    await page.locator('.model-button').click()
    await button('Select model').click()
    await button(name).click()
    await page.locator('.model-link', { hasText: name }).waitFor()
    await key('Escape')
    const shield = button('Permissions')
    assert.equal(
      await shield.evaluate((el) => el.classList.contains('full-access')),
      name === 'Gemini Test',
    )
    if (name === 'Gemini Test') {
      await page.waitForFunction(
        () =>
          getComputedStyle(document.querySelector('.compose button.full-access')).color ===
          'rgb(255, 154, 85)',
      )
      assert.equal(await page.getByText('Auto-approval on · Turn off').count(), 0)
    }
    await shield.click()
    await openai.getByRole('button', { name: 'Ask for approval', pressed: true }).waitFor()
    await anthropic.getByRole('button', { name: 'Approve for me', pressed: true }).waitFor()
    await google.getByRole('button', { name: 'Full access', pressed: true }).waitFor()
    await permissions.getByRole('button', { name: 'Done' }).click()
  }
  await button('Demo').first().click()
  assert.equal(await page.locator('.sessions').count(), 0)
  await draft.fill('/mcp')
  await key('Enter')
  const mcp = page.getByRole('dialog', { name: 'MCP servers' })
  await mcp.getByLabel('Server name').fill('docs')
  await mcp.getByLabel('Server URL').fill('https://example.com/mcp')
  await mcp.getByRole('button', { name: 'Add server' }).click()
  await mcp.getByRole('button', { name: 'Remove docs' }).waitFor()
  await mcp.getByLabel('Provider').selectOption('1')
  assert.equal(await mcp.getByRole('button', { name: 'Remove docs' }).count(), 0)
  await mcp.getByLabel('Provider').selectOption('0')
  await mcp.getByRole('button', { name: 'Remove docs' }).click()
  await mcp.getByRole('button', { name: 'Remove docs' }).waitFor({ state: 'hidden' })
  await mcp.getByLabel('Provider').selectOption('2')
  await mcp.getByLabel('Server name').fill('agy_docs')
  await mcp.getByLabel('Server URL').fill('https://example.com/mcp')
  await mcp.getByRole('button', { name: 'Add server' }).click()
  await mcp.getByRole('button', { name: 'Open Antigravity MCP setup' }).click()
  await mcp.getByText('Use /mcp in the Antigravity window to authorize a server.').waitFor()
  assert.ok(await page.evaluate(() => window.calls.some(({ action }) => action === 'antigravity_mcp_setup')))
  await mcp.getByRole('button', { name: 'Done' }).click()
  await page.evaluate(() => {
    window.fixture.providers[1].quota_note = 'setup'
  })
  const claudeUsage = page.getByRole('region', { name: 'Claude Code usage' })
  await claudeUsage.getByRole('button', { name: 'Enable usage' }).click()
  await page.waitForFunction(() => window.calls.some((c) => c.action === 'claude_usage_setup'))
  await draft.fill('/plugins')
  await key('Enter')
  const connections = page.getByRole('dialog', { name: 'Plugins and apps' })
  await connections.getByRole('checkbox').click()
  await page.waitForFunction(() => window.fixture.providers[0].profileConnections)
  await connections.getByRole('combobox').selectOption('1')
  assert.equal(await connections.getByRole('checkbox').isChecked(), false)
  await connections.getByRole('button', { name: 'List installed plugins' }).click()
  await connections.getByText('Docs', { exact: true }).waitFor()
  await connections.getByLabel('Marketplace plugin ID').fill('docs@example')
  await connections.getByRole('button', { name: 'Install with provider' }).click()
  await connections.getByRole('status').waitFor()
  assert.equal(
    await page.evaluate(() => window.calls.find((c) => c.action === 'plugin_install').data.index),
    1,
  )
  await connections.getByRole('combobox').selectOption('2')
  assert.equal(await connections.getByRole('checkbox').count(), 0)
  await connections.getByRole('button', { name: 'Connect apps' }).click()
  await page.waitForFunction(() =>
    window.calls.some((c) => c.action === 'provider_apps' && c.data.index === 2),
  )
  await connections.getByRole('button', { name: 'Done' }).click()
  await page.evaluate(() => {
    const state = window.fixture
    state.history.push({ by: 'You', text: 'Change the example', error: false })
    state.providers[0].pending = true
    state.partial = 'Streaming start'
  })
  const liveReply = page.getByRole('article', { name: 'Streaming reply' })
  const caret = liveReply.locator('.reply-caret')
  await liveReply.getByText('Streaming start').waitFor()
  await caret.waitFor()
  const caretAnimation = () => caret.evaluate((el) => getComputedStyle(el).animationName)
  assert.equal(await caretAnimation(), 'reply-pulse')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  assert.equal(await caretAnimation(), 'none')
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await page.evaluate(() => {
    window.fixture.partial = 'Streaming start and more'
    window.fixture.toolRunning = true
  })
  await liveReply.getByText('Streaming start and more').waitFor()
  await page.getByText('Running a tool', { exact: true }).waitFor()
  await caret.waitFor({ state: 'hidden' })
  await page.evaluate(() => { window.fixture.toolRunning = false })
  await caret.waitFor()
  await page.getByTitle('Stop', { exact: true }).click()
  await liveReply.waitFor({ state: 'hidden' })
  await page.locator('.transcript article').getByText('Streaming start and more').waitFor()
  await page.evaluate(() => {
    window.fixture.commandRuns = [
      { id: 1, command: 'cargo fmt', output: '', status: 'Exit 0' },
      { id: 2, command: 'cargo check', output: 'compiler diagnostic', status: 'Exit 1' },
      { id: 3, command: 'cargo test', output: 'running 3 tests', status: null },
    ]
  })
  const commandActivity = page.locator('.command-activity')
  await commandActivity.getByText('Completed', { exact: true }).waitFor()
  const failure = commandActivity.locator('.command-run').filter({ hasText: 'cargo check' })
  await failure.getByText('Exit 1', { exact: true }).waitFor()
  await failure.locator('summary').click()
  await failure.locator('pre').getByText('compiler diagnostic').waitFor()
  await commandActivity.getByText('Running', { exact: true }).waitFor()
  await page.evaluate(() => {
    window.fixture.commandRuns[2].status = 'Exit 0'
  })
  await commandActivity.getByText('Running', { exact: true }).waitFor({ state: 'hidden' })

  const openReview = async (id) => page.evaluate((id) => {
    const state = window.fixture
    state.providers[0].pending = true
    state.toolRunning = false
    state.review = { id, folder: state.project.root, files: ['example.txt', 'other.txt'], command: true }
  }, id)
  const review = page.getByRole('region', { name: 'Review proposed file changes' })
  await openReview(41)
  await review.locator('.removed').getByText('-old line').waitFor()
  await review.locator('.added').getByText('+new line').waitFor()
  assert.equal(await review.locator('.added').evaluate((line) => {
    const pane = line.closest('.edit-content')
    return line.getBoundingClientRect().bottom <= pane.getBoundingClientRect().bottom
  }), true)
  await review.getByRole('button', { name: 'other.txt' }).click()
  await review.locator('.added').getByText('+new file').waitFor()
  await review.getByRole('button', { name: 'Reject' }).click()
  await review.waitFor({ state: 'hidden' })
  await openReview(42)
  await review.getByRole('button', { name: 'Apply' }).click()
  await page.getByText('Applied file changes', { exact: true }).click()
  await page.getByRole('button', { name: 'Revert example.txt' }).click()
  await page.getByText('Applied file changes', { exact: true }).waitFor({ state: 'hidden' })
  assert.deepEqual(
    await page.evaluate(() => window.calls.filter((c) => c.action === 'review_edits').map((c) => [c.data.id, c.data.apply])),
    [[41, false], [42, true]],
  )
  assert.deepEqual(errors, [])
  console.log('Shared UI smoke test passed at 820 × 580')
} finally {
  await browser?.close()
  await server.close()
}
