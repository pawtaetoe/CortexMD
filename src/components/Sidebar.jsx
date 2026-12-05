import { useEffect, useMemo, useState } from 'react'
import { errorMessage, searchNotes } from '../vault.js'

// Wait after the last keystroke before searching.
const SEARCH_DELAY_MS = 150
const OTHER_GROUP = 'Other'

const labelOf = (folder) => folder.charAt(0).toUpperCase() + folder.slice(1)

// One group per type folder, in schema order, then everything else.
function groupNotes(folders, items) {
  const groups = folders.map(({ folder, type }) => ({ key: folder, type, items: [] }))
  const byFolder = new Map(groups.map((group) => [group.key, group]))
  const other = { key: OTHER_GROUP, type: null, items: [] }
  for (const item of items) {
    const top = item.path.split('/')[0]
    ;(byFolder.get(top) ?? other).items.push(item)
  }
  return other.items.length ? [...groups, other] : groups
}

export function Sidebar({ folders, notes, activePath, onOpen, onCreate, onRetry }) {
  const [query, setQuery] = useState('')
  const [search, setSearch] = useState({ status: 'idle', results: [] })
  const groups = useMemo(() => groupNotes(folders, notes.items), [folders, notes.items])
  const searching = query.trim() !== ''

  useEffect(() => {
    const text = query.trim()
    if (!text) {
      return undefined
    }
    let current = true
    const timer = setTimeout(async () => {
      try {
        const results = await searchNotes(text)
        if (current) setSearch({ status: 'ready', results })
      } catch (error) {
        if (current) setSearch({ status: 'error', results: [], error: errorMessage(error) })
      }
    }, SEARCH_DELAY_MS)
    return () => {
      current = false
      clearTimeout(timer)
    }
  }, [query])

  return (
    <nav
      aria-label="Notes"
      className="flex min-h-0 flex-col gap-3 border-r border-stone-200/80 px-3 py-4 dark:border-stone-800"
    >
      <p className="px-2 text-sm font-semibold tracking-tight">CortexMD</p>
      <input
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Search notes"
        aria-label="Search notes"
        className="rounded-lg border border-stone-200 bg-white px-3 py-1.5 text-sm outline-none transition-colors duration-[120ms] placeholder:text-stone-400 focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-900 dark:focus-visible:ring-indigo-900"
      />
      <div className="-mx-1 min-h-0 flex-1 overflow-y-auto px-1">
        {searching ? (
          <SearchResults search={search} activePath={activePath} onOpen={onOpen} />
        ) : (
          <FolderTree
            groups={groups}
            notes={notes}
            activePath={activePath}
            onOpen={onOpen}
            onCreate={onCreate}
            onRetry={onRetry}
          />
        )}
      </div>
    </nav>
  )
}

function FolderTree({ groups, notes, activePath, onOpen, onCreate, onRetry }) {
  if (notes.status === 'loading') {
    return <SkeletonRows />
  }
  if (notes.status === 'error') {
    return (
      <div role="alert" className="space-y-2 px-2 text-sm">
        <p>Couldn’t load your notes. {notes.error}</p>
        <button type="button" className={quietButton} onClick={onRetry}>
          Retry
        </button>
      </div>
    )
  }
  return (
    <ul className="space-y-4">
      {groups.map((group) => (
        <li key={group.key}>
          <div className="group flex items-center justify-between px-2">
            <h2 className="text-xs font-medium uppercase tracking-wide text-stone-500 dark:text-stone-400">
              {labelOf(group.key)}
            </h2>
            {group.type && (
              <button
                type="button"
                aria-label={`New page in ${labelOf(group.key)}`}
                title={`New page in ${labelOf(group.key)}`}
                className="rounded-md px-1.5 text-stone-500 opacity-60 transition-opacity duration-[120ms] hover:bg-stone-200/70 hover:opacity-100 focus-visible:opacity-100 group-hover:opacity-100 dark:hover:bg-stone-800"
                onClick={() => onCreate(group.type)}
              >
                +
              </button>
            )}
          </div>
          {group.items.length ? (
            <ul className="mt-1">
              {group.items.map((item) => (
                <NoteRow
                  key={item.path}
                  item={item}
                  active={item.path === activePath}
                  onOpen={onOpen}
                />
              ))}
            </ul>
          ) : (
            <p className="px-2 pt-1 text-xs text-stone-400 dark:text-stone-500">No notes yet</p>
          )}
        </li>
      ))}
    </ul>
  )
}

function SearchResults({ search, activePath, onOpen }) {
  if (search.status === 'idle') {
    return <SkeletonRows />
  }
  if (search.status === 'error') {
    return (
      <p role="alert" className="px-2 text-sm">
        Search failed. {search.error}
      </p>
    )
  }
  if (!search.results.length) {
    return <p className="px-2 text-sm text-stone-500 dark:text-stone-400">No notes match.</p>
  }
  return (
    <ul aria-label="Search results">
      {search.results.map((result) => (
        <NoteRow
          key={result.path}
          item={result}
          active={result.path === activePath}
          onOpen={onOpen}
          detail={result.snippet}
        />
      ))}
    </ul>
  )
}

function NoteRow({ item, active, onOpen, detail }) {
  return (
    <li>
      <button
        type="button"
        aria-current={active ? 'page' : undefined}
        onClick={() => onOpen({ path: item.path, title: item.title })}
        className={`w-full rounded-md px-2 py-1 text-left text-sm transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-indigo-400 ${
          active
            ? 'bg-stone-200/80 font-medium dark:bg-stone-800'
            : 'hover:bg-stone-200/50 dark:hover:bg-stone-800/60'
        }`}
      >
        <span className="block truncate">{item.title}</span>
        {detail && (
          <span className="block truncate text-xs text-stone-500 dark:text-stone-400">
            {detail}
          </span>
        )}
      </button>
    </li>
  )
}

function SkeletonRows() {
  return (
    <ul aria-hidden="true" className="space-y-2 px-2 pt-1">
      {[70, 55, 80, 45].map((width) => (
        <li
          key={width}
          className="h-4 animate-pulse rounded bg-stone-200 motion-reduce:animate-none dark:bg-stone-800"
          style={{ width: `${width}%` }}
        />
      ))}
    </ul>
  )
}

const quietButton =
  'rounded-md border border-stone-200 px-2 py-1 text-sm transition-colors duration-[120ms] hover:bg-stone-100 dark:border-stone-700 dark:hover:bg-stone-800'
