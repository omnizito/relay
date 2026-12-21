import { For, Show, createMemo, createResource, createSignal } from 'solid-js'
import { FileDiff } from 'lucide-solid'
import { structuredPatch } from 'diff'
import { action, busy, state, type EditReview } from './relay'

type FileChange = { path: string; before: string | null; after: string }

function Diff(props: { change: FileChange }) {
  const patch = createMemo(() => {
    const { path, before, after } = props.change
    // Keep line-ending-only changes visible in the patch.
    return structuredPatch(path, path, before ?? '', after, undefined, undefined, {
      context: 3,
      timeout: 175,
    })
  })
  return (
    <Show
      when={patch()}
      fallback={
        <div class="edit-comparison">
          <strong>Before</strong>
          <pre>{props.change.before ?? '(New file)'}</pre>
          <strong>Proposed</strong>
          <pre>{props.change.after}</pre>
        </div>
      }
    >
      {(diff) => (
        <pre class="file-diff">
          <For each={diff().hunks}>
            {(hunk) => (
              <>
                <span class="diff-range">
                  @@ -{hunk.oldStart},{hunk.oldLines} +{hunk.newStart},{hunk.newLines} @@
                </span>
                <For each={hunk.lines}>
                  {(line) => (
                    <span
                      classList={{ added: line.startsWith('+'), removed: line.startsWith('-') }}
                    >
                      {line.replace(/\r/g, '␍')}
                    </span>
                  )}
                </For>
              </>
            )}
          </For>
          <Show when={!diff().hunks.length}>(Empty file)</Show>
        </pre>
      )}
    </Show>
  )
}

function Review(props: { review: EditReview }) {
  const [selected, select] = createSignal(0)
  const [deciding, setDeciding] = createSignal(false)
  const [change] = createResource(selected, (index) =>
    action<FileChange>('edit_diff', { id: props.review.id, index }),
  )
  async function decide(apply: boolean) {
    setDeciding(true)
    if (!(await action('review_edits', { id: props.review.id, apply }))) setDeciding(false)
  }
  return (
    <section class="approval edit-review" aria-label="Review proposed file changes">
      <strong class="row"><FileDiff /> Review file changes</strong>
      <div class="edit-files scroll" aria-label="Proposed files">
        <For each={props.review.files}>
          {(path, index) => (
            <button type="button" aria-pressed={selected() === index()} onClick={() => select(index())}>
              {path}
            </button>
          )}
        </For>
      </div>
      <div class="edit-content scroll" tabIndex={0} aria-label="Proposed diff">
        <Show when={!change.loading && change()} fallback={<p>{change.loading ? 'Loading diff…' : 'Diff unavailable'}</p>}>
          {(entry) => <Diff change={entry()} />}
        </Show>
      </div>
      <div class="row edit-actions">
        <small>{props.review.command ? 'The PowerShell step depends on these edits.' : props.review.folder}</small>
        <span class="space" />
        <button class="secondary" disabled={deciding()} onClick={() => decide(false)}>Reject</button>
        <button class="primary" disabled={deciding() || change.loading || !change()} onClick={() => decide(true)}>Apply</button>
      </div>
    </section>
  )
}

export function FileChanges() {
  const [undoing, setUndoing] = createSignal(false)
  async function undo(index: number, path: string) {
    setUndoing(true)
    await action('undo_edit', { index, text: path })
    setUndoing(false)
  }
  return (
    <>
      <Show when={state.review} keyed>
        {(review) => <Review review={review} />}
      </Show>
      <Show when={!busy() && state.appliedEdits?.length}>
        <details class="applied-edits shell">
          <summary>Applied file changes</summary>
          <div class="scroll">
            <For each={state.appliedEdits}>
              {(edit) => (
                <div class="row">
                  <span class="space truncate" title={edit.path}>{edit.path}</span>
                  <button class="secondary" disabled={undoing()} onClick={() => undo(edit.index, edit.path)}
                    aria-label={'Revert ' + edit.path}>
                    Revert
                  </button>
                </div>
              )}
            </For>
          </div>
        </details>
      </Show>
    </>
  )
}
