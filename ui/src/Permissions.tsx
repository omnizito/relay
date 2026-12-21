import { For, Show, createSignal } from 'solid-js'
import { action, state, type Permission } from './relay'

const modes: { id: Permission; label: string }[] = [
  { id: 'ask', label: 'Ask for approval' },
  { id: 'approve_for_me', label: 'Approve for me' },
  { id: 'full_access', label: 'Full access' },
]

export function Permissions(props: { close: () => void; integrations: () => void }) {
  const [saving, setSaving] = createSignal(false)
  async function save(index: number, mode: Permission) {
    if (saving()) return
    setSaving(true)
    try {
      await action('permission', { index, mode })
    } finally {
      setSaving(false)
    }
  }
  return (
    <>
      <h2>Permissions</h2>
      <Show when={state.project} fallback={<p>Open a project folder to set permissions.</p>}>
        <p title={state.project?.root}>PowerShell command permissions for this project</p>
        <dl class="permission-details">
          <dt>Ask for approval</dt>
          <dd>Review every command.</dd>
          <dt>Approve for me</dt>
          <dd>Review each new command once per reply. Exact repeats run automatically.</dd>
          <dt>Full access</dt>
          <dd>Run commands without asking. Commands can reach files outside the project.</dd>
        </dl>
      </Show>
      <For each={state.providers}>
        {(provider, index) => (
          <fieldset class="permission-provider" disabled={saving() || provider.permission == null}>
            <legend>
              {provider.company} · {provider.name}
            </legend>
            <For each={modes}>
              {(mode) => (
                <button
                  type="button"
                  aria-pressed={mode.id === (provider.permission ?? 'ask')}
                  onClick={() => save(index(), mode.id)}
                >
                  {mode.label}
                </button>
              )}
            </For>
          </fieldset>
        )}
      </For>
      <div class="row end">
        <button onClick={props.integrations}>MCP servers</button>
        <button class="primary" onClick={props.close}>
          Done
        </button>
      </div>
    </>
  )
}
