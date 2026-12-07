import { READ_ONLY_HINT } from '../pages/readOnlyHint.js'
import { CalendarIcon } from './Sidebar.jsx'

// The phone layout's navigation bar (docs/03 §5), at the foot of the screen within thumb
// reach and above the system's gesture area.
// - `current`: 'pages' or 'calendar' while that view shows, else null.
// - `onPages()`: shows the page list (the sidebar, as a page of its own).
// - `onSearch(button)`: opens the palette, which is the Search tab.
// - `onCapture(button)`: opens Quick capture; `readOnly` turns it off, saying why.
// - `onCalendar()`: shows the calendar.
export function BottomNav({ current, readOnly = false, onPages, onSearch, onCapture, onCalendar }) {
  return (
    <nav
      aria-label="Main"
      className="flex shrink-0 border-t border-stone-200/80 bg-stone-50 pb-[env(safe-area-inset-bottom)] dark:border-stone-800 dark:bg-stone-900"
    >
      <Tab label="Pages" current={current === 'pages'} onClick={onPages}>
        <PagesIcon />
      </Tab>
      <Tab label="Search" popup="dialog" onClick={onSearch}>
        <SearchIcon />
      </Tab>
      <Tab label="Capture" popup="dialog" off={readOnly} onClick={onCapture}>
        <CaptureIcon />
      </Tab>
      <Tab label="Calendar" current={current === 'calendar'} onClick={onCalendar}>
        <CalendarIcon />
      </Tab>
    </nav>
  )
}

// One destination: icon over its label, a full 56 px tall, so it is easy to hit.
function Tab({ label, current = false, popup, off = false, onClick, children }) {
  return (
    <button
      type="button"
      aria-current={current ? 'page' : undefined}
      aria-haspopup={off ? undefined : popup}
      aria-disabled={off || undefined}
      title={off ? READ_ONLY_HINT : undefined}
      onClick={(event) => !off && onClick(event.currentTarget)}
      className={`flex min-h-14 flex-1 flex-col items-center justify-center gap-1 text-xs font-medium transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-indigo-400 active:bg-stone-200/70 aria-disabled:opacity-50 dark:active:bg-stone-800 ${
        current ? 'text-indigo-700 dark:text-indigo-300' : 'text-stone-600 dark:text-stone-300'
      }`}
    >
      {children}
      {label}
    </button>
  )
}

const iconClass =
  'size-5 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]'

// Two stacked pages, drawn in the text colour.
function PagesIcon() {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={iconClass}>
      <path d="M14 3H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V7Z" />
      <path d="M14 3v4h4M9 21h8a2 2 0 0 0 2-2V9" />
    </svg>
  )
}

// A magnifying glass, drawn in the text colour.
function SearchIcon() {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={iconClass}>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-4-4" />
    </svg>
  )
}

// A plus in a rounded square, drawn in the text colour.
function CaptureIcon() {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={iconClass}>
      <rect x="3" y="3" width="18" height="18" rx="4" />
      <path d="M12 8v8M8 12h8" />
    </svg>
  )
}
