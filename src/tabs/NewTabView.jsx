import { PALETTE_SHORTCUT, paletteOptions } from '../panels/palette.js'
import { SideLabel } from '../ui/SideLabel.jsx'
import { openOnClick } from './openIntent.js'

// A New tab's page (docs/03 §4 item 10): the pages opened lately, as the palette lists them,
// and how to search.
// - `recent`: listed notes (`{ path, title }`), most recent first.
// - `titles`: every note's path to its title, for each page's parent path.
// - `labelSides`: each page says whether it is on Server or Local.
// - `onOpen(entry)`: opens a page, `entry.tab` saying where (openIntent.js).
export function NewTabView({ recent, titles, labelSides = false, onOpen }) {
  const pages = paletteOptions([], recent, [], titles, labelSides)
  return (
    <div className="mx-auto w-full max-w-(--note-width) px-6 pt-16 pb-24">
      <h1 className="text-2xl font-semibold tracking-tight">New tab</h1>
      <p className="mt-2 text-sm text-stone-500 dark:text-stone-400">
        Press{' '}
        <kbd className="rounded border border-stone-300 px-1 font-sans text-xs dark:border-stone-600">
          {PALETTE_SHORTCUT}
        </kbd>{' '}
        to search your pages, or open one from the sidebar.
      </p>
      <section aria-labelledby="new-tab-recent" className="mt-10">
        <h2 id="new-tab-recent" className="text-xs font-medium text-stone-500 dark:text-stone-400">
          Recent
        </h2>
        {pages.length ? (
          <ul className="mt-2">
            {pages.map(({ id, title, side, parent, action }) => (
              <li key={id}>
                <button
                  type="button"
                  {...openOnClick((tab) => onOpen({ path: action.path, title, tab }))}
                  className="-mx-2 flex w-[calc(100%+1rem)] min-w-0 items-baseline gap-2 rounded-md px-2 py-1.5 text-left transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
                >
                  <span className="truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                    {title}
                  </span>
                  {side && <SideLabel side={side} />}
                  {parent && (
                    <span className="min-w-0 shrink-[4] truncate text-xs text-stone-500 dark:text-stone-400">
                      <span className="sr-only">, in </span>
                      {parent}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="mt-2 text-sm text-stone-500 dark:text-stone-400">
            Pages you open show here.
          </p>
        )}
      </section>
    </div>
  )
}
