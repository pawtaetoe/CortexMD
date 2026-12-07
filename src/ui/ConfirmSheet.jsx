import { useId, useRef, useState } from 'react'
import { errorMessage } from '../vault/vault.js'
import { isComposing } from './keys.js'
import { trapTab } from './trapTab.js'

// Asks before a change that can't be taken back: a bottom sheet on a phone, a dialog
// otherwise. Tab stays inside, Escape cancels, and focus goes back to what opened it.
// - `title`: names the exact target, as "Remove alice from o/app?".
// - `effect`: what happens, in plain words; `confirmLabel`: the button doing it.
// - `typeToConfirm`: a name to type before the button works, or null.
// - `onConfirm()`: does it; a rejection keeps the sheet open, saying why. `onClose()`: gone.
export function ConfirmSheet({
  title,
  effect,
  confirmLabel,
  typeToConfirm = null,
  onConfirm,
  onClose,
}) {
  const [typed, setTyped] = useState('')
  // 'idle', 'pending', or `{ error }` after a failed try.
  const [status, setStatus] = useState('idle')
  const panel = useRef(null)
  const [returnTo] = useState(() => document.activeElement)
  const id = useId()
  const pending = status === 'pending'
  const blocked = pending || (typeToConfirm !== null && typed !== typeToConfirm)

  const close = () => {
    onClose()
    returnTo?.focus?.()
  }
  const confirm = async (event) => {
    event.preventDefault()
    if (blocked) return
    setStatus('pending')
    try {
      await onConfirm()
      close()
    } catch (error) {
      setStatus({ error: errorMessage(error) })
    }
  }

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 md:items-center md:justify-center dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget || pending) return
        event.preventDefault()
        close()
      }}
    >
      <form
        ref={panel}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${id}-title`}
        aria-describedby={`${id}-effect`}
        onSubmit={confirm}
        onKeyDown={(event) => {
          if (isComposing(event)) return
          if (event.key === 'Escape') {
            event.preventDefault()
            if (!pending) close()
          } else if (event.key === 'Tab') {
            trapTab(event, panel.current)
          }
        }}
        className="sheet-up-enter w-full rounded-t-2xl border-t border-stone-200 bg-white px-4 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] shadow-2xl shadow-stone-900/20 md:max-w-md md:rounded-2xl md:border md:pb-4 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <h2 id={`${id}-title`} className="text-base font-semibold break-words">
          {title}
        </h2>
        <p id={`${id}-effect`} className="mt-1 text-sm text-stone-600 dark:text-stone-300">
          {effect}
        </p>
        {typeToConfirm !== null && (
          <label className="mt-3 block text-sm text-stone-600 dark:text-stone-300">
            <span className="block">
              Type <strong className="font-semibold break-all">{typeToConfirm}</strong> to confirm
            </span>
            <input
              autoFocus
              value={typed}
              onChange={(event) => setTyped(event.target.value)}
              spellCheck={false}
              autoCapitalize="off"
              autoComplete="off"
              className="mt-1 min-h-11 w-full rounded-lg border border-stone-200 bg-white px-3 text-base outline-none transition-colors duration-[120ms] focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-950 dark:focus-visible:ring-indigo-900"
            />
          </label>
        )}
        {/* A fixed slot, so the buttons never move when an error shows. */}
        <p role="alert" className="min-h-5 pt-1 text-sm text-red-700 dark:text-red-300">
          {typeof status === 'object' ? status.error : ''}
        </p>
        <div className="mt-1 flex justify-end gap-2">
          <button
            type="button"
            autoFocus={typeToConfirm === null}
            disabled={pending}
            onClick={close}
            className={`${sheetButton} text-stone-700 hover:bg-stone-100 dark:text-stone-200 dark:hover:bg-stone-800`}
          >
            Cancel
          </button>
          <button
            type="submit"
            aria-disabled={blocked || undefined}
            className={`${sheetButton} bg-red-600 font-medium text-white hover:bg-red-700 aria-disabled:opacity-50 aria-disabled:hover:bg-red-600 dark:bg-red-500`}
          >
            {pending ? 'Working…' : confirmLabel}
          </button>
        </div>
      </form>
    </div>
  )
}

const sheetButton =
  'min-h-11 min-w-20 rounded-lg px-4 text-base transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:opacity-50'
