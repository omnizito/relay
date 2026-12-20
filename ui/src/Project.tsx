import { For, Show, createSignal, onMount } from 'solid-js'
import { ExternalLink, FolderOpen, ShieldCheck, Unlink, X } from 'lucide-solid'
import { state, action, busy } from './relay'

export function Project(props: {
  close: () => void
  dirty: (value: boolean) => void
  changed: () => void
}) {
  const [index, select] = createSignal(0)
  const [original, loaded] = createSignal<string>()
  const [edit, write] = createSignal('')
  const [waiting, wait] = createSignal(false)
  const [confirm, ask] = createSignal<'auto' | 'detach' | 'reload'>()
  const dirty = () => original() !== undefined && original() !== edit()
  async function read(i: number) {
    wait(true)
    const result = await action<{ text: string }>('read', { index: i })
    if (result) {
      select(i)
      loaded(result.text)
      write(result.text)
      props.dirty(false)
    }
    wait(false)
  }
  onMount(() => {
    if (state.project) void read(0)
  })
  async function save() {
    wait(true)
    if (await action('save', { text: edit(), index: index(), original: original() })) {
      loaded(edit())
      props.dirty(false)
      props.changed()
    }
    wait(false)
  }
  async function attach() {
    wait(true)
    const result = await action('attach')
    if (result?.project) {
      props.changed()
      await read(0)
    }
    wait(false)
  }
  async function confirmAction() {
    const choice = confirm()
    ask(undefined)
    if (choice === 'auto') await action('auto', { enabled: true })
    if (choice === 'reload') await read(index())
    if (choice === 'detach' && (await action('detach'))) {
      props.changed()
      props.close()
    }
  }
  return (
    <div class="project">
      <div class="row">
        <FolderOpen />
        <h2>{state.project ? 'Project settings' : 'Open project'}</h2>
        <span class="space" />
        <button title="Close project settings" onClick={props.close}>
          <X />
        </button>
      </div>
      <Show
        when={state.project}
        fallback={
          <>
            <p>
              Choose a trusted folder. The selected model can read and edit project files directly.
              Each turn shares recent messages, note excerpts and filtered file paths.
            </p>
            <p>
              Relay keeps Markdown notes in Documents\Relay Brain. Terminal commands ask first
              unless you previously enabled auto-approval for this project.
            </p>
            <button class="primary" disabled={waiting() || busy()} onClick={attach}>
              <FolderOpen />
              Choose project folder
            </button>
          </>
        }
      >
        {(project) => (
          <>
            <button class="path" title="Open in Explorer" onClick={() => action('folder')}>
              {project().root}
              <ExternalLink />
            </button>
            <div class="row wrap">
              <ShieldCheck />
              Terminal commands
              <span class="space" />
              <button
                class="secondary"
                disabled={waiting()}
                onClick={() => (state.auto ? action('auto', { enabled: false }) : ask('auto'))}
              >
                {state.auto ? 'Turn off auto-approval' : 'Enable auto-approval'}
              </button>
              <button
                class="secondary"
                disabled={dirty() || waiting()}
                onClick={() => ask('detach')}
              >
                <Unlink />
                Disconnect
              </button>
            </div>
            <Show when={confirm()}>
              {(choice) => (
                <div class="warning">
                  <p>
                    {choice() === 'auto'
                      ? 'Allow commands without asking in every chat linked to this project, including after restart? Commands can read secrets and modify files outside the project.'
                      : choice() === 'detach'
                        ? 'Disconnect this chat? Project files and notes will stay on disk.'
                        : 'Discard unsaved edits and reload this note?'}
                  </p>
                  <div class="row">
                    <button onClick={() => ask(undefined)}>Cancel</button>
                    <button class="secondary" onClick={confirmAction}>
                      {choice() === 'auto'
                        ? 'Always allow for this project'
                        : choice() === 'detach'
                          ? 'Disconnect'
                          : 'Discard and reload'}
                    </button>
                  </div>
                </div>
              )}
            </Show>
            <h3>Project notes</h3>
            <div class="notes">
              <nav>
                <For each={state.notes}>
                  {(note, i) => (
                    <button
                      disabled={waiting() || dirty()}
                      classList={{ chosen: i() === index() }}
                      onClick={() => read(i())}
                    >
                      {note}
                    </button>
                  )}
                </For>
              </nav>
              <textarea
                aria-label="Note contents"
                disabled={waiting() || original() === undefined}
                value={edit()}
                spellcheck={false}
                onInput={(e) => {
                  write(e.currentTarget.value)
                  props.dirty(dirty())
                }}
              />
            </div>
            <div class="row wrap">
              <button disabled={waiting()} onClick={() => action('obsidian', { index: index() })}>
                <ExternalLink />
                Open in Obsidian
              </button>
              <span class="space" />
              <button
                disabled={waiting()}
                onClick={() => (dirty() ? ask('reload') : read(index()))}
              >
                Reload
              </button>
              <button class="primary" disabled={!dirty() || waiting()} onClick={save}>
                Save note
              </button>
            </div>
          </>
        )}
      </Show>
    </div>
  )
}
