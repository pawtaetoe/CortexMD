import { Fragment, useCallback, useEffect, useRef, useState } from 'react'
import { errorMessage, forgetBinned, listBin, restoreBinned } from '../vault/vault.js'
import { SIDE_LABELS } from '../vault/sides.js'
import { usePopover } from '../ui/usePopover.js'

const BINNED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' })

// Pages moved to the Bin, each restorable or deletable for good (kept 30 days).
// - `anchor`: viewport `{ left, top, bottom }` of the Bin button.
// - `onRestored(path)`: a page came back, at `path`.
// - `opener`: the Bin button, which closes it itself on a second click.
// - `onClose()`: closes it; focus goes back to the Bin button.
// - `side`: whose Bin, as each side has its own; named only while there are two.
export function BinPanel({ anchor, opener, onRestored, onClose, side }) {
  const [bin, setBin] = useState({ status: 'loading', items: [] })
  // The item asking whether to delete it for good, and an action running or failed.
  const [confirming, setConfirming] = useState(null)
  const [busy, setBusy] = useState(null)
  const [problem, setProblem] = useState(null)
  const panel = useRef(null)

  const load = useCallback(async () => setBin(await fetchBin(side)), [side])
  useEffect(() => {
    let current = true
    fetchBin(side).then((found) => current && setBin(found))
    return () => {
      current = false
    }
  }, [side])

  // A click elsewhere closes it; so does Esc.
  usePopover(panel, { anchor, opener, onClose })

  const run = async (item, action) => {
    setBusy(item.id)
    setProblem(null)
    try {
      await action()
      await load()
    } catch (error) {
      setProblem({ id: item.id, message: errorMessage(error) })
    } finally {
      setBusy(null)
      setConfirming(null)
    }
  }
  const restore = (item) =>
    run(item, async () => {
      onRestored(await restoreBinned(item.id, side))
    })
  const forget = (item) => run(item, () => forgetBinned(item.id, side))
  const name = side ? `${SIDE_LABELS[side]} Bin` : 'Bin'

  return (
    <div
      ref={panel}
      role="dialog"
      aria-label={name}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        if (confirming !== null) setConfirming(null)
        else onClose()
      }}
      className="menu-enter fixed z-50 flex max-h-[70vh] w-80 flex-col rounded-xl border border-stone-200 bg-white shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <div className="border-b border-stone-200 px-4 pt-3 pb-2 dark:border-stone-700">
        <p className="text-sm font-semibold">{name}</p>
        <p className="text-xs text-stone-500 dark:text-stone-400">
          Pages here are deleted for good after 30 days.
        </p>
      </div>
      <div className="min-h-0 overflow-y-auto py-1.5">
        {bin.status === 'loading' && (
          <p className="px-4 py-2 text-sm text-stone-500 dark:text-stone-400">Loading…</p>
        )}
        {bin.status === 'error' && (
          <div role="alert" className="space-y-2 px-4 py-2 text-sm">
            <p>Couldn’t open the Bin. {bin.error}</p>
            <button type="button" className={smallButton} onClick={load}>
              Retry
            </button>
          </div>
        )}
        {bin.status === 'ready' && bin.items.length === 0 && (
          <p className="px-4 py-3 text-sm text-stone-500 dark:text-stone-400">
            The Bin is empty. Pages you move here can be restored for 30 days.
          </p>
        )}
        <ul>
          {bin.items.map((item) => (
            <li key={item.id} className="mx-1.5 rounded-lg px-2.5 py-1.5">
              <div className="flex items-center gap-2">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm text-stone-800 dark:text-stone-100">
                    {item.title}
                  </p>
                  <p className="truncate text-xs text-stone-500 dark:text-stone-400">
                    {item.subPages > 0 &&
                      `With ${item.subPages} ${item.subPages === 1 ? 'sub-page' : 'sub-pages'}, `}
                    binned {BINNED.format(new Date(item.binnedAt * 1000))}
                  </p>
                </div>
                {/* Keyed apart, so Keep mounts anew and takes focus. */}
                {confirming === item.id ? (
                  <Fragment key="confirm">
                    <button
                      type="button"
                      disabled={busy !== null}
                      onClick={() => forget(item)}
                      className={`${smallButton} border-red-300 text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950`}
                    >
                      Delete for good
                    </button>
                    <button
                      type="button"
                      // The safe choice has focus, so Enter never deletes by accident.
                      autoFocus
                      onClick={() => setConfirming(null)}
                      className={smallButton}
                    >
                      Keep
                    </button>
                  </Fragment>
                ) : (
                  <Fragment key="actions">
                    <button
                      type="button"
                      disabled={busy !== null}
                      aria-label={`Restore ${item.title}`}
                      onClick={() => restore(item)}
                      className={smallButton}
                    >
                      Restore
                    </button>
                    <button
                      type="button"
                      disabled={busy !== null}
                      aria-label={`Delete ${item.title} for good`}
                      onClick={() => setConfirming(item.id)}
                      className={smallButton}
                    >
                      Delete
                    </button>
                  </Fragment>
                )}
              </div>
              {problem?.id === item.id && (
                <p role="alert" className="mt-1 text-xs text-red-700 dark:text-red-300">
                  {problem.message}
                </p>
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  )
}

// The Bin as panel state; never rejects.
const fetchBin = (side) =>
  listBin(side).then(
    (items) => ({ status: 'ready', items }),
    (error) => ({ status: 'error', items: [], error: errorMessage(error) }),
  )

const smallButton =
  'shrink-0 rounded-md border border-stone-200 px-2 py-0.5 text-xs transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-50 dark:border-stone-700 dark:hover:bg-stone-800'
