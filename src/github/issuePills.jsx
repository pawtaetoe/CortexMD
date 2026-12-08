import { StatusChip } from '../editor/components/PropertyBar.jsx'

// How issues read in the Issues view and the issue detail (docs/04 §3, Views): state, labels
// and types as tonal pills, each in words as well as colour.

const pill = 'inline-flex items-center gap-1 rounded-md px-1.5 py-px text-[0.8125rem]'

// A project's Status names onto the property bar's tones, by meaning; others stay neutral.
const TONES = [
  [/done|closed|shipped|complete/i, 'done'],
  [/review|testing|qa/i, 'review'],
  [/progress|doing|active|started/i, 'active'],
]

const toneOf = (name) => TONES.find(([pattern]) => pattern.test(name))?.[1] ?? 'backlog'

// A Status column or menu value as a pill.
export function StatusPill({ name }) {
  return <StatusChip option={{ value: toneOf(name), label: name }} />
}

// A project's Status options for PropertyMenu, as `{ value, label }`.
export const statusOptions = (names) => names.map((name) => ({ value: name, label: name }))

export function StatePill({ state }) {
  const closed = state === 'closed'
  return (
    <span
      className={`${pill} ${
        closed
          ? 'bg-violet-100 text-violet-800 dark:bg-violet-900/40 dark:text-violet-200'
          : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-200'
      }`}
    >
      <span aria-hidden="true">{closed ? '✓' : '○'}</span>
      {closed ? 'Closed' : 'Open'}
    </span>
  )
}

export function LabelPill({ name }) {
  return (
    <span
      className={`${pill} bg-stone-200/70 text-stone-700 dark:bg-stone-700/60 dark:text-stone-200`}
    >
      {name}
    </span>
  )
}

export function TypePill({ name }) {
  return (
    <span
      className={`${pill} bg-indigo-100 text-indigo-800 dark:bg-indigo-900/40 dark:text-indigo-200`}
    >
      {name}
    </span>
  )
}

// Queued here and not yet on GitHub.
export function PendingPill() {
  return (
    <span
      title="Waiting to send to GitHub"
      className={`${pill} bg-amber-100 text-amber-900 dark:bg-amber-900/40 dark:text-amber-200`}
    >
      <span aria-hidden="true">↻</span>
      Pending
    </span>
  )
}
