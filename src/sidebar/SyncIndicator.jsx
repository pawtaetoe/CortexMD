import { syncView } from '../vault/syncStatus.js'

// A small mark beside the Server heading saying what sync is doing (docs/03 §4): turning
// arrows while syncing, a crossed circle offline, an amber "!" when the user must act, a
// muted tick once synced. Each has its words as label and tooltip; nothing shows before a
// first sync. Its slot keeps its width, so the heading never shifts.
// - `status`: as vault.js `serverStatus` gives it, or null.
export function SyncIndicator({ status }) {
  const view = syncView(status)
  return (
    <span className="inline-flex size-3.5 shrink-0 items-center justify-center">
      {view && (
        <span
          key={view.kind}
          role="img"
          aria-label={view.label}
          title={view.label}
          data-sync={view.kind}
          className={`fade-enter inline-flex ${TONE[view.kind]}`}
        >
          {ICONS[view.kind]}
        </span>
      )}
    </span>
  )
}

// Muted, but at 3:1 or more on the sidebar in both themes.
const TONE = {
  syncing: 'text-stone-500 dark:text-stone-400',
  offline: 'text-stone-500 dark:text-stone-400',
  attention: 'text-amber-700 dark:text-amber-400',
  synced: 'text-stone-500 dark:text-stone-400',
}

const svg =
  'size-3 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]'

const ICONS = {
  // Turns slowly, by transform only; stays still with reduced motion.
  syncing: (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className={`${svg} animate-spin [animation-duration:2s] motion-reduce:animate-none`}
    >
      <path d="M20 12a8 8 0 0 1-14 5.3M4 12a8 8 0 0 1 14-5.3M18 3v4h-4M6 21v-4h4" />
    </svg>
  ),
  offline: (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={svg}>
      <circle cx="12" cy="12" r="8" />
      <path d="M6.5 17.5l11-11" />
    </svg>
  ),
  attention: (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={svg}>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7.5v5.5M12 16.5v.01" />
    </svg>
  ),
  synced: (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={svg}>
      <path d="M5 12.5l4.5 4.5L19 7.5" />
    </svg>
  ),
}
