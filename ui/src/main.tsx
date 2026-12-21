import { For, Show, createSignal, createMemo, createEffect, onCleanup, onMount } from 'solid-js'
import { render } from 'solid-js/web'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  ArrowUp,
  Zap,
  Ellipsis,
  FolderOpen,
  Layers,
  MessageSquare,
  Minus,
  PanelLeft,
  PenLine,
  Pin,
  PinOff,
  Plus,
  Search,
  Square,
  SquarePen,
  Trash2,
  X,
} from 'lucide-solid'
import '@fontsource-variable/inter/index.css'
import '@fontsource/jetbrains-mono/latin-400.css'
import {
  action,
  state,
  busy,
  change,
  draft,
  input,
  error,
  finish,
  folder,
  model,
  name,
  chatGPT,
  provider,
  effort,
  send,
  setError,
  shortTime,
  start,
  switching,
  type Chat,
} from './relay'
import { Transcript, Logo, Shell } from './Conversation'
import { ContextTab } from './ContextTab'
import { ModelPicker, Usage } from './Models'
import { Project } from './Project'
import './style.css'
import './context.css'

const win = getCurrentWindow()
type Dialog = { kind: 'rename' | 'delete'; chat: Chat } | { kind: 'project' | 'exit' }
function App() {
  const [sidebar, showSidebar] = createSignal(true)
  const [context, showContext] = createSignal(false)
  const [picker, showPicker] = createSignal(false)
  const [query, search] = createSignal('')
  const [menu, showMenu] = createSignal<{ x: number; y: number; chat: Chat }>()
  const [dialog, open] = createSignal<Dialog>()
  const [title, rename] = createSignal('')
  const [dirty, setDirty] = createSignal(false)
  const [discard, askDiscard] = createSignal(false)
  const [closing, setClosing] = createSignal(false)
  const [revision, update] = createSignal(1)
  const disabled = () => busy() || switching() || closing() || state.thread < 0
  const chats = createMemo(() =>
    [...state.chats].sort((a, b) => Number(b.pinned) - Number(a.pinned)),
  )
  const empty = () => !state.history.length && !state.terminal
  let trigger!: HTMLButtonElement
  let editor!: HTMLTextAreaElement, filter!: HTMLInputElement
  const focus = () => requestAnimationFrame(() => editor?.focus())
  function reset() {
    showMenu(undefined)
    showPicker(false)
  }
  function dismiss() {
    if (dirty() && !discard()) {
      askDiscard(true)
      return
    }
    askDiscard(false)
    setDirty(false)
    open(undefined)
  }
  async function exit(force = false) {
    if (closing()) return
    reset()
    if (dirty()) {
      askDiscard(true)
      return
    }
    if (!force && busy()) {
      open({ kind: 'exit' })
      return
    }
    setClosing(true)
    try {
      if ((await finish()) || (force && state.error)) await win.destroy()
      else if (state.error) open({ kind: 'exit' })
    } catch (e) {
      setError(String(e))
    } finally {
      setClosing(false)
    }
  }
  async function navigate(index?: number) {
    if (disabled()) return
    reset()
    if (index === undefined) search('')
    if (index !== 0) await change(index === undefined ? 'new' : 'restore', index)
    showContext(false)
    focus()
  }
  function find() {
    showSidebar(true)
    requestAnimationFrame(() => {
      filter.focus()
      filter.select()
    })
  }
  function setQuery(q: string) {
    search(q)
    void action('search', { text: q })
  }
  function project() {
    reset()
    open({ kind: 'project' })
  }
  function toggle() {
    showSidebar((s) => !s)
  }
  function options(chat: Chat, x: number, y: number) {
    if (disabled()) return
    showPicker(false)
    showMenu({
      chat: { ...chat },
      x: Math.min(x, innerWidth - 190),
      y: Math.min(y, innerHeight - 134),
    })
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (picker()) {
        reset()
        focus()
      } else if (menu()) reset()
      else if (dialog()) dismiss()
      else if (query()) setQuery('')
      else {
        showContext(false)
        focus()
      }
      e.preventDefault()
      return
    }
    if (e.key === 'F5' || (e.ctrlKey && e.key.toLowerCase() === 'r')) {
      e.preventDefault()
      return
    }
    if (!e.ctrlKey || e.isComposing) return
    const k = e.key.toLowerCase()
    if (dialog() || picker() || closing()) {
      if (['n', 'b', 'f'].includes(k)) e.preventDefault()
      return
    }
    if (k === 'n') void navigate()
    else if (k === 'b') toggle()
    else if (k === 'f') find()
    else return
    e.preventDefault()
  }
  onMount(() => {
    const stop = start()
    const unlisten = win.onCloseRequested((e) => {
      e.preventDefault()
      void exit()
    })
    window.addEventListener('keydown', key)
    window.addEventListener('resize', reset)
    focus()
    onCleanup(() => {
      stop()
      void unlisten.then((f) => f())
      window.removeEventListener('keydown', key)
      window.removeEventListener('resize', reset)
    })
  })
  createEffect(() => {
    draft()
    context()
    queueMicrotask(() => {
      if (editor?.isConnected) {
        editor.style.height = 'auto'
        editor.style.height = editor.scrollHeight + 'px'
      }
    })
  })
  return (
    <div
      class="app"
      onPointerDown={(e) => {
        if (!(e.target as Element).closest('.pop,.model-button')) reset()
      }}
      onContextMenu={(e) => {
        if (!(e.target as Element).closest('textarea,input,.markdown,pre,.plain'))
          e.preventDefault()
      }}
    >
      <Show when={sidebar()}>
        <aside inert={!!dialog() || picker()}>
          <div class="brand row" data-tauri-drag-region>
            <Logo />
            Relay
            <span class="space" data-tauri-drag-region />
            <button title="Toggle sidebar (Ctrl+B)" onClick={toggle}>
              <PanelLeft />
            </button>
          </div>
          <div class="tools">
            <button class="new wide" disabled={disabled()} onClick={() => navigate()}>
              <SquarePen />
              New chat
              <span class="space" />
              <kbd>Ctrl N</kbd>
            </button>
            <label class="row search">
              <Search />
              <input
                ref={filter}
                type="search"
                aria-label="Search chats"
                placeholder="Search chats"
                value={query()}
                onInput={(e) => setQuery(e.currentTarget.value)}
              />
              <Show when={!query()}>
                <kbd>Ctrl F</kbd>
              </Show>
            </label>
          </div>
          <div class="history scroll">
            <div class="caption">{query() ? 'Results' : 'Chats'}</div>
            <For
              each={chats()}
              fallback={
                <div class="empty-list">{query() ? 'No matching chats' : 'No saved chats yet'}</div>
              }
            >
              {(chat) => (
                <div
                  class="chat row"
                  classList={{ chosen: chat.index === 0 }}
                  onContextMenu={(e) => {
                    e.preventDefault()
                    options(chat, e.clientX, e.clientY)
                  }}
                >
                  <button
                    disabled={disabled()}
                    class="space"
                    title={chat.project ? chat.title + ' · ' + chat.project : chat.title}
                    onClick={() => navigate(chat.index)}
                  >
                    <Show when={chat.pinned}>
                      <Pin />
                    </Show>
                    <span class="truncate">{chat.title}</span>
                  </button>
                  <small>{shortTime(chat.time)}</small>
                  <button
                    disabled={disabled()}
                    class="more"
                    title="Chat options"
                    onClick={(e) => options(chat, e.clientX, e.clientY)}
                  >
                    <Ellipsis />
                  </button>
                </div>
              )}
            </For>
          </div>
          <Usage />
        </aside>
      </Show>
      <main inert={!!dialog() || picker()}>
        <header class="row" data-tauri-drag-region>
          <div class="left row" data-tauri-drag-region>
            <Show when={!sidebar()}>
              <button title="Toggle sidebar (Ctrl+B)" onClick={toggle}>
                <PanelLeft />
              </button>
              <button title="New chat (Ctrl+N)" disabled={disabled()} onClick={() => navigate()}>
                <Plus />
              </button>
            </Show>
            <span class="truncate" data-tauri-drag-region>
              {state.title}
            </span>
            <button
              title="Current chat options"
              disabled={disabled() || (!state.chats.some((c) => c.index === 0) && !draft())}
              onClick={(e) =>
                options(
                  {
                    index: 0,
                    title: state.title,
                    pinned: state.chats.find((c) => c.index === 0)?.pinned ?? false,
                    time: 0,
                    project: null,
                  },
                  e.clientX,
                  e.clientY,
                )
              }
            >
              <Ellipsis />
            </button>
          </div>
          <nav class="tabs row">
            <button
              classList={{ selected: !context() }}
              onClick={() => {
                showContext(false)
                focus()
              }}
            >
              <MessageSquare />
              Chat
            </button>
            <button classList={{ selected: context() }} onClick={() => showContext(!context())}>
              <Layers />
              Context
              <Show when={context()}>
                <X aria-hidden="true" />
              </Show>
            </button>
          </nav>
          <div class="right row" data-tauri-drag-region>
            <button title="Minimize" onClick={() => win.minimize()}>
              <Minus />
            </button>
            <button title="Maximize or restore" onClick={() => win.toggleMaximize()}>
              <Square />
            </button>
            <button title="Close" onClick={() => exit()}>
              <X />
            </button>
          </div>
        </header>
        <Show when={state.error || state.unreadable}>
          <div class="alert">
            {state.error ||
              state.unreadable + ' saved chats could not be read. Their files were preserved.'}
          </div>
        </Show>
        <Show
          when={context()}
          fallback={
            <div class="conversation" classList={{ empty: empty() }}>
              <Show when={empty()} fallback={<Transcript />}>
                <div class="wordmark">
                  <Logo />
                  Relay
                </div>
              </Show>
              <div class="dock column">
                <Shell />
                <div class="compose">
                  <textarea
                    ref={editor}
                    rows="1"
                    value={draft()}
                    disabled={switching() || closing() || state.thread < 0}
                    onInput={(e) => input(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (
                        e.key !== 'Enter' ||
                        e.shiftKey ||
                        e.ctrlKey ||
                        e.altKey ||
                        e.metaKey ||
                        e.isComposing
                      )
                        return
                      e.preventDefault()
                      reset()
                      send()
                    }}
                    placeholder="Ask anything…"
                    aria-label="Message"
                    spellcheck={false}
                  />
                  <div class="row">
                    <button
                      class="project-button"
                      title={state.project?.root || 'Open project'}
                      disabled={disabled()}
                      onClick={project}
                    >
                      <FolderOpen />
                      <span class="truncate">{folder() || 'Open project'}</span>
                    </button>
                    <span class="space" />
                    <button
                      class="model-button"
                      ref={trigger}
                      aria-haspopup="dialog"
                      aria-expanded={picker()}
                      disabled={disabled()}
                      onClick={() => showPicker((s) => !s)}
                    >
                      <Show when={chatGPT() && state.fast}>
                        <Zap class="fast-icon" fill="currentColor" />
                      </Show>
                      <span class="truncate">
                        {model()
                          ? name(model()!)
                          : state.providers.some((p) => p.loading)
                            ? 'Loading models…'
                            : 'Choose model'}
                      </span>
                      <Show when={model() && provider()?.effort}>
                        <span class="model-effort">{effort(provider().effort)}</span>
                      </Show>
                    </button>
                    <Show
                      when={busy()}
                      fallback={
                        <button
                          class="send"
                          title="Send (Enter)"
                          disabled={!draft().trim() || !state.ready || switching()}
                          onClick={send}
                        >
                          <ArrowUp />
                        </button>
                      }
                    >
                      <button class="send stop" title="Stop" onClick={() => action('stop')}>
                        <Square fill="currentColor" />
                      </button>
                    </Show>
                  </div>
                </div>
                <Show when={state.auto}>
                  <div class="hint row">
                    <button class="auto" onClick={() => action('auto', { enabled: false })}>
                      Auto-approval on · Turn off
                    </button>
                  </div>
                </Show>
              </div>
            </div>
          }
        >
          <Show when={revision()} keyed>
            {(_revision) => <ContextTab project={project} />}
          </Show>
          <Show when={busy()}>
            <div class="row return">
              <button class="secondary" onClick={() => showContext(false)}>
                {state.approval ? 'Review command in chat' : 'Return to chat'}
              </button>
              <button class="secondary" onClick={() => action('stop')}>
                Stop
              </button>
            </div>
          </Show>
        </Show>
      </main>
      <Show when={picker()}>
        <div class="shade picker-shade" onPointerDown={focus} />
        <ModelPicker anchor={trigger.getBoundingClientRect()} />
      </Show>
      <Show when={menu()} keyed>
        {(m) => (
          <div class="menu pop" style={{ left: m.x + 'px', top: m.y + 'px' }}>
            <button
              onClick={() => {
                rename(m.chat.title)
                open({ kind: 'rename', chat: m.chat })
                reset()
              }}
            >
              <PenLine />
              Rename
            </button>
            <button
              onClick={() => {
                void action('pin', { index: m.chat.index })
                reset()
              }}
            >
              {m.chat.pinned ? <PinOff /> : <Pin />}
              {m.chat.pinned ? 'Unpin' : 'Pin'}
            </button>
            <button
              class="danger"
              onClick={() => {
                open({ kind: 'delete', chat: m.chat })
                reset()
              }}
            >
              <Trash2 />
              Delete
            </button>
          </div>
        )}
      </Show>
      <Show when={dialog()} keyed>
        {(d) => (
          <div
            class="shade modal"
            onClick={(e) => {
              if (e.target === e.currentTarget) dismiss()
            }}
          >
            <div class="pop dialog scroll" role="dialog" aria-modal="true">
              {d.kind === 'project' ? (
                <Project close={dismiss} dirty={setDirty} changed={() => update((v) => v + 1)} />
              ) : d.kind === 'rename' ? (
                <form
                  onSubmit={async (e) => {
                    e.preventDefault()
                    if (
                      title().trim() &&
                      (await action('rename', { index: d.chat.index, text: title() }))
                    )
                      dismiss()
                  }}
                >
                  <h2>Rename chat</h2>
                  <input
                    aria-label="Chat name"
                    ref={(el) => queueMicrotask(() => el.select())}
                    value={title()}
                    onInput={(e) => rename(e.currentTarget.value)}
                  />
                  <div class="row end">
                    <button type="button" onClick={dismiss}>
                      Cancel
                    </button>
                    <button disabled={!title().trim()} class="primary">
                      Save
                    </button>
                  </div>
                </form>
              ) : d.kind === 'delete' ? (
                <>
                  <h2>Delete chat?</h2>
                  <p>
                    “{d.chat.title}” will be deleted from this device. Project files and notes will
                    stay on disk.
                  </p>
                  <div class="row end">
                    <button onClick={dismiss}>Cancel</button>
                    <button
                      class="destructive"
                      onClick={async () => {
                        if (await change('delete', d.chat.index)) dismiss()
                      }}
                    >
                      Delete
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <h2>Close Relay?</h2>
                  <p>{state.error || 'The current reply will be interrupted.'}</p>
                  <div class="row end">
                    <button onClick={dismiss}>Cancel</button>
                    <button class="destructive" onClick={() => exit(true)}>
                      Close anyway
                    </button>
                  </div>
                </>
              )}
              <Show when={discard()}>
                <div class="warning row wrap">
                  Discard unsaved note edits?
                  <span class="space" />
                  <button onClick={() => askDiscard(false)}>Keep editing</button>
                  <button class="destructive" onClick={dismiss}>
                    Discard
                  </button>
                </div>
              </Show>
            </div>
          </div>
        )}
      </Show>
      <Show when={error()}>
        <div class="toast row" role="alert">
          {error()}
          <button title="Dismiss error" onClick={() => setError('')}>
            <X />
          </button>
        </div>
      </Show>
    </div>
  )
}
render(() => <App />, document.getElementById('root')!)
