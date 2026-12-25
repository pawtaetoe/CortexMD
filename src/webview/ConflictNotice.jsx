import { useId, useState } from 'react'
import { copyText } from './copyText.js'
import { QUIET_BUTTON } from './styles.js'

// A save the server's merge couldn't settle (docs/06 §10, Editing): the page now shows the
// server's text, and this browser's version sits beside it to copy back what is still wanted.
// - `unsaved`: the title of a page left before its last text, `mine`, failed to save.
export function ConflictNotice({ mine, unsaved, onDismiss }) {
  const heading = useId()
  // 'idle', 'copied', or 'failed': nothing could copy, so the user is told to copy by hand.
  const [copy, setCopy] = useState('idle')
  const copyMine = async () => setCopy((await copyText(mine)) ? 'copied' : 'failed')
  return (
    <section
      role="status"
      aria-labelledby={heading}
      className="mb-8 rounded-xl border border-amber-200 bg-amber-50 p-4 text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
    >
      <h2 id={heading} className="font-semibold">
        <span aria-hidden="true">⚠ </span>
        {unsaved
          ? `Your last changes to “${unsaved}” weren’t saved`
          : 'Someone else changed this page at the same time'}
      </h2>
      <p className="mt-1 text-sm">
        {unsaved
          ? 'You had left the page before they could be saved. Your version of it is below. Copy what you still want, then open the page and add it again.'
          : 'Your changes overlapped theirs, so the page now shows their version. Yours is below, to copy back what you still want.'}
      </p>
      <details className="mt-3" open>
        <summary className="cursor-pointer text-sm font-medium">Your version</summary>
        <pre className="mt-2 max-h-80 overflow-auto rounded-lg bg-white/70 p-3 font-mono text-sm break-words whitespace-pre-wrap text-stone-800 dark:bg-stone-900/70 dark:text-stone-100">
          {mine}
        </pre>
      </details>
      <div className="mt-3 flex flex-wrap gap-2">
        <button type="button" onClick={copyMine} className={`${QUIET_BUTTON} -ml-3`}>
          {copy === 'copied' ? 'Copied' : 'Copy your version'}
        </button>
        <button type="button" onClick={onDismiss} className={QUIET_BUTTON}>
          Dismiss
        </button>
      </div>
      <span role="status" className="sr-only">
        {copy === 'copied' ? 'Your version copied' : ''}
      </span>
      {copy === 'failed' && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-300">
          Couldn’t copy. Select your version above and copy it.
        </p>
      )}
    </section>
  )
}
