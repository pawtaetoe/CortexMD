import { useRef, useState } from 'react'
import { isComposing } from '../ui/keys.js'
import { trapTab } from '../ui/trapTab.js'
import { errorMessage, newFromTemplate } from '../vault/vault.js'

// Names a page made from a template (docs/03 §4 item 7): a bottom sheet on a phone, a dialog
// otherwise. The page lands at the top level of the side pages are made on.
// - `template`: `{ path, title }`.
// - `onCreated(entry)`: the page `{ path, title }` was made; `onClose()`: nothing was.
export function TemplateDialog({ template, onCreated, onClose }) {
  const [title, setTitle] = useState('')
  // 'idle', 'saving', or `{ error }` after a failed try, the title kept.
  const [status, setStatus] = useState('idle')
  const panel = useRef(null)
  const [returnTo] = useState(() => document.activeElement)
  const saving = status === 'saving'

  const cancel = () => {
    onClose()
    returnTo?.focus?.()
  }
  const create = async (event) => {
    event.preventDefault()
    if (saving) return
    setStatus('saving')
    try {
      onCreated(await newFromTemplate(template.path, title))
    } catch (error) {
      setStatus({ error: errorMessage(error) })
    }
  }

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 md:items-center md:justify-center dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        cancel()
      }}
    >
      <form
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-labelledby="template-title"
        aria-describedby="template-hint"
        onSubmit={create}
        onKeyDown={(event) => {
          if (isComposing(event)) return
          if (event.key === 'Escape') {
            event.preventDefault()
            cancel()
          } else if (event.key === 'Tab') {
            trapTab(event, panel.current)
          }
        }}
        className="sheet-up-enter w-full rounded-t-2xl border-t border-stone-200 bg-white px-4 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] shadow-2xl shadow-stone-900/20 md:max-w-md md:rounded-2xl md:border md:pb-4 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <h2 id="template-title" className="text-base font-semibold">
          New from “{template.title}”
        </h2>
        <p id="template-hint" className="mt-1 text-sm text-stone-500 dark:text-stone-400">
          Its {'{{title}}'}, {'{{date}}'} and {'{{time}}'} are filled in for the new page.
        </p>
        <input
          autoFocus
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          aria-label="Page title"
          aria-invalid={typeof status === 'object' || undefined}
          aria-describedby={typeof status === 'object' ? 'template-error' : undefined}
          placeholder="Untitled"
          enterKeyHint="done"
          className="mt-3 min-h-11 w-full rounded-lg border border-stone-200 bg-white px-3 text-base outline-none transition-colors duration-[120ms] placeholder:text-stone-400 focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-950 dark:focus-visible:ring-indigo-900"
        />
        {/* A fixed slot, so the buttons never move when an error shows. */}
        <p
          id="template-error"
          role="alert"
          className="min-h-5 pt-1 text-sm text-red-700 dark:text-red-300"
        >
          {typeof status === 'object' ? status.error : ''}
        </p>
        <div className="mt-1 flex justify-end gap-2">
          <button
            type="button"
            onClick={cancel}
            className={`${dialogButton} text-stone-700 dark:text-stone-200`}
          >
            Cancel
          </button>
          <button
            type="submit"
            aria-disabled={saving || undefined}
            className={`${dialogButton} bg-indigo-600 font-medium text-white aria-disabled:opacity-50 dark:bg-indigo-500`}
          >
            {saving ? 'Creating…' : 'Create page'}
          </button>
        </div>
      </form>
    </div>
  )
}

const dialogButton =
  'min-h-11 min-w-20 rounded-lg px-4 text-base transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400'
