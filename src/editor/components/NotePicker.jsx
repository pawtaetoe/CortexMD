import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { pagePickerItems } from '../pageLinks.js'
import { isComposing } from '../../ui/keys.js'
import { useNoteSearch } from '../../panels/search.js'
import { errorMessage, listNotes } from '../../vault/vault.js'
import { placePopover } from '../../ui/placePopover.js'

const LISTBOX_ID = 'note-picker-options'

const TOP_LEVEL = { id: 'top', path: null, title: 'Top level', hint: 'Not inside any page' }

// Picks where blocks or a page move to (docs/03 §3, Move to…), or where a new event page goes:
// a search box over the notes.
// Before anything is typed it lists the first notes.
// - `anchor`: viewport `{ left, top, bottom }` of what opened it.
// - `exclude`: the open note's path, never offered.
// - `allows(path)`: optional; only notes it accepts are offered.
// - `topLevel`: offers "Top level" first, picked as `{ path: null }`.
// - `onPick({ path, title })`; `onClose()` without a choice.
// - `label`: what picking does, naming the dialog and its search box.
export function NotePicker({
  anchor,
  exclude,
  allows,
  topLevel = false,
  label = 'Move to',
  onPick,
  onClose,
}) {
  const [query, setQuery] = useState('')
  const search = useNoteSearch(query)
  const [all, setAll] = useState({ status: 'pending', results: [] })
  const box = useRef(null)
  const list = useRef(null)
  const pointer = useRef(null)

  useEffect(() => {
    let current = true
    listNotes()
      .then((results) => current && setAll({ status: 'ready', results }))
      .catch(
        (error) => current && setAll({ status: 'error', results: [], error: errorMessage(error) }),
      )
    return () => {
      current = false
    }
  }, [])

  const source = query.trim() ? search : all
  const options = useMemo(() => {
    const notes = pagePickerItems(query, source.results, exclude).filter(
      (item) => item.kind === 'note' && (!allows || allows(item.path)),
    )
    const typed = query.trim().toLowerCase()
    const top = topLevel && TOP_LEVEL.title.toLowerCase().startsWith(typed)
    return top ? [TOP_LEVEL, ...notes] : notes
  }, [query, source.results, exclude, allows, topLevel])
  const [active, setActive] = useState({ options, index: 0 })
  // New results restart the highlight at the top.
  const index = active.options === options ? active.index : 0
  // Enter pressed before this query's results arrived picks the top one once they do.
  const [queuedEnter, setQueuedEnter] = useState(false)
  const pending = source.status === 'pending'

  useLayoutEffect(() => placePopover(box.current, anchor), [anchor])

  // Again after the frame, as the editor may still have a focus of its own queued for it.
  useEffect(() => {
    const frame = requestAnimationFrame(() => box.current?.querySelector('input')?.focus())
    return () => cancelAnimationFrame(frame)
  }, [])

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [index, options])

  useEffect(() => {
    if (!queuedEnter || pending) return
    // The queue fires once, when results settle.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setQueuedEnter(false)
    if (options[0]) onPick(options[0])
  }, [queuedEnter, pending, options, onPick])

  // A click elsewhere closes it.
  useEffect(() => {
    const outside = (event) => {
      if (event.target instanceof Node && box.current?.contains(event.target)) return
      onClose()
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [onClose])

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (event.key === 'Escape') {
      event.preventDefault()
      onClose()
    } else if (step && options.length) {
      event.preventDefault()
      setActive({ options, index: (index + step + options.length) % options.length })
    } else if (event.key === 'Enter') {
      event.preventDefault()
      if (pending) setQueuedEnter(true)
      else if (options[index]) onPick(options[index])
    } else if (event.key === 'Tab') {
      // The input is the only stop, so focus stays inside.
      event.preventDefault()
    }
  }

  return (
    <div
      ref={box}
      role="dialog"
      aria-label={label}
      // Clicks inside never take focus from the input, which handles every key.
      onMouseDown={(event) => event.target.tagName !== 'INPUT' && event.preventDefault()}
      className="menu-enter fixed z-50 w-72 overflow-hidden rounded-xl border border-stone-200 bg-white shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <input
        autoFocus
        value={query}
        onChange={(event) => {
          setQuery(event.target.value)
          setQueuedEnter(false)
        }}
        onKeyDown={onKeyDown}
        placeholder={`${label}…`}
        role="combobox"
        aria-label={`Note to ${label.toLowerCase()}`}
        aria-expanded={options.length > 0}
        aria-controls={LISTBOX_ID}
        aria-autocomplete="list"
        aria-activedescendant={options[index] ? `${LISTBOX_ID}-${options[index].id}` : undefined}
        className="w-full border-b border-stone-200 bg-transparent px-3.5 py-2.5 text-sm outline-none placeholder:text-stone-400 dark:border-stone-700"
      />
      <ul
        ref={list}
        id={LISTBOX_ID}
        role="listbox"
        aria-label="Notes"
        aria-busy={pending}
        className="max-h-72 overflow-y-auto py-1.5 empty:hidden"
      >
        {options.map((option, optionIndex) => {
          const selected = optionIndex === index
          return (
            <li
              key={option.id}
              id={`${LISTBOX_ID}-${option.id}`}
              role="option"
              aria-selected={selected}
              onClick={() => onPick(option)}
              onMouseMove={(event) => {
                // Real pointer movement only, not the move WebKit fakes after a scroll.
                const point = `${event.clientX},${event.clientY}`
                if (point === pointer.current) return
                pointer.current = point
                if (!selected) setActive({ options, index: optionIndex })
              }}
              className={`mx-1.5 flex cursor-pointer flex-col rounded-lg border-l-2 px-2.5 py-1.5 transition-colors duration-[120ms] ${
                selected
                  ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                  : 'border-transparent'
              }`}
            >
              <span className="truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                {option.title}
              </span>
              <span className="truncate text-xs text-stone-500 dark:text-stone-400">
                {option.hint}
              </span>
            </li>
          )
        })}
      </ul>
      <p
        role="status"
        className="px-3.5 py-2.5 text-sm text-stone-500 empty:hidden dark:text-stone-400"
      >
        {pickerNotice(query, source, options)}
      </p>
    </div>
  )
}

// What the picker says when it has no notes to show, else nothing.
function pickerNotice(query, source, options) {
  if (options.length > 0) return ''
  if (source.status === 'error') return `Couldn’t load notes. ${source.error}`
  if (source.status === 'pending') return 'Loading notes…'
  return query.trim() ? 'No notes match.' : 'There’s no other note yet.'
}
