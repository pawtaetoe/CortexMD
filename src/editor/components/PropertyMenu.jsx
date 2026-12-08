import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { isComposing } from '../../ui/keys.js'
import { placePopover } from '../../ui/placePopover.js'

// A property value picked from a short list, like Notion's select (docs/03 §3): the field
// shows the value, and a click opens a menu of options with the current one checked.
// - `options`: `{ value, label, hint? }`; a value not among them is kept and shown as is.
// - `renderValue(option)`: how a chosen option shows in the field and the menu.
// - `onChange(value)`: a picked value, or '' for Clear.
// - `labelledBy`: id of the property's label.
// - `readOnly`: shows the value as plain text.
export function PropertyMenu({ value, options, renderValue, onChange, labelledBy, readOnly }) {
  const [trigger, setTrigger] = useState(null)
  const current = currentOption(options, value)
  const shown = current ? renderValue(current) : <span className={emptyValue}>Empty</span>
  if (readOnly) return <span className="flex min-h-7 items-center px-2 py-1">{shown}</span>
  return (
    <>
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={trigger !== null}
        aria-labelledby={labelledBy}
        onClick={(event) => setTrigger(trigger ? null : event.currentTarget)}
        onKeyDown={(event) => {
          if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
            event.preventDefault()
            setTrigger(event.currentTarget)
          }
        }}
        className={propertyField}
      >
        {shown}
      </button>
      {trigger && (
        <PropertyPicker
          trigger={trigger}
          value={value}
          options={options}
          renderValue={renderValue}
          labelledBy={labelledBy}
          onChange={onChange}
          onDone={() => setTrigger(null)}
        />
      )}
    </>
  )
}

// The value's option, or one made for a value not among `options`; null without a value.
function currentOption(options, value) {
  return (
    options.find((option) => option.value === value) ?? (value ? { value, label: value } : null)
  )
}

// The open list of `options` beside `trigger`, for PropertyMenu or the page's ⋯ menu. Takes
// `value`, `options`, `renderValue` and `onChange` as PropertyMenu does; named by
// `labelledBy` or `label`. `onDone()` once it closes; a pick or Escape returns focus to
// `trigger`.
export function PropertyPicker({
  trigger,
  value,
  options,
  renderValue,
  labelledBy,
  label,
  onChange,
  onDone,
}) {
  const current = currentOption(options, value)
  const known = options.includes(current)
  const choices = known || !current ? options : [current, ...options]
  const close = () => {
    trigger.focus()
    onDone()
  }
  return (
    <OptionList
      trigger={trigger}
      options={choices}
      value={current?.value ?? ''}
      renderValue={renderValue}
      labelledBy={labelledBy}
      label={label}
      onPick={(next) => {
        close()
        if (next !== (current?.value ?? '')) onChange(next)
      }}
      onClose={close}
      onDismiss={onDone}
    />
  )
}

// The open menu: arrows move, Enter or Space picks, Escape closes, Tab leaves.
function OptionList({
  trigger,
  options,
  value,
  renderValue,
  labelledBy,
  label,
  onPick,
  onClose,
  onDismiss,
}) {
  const id = useId()
  const box = useRef(null)
  const list = useRef(null)
  const items = value ? [...options, { value: '', label: 'Clear' }] : options
  const [active, setActive] = useState(() =>
    Math.max(
      0,
      items.findIndex((item) => item.value === value),
    ),
  )

  useLayoutEffect(() => placePopover(box.current, trigger.getBoundingClientRect()), [trigger])
  useEffect(() => list.current.focus(), [])

  // A click elsewhere closes it, leaving focus where that click put it.
  useEffect(() => {
    const outside = (event) => {
      if (![box.current, trigger].some((element) => element.contains(event.target))) onDismiss()
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [trigger, onDismiss])

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    const last = items.length - 1
    const moves = {
      ArrowDown: Math.min(active + 1, last),
      ArrowUp: Math.max(active - 1, 0),
      Home: 0,
      End: last,
    }
    if (event.key in moves) {
      event.preventDefault()
      setActive(moves[event.key])
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      onPick(items[active].value)
    } else if (event.key === 'Escape') {
      event.preventDefault()
      onClose()
    } else if (event.key === 'Tab') {
      onDismiss()
    }
  }

  return (
    <div
      ref={box}
      className="menu-enter fixed z-50 w-64 rounded-xl border border-stone-200 bg-white p-1 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <ul
        ref={list}
        role="listbox"
        tabIndex={-1}
        aria-labelledby={labelledBy}
        aria-label={label}
        aria-activedescendant={`${id}-${active}`}
        onKeyDown={onKeyDown}
        className="outline-none"
      >
        {items.map((item, index) => {
          const clear = index === options.length
          const selected = !clear && item.value === value
          return (
            <li
              key={`${index}:${item.value}`}
              id={`${id}-${index}`}
              role="option"
              aria-selected={selected}
              onClick={() => onPick(item.value)}
              onMouseMove={() => index !== active && setActive(index)}
              className={`flex cursor-pointer items-start gap-2 rounded-lg px-2 py-1.5 text-sm transition-colors duration-[120ms] ${
                index === active ? 'bg-stone-100 dark:bg-stone-800' : ''
              } ${clear ? 'mt-1 border-t border-stone-100 text-stone-500 dark:border-stone-800 dark:text-stone-400' : ''}`}
            >
              <span className="min-w-0 flex-1">
                {clear ? item.label : renderValue(item)}
                {item.hint && (
                  <span className="mt-0.5 block text-xs leading-snug text-stone-500 dark:text-stone-400">
                    {item.hint}
                  </span>
                )}
              </span>
              {selected && (
                <span aria-hidden="true" className="mt-0.5 text-indigo-600 dark:text-indigo-300">
                  ✓
                </span>
              )}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

// The value area of a property row: quiet until hovered, like the rest of the header.
const propertyField =
  'flex min-h-7 w-full items-center rounded-md px-2 py-1 text-left transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 aria-expanded:bg-stone-100 dark:hover:bg-stone-800 dark:aria-expanded:bg-stone-800'

const emptyValue = 'text-stone-400 dark:text-stone-500'
