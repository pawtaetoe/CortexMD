import { memo, useEffect, useId, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { movedPath } from '../../pages/pageMoves.js'
import { openOnClick } from '../../tabs/openIntent.js'
import { refocus } from '../../ui/refocus.js'
import { SideLabel } from '../../ui/SideLabel.jsx'
import { sideLabel, sideOf } from '../../vault/sides.js'
import { linkedFrom } from '../../vault/vault.js'

// Entries shown before "Show more", so a page many link to stays quick to draw.
export const SHOWN_LINKS = 50

// The list last loaded, with its vault, so the page reopening at its new path after a move
// keeps it, and another vault's page at the same path never shows it.
let lastLoaded = { root: null, path: null, links: [] }

// The last list follows page `moves` (`[{ from, to }]`), the page's and its entries' paths.
export function linkedFromAfterMoves(moves) {
  lastLoaded = {
    ...lastLoaded,
    path: movedPath(lastLoaded.path, moves),
    links: lastLoaded.links.map((link) => ({ ...link, path: movedPath(link.path, moves) })),
  }
}

// The pages linking to the open note, at its foot, each opening its page. Shows nothing when
// none do. Not part of the note's text: it is never saved.
// - `root`: the open vault's folder.
// - `path`: the open note.
// - `titles`: every note's path to its title; each new one loads the links again, the old
//   ones staying until the new ones come.
// - `labelSides`: each entry says whether its page is on Server or Local.
// - `onOpen(entry, focus)`: opens a linking page, the cursor at its link to this one
//   (`focus` is `{ link, snippet }`), in a new tab as `entry.tab` says (openIntent.js).
// - `onLeave()`: focuses the note's text, when the whole list goes from under the keyboard.
export const LinkedFrom = memo(function LinkedFrom({
  root,
  path,
  titles,
  labelSides = false,
  onOpen,
  onLeave,
}) {
  // The links last loaded, with the note they are for.
  const [loaded, setLoaded] = useState(() =>
    lastLoaded.root === root && lastLoaded.path === path ? lastLoaded : { path, links: [] },
  )
  const [expanded, setExpanded] = useState(true)
  const [showAll, setShowAll] = useState(false)
  const listId = useId()
  const section = useRef(null)
  const toggle = useRef(null)

  useEffect(() => {
    let current = true
    const entries = () => [...(section.current?.querySelectorAll('li button') ?? [])]
    linkedFrom(path).then(
      (links) => {
        if (!current) return
        // A page moved or binned away no longer has links: the list stays until it reopens.
        if (!links.length && !titles.has(path)) return
        // An entry or the section going from under the keyboard hands focus on.
        if (section.current?.contains(document.activeElement)) {
          const was = entries().indexOf(document.activeElement)
          refocus(() => {
            const now = entries()
            const next =
              now[was < 0 ? now.length - 1 : Math.min(was, now.length - 1)] ?? toggle.current
            if (next) next.focus()
            else onLeave()
          })
        }
        lastLoaded = { root, path, links }
        // Drawn now, so the hand-on frame never runs before the list changes.
        flushSync(() => setLoaded(lastLoaded))
      },
      // A quiet extra: a failed load keeps the last list, and the next vault change retries.
      () => {},
    )
    return () => {
      current = false
    }
  }, [root, path, titles, onLeave])

  const links = loaded.path === path ? loaded.links : []
  if (!links.length) return null
  const shown = showAll ? links : links.slice(0, SHOWN_LINKS)
  const showMore = () => {
    setShowAll(true)
    // The button goes; the keyboard moves to the first entry it brought.
    refocus(() => section.current?.querySelectorAll('li button')[SHOWN_LINKS]?.focus())
  }
  return (
    <section
      ref={section}
      aria-label="Linked from"
      className="view-enter mt-16 border-t border-stone-200 pt-3 dark:border-stone-800"
    >
      <button
        ref={toggle}
        type="button"
        aria-expanded={expanded}
        aria-controls={listId}
        onClick={() => setExpanded((open) => !open)}
        className="-ml-1 flex items-center gap-1.5 rounded-md px-1 py-0.5 text-sm text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100"
      >
        <span
          aria-hidden="true"
          className={`text-[0.6rem] transition-transform duration-[120ms] motion-reduce:transition-none ${expanded ? 'rotate-90' : ''}`}
        >
          ▶
        </span>
        Linked from
        <span className="text-stone-400 tabular-nums dark:text-stone-500">{links.length}</span>
      </button>
      <div id={listId} hidden={!expanded}>
        <ul className="mt-1">
          {shown.map((link) => (
            <li key={link.path}>
              <button
                type="button"
                {...openOnClick((tab) =>
                  onOpen(
                    { path: link.path, title: link.title, tab },
                    { link: path, snippet: link.snippet },
                  ),
                )}
                className="-mx-2 block w-[calc(100%+1rem)] rounded-md px-2 py-1.5 text-left transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
              >
                <span className="flex items-center gap-1.5">
                  <span className="min-w-0 truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                    {link.title}
                  </span>
                  {labelSides && <SideLabel side={sideLabel(sideOf(link.path))} />}
                </span>
                <span className="block truncate text-sm text-stone-500 dark:text-stone-400">
                  {link.snippet}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {shown.length < links.length && (
          <button
            type="button"
            onClick={showMore}
            className="mt-1 rounded-md px-1 py-0.5 text-sm text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100"
          >
            Show {links.length - shown.length} more
          </button>
        )}
      </div>
    </section>
  )
})
