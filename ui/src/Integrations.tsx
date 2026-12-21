import { For, Show, createSignal } from 'solid-js'
import { action, state } from './relay'

export function Integrations(props: { close: () => void; connections: () => void }) {
  const [provider, chooseProvider] = createSignal(state.active)
  const [name, setName] = createSignal('')
  const [url, setUrl] = createSignal('')
  const [saving, setSaving] = createSignal(false)
  async function save(operation: 'mcp_add' | 'mcp_remove', serverName: string) {
    if (saving()) return
    setSaving(true)
    try {
      if (await action(operation, { index: provider(), text: serverName, url: url() })) {
        if (operation === 'mcp_add') {
          setName('')
          setUrl('')
        }
      }
    } finally {
      setSaving(false)
    }
  }
  return (
    <>
      <h2>MCP servers</h2>
      <Show when={state.project} fallback={<p>Open a project folder to connect MCP servers.</p>}>
        <p>
          Connect trusted Streamable HTTP servers for this project. The selected agent can call
          their tools and share relevant context with them.
        </p>
        <form
          class="integration-form"
          onSubmit={(event) => {
            event.preventDefault()
            void save('mcp_add', name())
          }}
        >
          <label>
            Provider
            <select
              value={provider()}
              disabled={saving()}
              onChange={(event) => chooseProvider(Number(event.currentTarget.value))}
            >
              <For each={state.providers}>
                {(p, index) => <option value={index()}>{p.name}</option>}
              </For>
            </select>
          </label>
          <label>
            Server name
            <input
              required
              maxLength={48}
              pattern="[A-Za-z0-9_]+"
              value={name()}
              onInput={(event) => setName(event.currentTarget.value)}
            />
          </label>
          <label>
            Server URL
            <input
              required
              type="url"
              maxLength={2048}
              placeholder="https://example.com/mcp"
              value={url()}
              onInput={(event) => setUrl(event.currentTarget.value)}
            />
          </label>
          <button type="submit" class="primary" disabled={saving()}>
            Add server
          </button>
        </form>
        <For each={state.mcpServers.filter((server) => server.provider === provider())}>
          {(server) => (
            <div class="row integration-server">
              <div class="space">
                <strong>{server.name}</strong>
                <div class="truncate" title={server.url}>
                  {server.url}
                </div>
              </div>
              <button
                disabled={saving()}
                aria-label={'Remove ' + server.name}
                onClick={() => save('mcp_remove', server.name)}
              >
                Remove
              </button>
            </div>
          )}
        </For>
      </Show>
      <div class="row end">
        <button onClick={props.connections}>Plugins and apps</button>
        <button onClick={props.close}>Done</button>
      </div>
    </>
  )
}
