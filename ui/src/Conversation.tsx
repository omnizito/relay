import { For, Show, createSignal, createEffect, on } from 'solid-js'
import { Check, ChevronDown, ChevronRight, CircleMinus, CircleX, Copy, LoaderCircle, Terminal, UserRound, Zap } from 'lucide-solid'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import hljs from 'highlight.js/lib/common'
import 'highlight.js/styles/github-dark-dimmed.css'
import { action, state, busy, provider, setError, type Message, speedText } from './relay'

export function Logo() {
  return (
    <svg class="logo" viewBox="0 0 42 28" aria-hidden="true">
      <path fill="#60c9a7" d="M12 1h8L9 27H1z" />
      <path fill="#81dfbc" d="M23 1h8L20 27h-8z" />
      <path fill="#a2edd1" d="M34 1h8L31 27h-8z" />
    </svg>
  )
}

function Markdown(props: { text: string }) {
  let el!: HTMLDivElement
  createEffect(() => {
    const html = marked.parse(props.text, { async: false, breaks: true })
    const safe = DOMPurify.sanitize(html, {
      ALLOWED_TAGS: [
        'p',
        'div',
        'span',
        'strong',
        'em',
        'del',
        'blockquote',
        'ul',
        'ol',
        'li',
        'pre',
        'code',
        'h1',
        'h2',
        'h3',
        'h4',
        'h5',
        'h6',
        'br',
        'hr',
        'table',
        'thead',
        'tbody',
        'th',
        'tr',
        'td',
        'a',
        'kbd',
        'sup',
        'sub',
        'details',
        'summary',
      ],
      ALLOWED_ATTR: ['class', 'start', 'href'],
      ALLOW_DATA_ATTR: false,
      RETURN_DOM_FRAGMENT: true,
    })
    if (!safe) {
      el.textContent = props.text
      return
    }
    for (const node of safe.querySelectorAll('[class]')) {
      if (node.tagName !== 'CODE' || !/^language-[\w#+.-]+$/.test(node.className))
        node.removeAttribute('class')
    }
    for (const link of safe.querySelectorAll('a')) {
      const url = link.getAttribute('href')
      link.removeAttribute('href')
      if (url && url !== link.textContent) link.append(' (' + url + ')')
    }
    for (const code of safe.querySelectorAll<HTMLElement>('pre code')) {
      const lang = code.className.slice(9)
      if (lang && hljs.getLanguage(lang) && code.textContent!.length < 50000)
        hljs.highlightElement(code)
    }
    el.replaceChildren(safe)
  })
  return <div class="markdown" ref={el} />
}
function Turn(props: { message: Message }) {
  const m = props.message
  const [copied, mark] = createSignal(false)
  async function copy() {
    try {
      await navigator.clipboard.writeText(m.text)
      mark(true)
      setTimeout(() => mark(false), 1400)
    } catch (e) {
      setError(String(e))
    }
  }
  return (
    <article classList={{ failure: m.error }}>
      <div class="author row">
        <Show when={m.by === 'You'} fallback={<Logo />}>
          <UserRound />
        </Show>
        {m.by}
        <Show when={!m.error && m.speed}>
          {(s) => (
            <span class={'speed ' + s()} title={speedText[s()].detail}>
              <Zap />
              {speedText[s()].label}
            </span>
          )}
        </Show>
        <button title="Copy message" onClick={copy}>
          <Show when={copied()} fallback={<Copy />}>
            <Check />
          </Show>
        </button>
      </div>
      <Show when={m.by !== 'You' && !m.error} fallback={<div class="plain">{m.text}</div>}>
        <Markdown text={m.text} />
      </Show>
    </article>
  )
}

export function Transcript() {
  let el!: HTMLDivElement
  let pinned = true
  createEffect(
    on(
      () => [state.thread, state.history.length, state.approval, state.review, state.partial, busy()],
      (_, prev) => {
        if (pinned || !prev || prev[0] !== state.thread || (prev[1] !== state.history.length && state.history.at(-1)?.by === 'You'))
          requestAnimationFrame(() => (el.scrollTop = el.scrollHeight))
      },
    ),
  )
  return (
    <div
      ref={el}
      class="transcript scroll"
      onScroll={() => (pinned = el.scrollHeight - el.scrollTop - el.clientHeight < 60)}
    >
      <div class="column">
        <For each={state.history}>{(message) => <Turn message={message} />}</For>
        <Show when={busy()}>
          <Show when={state.partial}>
            <article aria-label="Streaming reply">
              <div class="author row"><Logo />{provider()?.name}</div>
              <div class="plain">
                {state.partial}
                <Show when={!state.approval && !state.review && !state.running && !state.toolRunning}>
                  <span class="reply-caret" aria-hidden="true" />
                </Show>
              </div>
            </article>
          </Show>
          <div class="working row" role="status">
            <span class="activity-mark" classList={{ paused: !!(state.approval || state.review) }} aria-hidden="true">
              <Logo />
            </span>
            {state.review
              ? 'Waiting for file review'
              : state.approval
                ? 'Waiting for approval'
                : state.running
                  ? 'Running PowerShell'
                  : state.toolRunning
                    ? 'Running a tool'
                    : state.partial
                      ? 'Writing reply…'
                      : provider()?.name + ' is working…'}
          </div>
        </Show>
      </div>
    </div>
  )
}

export function Shell() {
  const [expanded, expand] = createSignal(!!state.running)
  let output: HTMLPreElement | undefined
  createEffect(
    on(
      () => state.running,
      (cmd) => {
        if (cmd) expand(true)
      },
    ),
  )
  createEffect(
    on(
      () => [state.terminal, expanded()],
      () => {
        if (expanded())
          queueMicrotask(() => {
            if (output) output.scrollTop = output.scrollHeight
          })
      },
    ),
  )
  return (
    <>
      <Show when={state.commandRuns?.length && !state.approval && !state.review}>
        <details class="command-activity" open>
          <summary class="row"><Terminal /> Command activity</summary>
          <ol class="command-list scroll">
            <For each={state.commandRuns.map((run) => run.id).reverse()}>
              {(id) => {
                const run = () => state.commandRuns.find((item) => item.id === id)!
                const status = () => run().status
                const complete = () => status() === 'Exit 0'
                const paused = () => ['Stopped', 'Declined', 'Interrupted'].includes(status() ?? '')
                return (
                  <li>
                    <details class="command-run">
                      <summary class="row">
                        <span class="command-icon" classList={{ complete: complete(), failed: !!status() && !complete() && !paused() }} aria-hidden="true">
                          <Show when={status()} fallback={<LoaderCircle class="command-spinner" />}>
                            <Show when={complete()} fallback={paused() ? <CircleMinus /> : <CircleX />}>
                              <Check />
                            </Show>
                          </Show>
                        </span>
                        <code class="space truncate" title={run().command}>{run().command}</code>
                        <span class="command-status">
                          {complete() ? 'Completed' : status() ?? 'Running'}
                        </span>
                        <ChevronRight class="command-chevron" />
                      </summary>
                      <code class="command-full">{run().command}</code>
                      <pre class="scroll">
                        {run().truncated ? '[Earlier output omitted]\n' : ''}
                        {run().output || (!status() ? 'Waiting for output…' : 'No output')}
                      </pre>
                    </details>
                  </li>
                )
              }}
            </For>
          </ol>
        </details>
      </Show>
      <Show when={state.terminal && !state.approval && !state.review}>
        <div class="shell">
          <button class="row wide" onClick={() => expand(!expanded())}>
            <Terminal />
            PowerShell<span class="truncate">{state.running || 'Output'}</span>
            <span class="space" />
            {expanded() ? <ChevronDown /> : <ChevronRight />}
          </button>
          <Show when={expanded()}>
            <pre ref={output} class="scroll">
              {state.terminal || state.running}
            </pre>
          </Show>
        </div>
      </Show>
      <Show when={state.approval} keyed>
        {(req) => {
          const decide = (text: string) => action('approve', { command: req.command, text })
          return (
            <section class="approval scroll">
              <strong class="row">
                <Terminal />
                Allow {provider()?.name} to run this PowerShell command?
              </strong>
              <p>{req.folder}</p>
              <pre>{req.command}</pre>
              <Show when={req.changed.length}>
                <p>Already changed · {req.changed.join(', ')}</p>
              </Show>
              <p>
                Commands run with your Windows permissions and can affect files outside this
                project. Full access applies to this agent in future chats in this project.
              </p>
              <div class="row wrap">
                <button class="secondary" onClick={() => decide('decline')}>
                  Decline
                </button>
                <span class="space" />
                <button class="secondary" onClick={() => decide('always')}>
                  Run &amp; grant full access
                </button>
                <button class="primary" onClick={() => decide('once')}>
                  {provider()?.permission === 'approve_for_me'
                    ? 'Approve for this reply'
                    : 'Run once'}
                </button>
              </div>
            </section>
          )
        }}
      </Show>
    </>
  )
}
