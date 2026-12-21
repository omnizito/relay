import { For, Show, createSignal } from 'solid-js'
import { ExternalLink, Puzzle } from 'lucide-solid'
import { action, state } from './relay'
import { invoke } from '@tauri-apps/api/core'

type Plugin = { id: string; name: string; enabled: boolean | null }
export function Connections(props: { close: () => void; mcp: () => void }) {
  const [index, select] = createSignal(state.active)
  const [plugin, setPlugin] = createSignal('')
  const [waiting, setWaiting] = createSignal(false)
  const [status, setStatus] = createSignal('')
  const [inventory, setInventory] = createSignal<Plugin[]>()
  const [loading, setLoading] = createSignal(false)
  const [listError, setListError] = createSignal(false)
  const selected = () => state.providers[index()]
  const antigravity = () => selected()?.company === 'Google'
  async function loadInstalled() {
    const provider = index()
    setLoading(true)
    setListError(false)
    try {
      setInventory(await invoke<Plugin[]>('provider_plugins', { index: provider }))
    } catch {
      setListError(true)
    } finally {
      setLoading(false)
    }
  }
  async function run(operation: string, data = {}) {
    if (waiting()) return
    setWaiting(true)
    setStatus('')
    try {
      if (
        (await action(operation, { index: index(), ...data })) &&
        operation !== 'provider_connections'
      )
        setStatus('Continue in the provider window.')
    } finally {
      setWaiting(false)
    }
  }
  return (
    <>
      <h2>Plugins and apps</h2>
      <div class="integration-form">
        <label>
          Provider
          <select
            value={index()}
            disabled={waiting() || loading()}
            onChange={(event) => {
              select(Number(event.currentTarget.value))
              setPlugin('')
              setStatus('')
              setInventory(undefined)
              setListError(false)
            }}
          >
            <For each={state.providers}>
              {(provider, i) => <option value={i()}>{provider.name}</option>}
            </For>
          </select>
        </label>
      </div>
      <Show when={selected()}>
        <div class="row wrap">
          <button disabled={waiting()} onClick={() => run('plugin_manager')}>
            <Puzzle /> Open plugin manager
          </button>
          <button disabled={waiting()} onClick={() => run('provider_apps')}>
            <ExternalLink /> Connect apps
          </button>
        </div>
        <p>
          {antigravity()
            ? 'Use /plugin in Antigravity to install plugins and /mcp to authorize their connected apps. Antigravity uses the plugins enabled in its provider profile.'
            : selected()?.company === 'OpenAI'
              ? 'Use /plugins in Codex to browse or connect apps bundled with a plugin. Browser setup uses your ChatGPT account.'
              : 'Use /plugin in Claude Code to browse plugins. Connect apps in Claude’s connector settings.'}
        </p>
        <form
          class="integration-form"
          onSubmit={(event) => {
            event.preventDefault()
            void run('plugin_install', { text: plugin() })
          }}
        >
          <label>
            Marketplace plugin ID
            <input
              required
              maxLength={150}
              placeholder={antigravity() ? 'plugin-name' : 'plugin-name@marketplace'}
              value={plugin()}
              onInput={(event) => setPlugin(event.currentTarget.value)}
            />
          </label>
          <button class="primary" type="submit" disabled={waiting()}>
            Install with provider
          </button>
        </form>
        <button class="secondary" disabled={loading()} onClick={loadInstalled}>
          {loading() ? 'Checking installed plugins…' : 'List installed plugins'}
        </button>
        <Show when={listError()}>
          <p role="status">Could not read the provider’s plugin list.</p>
        </Show>
        <Show when={inventory()}>
          {(plugins) => (
            <For each={plugins()} fallback={<p>No installed plugins reported.</p>}>
              {(item) => (
                <div class="row integration-server" title={item.id}>
                  <strong class="space truncate">{item.name}</strong>
                  <Show when={item.enabled !== null}>
                    <small>{item.enabled ? 'Enabled' : 'Disabled'}</small>
                  </Show>
                </div>
              )}
            </For>
          )}
        </Show>
        <Show when={!antigravity()}>
          <label class="row connection-toggle">
            <input
              type="checkbox"
              checked={selected()?.profileConnections ?? false}
              disabled={waiting() || !state.project}
              onChange={(event) => {
                const enabled = event.currentTarget.checked
                event.currentTarget.checked = !!selected()?.profileConnections
                void run('provider_connections', { enabled })
              }}
            />
            Use provider plugins and apps in this project
          </label>
          <p>
            {state.project
              ? 'This loads the provider’s user configuration, including enabled plugins, connected tools, and their hooks. Provider permissions apply to these tools.'
              : 'Open a project folder to enable provider connections for its conversations.'}
          </p>
        </Show>
        <Show when={status()}>
          <small role="status">{status()}</small>
        </Show>
      </Show>
      <div class="row end">
        <button onClick={props.mcp}>MCP servers</button>
        <button onClick={props.close}>Done</button>
      </div>
    </>
  )
}
