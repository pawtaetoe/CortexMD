import { useId, useState } from 'react'
import { field, smallButton } from '../panels/settingsControls.js'

// A peer's name, email and GitHub username, for adding one or editing it (docs/06 §11).
// - `initial`: `{ name, email, githubLogin }` to start from; blank fields when left out.
// - `submitLabel`: the button, as "Add" or "Save".
// - `onSubmit(entry)`: saves it; resolves true once saved, which empties a new form.
// - `onCancel()`: shows Cancel, as when editing.
export function PeerForm({ initial, submitLabel, busy, onSubmit, onCancel }) {
  const [entry, setEntry] = useState(() => ({
    name: initial?.name ?? '',
    email: initial?.email ?? '',
    githubLogin: initial?.githubLogin ?? '',
  }))
  const id = useId()
  const set = (key) => (event) => setEntry({ ...entry, [key]: event.target.value })
  const submit = async (event) => {
    event.preventDefault()
    if ((await onSubmit(entry)) && !initial) setEntry({ name: '', email: '', githubLogin: '' })
  }
  return (
    <form onSubmit={submit} className="grid gap-2 sm:grid-cols-2">
      <label htmlFor={`${id}-name`} className={label}>
        <span className="block">Name</span>
        <input
          id={`${id}-name`}
          value={entry.name}
          autoComplete="off"
          onChange={set('name')}
          className={field}
        />
      </label>
      <label htmlFor={`${id}-email`} className={label}>
        <span className="block">Email</span>
        <input
          id={`${id}-email`}
          type="email"
          value={entry.email}
          autoComplete="off"
          onChange={set('email')}
          className={field}
        />
      </label>
      <label htmlFor={`${id}-github`} className={label}>
        <span className="block">GitHub username (optional)</span>
        <input
          id={`${id}-github`}
          value={entry.githubLogin}
          spellCheck={false}
          autoCapitalize="off"
          autoComplete="off"
          onChange={set('githubLogin')}
          className={field}
        />
      </label>
      <span className="flex items-end gap-2">
        <button
          type="submit"
          disabled={busy || !entry.name.trim() || !entry.email.trim()}
          className={smallButton}
        >
          {submitLabel}
        </button>
        {onCancel && (
          <button type="button" onClick={onCancel} className={smallButton}>
            Cancel
          </button>
        )}
      </span>
    </form>
  )
}

const label = 'block min-w-0 space-y-1 text-xs text-stone-600 dark:text-stone-300'
