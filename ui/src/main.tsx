import { For, Show, createSignal, createMemo, createEffect, onCleanup, onMount } from 'solid-js'
import { render } from 'solid-js/web'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  ArrowUp,
  ChevronDown,
  ChevronRight,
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
  Shield,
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
import { FileChanges } from './FileChanges'
import { ContextTab } from './ContextTab'
import { ModelPicker, Usage } from './Models'
import { Project } from './Project'
import { Permissions } from './Permissions'
import { Integrations } from './Integrations'
import { Connections } from './Connections'
import './style.css'
import './context.css'

const win = getCurrentWindow()
type Dialog =
  | { kind: 'rename' | 'delete'; chat: Chat }
  | { kind: 'project' | 'permissions' | 'mcp' | 'connections' | 'exit' }
function App() {
  const [sidebar, showSidebar] = createSignal(true)
  const [context, showContext] = createSignal(false)
  const [picker, showPicker] = createSignal(false)
  const [slashOpen, showSlash] = createSignal(false)
  const [slashIndex, selectSlash] = createSignal(0)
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
  const groups = createMemo(() => {
    const byFolder = new Map<string, Chat[]>()
    for (const chat of chats()) {
      if (!chat.project) continue
      const root = chat.project
      if (!byFolder.has(root)) byFolder.set(root, [])
      byFolder.get(root)!.push(chat)
    }
    return byFolder
  })
  const [projectsOpen, setProjectsOpen] = createSignal(true)
  async function projectSession(index?: number) {
    if (disabled()) return
    const thread = state.thread
    const next = await change(index === undefined ? 'open_project' : 'project_session', index)
    if (!next || next.thread === thread) return
    search('')
    setProjectsOpen(true)
    showContext(false)
    focus()
  }
  const empty = () => !state.history.length && !state.terminal && !state.commandRuns?.length
  let trigger!: HTMLButtonElement
  let editor!: HTMLTextAreaElement, filter!: HTMLInputElement
  const focus = () => requestAnimationFrame(() => editor?.focus())
  const autoCompactCommand = {
    name: '/autocompact',
    description: 'Toggle or set the token threshold, e.g. /autocompact 400k',
    run: (text: string) => action('auto_compact', { enabled: !state.autoCompact, text }),
  }
  const commands = [
    { name: '/new', description: 'Start a new chat', run: () => navigate() },
    {
      name: '/model',
      description: 'Choose a model and reasoning effort',
      run: () => showPicker(true),
    },
    { name: '/project', description: 'Manage the current chat’s project', run: project },
    { name: '/permissions', description: 'Manage agent command approvals', run: permissions },
    { name: '/mcp', description: 'Connect MCP servers to this project', run: integrations },
    { name: '/plugins', description: 'Install and manage provider plugins', run: connections },
    { name: '/apps', description: 'Connect provider apps', run: connections },
    {
      name: '/context',
      description: 'Inspect the context sent to the model',
      run: () => showContext(true),
    },
    autoCompactCommand,
    { name: '/search', description: 'Search saved chats', run: find },
    { name: '/sidebar', description: 'Toggle the sidebar', run: toggle },
  ]
  const matches = createMemo(() =>
    slashOpen() && !disabled() && /^\/[a-z]*$/i.test(draft())
      ? commands.filter((command) => command.name.startsWith(draft().toLowerCase()))
      : [],
  )
  const selectedCommand = () =>
    matches()[slashIndex()] ??
    (!disabled() && /^\/autocompact(?:\s|$)/i.test(draft().trim())
      ? autoCompactCommand
      : undefined)
  function runCommand(command: (typeof commands)[number]) {
    if (disabled()) return
    const argument = draft().trim().slice(command.name.length).trim()
    reset()
    input('')
    void command.run(argument)
  }
  function submit() {
    const command = selectedCommand()
    if (command) runCommand(command)
    else {
      reset()
      send()
    }
  }
  function reset() {
    showMenu(undefined)
    showPicker(false)
    showSlash(false)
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
  function permissions() {
    reset()
    open({ kind: 'permissions' })
  }
  function integrations() {
    reset()
    open({ kind: 'mcp' })
  }
  function connections() {
    reset()
    open({ kind: 'connections' })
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
  const chatRow = (chat: Chat) => (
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
  )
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
        if (!(e.target as Element).closest('.pop,.model-button,.slash-commands,.compose .send'))
          reset()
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
            <Show when={!query()}>
              <div class="row projects-heading">
                <button
                  aria-expanded={projectsOpen()}
                  onClick={() => setProjectsOpen(!projectsOpen())}
                >
                  Projects {projectsOpen() ? <ChevronDown /> : <ChevronRight />}
                </button>
                <span class="space" />
                <button
                  title="Open project folder"
                  disabled={disabled()}
                  onClick={() => projectSession()}
                >
                  <Plus />
                </button>
              </div>
              <Show when={projectsOpen()}>
                <For each={[...groups().keys()]}>
                  {(root) => {
                    const [expanded, setExpanded] = createSignal(true)
                    const label = root.split(/[\\/]/).pop() || root
                    return (
                      <div class="project-group">
                        <div class="row folder-heading">
                          <button
                            class="space"
                            title={root}
                            aria-expanded={expanded()}
                            onClick={() => setExpanded(!expanded())}
                          >
                            <FolderOpen />
                            <span class="truncate">{label}</span>
                          </button>
                          <button
                            title={'New session in ' + root}
                            disabled={disabled()}
                            onClick={() => {
                              setExpanded(true)
                              void projectSession(groups().get(root)![0].index)
                            }}
                          >
                            <Plus />
                          </button>
                        </div>
                        <Show when={expanded()}>
                          <div class="sessions">
                            <For each={groups().get(root)}>{chatRow}</For>
                          </div>
                        </Show>
                      </div>
                    )
                  }}
                </For>
              </Show>
            </Show>
            <div class="caption">{query() ? 'Results' : 'Chats'}</div>
            <For
              each={query() ? chats() : chats().filter((chat) => !chat.project)}
              fallback={
                <div class="empty-list">{query() ? 'No matching chats' : 'No saved chats yet'}</div>
              }
            >
              {chatRow}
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
                <FileChanges />
                <Shell />
                <div class="compose">
                  <textarea
                    ref={editor}
                    rows="1"
                    value={draft()}
                    disabled={switching() || closing() || state.thread < 0}
                    onInput={(e) => {
                      input(e.currentTarget.value)
                      showSlash(true)
                      selectSlash(0)
                    }}
                    onBlur={() => showSlash(false)}
                    onKeyDown={(e) => {
                      if (e.isComposing) return
                      if (matches().length && e.key === 'Escape') {
                        e.preventDefault()
                        e.stopPropagation()
                        showSlash(false)
                        return
                      }
                      if (matches().length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
                        e.preventDefault()
                        const count = matches().length
                        const direction = e.key === 'ArrowDown' ? 1 : -1
                        selectSlash((slashIndex() + direction + count) % count)
                        document.getElementById(selectedCommand()?.name ?? '')?.scrollIntoView({
                          block: 'nearest',
                        })
                        return
                      }
                      if (e.key !== 'Enter' || e.shiftKey || e.ctrlKey || e.altKey || e.metaKey)
                        return
                      e.preventDefault()
                      submit()
                    }}
                    placeholder="Ask anything…"
                    aria-label="Message"
                    aria-controls={matches().length ? 'slash-commands' : undefined}
                    aria-activedescendant={selectedCommand()?.name}
                    spellcheck={false}
                  />
                  <Show when={matches().length}>
                    <div
                      class="slash-commands scroll"
                      id="slash-commands"
                      role="listbox"
                      aria-label="Relay commands"
                    >
                      <For each={matches()}>
                        {(command, index) => (
                          <button
                            id={command.name}
                            role="option"
                            aria-selected={index() === slashIndex()}
                            tabIndex={-1}
                            onMouseDown={(e) => e.preventDefault()}
                            onClick={() => runCommand(command)}
                          >
                            <strong>{command.name}</strong>
                            <span class="truncate">{command.description}</span>
                          </button>
                        )}
                      </For>
                    </div>
                  </Show>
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
                    <small role="status" class="truncate">
                      <Show when={state.autoCompact}>
                        {state.autoCompactTokens === null
                          ? 'Auto-compact on'
                          : 'Auto-compact · ' + state.autoCompactTokens.toLocaleString()}
                      </Show>
                    </small>
                    <button
                      aria-label="Permissions"
                      title={
                        model() && provider()?.permission === 'full_access'
                          ? 'Permissions · Full access'
                          : 'Permissions'
                      }
                      classList={{
                        'full-access': !!model() && provider()?.permission === 'full_access',
                      }}
                      disabled={disabled()}
                      onClick={permissions}
                    >
                      <Shield />
                    </button>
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
                        <span class="model-effort" data-effort={provider().effort}>
                          {effort(provider().effort)}
                        </span>
                      </Show>
                    </button>
                    <Show
                      when={busy()}
                      fallback={
                        <button
                          class="send"
                          title={selectedCommand() ? 'Run command (Enter)' : 'Send (Enter)'}
                          disabled={
                            !selectedCommand() && (!draft().trim() || !state.ready || switching())
                          }
                          onMouseDown={(e) => {
                            if (selectedCommand()) e.preventDefault()
                          }}
                          onClick={submit}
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
                {state.review ? 'Review file changes in chat' : state.approval ? 'Review command in chat' : 'Return to chat'}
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
            <div
              class="pop dialog scroll"
              role="dialog"
              aria-modal="true"
              aria-label={
                d.kind === 'permissions'
                  ? 'Permissions'
                  : d.kind === 'mcp'
                    ? 'MCP servers'
                    : d.kind === 'connections'
                      ? 'Plugins and apps'
                      : undefined
              }
            >
              {d.kind === 'project' ? (
                <Project close={dismiss} dirty={setDirty} changed={() => update((v) => v + 1)} />
              ) : d.kind === 'permissions' ? (
                <Permissions close={dismiss} integrations={integrations} />
              ) : d.kind === 'mcp' ? (
                <Integrations close={dismiss} connections={connections} />
              ) : d.kind === 'connections' ? (
                <Connections close={dismiss} mcp={integrations} />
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
