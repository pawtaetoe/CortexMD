import { useEffect, useId, useRef, useState } from 'react'
import { formatDay } from './calendarDates.js'
import { errorMessage } from '../vault/vault.js'
import { NotePicker } from '../editor/components/NotePicker.jsx'
import { trapTab } from '../ui/trapTab.js'
import { usePopover } from '../ui/usePopover.js'

// Makes an event page on `date` (docs/03 §4, Calendar), as a modal dialog: its title, an
// optional start and end time (`time` fills the start, from a clicked hour), and where it
// goes, the top level unless a page is picked. Tab stays inside it.
// - `anchor`, `opener`: as for other panels; `onClose()` closes it without a page, and the
//   caller returns focus to `opener`.
// - `onCreate({ title, time, endTime, parent })`: resolves once the page is made; a
//   rejection keeps the dialog open with the reason.
export function NewEventDialog({ anchor, opener, date, time = '', locale, onCreate, onClose }) {
  const panel = useRef(null)
  const insideButton = useRef(null)
  const insideId = useId()
  const placeId = useId()
  const [title, setTitle] = useState('')
  const [start, setStart] = useState(time)
  const [end, setEnd] = useState('')
  // `{ path, title }` of the page it goes inside; null for the top level.
  const [parent, setParent] = useState(null)
  const [picking, setPicking] = useState(null)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  usePopover(panel, { anchor, opener, onClose, holding: pending })
  // After the panel takes focus as it opens.
  const titleInput = useRef(null)
  useEffect(() => titleInput.current?.focus(), [])

  const submit = async (event) => {
    event.preventDefault()
    if (start && end && end <= start) {
      setError('The end time must be after the start time.')
      return
    }
    setPending(true)
    setError('')
    try {
      await onCreate({
        title: title.trim(),
        time: start,
        endTime: start ? end : '',
        parent: parent?.path ?? null,
      })
    } catch (failure) {
      setError(errorMessage(failure))
      setPending(false)
    }
  }

  const day = formatDay(date, locale, { dateStyle: 'full' })
  return (
    <form
      ref={panel}
      role="dialog"
      aria-modal="true"
      aria-label={`New event on ${day}`}
      tabIndex={-1}
      onSubmit={submit}
      onKeyDown={(event) => {
        // The page picker inside handles its own keys first.
        if (event.defaultPrevented) return
        if (event.key === 'Tab') trapTab(event, panel.current)
        if (event.key !== 'Escape' || pending) return
        event.preventDefault()
        onClose()
      }}
      className="menu-enter fixed z-50 w-80 space-y-3 rounded-xl border border-stone-200 bg-white p-4 text-sm shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <p className="font-semibold">New event · {day}</p>
      <label className="block space-y-1">
        <span className="text-stone-600 dark:text-stone-300">Title</span>
        <input
          ref={titleInput}
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          placeholder="Untitled"
          className={field}
        />
      </label>
      <fieldset className="flex items-end gap-2">
        <legend className="mb-1 text-stone-600 dark:text-stone-300">
          Time <span className="text-stone-500 dark:text-stone-400">(empty for all day)</span>
        </legend>
        <label className="min-w-0 flex-1 space-y-1">
          <span className="sr-only">Starts</span>
          <input
            type="time"
            value={start}
            onChange={(event) => setStart(event.target.value)}
            aria-label="Starts"
            className={field}
          />
        </label>
        <span aria-hidden="true" className="pb-1.5 text-stone-400">
          –
        </span>
        <label className="min-w-0 flex-1 space-y-1">
          <span className="sr-only">Ends</span>
          <input
            type="time"
            value={end}
            min={start || undefined}
            disabled={!start}
            onChange={(event) => setEnd(event.target.value)}
            aria-label="Ends"
            className={`${field} disabled:opacity-50`}
          />
        </label>
      </fieldset>
      <div className="flex items-center justify-between gap-2">
        <span id={insideId} className="text-stone-600 dark:text-stone-300">
          Inside
        </span>
        <button
          ref={insideButton}
          type="button"
          aria-labelledby={`${insideId} ${placeId}`}
          aria-haspopup="dialog"
          aria-expanded={Boolean(picking)}
          onClick={(event) => {
            const { left, top, bottom } = event.currentTarget.getBoundingClientRect()
            setPicking({ left, top, bottom })
          }}
          className="min-w-0 truncate rounded-md border border-stone-200 px-2 py-1 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:border-stone-700 dark:hover:bg-stone-800"
        >
          <span id={placeId}>{parent?.title ?? 'Top level'}</span>
        </button>
      </div>
      {error && (
        <p role="alert" className="text-red-700 dark:text-red-300">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2 pt-1">
        <button type="button" onClick={onClose} disabled={pending} className={quietButton}>
          Cancel
        </button>
        <button
          type="submit"
          disabled={pending}
          className="rounded-md bg-indigo-600 px-3 py-1 font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:opacity-60"
        >
          {pending ? 'Creating…' : 'Create'}
        </button>
      </div>
      {picking && (
        <NotePicker
          anchor={picking}
          label="Put inside"
          topLevel
          onPick={(page) => {
            setParent(page.path ? { path: page.path, title: page.title } : null)
            setPicking(null)
            insideButton.current?.focus()
          }}
          onClose={() => {
            setPicking(null)
            insideButton.current?.focus()
          }}
        />
      )}
    </form>
  )
}

const field =
  'w-full rounded-md border border-stone-200 bg-white px-2 py-1 outline-none transition-colors duration-[120ms] focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-900 dark:focus-visible:ring-indigo-900'

const quietButton =
  'rounded-md px-3 py-1 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-60 dark:hover:bg-stone-800'
