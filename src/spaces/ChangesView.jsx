import { useEffect, useId, useRef, useState } from 'react'
import { Loaded, muted, rowList, useAdminData } from '../github/admin/AdminSection.jsx'
import { formatWhen } from '../pages/history.js'
import { DiffHunks, DiffSkeleton } from '../panels/DiffHunks.jsx'
import { smallButton } from '../panels/settingsControls.js'
import { plainPath } from '../vault/sides.js'
import { errorMessage } from '../vault/vault.js'
import { spaceChangeVersions, spaceChanges } from '../vault/spaces.js'
import { spacePage } from './useSpaces.js'

// How many changes the server sends at a time.
const PAGE_SIZE = 50

// Who made a change: "You", a member's name, or "<name>’s agent" (docs/06 §8).
export function changeAuthor(change, self) {
  const name = change.user === self ? 'You' : change.name
  if (change.actor !== 'agent') return name
  return change.user === self ? 'Your agent' : `${name}’s agent`
}

// What a change did to its page in a line, before its diff.
export function changeSummary({ before, after }) {
  if (before === null) return 'This change made the page.'
  if (after === null) return 'This change deleted the page.'
  return 'Green lines are what this change added, red ones what it removed.'
}

// A space's Recent changes (docs/06 §8), in a tab of its own: the newest changes, who made
// them, to which page and when, each opening its diff on click, with older ones on demand.
// - `space`: as vault/spaces.js `listSpaces` gives it, or null once it isn't listed.
// - `slug`: the space's slug, known even when it isn't listed.
// - `self`: this user's id; `titles`: page path to title, for the pages' names.
// - `version`: changes whenever the notes list does, so the list reads again.
// - `onOpen(entry)`: opens a page, `{ path, title }`.
export function ChangesView({ space, slug, self, titles, version, onOpen }) {
  const data = useAdminData(`changes:${slug}`, () => spaceChanges(slug))
  // Older pages of changes, read on demand: `{ list, more, status }`.
  const [older, setOlder] = useState({ list: [], more: true, status: 'idle' })
  // The notes list changed since the changes were read: they are read again, the older ones
  // left to be asked for again.
  const [readFor, setReadFor] = useState(version)
  if (version !== readFor) {
    setReadFor(version)
    setOlder({ list: [], more: true, status: 'idle' })
  }
  const { reload } = data
  const firstRead = useRef(readFor)
  useEffect(() => {
    if (firstRead.current === readFor) return
    firstRead.current = readFor
    reload()
  }, [readFor, reload])

  const name = space?.name ?? slug
  const showOlder = async (first) => {
    const shown = [...first, ...older.list]
    setOlder((now) => ({ ...now, status: 'loading' }))
    try {
      const next = await spaceChanges(slug, shown.at(-1).commit)
      setOlder((now) => ({
        list: [...now.list, ...next],
        more: next.length >= PAGE_SIZE,
        status: 'idle',
      }))
    } catch (error) {
      setOlder((now) => ({ ...now, status: 'error', error: errorMessage(error) }))
    }
  }

  return (
    <div className="mx-auto max-w-(--note-width) px-6 pt-8 pb-24">
      <h1 className="text-2xl font-semibold tracking-tight">Recent changes</h1>
      <p className="mt-1 text-sm text-stone-500 dark:text-stone-400">
        {space
          ? `The latest edits in “${name}”, newest first. Choose one to see what changed.`
          : `“${name}” isn’t one of your spaces anymore.`}
      </p>
      {space && (
        <div className="mt-6 space-y-3">
          <Loaded ready={data.ready} retry={data.retry} what="the recent changes" rows={5}>
            {(first) =>
              !first.length ? (
                <p className="text-sm text-stone-500 dark:text-stone-400">
                  No changes yet. Edits made in this space show here.
                </p>
              ) : (
                <>
                  <ul aria-label={`Changes in ${name}`} className={rowList}>
                    {[...first, ...older.list].map((change, index) => (
                      <ChangeRow
                        // A commit lists each file once.
                        key={`${change.commit}:${change.path}:${index}`}
                        change={{ ...change, path: spacePage(slug, change.path) }}
                        self={self}
                        titles={titles}
                        onOpen={onOpen}
                      />
                    ))}
                  </ul>
                  {older.status === 'error' && (
                    <p role="alert" className="text-sm text-red-700 dark:text-red-300">
                      Couldn’t read older changes. {older.error}
                    </p>
                  )}
                  {first.length >= PAGE_SIZE && older.more && (
                    <button
                      type="button"
                      aria-disabled={older.status === 'loading' || undefined}
                      onClick={() => older.status !== 'loading' && showOlder(first)}
                      className={`${smallButton} min-h-11 px-3 text-sm md:min-h-8`}
                    >
                      {older.status === 'loading' ? 'Reading…' : 'Show older changes'}
                    </button>
                  )}
                </>
              )
            }
          </Loaded>
        </div>
      )}
    </div>
  )
}

// One change: who, which page, when; opening shows what it changed, with Open page.
function ChangeRow({ change, self, titles, onOpen }) {
  const [open, setOpen] = useState(false)
  const id = useId()
  const listed = titles.has(change.path)
  const title = titles.get(change.path) ?? plainPath(change.path).replace(/\.md$/, '')
  return (
    <li>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={`${id}-diff`}
        onClick={() => setOpen(!open)}
        className="flex min-h-11 w-full items-center gap-3 px-3 py-2 text-left text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800/60"
      >
        <span
          aria-hidden="true"
          className={`text-[0.6rem] text-stone-400 transition-transform duration-[120ms] motion-reduce:transition-none ${open ? 'rotate-90' : ''}`}
        >
          ▶
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate font-medium">{title}</span>
          <span className={`${muted} block truncate`}>
            {changeAuthor(change, self)} · {formatWhen(change.at)}
          </span>
        </span>
      </button>
      {open && (
        <div id={`${id}-diff`} className="fade-enter space-y-3 px-3 pt-1 pb-3">
          <ChangeDiff path={change.path} commit={change.commit} />
          {listed ? (
            <button
              type="button"
              onClick={() => onOpen({ path: change.path, title })}
              className={`${smallButton} min-h-11 px-3 text-sm md:min-h-8`}
            >
              Open {title}
            </button>
          ) : (
            <p className={muted}>This page isn’t in the space anymore.</p>
          )}
        </div>
      )}
    </li>
  )
}

// What a change did, from the space's history on the server.
function ChangeDiff({ path, commit }) {
  // null while loading, `{ before, after, hunks }` or `{ error }`.
  const [diff, setDiff] = useState(null)
  const [tries, setTries] = useState(0)
  useEffect(() => {
    let current = true
    spaceChangeVersions(path, commit).then(
      (found) => current && setDiff(found),
      (error) => current && setDiff({ error: errorMessage(error) }),
    )
    return () => {
      current = false
    }
  }, [path, commit, tries])

  if (!diff) return <DiffSkeleton />
  if (diff.error) {
    return (
      <div role="alert" className="flex items-center gap-3 text-sm">
        <span className="min-w-0 flex-1">Couldn’t show this change. {diff.error}</span>
        <button
          type="button"
          onClick={() => {
            setDiff(null)
            setTries((count) => count + 1)
          }}
          className={smallButton}
        >
          Retry
        </button>
      </div>
    )
  }
  if (!diff.hunks.length) {
    return (
      <p className="text-sm text-stone-500 dark:text-stone-400">
        The page’s text reads the same after this change as before it.
      </p>
    )
  }
  return (
    <div className="space-y-2">
      <p className="text-sm text-stone-500 dark:text-stone-400">{changeSummary(diff)}</p>
      <DiffHunks hunks={diff.hunks} />
    </div>
  )
}
