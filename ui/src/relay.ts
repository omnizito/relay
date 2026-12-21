import { invoke } from '@tauri-apps/api/core'
import { batch, createSignal } from 'solid-js'
import { createStore, reconcile } from 'solid-js/store'
export type Chat = {
  index: number
  title: string
  pinned: boolean
  time: number
  project: string | null
}
export type Model = { id: string; name: string; efforts: string[]; context_window: number | null }
export type Permission = 'ask' | 'approve_for_me' | 'full_access'
type Provider = {
  name: string
  company: string
  permission: Permission | null
  profileConnections?: boolean
  liveReplies?: boolean | null
  auth: string
  loading: boolean
  models: Model[]
  selected: number
  effort: string
  limits: {
    group?: string
    window: string
    remaining: number
    reset: number | null
    reset_label?: string
  }[]
  quota_note?: 'setup' | 'unavailable' | null
  pending: boolean
}
// Present only on replies sent with Fast on. Read from server completions matched by response ID.
export type Speed = 'fast' | 'downgraded' | 'unverified'
export type Message = { by: string; text: string; error: boolean; speed?: Speed }
export type Tier = { requested: string; delivered: string[]; responses: number }
export type Measurement = {
  model: string
  input: number
  cached: number | null
  output: number
  thinking: number | null
  window: number | null
  tier?: Tier
}
const tierNames: Record<string, string> = { priority: 'Fast', default: 'Default', flex: 'Flex' }
export const tierName = (t: string) => tierNames[t] ?? t.charAt(0).toUpperCase() + t.slice(1)
export const speedText: Record<Speed, { label: string; detail: string }> = {
  fast: {
    label: 'Fast',
    detail: 'Fast requested · Fast delivered, confirmed by the server for every request.',
  },
  downgraded: {
    label: 'Fast not delivered',
    detail:
      'Fast requested · the server completed at a slower tier. Open Context to see each request.',
  },
  unverified: {
    label: 'Fast unverified',
    detail: 'Fast requested · the delivered tier could not be confirmed from the server.',
  },
}
export type EditReview = { id: number; folder: string; files: string[]; command: boolean }
type State = {
  fast: boolean
  autoCompact: boolean
  autoCompactTokens: number | null
  modelContextWindow: number | null
  modelWindowChecking: boolean
  measurements: Measurement[]
  thread: number
  chats: Chat[]
  title: string
  history: Message[]
  draft: string
  providers: Provider[]
  active: number
  ready: boolean
  project: { root: string; folder: string } | null
  mcpServers: { provider: number; name: string; url: string }[]
  notes: string[]
  auto: boolean
  approval: { command: string; folder: string; changed: string[] } | null
  review: EditReview | null
  appliedEdits: { index: number; path: string }[]
  partial: string
  toolRunning: boolean
  running: string | null
  terminal: string
  commandRuns: { id: number; command: string; output: string; status: string | null; truncated: boolean }[]
  error: string | null
  unreadable: number
  version: string
}
export type ContextData = {
  raw: string
  draft: string
  system: string
  tools: string
  history: { author: string; text: string }[]
  files: string[]
  notes: [string, string][]
  compaction: {
    chosenTokens: number
    effectiveTokens: number
    modelWindow: number | null
  } | null
}
export const [state, setState] = createStore<State>({
  fast: false,
  autoCompact: false,
  autoCompactTokens: null,
  modelContextWindow: null,
  modelWindowChecking: false,
  measurements: [],
  thread: -1,
  chats: [],
  title: 'New chat',
  history: [],
  draft: '',
  providers: [],
  active: 0,
  ready: false,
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
  version: '',
})
export const [error, setError] = createSignal('')
export const [draft, setDraft] = createSignal('')
export const busy = () => state.providers.some((p) => p.pending)
export const provider = () => state.providers[state.active]
export const chatGPT = () => provider()?.name === 'Codex' && state.ready
export const model = () => (state.ready ? provider()?.models[provider()?.selected] : undefined)
export const name = (m: Model) =>
  m.name
    .replace(/^(GPT-[0-9.]+)-/i, '$1 ')
    .replace(/\s+(?:\(?(?:low|medium|high|xhigh|max|extra high)\)?)$/i, '')
export const effort = (s: string) =>
  s === 'xhigh' ? 'Extra High' : s ? s[0].toUpperCase() + s.slice(1) : 'Default'
export const folder = () => state.project?.root.split(/[\\/]/).pop()
export const shortTime = (ms: number) => {
  if (!ms) return ''
  const minutes = Math.floor((Date.now() - ms) / 60000)
  if (minutes < 1) return 'now'
  if (minutes < 60) return minutes + 'm'
  if (minutes < 1440) return Math.floor(minutes / 60) + 'h'
  return new Date(ms).toLocaleDateString('en', { month: 'short', day: 'numeric' })
}
let chain = Promise.resolve()
let pending = 0
let saving = 0
let typing = false
let sending = false
export function action<T = State>(
  action: string,
  data: Record<string, unknown> = {},
): Promise<T | undefined> {
  const thread = state.thread
  pending++
  const task = chain
    .then(async () => {
      if (thread >= 0 && thread !== state.thread) return
      const response = await invoke<T>('relay', {
        action,
        data: { ...data, ...(thread >= 0 ? { thread } : {}) },
      })
      if (action === 'read' || action === 'context' || action === 'edit_diff') return response
      const next = response as State
      batch(() => {
        if (next.thread !== state.thread || (action === 'send' && draft() === data.text))
          setDraft(next.draft)
        setState(reconcile(next, { key: null }))
      })
      return response
    })
    .catch((e) => {
      setError(String(e))
      return undefined
    })
    .finally(() => pending--)
  chain = task.then(() => {})
  return task
}
export function input(text: string) {
  setDraft(text)
  typing = true
  window.clearTimeout(saving)
  saving = window.setTimeout(flush, 120)
}
export function flush() {
  if (typing) {
    typing = false
    return action('draft', { text: draft() }).then((result) => {
      if (!result) typing = true
      return !!result
    })
  }
  return true
}
export const [switching, setSwitching] = createSignal(false)
export async function finish() {
  await chain
  if (!(await flush())) return false
  const result = await action('finish')
  return !!result && !result.error
}
export function send() {
  if (!sending && !switching() && !busy() && state.ready && draft().trim()) {
    sending = true
    typing = false
    void action('send', { text: draft() }).then((result) => {
      sending = false
      if (!result) typing = true
    })
  }
}
export async function change(actionName: string, index?: number) {
  if (switching() || busy()) return
  setSwitching(true)
  try {
    await chain
    if (await flush()) return await action(actionName, { index })
  } finally {
    setSwitching(false)
  }
}
export function start() {
  void action('sync')
  let ticks = 0
  const timer = setInterval(() => {
    if (!pending && (busy() || state.providers.some((p) => p.loading) || ++ticks >= 10)) {
      ticks = 0
      void action('sync')
    }
  }, 200)
  return () => clearInterval(timer)
}
