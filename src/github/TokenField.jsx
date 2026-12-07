import { useState } from 'react'
import { field, smallButton } from '../panels/settingsControls.js'

// A token typed into a masked field and never shown again once saved: Replace opens the field
// again, Remove forgets it. What was typed leaves the page once sent, saved or not.
// - `label`, `hint`, `placeholder`: the field's name, the line under it, and its example.
// - `saved`: a token is kept; `savedText`: what shows then, before the mask.
// - `onSave(token)`: resolves true once kept; `onRemove()`; `busy`: a change is running.
export function TokenField({ label, hint, placeholder, saved, savedText, busy, onSave, onRemove }) {
  const [replacing, setReplacing] = useState(false)
  const [token, setToken] = useState('')

  const save = async (event) => {
    event.preventDefault()
    if (!token.trim()) return
    const sending = onSave(token)
    setToken('')
    if (await sending) setReplacing(false)
  }

  if (saved && !replacing) {
    return (
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 text-xs text-stone-600 dark:text-stone-300">
          {savedText} <span aria-hidden="true">••••••••</span>
        </p>
        <button
          type="button"
          disabled={busy}
          onClick={() => setReplacing(true)}
          className={smallButton}
        >
          Replace
        </button>
        <button type="button" disabled={busy} onClick={onRemove} className={smallButton}>
          Remove
        </button>
      </div>
    )
  }
  return (
    <form onSubmit={save} className="space-y-1">
      <label className="block space-y-1 text-xs text-stone-600 dark:text-stone-300">
        <span className="block">{label}</span>
        <span className="flex items-end gap-2">
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={token}
            placeholder={placeholder}
            onChange={(event) => setToken(event.target.value)}
            className={field}
          />
          <button type="submit" disabled={busy || !token.trim()} className={smallButton}>
            Save
          </button>
        </span>
      </label>
      <p className="text-xs text-stone-500 dark:text-stone-400">{hint}</p>
      {replacing && (
        <button
          type="button"
          className={smallButton}
          onClick={() => {
            setReplacing(false)
            setToken('')
          }}
        >
          Cancel
        </button>
      )}
    </form>
  )
}
