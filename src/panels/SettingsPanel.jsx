import { useRef } from 'react'
import { FONT_SIZES, FONT_STYLES } from '../pages/noteFont.js'
import { NOTE_WIDTHS } from '../pages/noteWidth.js'
import { GitHubSettings } from '../github/GitHubSettings.jsx'
import { AgentAccessSettings } from './AgentAccessSettings.jsx'
import { ServerSettings } from './ServerSettings.jsx'
import { isMobile } from '../ui/compact.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'
import { usePopover } from '../ui/usePopover.js'

// The app's preferences, opened from the sidebar; changes apply at once.
// - `anchor`, `opener`: as for the Bin panel; `onClose()` closes it, focus going back to
//   the button.
// - `width`, `onWidth(id)`: the notes' width (noteWidth.js).
// - `font`, `onFont(kind, id)`: every note's default `{ style, size }` (noteFont.js); a
//   page's ⋯ menu can set its own.
// - `onServerChange(info)`: Server was turned on or off or paired (vault.js `serverInfo`).
// Server, GitHub and Agent access below load and change their own settings.
export function SettingsPanel({
  anchor,
  opener,
  width,
  onWidth,
  font,
  onFont,
  onServerChange,
  onClose,
}) {
  const panel = useRef(null)
  usePopover(panel, { anchor, opener, onClose })
  const choices = [
    {
      label: 'Note width',
      options: NOTE_WIDTHS.map(({ id, label, short }) => ({ id, label: `${label} width`, short })),
      value: width,
      onChange: onWidth,
    },
    {
      label: 'Font',
      options: FONT_STYLES,
      value: font.style,
      onChange: (id) => onFont('style', id),
    },
    {
      label: 'Text size',
      options: FONT_SIZES,
      value: font.size,
      onChange: (id) => onFont('size', id),
    },
  ]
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
      className="menu-enter fixed z-50 max-h-[85vh] w-72 overflow-y-auto rounded-xl border border-stone-200 bg-white p-4 shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <p className="text-sm font-semibold">Settings</p>
      {choices.map(({ label, options, value, onChange }) => (
        <div key={label} className="mt-3 space-y-1.5">
          <p aria-hidden="true" className="text-sm text-stone-600 dark:text-stone-300">
            {label}
          </p>
          <SegmentedControl
            label={label}
            options={options.map(({ id, label: name, short }) => ({ id, label: name, short }))}
            value={value}
            onChange={onChange}
          />
        </div>
      ))}
      <p className="mt-3 text-xs text-stone-500 dark:text-stone-400">
        A page’s ⋯ menu can set its own font and text size.
      </p>
      <ServerSettings onChange={onServerChange} />
      <GitHubSettings />
      {/* Coding agents don't run on phones, so there is no endpoint (docs/02 §6). */}
      {!isMobile && <AgentAccessSettings />}
    </div>
  )
}
