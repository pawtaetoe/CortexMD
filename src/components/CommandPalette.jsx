import { useEffect, useMemo, useRef, useState } from 'react'
import { isComposing } from '../keys.js'
import { filterCommands, isPaletteShortcut, paletteOptions } from '../palette.js'
import { useNoteSearch } from '../search.js'

const LISTBOX_ID = 'palette-options'

// `[group, options]` pairs in first-seen order.
function groupOptions(options) {
  const groups = new Map()
  for (const option of options) {
    if (!groups.has(option.group)) groups.set(option.group, [])
    groups.get(option.group).push(option)
  }
  return [...groups]
}

// Ctrl/⌘+K: one input that jumps to notes and runs commands (docs/03 §4 item 6).
// - `commands`: from `paletteCommands`.
// - `onRun(action, returnTo)`: runs an option's action after the palette closes;
//   `returnTo` is the element focused before it opened.
// - `onClose()`: closes the palette.
export function CommandPalette({ commands, onRun, onClose }) {
  const [query, setQuery] = useState('')
  const search = useNoteSearch(query)
  const pending = search.status === 'pending'
  const options = useMemo(
    () => paletteOptions(search.results, filterCommands(query, commands)),
    [search.results, query, commands],
  )
  const [active, setActive] = useState({ options, index: 0 })
  // New results restart the highlight at the top.
  const index = active.options === options ? active.index : 0
  // Enter pressed before this query's results arrived runs the top one once they do.
  const [queuedEnter, setQueuedEnter] = useState(false)
  const input = useRef(null)
  const list = useRef(null)
  const pointer = useRef(null)
  const optionId = (option) => `${LISTBOX_ID}-${option.id}`

  // Captured before the input takes focus.
  const [returnTo] = useState(() => document.activeElement)

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [index, options])

  const cancel = () => {
    onClose()
    returnTo?.focus?.()
  }

  const run = (option) => {
    onClose()
    onRun(option.action, returnTo)
  }

  useEffect(() => {
    if (queuedEnter && !pending && options[0]) run(options[0])
    // `run` is recreated every render; the queue only fires when results settle.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [queuedEnter, pending, options])

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (isPaletteShortcut(event) || event.key === 'Escape') {
      event.preventDefault()
      cancel()
    } else if (step && options.length) {
      event.preventDefault()
      setActive({ options, index: (index + step + options.length) % options.length })
    } else if (event.key === 'Enter') {
      event.preventDefault()
      // Commands match the current text already; only notes can be out of date.
      const choice = options[index]
      if (pending && (!choice || choice.group === 'Notes')) setQueuedEnter(true)
      else if (choice) run(choice)
    } else if (event.key === 'Tab') {
      // The input is the dialog's only stop, so focus stays inside it.
      event.preventDefault()
    }
  }

  const groups = groupOptions(options)
  const empty = query.trim() && search.status === 'ready' && options.length === 0

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-start justify-center bg-stone-950/30 px-4 pt-[12vh] dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        // Without this, the click's default focus step blurs the element focus returns to.
        event.preventDefault()
        cancel()
      }}
    >
      <div
        // Clicks inside never take focus from the input, which handles every key.
        onMouseDown={(event) => event.target !== input.current && event.preventDefault()}
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        className="menu-enter w-full max-w-xl overflow-hidden rounded-2xl border border-stone-200 bg-white shadow-2xl shadow-stone-900/20 [--menu-origin:top_center] dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <input
          ref={input}
          autoFocus
          value={query}
          onChange={(event) => {
            setQuery(event.target.value)
            setQueuedEnter(false)
          }}
          onKeyDown={onKeyDown}
          placeholder="Search notes or type a command"
          role="combobox"
          aria-label="Search notes or commands"
          aria-expanded={options.length > 0}
          aria-controls={LISTBOX_ID}
          aria-autocomplete="list"
          aria-activedescendant={options[index] ? optionId(options[index]) : undefined}
          className="w-full border-b border-stone-200 bg-transparent px-4 py-3.5 text-base outline-none placeholder:text-stone-400 dark:border-stone-700"
        />
        <div
          ref={list}
          id={LISTBOX_ID}
          role="listbox"
          aria-label="Results"
          aria-busy={pending}
          className="max-h-[50vh] overflow-y-auto py-2"
        >
          {groups.map(([group, members]) => (
            <div
              key={group}
              role="group"
              aria-label={group}
              // Notes from the previous query fade while the new search runs.
              className={`transition-opacity duration-[120ms] ${
                pending && group === 'Notes' ? 'opacity-50' : ''
              }`}
            >
              <p
                aria-hidden="true"
                className="px-4 pt-2 pb-1 text-xs font-medium text-stone-500 dark:text-stone-400"
              >
                {group}
              </p>
              {members.map((option) => {
                const optionIndex = options.indexOf(option)
                const selected = optionIndex === index
                return (
                  <div
                    key={option.id}
                    id={optionId(option)}
                    role="option"
                    aria-selected={selected}
                    onClick={() => run(option)}
                    onMouseMove={(event) => {
                      // Real pointer movement only, not the move WebKit fakes after a scroll.
                      const point = `${event.clientX},${event.clientY}`
                      if (point === pointer.current) return
                      pointer.current = point
                      if (!selected) setActive({ options, index: optionIndex })
                    }}
                    className={`mx-2 flex cursor-pointer flex-col rounded-lg border-l-2 px-3 py-2 transition-colors duration-[120ms] ${
                      selected
                        ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                        : 'border-transparent'
                    }`}
                  >
                    <span className="truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                      {option.title}
                    </span>
                    {option.hint && (
                      <span className="truncate text-xs text-stone-500 dark:text-stone-400">
                        {option.hint}
                      </span>
                    )}
                  </div>
                )
              })}
            </div>
          ))}
        </div>
        <p
          role="status"
          className="px-4 pb-3 text-sm text-stone-500 empty:hidden dark:text-stone-400"
        >
          {empty ? 'No notes or commands match.' : ''}
          {search.status === 'error' ? `Search failed. ${search.error}` : ''}
        </p>
      </div>
    </div>
  )
}
