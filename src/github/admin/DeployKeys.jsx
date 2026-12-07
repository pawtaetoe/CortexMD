import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { addDeployKey, deleteDeployKey, deployKeys } from '../admin.js'
import {
  ActionNote,
  Empty,
  Loaded,
  caption,
  formatWhen,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from './AdminSection.jsx'

// SSH keys that reach this one repository, and adding one.
export function DeployKeys({ repo, confirm }) {
  const data = useAdminData(`deployKeys:${repo}`, () => deployKeys(repo))
  const { busy, note, run, say } = useAdminAction()

  const remove = (key) =>
    confirm({
      title: `Delete the deploy key “${key.title}”?`,
      effect: `Machines using it can no longer ${key.readOnly ? 'read' : 'read or push to'} ${repo}.`,
      confirmLabel: 'Delete key',
      onConfirm: async () => {
        await deleteDeployKey(repo, key.id)
        say(`Deleted ${key.title}.`)
        data.reload()
      },
    })

  return (
    <div className="space-y-4">
      <Loaded ready={data.ready} retry={data.retry} what="the deploy keys">
        {(list) =>
          list.length === 0 ? (
            <Empty>No deploy keys yet.</Empty>
          ) : (
            <ul aria-label="Deploy keys" className={rowList}>
              {list.map((key) => (
                <li key={key.id} className={row}>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{key.title}</span>
                    <span className={`${muted} block`}>
                      {key.readOnly ? 'Read only' : 'Read and write'} · Added{' '}
                      {formatWhen(key.createdAt)}
                    </span>
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => remove(key)}
                    className={smallButton}
                  >
                    Delete…
                  </button>
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
      <KeyForm
        busy={busy}
        onAdd={(title, key, readOnly) =>
          run(async () => {
            await addDeployKey(repo, title, key, readOnly)
            data.reload()
          }, `Added ${title}.`)
        }
      />
      <ActionNote note={note} />
    </div>
  )
}

function KeyForm({ busy, onAdd }) {
  const [title, setTitle] = useState('')
  const [key, setKey] = useState('')
  const [write, setWrite] = useState(false)
  const submit = async (event) => {
    event.preventDefault()
    if (!title.trim() || !key.trim()) return
    if (await onAdd(title.trim(), key.trim(), !write)) {
      setTitle('')
      setKey('')
      setWrite(false)
    }
  }
  return (
    <form onSubmit={submit} className="space-y-2">
      <p className={caption}>Add a deploy key</p>
      <input
        aria-label="Key title"
        placeholder="Title"
        value={title}
        onChange={(event) => setTitle(event.target.value)}
        className={field}
      />
      <textarea
        aria-label="Public key"
        placeholder="ssh-ed25519 AAAA…"
        value={key}
        rows={3}
        onChange={(event) => setKey(event.target.value)}
        spellCheck={false}
        autoCapitalize="off"
        className={`${field} font-mono text-xs`}
      />
      <label className="flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11">
        <input
          type="checkbox"
          checked={write}
          onChange={(event) => setWrite(event.target.checked)}
          className="size-4 accent-indigo-600"
        />
        Allow pushing with this key
      </label>
      <button type="submit" disabled={busy || !title.trim() || !key.trim()} className={smallButton}>
        Add key
      </button>
    </form>
  )
}
