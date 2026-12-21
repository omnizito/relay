import { For, Index, Show, createMemo, createSignal, createEffect, on } from 'solid-js'
import {
  Blocks,
  Database,
  FileText,
  FolderOpen,
  MessageSquare,
  PenLine,
  RefreshCw,
  SlidersHorizontal,
  SquareTerminal,
  Brain,
  ArrowUpRight,
  Zap,
} from 'lucide-solid'
import { action, busy, flush, model, provider, state, tierName, type ContextData, type Measurement } from './relay'
const exact = (n: number) => n.toLocaleString('en')
const pct = (v: number) => (v > 0 && v < 0.01 ? '<0.01%' : Number(v.toFixed(2)) + '%')
type Group = {
  label: string
  icon: typeof Database
  color: string
  tokens: number
  share: number
  description: string
}
function categories(m: Measurement) {
  const row = (
    label: string,
    icon: typeof Database,
    color: string,
    tokens: number,
    description: string,
  ): Group => ({
    label,
    icon,
    color,
    tokens,
    share: m.input ? (100 * tokens) / m.input : 0,
    description,
  })
  if (m.cached == null)
    return [
      row(
        'Input',
        ArrowUpRight,
        '#949ed4',
        m.input,
        'This client reported the input total without a cache breakdown.',
      ),
    ]
  return [
    row('Cached input', Database, '#949ed4', m.cached, 'Input tokens read from the prompt cache.'),
    row(
      'Other input',
      ArrowUpRight,
      '#c395ab',
      m.input - m.cached,
      'Input tokens not read from cache, including any new cache writes.',
    ),
  ]
}
const barStyle = (g: Group) => ({ '--ink': g.color, '--portion': g.share + '%' })

function Mosaic(props: { groups: Group[]; reveal: (g: Group) => void }) {
  return (
    <div class="ctx-map">
      <For each={props.groups.filter((g) => g.tokens > 0)}>
        {(g) => (
          <button
            class="ctx-tile"
            style={{ ...barStyle(g), flex: g.tokens }}
            onClick={() => props.reveal(g)}
            title={g.label + ' · ' + exact(g.tokens) + ' tokens · ' + pct(g.share)}
            aria-label={'Inspect ' + g.label}
          >
            <span class="tile-title">
              <g.icon />
              <b>{g.label}</b>
            </span>
            <span class="tile-value">
              <b>{pct(g.share)}</b> {exact(g.tokens)}
            </span>
          </button>
        )}
      </For>
    </div>
  )
}

function Timeline(props: { pick: (i: number) => void; current: number }) {
  const [mode, setMode] = createSignal<'Input' | 'Total' | 'Cache'>('Input')
  const [hover, inspect] = createSignal<number>()
  const bars = createMemo(() =>
    state.measurements.map((m) =>
      mode() === 'Input' ? m.input : mode() === 'Cache' ? m.cached : m.input + m.output,
    ),
  )
  const peak = createMemo(() => bars().reduce<number>((n, v) => Math.max(n, v ?? 0), 0))
  const label = (i: number) => {
    const value = bars()[i]
    return (
      '#' +
      (i + 1) +
      ' · ' +
      state.measurements[i]?.model +
      ' · ' +
      (value == null ? 'Unavailable' : exact(value) + ' tokens')
    )
  }
  let chart!: HTMLDivElement
  createEffect(
    on(
      () => [state.thread, state.measurements.length],
      () => {
        inspect(undefined)
        if (props.current === state.measurements.length - 1) chart.scrollLeft = chart.scrollWidth
      },
    ),
  )
  return (
    <>
      <div class="ctx-caption">
        <span>{mode()} over time</span>
        <span class="space" />
        <For each={['Input', 'Total', 'Cache'] as const}>
          {(m) => (
            <button aria-pressed={mode() === m} onClick={() => setMode(m)}>
              {m}
            </button>
          )}
        </For>
      </div>
      <div class="ctx-chart">
        <div class="ctx-bars" ref={chart} onMouseLeave={() => inspect(undefined)}>
          <Index each={bars()}>
            {(value, i) => (
              <button
                class="ctx-sample"
                aria-pressed={props.current === i}
                onClick={() => props.pick(i)}
                onMouseEnter={() => inspect(i)}
                title={label(i)}
                aria-label={label(i)}
              >
                <span
                  style={{
                    height: value() ? Math.max(3, (100 * value()!) / peak()) + '%' : '2px',
                    background: value() == null ? '#555' : props.current === i ? '#bcc7fb' : '#aaa',
                  }}
                />
              </button>
            )}
          </Index>
        </div>
        <div class="ctx-axis">
          <span>
            {bars().length} {bars().length === 1 ? 'request' : 'requests'}
          </span>
          <span class="truncate">{label(hover() ?? props.current)}</span>
          <span>peak {bars().every((v) => v == null) ? '—' : exact(peak())}</span>
        </div>
      </div>
    </>
  )
}
function Preview(props: { data: ContextData }) {
  const groups = () => [
    {
      name: 'Messages',
      icon: MessageSquare,
      items: props.data.history.map((m) => [m.author, m.text]),
    },
    { name: 'Draft', icon: PenLine, items: props.data.draft ? [['You', props.data.draft]] : [] },
    {
      name: 'Tool catalog',
      icon: Blocks,
      items: props.data.tools ? [['Project tools', props.data.tools]] : [],
    },
    { name: 'Project notes', icon: FileText, items: props.data.notes },
    { name: 'System', icon: SlidersHorizontal, items: [['Relay instructions', props.data.system]] },
    { name: 'File paths', icon: FolderOpen, items: props.data.files.map((f) => [f, '']) },
  ]
  return (
    <>
      <div class="ctx-caption">Next request · Preview</div>
      <section class="ctx-table">
        <For each={groups()}>
          {(g) => (
            <details>
              <summary>
                <g.icon />
                <span>{g.name}</span>
              </summary>
              <div class="ctx-entries">
                <For each={g.items} fallback={<p>Nothing included.</p>}>
                  {(item) => (
                    <div>
                      <b>{item[0]}</b>
                      <Show when={item[1]}>
                        <pre>{item[1]}</pre>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            </details>
          )}
        </For>
      </section>
    </>
  )
}
function Usage(props: { m: Measurement }) {
  const groups = createMemo(() => categories(props.m))
  const refs = new Map<string, HTMLDetailsElement>()
  const reveal = (g: Group) => {
    const el = refs.get(g.label)
    if (el) {
      el.open = true
      el.scrollIntoView({ block: 'nearest' })
    }
  }
  return (
    <>
      <div class="ctx-caption">Input breakdown</div>
      <Show when={props.m.input > 0}>
        <Mosaic groups={groups()} reveal={reveal} />
      </Show>
      <div class="ctx-caption">
        <span class="truncate" title={props.m.model}>
          Request · {props.m.model}
        </span>
      </div>
      <section class="ctx-table">
        <For each={groups()}>
          {(g) => (
            <details ref={(el) => refs.set(g.label, el)} style={barStyle(g)}>
              <summary>
                <g.icon />
                <span>{g.label}</span>
                <div class="ctx-meter">
                  <div />
                </div>
                <strong>{exact(g.tokens)}</strong>
                <small>{props.m.input ? pct(g.share) : '—'}</small>
              </summary>
              <div class="ctx-entries">{g.description}</div>
            </details>
          )}
        </For>
        <details>
          <summary>
            <MessageSquare />
            <span>Output</span>
            <span />
            <strong>{exact(props.m.output)}</strong>
          </summary>
          <div class="ctx-entries">Includes reasoning tokens when reported.</div>
        </details>
        <Show when={props.m.thinking != null}>
          <details>
            <summary>
              <Brain />
              <span>Thinking</span>
              <span />
              <strong>{exact(props.m.thinking!)}</strong>
            </summary>
            <div class="ctx-entries">Included in output. Never counted twice.</div>
          </details>
        </Show>
        <Show when={props.m.tier}>
          {(t) => {
            const missed = () => t().delivered.some((d) => d !== t().requested)
            const delivered = () => {
              const names = [...new Set(t().delivered)].map(tierName).join(' + ')
              if (!names) return 'delivery unverified'
              const partial = t().delivered.length < t().responses ? ' (partly unverified)' : ''
              return names + ' delivered' + partial
            }
            return (
              <details class="tier" classList={{ 'tier-miss': missed() }}>
                <summary>
                  <Zap />
                  <span>Speed</span>
                  <span />
                  <strong>
                    {tierName(t().requested)} requested · {delivered()}
                  </strong>
                </summary>
                <div class="ctx-entries">
                  {missed()
                    ? 'The server completed at least one request below the requested tier. '
                    : ''}
                  Delivered tiers come from server completion events matched by response ID:{' '}
                  {t().delivered.length} of {t().responses} request
                  {t().responses === 1 ? '' : 's'} confirmed.
                </div>
              </details>
            )
          }}
        </Show>
        <details>
          <summary>
            <Blocks />
            <span>Total</span>
            <span />
            <strong>{exact(props.m.input + props.m.output)}</strong>
          </summary>
          <div class="ctx-entries">Input plus output for this client request.</div>
        </details>
      </section>
    </>
  )
}
export function ContextTab(props: { project: () => void }) {
  const [data, setData] = createSignal<ContextData>()
  const [loading, setLoading] = createSignal(false)
  const [raw, setRaw] = createSignal(false)
  const [selected, pick] = createSignal<number>()
  const index = () => Math.min(selected() ?? Infinity, state.measurements.length - 1)
  const record = () => state.measurements[index()]
  const capacity = () => record()?.window
  const usage = () => (capacity() ? (100 * record().input) / capacity()! : 0)
  const cache = () => {
    const m = record()
    if (m?.cached == null || !m.input) return '—'
    const hit = (100 * m.cached) / m.input
    return hit > 0 && hit < 0.01 ? '<0.01%' : hit.toFixed(2) + '%'
  }
  let generation = 0
  async function refresh() {
    const current = ++generation
    setLoading(true)
    const result = (await flush()) ? await action<ContextData>('context') : undefined
    if (current === generation) {
      setData(result)
      setLoading(false)
    }
  }
  createEffect(
    on(
      () => [state.thread, state.project?.root, state.history.length],
      () => pick(undefined),
    ),
  )
  createEffect(
    on(
      () => [
        state.thread,
        state.project?.root,
        state.history.length,
        state.autoCompact,
        state.autoCompactTokens,
        state.draft,
        state.active,
        model()?.id,
        model()?.context_window,
        provider()?.effort,
        state.modelContextWindow,
        state.modelWindowChecking,
        state.measurements.length,
      ],
      () => void refresh(),
    ),
  )
  return (
    <div class="context scroll">
      <div class="ctx-top">
        <span class="ctx-ring" style={{ '--used': Math.min(100, usage()) + '%' }} />
        <strong title="Reported input divided by the recorded model window">
          {capacity() ? pct(usage()) : '—'}
        </strong>
        <span class="dot">·</span>
        <span title="Reported input tokens / model capacity">
          {record() ? exact(record().input) : '—'} / {capacity() ? exact(capacity()!) : '—'}
        </span>
        <span class="dot">·</span>
        <span class="ctx-muted" title="Cache reads divided by all input tokens">
          Cache hit {cache()}
        </span>
        <span class="space" />
        <button
          class="ctx-project"
          disabled={busy()}
          title={state.project?.root || 'Open project'}
          onClick={props.project}
        >
          <FolderOpen />
          <span>{state.project ? 'Project settings' : 'Open project'}</span>
        </button>
        <button title="Refresh context" disabled={loading()} onClick={refresh}>
          <RefreshCw classList={{ spin: loading() }} />
        </button>
        <button disabled={!data() && !raw()} aria-pressed={raw()} onClick={() => setRaw(!raw())}>
          {raw() ? 'Overview' : 'Raw'}
        </button>
      </div>
      <div class="ctx-track">
        <div style={{ width: Math.min(100, usage()) + '%', background: '#949ed4' }} />
      </div>
      <Show when={state.autoCompact && data()?.compaction}>
        {(budget) => (
          <p class="ctx-note">
            Auto-compact · {exact(budget().chosenTokens)} chosen ·{' '}
            {exact(budget().effectiveTokens)} effective (estimated history tokens).
            {budget().modelWindow === null
              ? state.modelWindowChecking
                ? ' Detecting model window…'
                : ' Model window unavailable.'
              : ' Model window ' + exact(budget().modelWindow!) + ' tokens.'}
          </p>
        )}
      </Show>
      <Show
        when={raw()}
        fallback={
          <>
            <Show
              when={record()}
              fallback={
                <p class="ctx-note">
                  Send a message to see reported token counts and cache hits. Earlier replies
                  without usage data cannot be measured retroactively.
                </p>
              }
            >
              {(m) => (
                <>
                  <Usage m={m()} />
                  <Timeline
                    current={index()}
                    pick={(i) => pick(i === state.measurements.length - 1 ? undefined : i)}
                  />
                  <p class="ctx-note">
                    Select a bar to inspect a measured request. Project turns can contain several
                    requests. Client totals can include multiple internal calls.
                  </p>
                </>
              )}
            </Show>
            <Show when={data()}>{(ctx) => <Preview data={ctx()} />}</Show>
          </>
        }
      >
        <div class="ctx-caption">
          <SquareTerminal />
          Next request · Raw prompt
        </div>
        <pre class="ctx-raw">{data()?.raw}</pre>
      </Show>
      <Show when={!data() && !loading()}>
        <p class="ctx-note">Preview unavailable. Check your project and refresh.</p>
      </Show>
    </div>
  )
}
