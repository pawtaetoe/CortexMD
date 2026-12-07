// Pages listed before "and N more".
const SHOWN = 5

const withoutExtension = (path) => path.replace(/\.md$/, '')

// What opening the vault renamed or left out, in words, for the notice and screen readers.
export function renamedSummary(renamed, tooLong = []) {
  const said = []
  if (renamed.length) {
    const pages =
      renamed.length === 1 ? 'A page was renamed' : `${renamed.length} pages were renamed`
    const links = renamed.every((page) => page.linksUpdated)
      ? 'Links to them were updated.'
      : 'Some links still use the old names, so they lead nowhere: search for an old name to find and fix them.'
    said.push(`${pages} because some systems don’t allow their old names. ${links}`)
  }
  if (tooLong.length) {
    const one = tooLong.length === 1
    const them = one ? 'it' : 'them'
    const pages = one ? 'A page is' : `${tooLong.length} pages are`
    said.push(
      `${pages} left out because the folders above ${them} have names too long for some systems to hold ${them}. Shorten a folder’s name to bring ${them} in.`,
    )
  }
  return said.join(' ')
}

// The first few `items` as list rows, then how many more.
function Rows({ items, row }) {
  const more = items.length - SHOWN
  return (
    <ul className="mt-1.5 space-y-0.5">
      {items.slice(0, SHOWN).map(row)}
      {more > 0 && <li>and {more} more</li>}
    </ul>
  )
}

// Says which pages opening the vault renamed so every device can hold them, and which it
// left out as too deep to rename (docs/03 §2).
// App announces `renamedSummary` itself: a live region shown already filled isn't read out.
// - `renamed`: `[{ from, to, linksUpdated }]` paths from the vault root.
// - `tooLong`: paths from the vault root.
export function RenamedNotice({ renamed, tooLong, onDismiss }) {
  const label = !tooLong.length
    ? 'Renamed pages'
    : renamed.length
      ? 'Renamed and left-out pages'
      : 'Pages left out'
  return (
    <section
      aria-label={label}
      className="mx-auto mt-6 flex max-w-(--note-width) flex-wrap items-start gap-x-3 gap-y-2 rounded-lg border border-stone-200 bg-stone-50 px-4 py-3 text-sm text-stone-700 dark:border-stone-800 dark:bg-stone-900 dark:text-stone-300"
    >
      <div className="min-w-0 flex-1 basis-64">
        <p>{renamedSummary(renamed, tooLong)}</p>
        {renamed.length > 0 && (
          <Rows
            items={renamed}
            row={({ from, to }) => (
              <li key={from} className="break-words">
                {withoutExtension(from)} <span aria-hidden="true">→</span>
                <span className="sr-only">is now</span>{' '}
                <span className="font-medium text-stone-900 dark:text-stone-100">
                  {withoutExtension(to)}
                </span>
              </li>
            )}
          />
        )}
        {tooLong.length > 0 && (
          <Rows
            items={tooLong}
            row={(path) => (
              <li key={path} className="break-words">
                {withoutExtension(path)}
              </li>
            )}
          />
        )}
      </div>
      <button
        type="button"
        onClick={onDismiss}
        className="shrink-0 rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-stone-200 focus-visible:outline-2 focus-visible:outline-stone-500 dark:hover:bg-stone-800"
      >
        Dismiss
      </button>
    </section>
  )
}
