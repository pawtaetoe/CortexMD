// Says a space was taken away from this device (docs/06 §7), above the note, until
// dismissed: `removed` is `{ slug, name, kept }` from the `space-removed` event.
// - `keptPage`: the first page of `orphaned/<slug>/` in the Server pages, or null (a guest's
//   are kept in the app's data folder, which no page shows); `onOpenKept()` opens it.
export function SpaceRemovedNotice({ removed, keptPage, onOpenKept, onDismiss }) {
  return (
    <section
      aria-label={`No access to ${removed.name}`}
      className="fade-enter mx-auto mt-6 flex max-w-(--note-width) flex-wrap items-start gap-x-3 gap-y-2 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
    >
      <p className="min-w-0 flex-1 basis-64">
        You no longer have access to “{removed.name}”.
        {removed.kept > 0 && (
          <span className="mt-1 block">
            Your unsynced edits are in orphaned/{removed.slug}
            {keptPage ? ', in your Server pages.' : ', in CortexMD’s data folder.'}
          </span>
        )}
      </p>
      <span className="flex gap-1">
        {removed.kept > 0 && keptPage && (
          <button type="button" className={noticeButton} onClick={onOpenKept}>
            Open orphaned/{removed.slug}
          </button>
        )}
        <button type="button" className={noticeButton} onClick={onDismiss}>
          Dismiss
        </button>
      </span>
    </section>
  )
}

const noticeButton =
  'rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-amber-100 focus-visible:outline-2 focus-visible:outline-amber-500 dark:hover:bg-amber-900'
