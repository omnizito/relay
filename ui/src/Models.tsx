import { For, Show, createSignal, onCleanup, onMount } from 'solid-js'
import {
  Check,
  ChevronDown,
  ChevronRight,
  RefreshCw,
  Zap,
  RotateCcw,
  Infinity as InfinityIcon,
  Asterisk,
  Sparkles,
  Terminal,
} from 'lucide-solid'
import { chatGPT, state, busy, model, name, effort, provider, action } from './relay'

const refreshing = () => state.providers.some((p) => p.loading)
function Refresh() {
  return (
    <button
      title="Refresh models and usage"
      disabled={busy() || refreshing()}
      onClick={() => action('refresh')}
    >
      <RefreshCw classList={{ spin: refreshing() }} />
    </button>
  )
}
// Sign-in runs in the client's own console window; refresh afterwards to pick it up.
function Connect(props: { index: number; auth: string }) {
  const install = () => props.auth === 'Install'
  return (
    <button
      class="connect"
      title={install() ? 'Open the install guide' : 'Sign in with your subscription'}
      onClick={() => action(install() ? 'install' : 'login', { index: props.index })}
    >
      {install() ? 'Install' : 'Sign in'}
    </button>
  )
}
const signedOut = (p: { auth: string; loading: boolean }) =>
  !p.loading && p.auth !== 'Signed in' && p.auth !== 'Checking'

/** When a limit window resets: a countdown within a day, else the local weekday and time. */
export function resetLabel(reset: number, now: number) {
  const ms = reset * 1000 - now
  if (ms <= 0) return 'Resets now'
  const mins = Math.ceil(ms / 60000)
  if (mins < 60) return `Resets in ${mins}m`
  if (mins < 24 * 60) return `Resets in ${Math.floor(mins / 60)}h ${mins % 60}m`
  const date = new Date(reset * 1000)
  const sameWeek = ms < 6 * 24 * 3600000
  return (
    'Resets ' +
    date.toLocaleString(undefined, {
      weekday: 'short',
      ...(sameWeek ? {} : { day: 'numeric', month: 'short' }),
      hour: '2-digit',
      minute: '2-digit',
    })
  )
}

export function Usage() {
  const [expanded, expand] = createSignal(true)
  const [now, setNow] = createSignal(Date.now())
  const [codexLoginOpened, setCodexLoginOpened] = createSignal(false)
  onMount(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000)
    onCleanup(() => clearInterval(timer))
  })
  return (
    <section class="usage">
      <div class="row">
        <button class="space" aria-expanded={expanded()} onClick={() => expand(!expanded())}>
          Usage {expanded() ? <ChevronDown /> : <ChevronRight />}
        </button>
        <Refresh />
      </div>
      <Show when={expanded()}>
        <div class="usage-cards scroll">
          <For each={state.providers}>
            {(p, i) => (
              <section class="client" data-provider={p.name} aria-label={p.name + ' usage'}>
                <div class="row client-heading" title={p.auth}>
                  <span class="client-icon" aria-hidden="true">
                    {p.company === 'Anthropic' ? (
                      <Asterisk />
                    ) : p.company === 'Google' ? (
                      <Sparkles />
                    ) : (
                      <Terminal />
                    )}
                  </span>
                  <strong class="truncate">{p.name}</strong>
                  <span class="space" />
                  <Show
                    when={signedOut(p)}
                    fallback={
                      <Show
                        when={p.limits.length && p.auth === 'Signed in'}
                        fallback={<small>{p.loading ? 'Checking…' : p.auth}</small>}
                      >
                        <i class="online" />
                      </Show>
                    }
                  >
                    <Connect index={i()} auth={p.auth} />
                  </Show>
                </div>
                <Show when={p.liveReplies != null && !p.loading && p.auth !== 'Install'}>
                  <Show
                    when={!p.liveReplies}
                    fallback={
                      <small class="quota-setup">
                        {p.profileConnections
                          ? 'This project uses the existing Codex profile'
                          : 'Live replies enabled'}
                      </small>
                    }
                  >
                    <button
                      class="connect quota-setup"
                      title="Sign in to a separate Codex profile for Relay"
                      disabled={busy()}
                      onClick={async () => setCodexLoginOpened(!!(await action('codex_stream_login')))}
                    >
                      Enable live replies
                    </button>
                    <Show when={codexLoginOpened()}>
                      <p class="stream-signin">Sign in with Codex, then refresh Usage.</p>
                    </Show>
                  </Show>
                </Show>
                <Show when={p.quota_note === 'setup' && !p.loading}>
                  <button
                    class="connect quota-setup"
                    title="Trust an empty Relay folder in Claude Code for usage checks"
                    disabled={busy()}
                    onClick={() => action('claude_usage_setup')}
                  >
                    Enable usage
                  </button>
                </Show>
                <Show when={p.quota_note === 'unavailable' && !p.loading}>
                  <small class="quota-setup">
                    {p.limits.length ? 'Showing last reported usage' : 'Usage unavailable'}
                  </small>
                </Show>
                <For each={[...new Set(p.limits.map((limit) => limit.group))]}>
                  {(group) => (
                    <div class="quota-group">
                      <Show when={group}>
                        <div class="limit-group">{group}</div>
                      </Show>
                      <div class="limits">
                        <For each={p.limits.filter((limit) => limit.group === group)}>
                          {(limit) => {
                            const reset = () => (limit.reset ? new Date(limit.reset * 1000) : null)
                            const expired = () => !!limit.reset && limit.reset * 1000 <= now()
                            const left = () =>
                              Math.min(100, Math.max(0, Math.round(limit.remaining)))
                            return (
                              <div
                                title={
                                  limit.window +
                                  ' remaining' +
                                  (reset() ? ' · Resets ' + reset()!.toLocaleString() : '')
                                }
                              >
                                <div class="row quota-heading">
                                  {limit.window}
                                  <span class="space" />
                                  <span
                                    class="quota-value"
                                    classList={{ low: !expired() && left() <= 15 }}
                                  >
                                    {expired() ? 'Refresh' : left() + '%'}
                                  </span>
                                </div>
                                <div
                                  class="meter"
                                  role={expired() ? undefined : 'meter'}
                                  aria-label={limit.window + ' remaining'}
                                  aria-valuemin={0}
                                  aria-valuemax={100}
                                  aria-valuenow={expired() ? undefined : left()}
                                >
                                  <div
                                    classList={{ low: left() <= 15 }}
                                    style={{ width: expired() ? '0' : left() + '%' }}
                                  />
                                </div>
                                <Show when={(limit.reset || limit.reset_label) && !expired()}>
                                  <div class="reset" title={limit.reset_label}>
                                    {limit.reset
                                      ? resetLabel(limit.reset, now())
                                      : limit.reset_label}
                                  </div>
                                </Show>
                              </div>
                            )
                          }}
                        </For>
                      </div>
                    </div>
                  )}
                </For>
              </section>
            )}
          </For>
        </div>
      </Show>
    </section>
  )
}

export function ModelPicker(props: { anchor: DOMRect }) {
  const [list, showList] = createSignal(!model())
  const [preview, setPreview] = createSignal<{ effort: string }>()
  const levels = () => model()?.efforts.filter((v) => v !== 'persistent') ?? []
  const persistent = () =>
    chatGPT() && model()?.id === 'gpt-6.3-astra' && model()?.efforts.includes('persistent')
  const current = () => preview()?.effort ?? provider()?.effort ?? ''
  const continuous = () => current() === 'persistent'
  const level = () => (continuous() ? max() : levels().indexOf(current()))
  const max = () => levels().length - 1
  const label = () => (continuous() ? 'Persistent' : effort(levels()[level()] ?? ''))
  const ratio = () => (max() > 0 ? Math.max(0, level()) / max() : 0)
  const a = props.anchor
  const bottom = window.innerHeight - a.top + 6
  const left = Math.round(
    Math.max(8, Math.min(window.innerWidth - 264, a.left + a.width / 2 - 128)),
  )
  const select = async (index: number, id: string, reset = false) => {
    setPreview(undefined)
    if (await action('model', { index, id, reset })) showList(false)
  }
  async function adjust(value: number, keepGoing = false) {
    const m = model()
    const selected = keepGoing ? 'persistent' : levels()[value]
    if (!m || !m.efforts.includes(selected)) return
    const choice = { effort: selected }
    setPreview(choice)
    await action('model', { index: state.active, id: m.id, effort: selected })
    // An earlier response can arrive while the user is already dragging again.
    if (preview() === choice) setPreview(undefined)
  }
  const focusList = (el: HTMLDivElement) =>
    queueMicrotask(() => {
      const current = el.querySelector<HTMLButtonElement>('.chosen') ?? el.querySelector('button')
      current?.focus({ preventScroll: true })
      current?.scrollIntoView({ block: 'nearest' })
    })
  return (
    <div
      role="dialog"
      aria-label="Model and effort"
      class="picker pop"
      style={{
        left: left + 'px',
        bottom: Math.min(bottom, window.innerHeight - (list() || !model() ? 328 : 106)) + 'px',
        'max-height': '320px',
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && list() && model()) {
          e.stopPropagation()
          showList(false)
        }
        if (list() && ['ArrowDown', 'ArrowUp'].includes(e.key)) {
          e.preventDefault()
          const items = Array.from(
            e.currentTarget.querySelectorAll<HTMLButtonElement>('button:enabled'),
          )
          const i = items.indexOf(document.activeElement as HTMLButtonElement)
          items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus()
        }
      }}
    >
      <Show
        when={list() || !model()}
        fallback={
          <div class="effort">
            <Show when={chatGPT()}>
              <button
                class="quick"
                title="Fast mode · May increase usage"
                aria-label="Fast mode"
                aria-pressed={state.fast}
                onClick={() => action('fast', { enabled: !state.fast })}
              >
                <Zap fill={state.fast ? 'currentColor' : 'none'} />
              </button>
            </Show>
            <button
              class="model-link"
              aria-label="Select model"
              ref={(el) => queueMicrotask(() => el.focus({ preventScroll: true }))}
              onClick={() => showList(true)}
            >
              <strong data-effort={current()}>{label()}</strong>
              <span>
                <span class="truncate">{model() && name(model()!)}</span>
                <ChevronRight />
              </span>
            </button>
            <button
              class="reset-effort"
              title="Reset effort"
              disabled={max() < 1}
              onClick={() => select(state.active, model()!.id, true)}
            >
              <RotateCcw />
            </button>
            <Show
              when={max() > 0}
              fallback={<p>{max() === 0 ? 'Fixed effort' : 'Automatic effort'}</p>}
            >
              <div class="effort-control">
                <div
                  class="rail"
                  data-effort={current()}
                  style={{ '--progress': 'calc(12px + (100% - 24px) * ' + ratio() + ')' }}
                >
                  <For each={levels()}>
                    {(_, i) => (
                      <i classList={{ filled: i() <= level(), current: i() === level() }} />
                    )}
                  </For>
                  <input
                    type="range"
                    min="0"
                    max={max()}
                    step="1"
                    value={Math.max(0, level())}
                    aria-label="Reasoning effort"
                    aria-valuetext={label()}
                    onInput={(e) => {
                      setPreview({ effort: levels()[e.currentTarget.valueAsNumber] })
                    }}
                    onPointerCancel={() => setPreview(undefined)}
                    onChange={(e) => adjust(e.currentTarget.valueAsNumber)}
                  />
                  <span class="knob" aria-hidden="true" />
                </div>
                <Show when={persistent()}>
                  <button
                    title="Persistent effort"
                    aria-pressed={continuous()}
                    onClick={() => adjust(max(), !continuous())}
                  >
                    <InfinityIcon />
                  </button>
                </Show>
              </div>
            </Show>
          </div>
        }
      >
        <div class="model-list scroll" ref={focusList}>
          <div class="row list-title">
            Select model
            <span class="space" />
            <Refresh />
          </div>
          <Show when={provider()?.models[0]}>
            {(m) => (
              <button
                class="recommended"
                title={'Reset to ' + name(m())}
                onClick={() => select(state.active, m().id, true)}
              >
                Default<small>Recommended set of models</small>
              </button>
            )}
          </Show>
          <For each={state.providers}>
            {(p, i) => (
              <section aria-label={p.name}>
                <Show when={i() > 0 || !p.models.length}>
                  <div class="group">{p.name}</div>
                </Show>
                <For
                  each={p.models}
                  fallback={
                    <p class="row">
                      {p.loading
                        ? 'Loading models…'
                        : p.auth === 'Signed in'
                          ? 'No models available'
                          : 'Not signed in'}
                      <Show when={signedOut(p)}>
                        <span class="space" />
                        <Connect index={i()} auth={p.auth} />
                      </Show>
                    </p>
                  }
                >
                  {(m) => {
                    const selected = () => state.active === i() && model()?.id === m.id
                    return (
                      <button
                        class="wide"
                        classList={{ chosen: selected() }}
                        aria-pressed={selected()}
                        title={p.name + ' · ' + name(m)}
                        onClick={() => select(i(), m.id)}
                      >
                        <span class="truncate">{name(m)}</span>
                        <Show when={selected()}>
                          <Check />
                        </Show>
                      </button>
                    )
                  }}
                </For>
              </section>
            )}
          </For>
        </div>
      </Show>
    </div>
  )
}
