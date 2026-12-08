const DIFF_MARKS = { removed: '−', added: '+', same: ' ' }
const DIFF_LABELS = { removed: 'Removed: ', added: 'Added: ', same: '' }
const DIFF_STYLES = {
  removed: 'bg-red-50 text-red-900 dark:bg-red-950/60 dark:text-red-100',
  added: 'bg-emerald-50 text-emerald-900 dark:bg-emerald-950/60 dark:text-emerald-100',
  same: 'text-stone-500 dark:text-stone-400',
}
// Never colour alone (docs/03 §4 item 8).
const DIFF_TEXT = { removed: 'line-through', added: 'underline', same: '' }

// Placeholder lines while a diff loads.
export function DiffSkeleton() {
  return (
    <div className="space-y-2" aria-hidden="true">
      {[70, 90, 55, 80].map((width) => (
        <div
          key={width}
          style={{ width: `${width}%` }}
          className="h-4 rounded bg-stone-100 dark:bg-stone-800"
        />
      ))}
    </div>
  )
}

// Line-diff hunks of `{ kind, text }` lines: removed in red, added in green. `labels` are
// read out before each line, by kind.
export function DiffHunks({ hunks, labels = DIFF_LABELS }) {
  return (
    <div className="space-y-3 font-mono text-[0.8125rem] leading-6">
      {hunks.map((hunk, hunkIndex) => (
        <div
          key={hunkIndex}
          className="overflow-hidden rounded-lg border border-stone-200 dark:border-stone-700"
        >
          {hunk.map((line, lineIndex) => (
            <div key={lineIndex} className={`flex gap-2 px-3 ${DIFF_STYLES[line.kind]}`}>
              <span aria-hidden="true" className="w-3 shrink-0 select-none">
                {DIFF_MARKS[line.kind]}
              </span>
              <span className="min-w-0 whitespace-pre-wrap break-words">
                <span className="sr-only">{labels[line.kind]}</span>
                <span className={DIFF_TEXT[line.kind]}>{line.text || ' '}</span>
              </span>
            </div>
          ))}
        </div>
      ))}
    </div>
  )
}
