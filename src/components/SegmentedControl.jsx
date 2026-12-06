import { useRef } from 'react'
import { segmentClass, segmentedTrack } from './segmented.js'

// One strip split into choices, as a radio group: Tab reaches the checked one, and the
// arrows pick the next.
// - `options`: `{ id, label, short? }`, showing `short` when given.
// - `value`: the checked id; `onChange(id)`.
export function SegmentedControl({ label, options, value, onChange }) {
  const strip = useRef(null)
  const pick = (index) => {
    const option = options[(index + options.length) % options.length]
    onChange(option.id)
    strip.current?.querySelectorAll('[role="radio"]')[options.indexOf(option)]?.focus()
  }
  const at = options.findIndex((option) => option.id === value)
  return (
    <div
      ref={strip}
      role="radiogroup"
      aria-label={label}
      className={segmentedTrack}
      onKeyDown={(event) => {
        const by = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[event.key]
        if (!by) return
        event.preventDefault()
        pick(at + by)
      }}
    >
      {options.map((option) => {
        const checked = option.id === value
        return (
          <button
            key={option.id}
            type="button"
            role="radio"
            aria-checked={checked}
            aria-label={option.label}
            title={option.label}
            tabIndex={checked ? 0 : -1}
            onClick={() => onChange(option.id)}
            className={`${segmentClass(checked, false)} focus-visible:ring-2 focus-visible:ring-indigo-400 focus-visible:ring-inset`}
          >
            {option.short ?? option.label}
          </button>
        )
      })}
    </div>
  )
}
