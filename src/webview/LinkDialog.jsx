import { useEffect, useId, useRef, useState } from 'react'
import { trapTab } from '../ui/trapTab.js'
import { useScrollLock } from '../ui/useScrollLock.js'
import { problemText } from './problems.js'
import { DANGER_BUTTON, PRIMARY_BUTTON, QUIET_BUTTON } from './styles.js'

// A small question over the page, as the app's sheets: a bottom sheet on a phone, a dialog
// otherwise. Tab stays inside, Esc cancels, focus goes back to what opened it, and the
// page behind doesn't scroll.
// - `onConfirm()`: does it; a rejection keeps the dialog open, saying why.
// - `tone`: 'danger' for what takes a page away, else 'primary'.
// - `children`: a field the action needs; without one, Cancel takes the focus.
export function LinkDialog({
  title,
  effect,
  confirmLabel,
  tone = 'primary',
  children,
  onConfirm,
  onClose,
}) {
  const [state, setState] = useState('idle')
  const panel = useRef(null)
  const submit = useRef(null)
  const [returnTo] = useState(() => document.activeElement)
  const id = useId()
  const pending = state === 'pending'
  useScrollLock()

  // A disabled button drops the focus, so a failure gives it back, to try again or cancel.
  useEffect(() => {
    if (typeof state === 'object') submit.current.focus()
  }, [state])

  const close = () => {
    onClose()
    returnTo?.focus?.()
  }
  const confirm = async (event) => {
    event.preventDefault()
    if (pending) return
    setState('pending')
    try {
      await onConfirm()
      close()
    } catch (error) {
      setState({ error: problemText(error) })
    }
  }

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 md:items-center md:justify-center dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !pending) close()
      }}
    >
      <form
        ref={panel}
        role={tone === 'danger' ? 'alertdialog' : 'dialog'}
        aria-modal="true"
        aria-labelledby={`${id}-title`}
        aria-describedby={`${id}-effect`}
        onSubmit={confirm}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && !pending) {
            event.preventDefault()
            close()
          } else if (event.key === 'Tab') {
            trapTab(event, panel.current)
          }
        }}
        className="sheet-up-enter w-full rounded-t-2xl border-t border-stone-200 bg-white px-4 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] shadow-2xl shadow-stone-900/20 md:max-w-md md:rounded-2xl md:border md:pb-4 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <h2 id={`${id}-title`} className="text-base font-semibold break-words">
          {title}
        </h2>
        <p
          id={`${id}-effect`}
          className="mt-1 text-sm break-words text-stone-600 dark:text-stone-300"
        >
          {effect}
        </p>
        {children && <div className="mt-3">{children}</div>}
        <p role="alert" className="min-h-5 pt-1 text-sm text-red-700 dark:text-red-300">
          {typeof state === 'object' ? state.error : ''}
        </p>
        <div className="mt-1 flex justify-end gap-2">
          <button
            type="button"
            autoFocus={!children}
            disabled={pending}
            onClick={close}
            className={QUIET_BUTTON}
          >
            Cancel
          </button>
          <button
            ref={submit}
            type="submit"
            disabled={pending}
            className={tone === 'danger' ? DANGER_BUTTON : PRIMARY_BUTTON}
          >
            {pending ? 'Working…' : confirmLabel}
          </button>
        </div>
      </form>
    </div>
  )
}
