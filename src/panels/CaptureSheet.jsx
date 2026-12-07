import { useRef, useState } from 'react'
import { isComposing } from '../ui/keys.js'
import { trapTab } from '../ui/trapTab.js'
import { capture, errorMessage } from '../vault/vault.js'

// Quick capture (docs/03 §5): a bottom sheet whose line goes to today's inbox page, as an
// agent's `kb_capture` or a share from another app does.
// - `onSaved(path)`: the line was saved in the inbox page at `path`; the sheet is done.
// - `onClose()`: closes it with nothing saved.
export function CaptureSheet({ onSaved, onClose }) {
  const [text, setText] = useState('')
  // 'idle', 'saving', or `{ error }` after a failed save, the text kept.
  const [status, setStatus] = useState('idle')
  const sheet = useRef(null)
  // Captured before the field takes focus.
  const [returnTo] = useState(() => document.activeElement)
  const saving = status === 'saving'
  const empty = text.trim() === ''

  const cancel = () => {
    onClose()
    returnTo?.focus?.()
  }

  const save = async (event) => {
    event.preventDefault()
    if (saving || empty) return
    setStatus('saving')
    try {
      onSaved(await capture(text))
    } catch (error) {
      setStatus({ error: errorMessage(error) })
    }
  }

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    if (event.key === 'Escape') {
      event.preventDefault()
      cancel()
    } else if (event.key === 'Tab') {
      trapTab(event, sheet.current)
    }
  }

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        cancel()
      }}
    >
      <form
        ref={sheet}
        role="dialog"
        aria-modal="true"
        aria-labelledby="capture-title"
        aria-describedby="capture-hint"
        onSubmit={save}
        onKeyDown={onKeyDown}
        className="sheet-up-enter w-full rounded-t-2xl border-t border-stone-200 bg-white px-4 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] shadow-2xl shadow-stone-900/20 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <h2 id="capture-title" className="text-base font-semibold">
          Quick capture
        </h2>
        <p id="capture-hint" className="mt-1 text-sm text-stone-500 dark:text-stone-400">
          Adds a line to today’s inbox page.
        </p>
        <input
          autoFocus
          value={text}
          onChange={(event) => setText(event.target.value)}
          aria-label="What to capture"
          aria-invalid={typeof status === 'object' || undefined}
          aria-describedby={typeof status === 'object' ? 'capture-error' : undefined}
          placeholder="An idea, a task, a link…"
          enterKeyHint="done"
          className="mt-3 min-h-12 w-full rounded-lg border border-stone-200 bg-white px-3 text-base outline-none transition-colors duration-[120ms] placeholder:text-stone-400 focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-950 dark:focus-visible:ring-indigo-900"
        />
        {/* A fixed slot, so the buttons never move when an error shows. */}
        <p
          id="capture-error"
          role="alert"
          className="min-h-5 pt-1 text-sm text-red-700 dark:text-red-300"
        >
          {typeof status === 'object' ? status.error : ''}
        </p>
        <div className="mt-1 flex justify-end gap-2">
          <button
            type="button"
            onClick={cancel}
            className={`${sheetButton} text-stone-700 dark:text-stone-200`}
          >
            Cancel
          </button>
          <button
            type="submit"
            aria-disabled={empty || saving || undefined}
            className={`${sheetButton} bg-indigo-600 font-medium text-white aria-disabled:opacity-50 dark:bg-indigo-500`}
          >
            {saving ? 'Saving…' : 'Save'}
          </button>
        </div>
      </form>
    </div>
  )
}

const sheetButton =
  'min-h-12 min-w-20 rounded-lg px-4 text-base transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400'
