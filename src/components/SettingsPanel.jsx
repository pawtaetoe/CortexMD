import { useRef } from 'react'
import { NOTE_WIDTHS } from '../noteWidth.js'
import { SegmentedControl } from './SegmentedControl.jsx'
import { usePopover } from './usePopover.js'

// The app's preferences, opened from the sidebar; changes apply at once.
// - `anchor`, `opener`: as for the Bin panel; `onClose()` closes it, focus going back to
//   the button.
// - `width`, `onWidth(id)`: the notes' width (noteWidth.js).
export function SettingsPanel({ anchor, opener, width, onWidth, onClose }) {
  const panel = useRef(null)
  usePopover(panel, { anchor, opener, onClose })
  return (
    <div
      ref={panel}
      role="dialog"
      aria-label="Settings"
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        onClose()
      }}
      className="menu-enter fixed z-50 w-72 rounded-xl border border-stone-200 bg-white p-4 shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <p className="text-sm font-semibold">Settings</p>
      <div className="mt-3 space-y-1.5">
        <p aria-hidden="true" className="text-sm text-stone-600 dark:text-stone-300">
          Note width
        </p>
        <SegmentedControl
          label="Note width"
          options={NOTE_WIDTHS.map(({ id, label, short }) => ({
            id,
            label: `${label} width`,
            short,
          }))}
          value={width}
          onChange={onWidth}
        />
      </div>
    </div>
  )
}
