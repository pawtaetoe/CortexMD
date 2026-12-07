// An issue's queued edits that need the person (docs/04 §3, Conflicts): those waiting to
// send, those that failed, and those GitHub changed meanwhile, each conflict with a
// Keep mine / Keep theirs choice.
// - `ops`: the issue detail's `ops`; `onResolve(opId, keep)` resolves, 'mine' or 'theirs'.
// - `busy`: the op being resolved, whose buttons wait.
export function OpNotices({ ops, busy, onResolve }) {
  const pending = ops.filter((op) => op.status === 'pending').length
  const failed = ops.filter((op) => op.status === 'failed')
  const conflicts = ops.filter((op) => op.status === 'conflict')
  if (!pending && !failed.length && !conflicts.length) return null
  return (
    <div className="space-y-2">
      {pending > 0 && (
        <p className="rounded-lg bg-amber-50 px-3 py-2 text-xs text-amber-900 dark:bg-amber-950 dark:text-amber-100">
          <span aria-hidden="true">↻ </span>
          {pending === 1 ? 'One change is' : `${pending} changes are`} waiting to send to GitHub.
        </p>
      )}
      {failed.map((op) => (
        <p
          key={op.op_id}
          className="rounded-lg bg-red-50 px-3 py-2 text-xs text-red-900 dark:bg-red-950 dark:text-red-100"
        >
          <span aria-hidden="true">⚠ </span>
          GitHub refused a change: {op.error ?? 'no reason given'}
        </p>
      ))}
      {conflicts.map((op) => (
        <section
          key={op.op_id}
          aria-label="Changed on GitHub too"
          className="space-y-2 rounded-lg border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-amber-950 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-100"
        >
          <p className="font-medium">
            <span aria-hidden="true">⚠ </span>
            This changed on GitHub while yours waited. Choose which to keep.
          </p>
          <dl className="space-y-1">
            {op.conflicts.map((conflict) => (
              <div key={conflict.field} className="grid grid-cols-[5rem_1fr] gap-x-2">
                <dt className="row-span-2 font-medium capitalize">{conflict.field}</dt>
                <dd>
                  <span className="text-amber-800 dark:text-amber-300">Yours: </span>
                  {fieldText(conflict.mine)}
                </dd>
                <dd>
                  <span className="text-amber-800 dark:text-amber-300">GitHub’s: </span>
                  {fieldText(conflict.theirs)}
                </dd>
              </div>
            ))}
          </dl>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={busy === op.op_id}
              onClick={() => onResolve(op.op_id, 'mine')}
              className={choice}
            >
              Keep mine
            </button>
            <button
              type="button"
              disabled={busy === op.op_id}
              onClick={() => onResolve(op.op_id, 'theirs')}
              className={choice}
            >
              Keep theirs
            </button>
          </div>
        </section>
      ))}
    </div>
  )
}

// A field's value in words: lists joined, nothing as "none".
export function fieldText(value) {
  if (value === null || value === undefined || value === '') return 'none'
  if (Array.isArray(value)) return value.length ? value.join(', ') : 'none'
  if (typeof value === 'object') return fieldText(value.value ?? value.name ?? null)
  return String(value)
}

const choice =
  'rounded-md border border-amber-300 bg-white px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-amber-100 focus-visible:outline-2 focus-visible:outline-amber-600 disabled:opacity-50 dark:border-amber-800 dark:bg-stone-900 dark:hover:bg-amber-900'
