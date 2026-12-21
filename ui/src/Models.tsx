import { For, Show, createSignal, createEffect, on, onCleanup, onMount } from 'solid-js'
import {
  Check,
  ChevronDown,
  ChevronRight,
  RefreshCw,
  Zap,
  RotateCcw,
  Infinity as InfinityIcon,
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
        <For each={state.providers}>
          {(p, i) => (
            <div class="client">
              <div class="row" title={p.auth}>
                <i classList={{ online: p.auth === 'Signed in' }} />
                {p.name}
                <span class="space" />
                <Show
                  when={signedOut(p)}
                  fallback={
                    <small>{p.loading ? 'Checking…' : p.limits.length ? '' : p.auth}</small>
                  }
                >
                  <Connect index={i()} auth={p.auth} />
                </Show>
              </div>
              <div class="limits">
                <For each={p.limits}>
                  {(limit) => {
                    const reset = () => (limit.reset ? new Date(limit.reset * 1000) : null)
                    const expired = () => !!limit.reset && limit.reset * 1000 <= now()
                    const left = () => Math.min(100, Math.max(0, Math.round(limit.remaining)))
                    return (
                      <div
                        title={
                          limit.window +
                          ' remaining' +
                          (reset() ? ' · Resets ' + reset()!.toLocaleString() : '')
                        }
                      >
                        <div class="row">
                          {limit.window}
                          <span class="space" />
                          {expired() ? 'Refresh' : left() + '%'}
                        </div>
                        <div class="meter">
                          <div
                            classList={{ low: left() <= 15 }}
                            style={{ width: expired() ? '0' : left() + '%' }}
                          />
                        </div>
                        <Show when={limit.reset && !expired()}>
                          <div class="reset">{resetLabel(limit.reset!, now())}</div>
                        </Show>
                      </div>
                    )
                  }}
                </For>
              </div>
            </div>
          )}
        </For>
      </Show>
    </section>
  )
}

export function ModelPicker(props: { anchor: DOMRect }) {
  const [list, showList] = createSignal(!model())
  const [level, setLevel] = createSignal(0)
  const levels = () => model()?.efforts.filter((v) => v !== 'persistent') ?? []
  const persistent = () =>
    chatGPT() && model()?.id === 'gpt-6.3-astra' && model()?.efforts.includes('persistent')
  const [continuous, setContinuous] = createSignal(false)
  const max = () => levels().length - 1
  const label = () => (continuous() ? 'Persistent' : effort(levels()[level()] ?? ''))
  const ratio = () => (max() > 0 ? Math.max(0, level()) / max() : 0)
  const a = props.anchor
  const bottom = window.innerHeight - a.top + 6
  const left = Math.round(
    Math.max(8, Math.min(window.innerWidth - 264, a.left + a.width / 2 - 128)),
  )
  createEffect(() => {
    const current = provider()?.effort
    setContinuous(current === 'persistent')
    setLevel(current === 'persistent' ? max() : levels().indexOf(current))
  })
  // The effort name slides in from the direction the slider moved.
  let labelEl: HTMLElement | undefined
  let shownLevel = level()
  createEffect(
    on(
      label,
      () => {
        const dir = level() >= shownLevel ? 1 : -1
        shownLevel = level()
        if (!labelEl || matchMedia('(prefers-reduced-motion: reduce)').matches) return
        labelEl.animate(
          [
            { opacity: 0.2, transform: `translateX(${dir * 10}px)` },
            { opacity: 1, transform: 'none' },
          ],
          { duration: 300, easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)' },
        )
      },
      { defer: true },
    ),
  )
  const select = async (index: number, id: string, reset = false) => {
    if (await action('model', { index, id, reset })) showList(false)
  }
  function adjust(value: number, keepGoing = false) {
    const m = model()
    const selected = keepGoing ? 'persistent' : levels()[value]
    if (!m || !m.efforts.includes(selected)) return
    setContinuous(keepGoing)
    setLevel(value)
    void action('model', { index: state.active, id: m.id, effort: selected })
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
              <strong ref={labelEl}>{label()}</strong>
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
                  style={{ '--progress': 'calc(12px + (100% - 24px) * ' + ratio() + ')' }}
                >
                  <For each={levels()}>
                    {(v, i) => <i classList={{ filled: i() <= level() }} />}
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
                      setContinuous(false)
                      setLevel(e.currentTarget.valueAsNumber)
                    }}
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
