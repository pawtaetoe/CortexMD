import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { field } from '../panels/settingsControls.js'
import { isComposing } from '../ui/keys.js'
import { pickerProblemText } from './github.js'

// Most matches listed at once; typing narrows the rest.
const SHOWN = 50
const REPO_NAME = /^[\w.-]+\/[\w.-]+$/

// What the picker says when it adds to a list.
const ADDING = {
  verb: 'Add',
  typedHint: 'Not in your list; GitHub checks it on refresh',
  noMatch: 'No repositories match. Type owner/name to add one.',
  noneLeft: 'Every repository you can reach is added.',
}

// A search box over the repositories the token reaches, adding the one picked; a typed
// `owner/name` not listed is offered too.
// - `label`: names the box; `chosen`: names already in the list, never offered.
// - `choices`: `{ status: 'idle' | 'pending' | 'ready', repos, more, problem }`, `repos` and
//   the rest as github.js `githubAvailableRepos` gives them.
// - `onLoad()`: asks for the repositories, the first time the box is focused.
// - `onAdd(name)`: resolves true once added; `busy`: nothing is added meanwhile.
// - `wording`: its words, as `ADDING`, for pickers that do something else with the pick.
export function RepoPicker({ label, chosen, choices, busy, onLoad, onAdd, wording = ADDING }) {
  const [query, setQuery] = useState('')
  const [open, setOpen] = useState(false)
  const box = useRef(null)
  const list = useRef(null)
  const pointer = useRef(null)
  const listId = `${useId()}-repos`

  const options = useMemo(() => {
    const typed = query.trim()
    const lower = typed.toLowerCase()
    const taken = new Set(chosen.map((name) => name.toLowerCase()))
    const matches = choices.repos
      .filter(
        ({ name, description }) =>
          !taken.has(name.toLowerCase()) &&
          (name.toLowerCase().includes(lower) || description?.toLowerCase().includes(lower)),
      )
      .slice(0, SHOWN)
      .map((repo) => ({ ...repo, id: repo.name }))
    const listed = matches.some(({ name }) => name.toLowerCase() === lower)
    const extra = REPO_NAME.test(typed) && !listed && !taken.has(lower)
    return extra ? [...matches, { id: `typed:${typed}`, name: typed, typed: true }] : matches
  }, [query, chosen, choices.repos])
  const [active, setActive] = useState({ options, index: 0 })
  // New matches restart the highlight at the top.
  const index = active.options === options ? active.index : 0
  const said = notice(choices, query, options, wording)
  const shown = open && (options.length > 0 || said !== '')

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [index, options])

  const pick = async (option) => {
    if (busy || !option) return
    if (await onAdd(option.name)) setQuery('')
  }

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      setOpen(false)
    } else if (step) {
      event.preventDefault()
      setOpen(true)
      if (open && options.length) {
        setActive({ options, index: (index + step + options.length) % options.length })
      }
    } else if (event.key === 'Enter') {
      event.preventDefault()
      if (open) pick(options[index])
      else setOpen(true)
    }
  }

  return (
    <div
      ref={box}
      className="relative"
      onBlur={(event) => {
        if (!box.current?.contains(event.relatedTarget)) setOpen(false)
      }}
    >
      <input
        type="text"
        role="combobox"
        aria-label={label}
        aria-expanded={shown}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={
          shown && options[index] ? `${listId}-${options[index].id}` : undefined
        }
        spellCheck={false}
        autoCapitalize="off"
        autoComplete="off"
        value={query}
        placeholder="Search your repositories or type owner/name"
        onFocus={() => {
          onLoad()
          setOpen(true)
        }}
        onClick={() => setOpen(true)}
        onChange={(event) => {
          setQuery(event.target.value)
          setOpen(true)
        }}
        onKeyDown={onKeyDown}
        className={field}
      />
      {shown && (
        <div
          // Clicks inside never take focus from the box, which handles every key.
          onMouseDown={(event) => event.preventDefault()}
          className="menu-enter absolute inset-x-0 top-full z-20 mt-1 overflow-hidden rounded-xl border border-stone-200 bg-white shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
        >
          <ul
            ref={list}
            id={listId}
            role="listbox"
            aria-label="Repositories"
            aria-busy={choices.status === 'pending'}
            className="max-h-72 overflow-y-auto py-1.5 empty:hidden"
          >
            {options.map((option, optionIndex) => {
              const selected = optionIndex === index
              return (
                <li
                  key={option.id}
                  id={`${listId}-${option.id}`}
                  role="option"
                  aria-selected={selected}
                  aria-disabled={busy || undefined}
                  onClick={() => pick(option)}
                  onMouseMove={(event) => {
                    // Real pointer movement only, not the move WebKit fakes after a scroll.
                    const point = `${event.clientX},${event.clientY}`
                    if (point === pointer.current) return
                    pointer.current = point
                    if (!selected) setActive({ options, index: optionIndex })
                  }}
                  className={`mx-1.5 flex cursor-pointer flex-col rounded-lg border-l-2 px-2.5 py-1.5 transition-colors duration-[120ms] pointer-coarse:py-2.5 ${
                    selected
                      ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                      : 'border-transparent'
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <span className="truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                      {option.typed ? `${wording.verb} ${option.name}` : option.name}
                    </span>
                    {option.private && (
                      <span className="shrink-0 rounded-md bg-stone-100 px-1.5 text-xs text-stone-600 dark:bg-stone-800 dark:text-stone-300">
                        Private
                      </span>
                    )}
                  </span>
                  {(option.description || option.typed) && (
                    <span className="truncate text-xs text-stone-500 dark:text-stone-400">
                      {option.typed ? wording.typedHint : option.description}
                    </span>
                  )}
                </li>
              )
            })}
          </ul>
          <p
            role="status"
            className="border-t border-stone-200 px-3.5 py-2 text-xs text-stone-500 empty:hidden dark:border-stone-700 dark:text-stone-400"
          >
            {said}
          </p>
        </div>
      )}
    </div>
  )
}

// What the list says under its options: why none show, or that not every repository was read.
function notice(choices, query, options, wording) {
  if (choices.status !== 'ready') return 'Loading your repositories…'
  const problem = pickerProblemText(choices.problem)
  if (problem) return problem
  if (options.length === 0) return query.trim() ? wording.noMatch : wording.noneLeft
  return choices.more ? 'Showing the 500 you pushed to last. Type owner/name for others.' : ''
}
