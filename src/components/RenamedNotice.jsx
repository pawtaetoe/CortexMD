// Pages listed before "and N more".
const SHOWN = 5

// Why a page kept a name some systems don't allow (`kept[].reason` from Rust).
const KEPT_REASONS = {
  inUse: 'open in another app',
  noPermission: 'CortexMD isn’t allowed to change it',
  noFreeName: 'every other name for it is taken',
  failed: 'renaming it didn’t work',
}

const withoutExtension = (path) => path.replace(/\.md$/, '')

// What opening the vault renamed and left out, as the vault info gives them; none for none.
export const renamesOf = (vault) => ({
  renamed: vault?.renamed ?? [],
  tooLong: vault?.tooLong ?? [],
  kept: vault?.kept ?? [],
})

// Whether `renames` (from `renamesOf`) has anything to say.
export const hasRenames = ({ renamed, tooLong, kept }) =>
  renamed.length + tooLong.length + kept.length > 0

// What opening the vault renamed or left out, in words, for the notice and screen readers.
export function renamedSummary({ renamed, tooLong, kept }) {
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
  if (kept.length) {
    said.push(
      kept.length === 1
        ? 'A page keeps a name some systems don’t allow, for the reason beside it. It’s tried again each time the vault opens.'
        : `${kept.length} pages keep names some systems don’t allow, for the reasons beside them. They’re tried again each time the vault opens.`,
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
// left out, as too deep to rename or for the reason beside each (docs/03 §2).
// App announces `renamedSummary` itself: a live region shown already filled isn't read out.
// - `renames`: from `renamesOf`; paths from the vault root, `renamed` as
//   `[{ from, to, linksUpdated }]`, `kept` as `[{ path, reason }]`.
export function RenamedNotice({ renames, onDismiss }) {
  const { renamed, tooLong, kept } = renames
  const leftOut = [
    ...tooLong.map((path) => ({ path })),
    ...kept.map(({ path, reason }) => ({
      path,
      reason: KEPT_REASONS[reason] ?? KEPT_REASONS.failed,
    })),
  ]
  const label = !leftOut.length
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
        <p>{renamedSummary(renames)}</p>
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
        {leftOut.length > 0 && (
          <Rows
            items={leftOut}
            row={({ path, reason }) => (
              <li key={path} className="break-words">
                {withoutExtension(path)}
                {reason && <span className="text-stone-500 dark:text-stone-400">: {reason}</span>}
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
