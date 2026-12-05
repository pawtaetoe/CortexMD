import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { isComposing } from '../keys.js'

// Space between the menu and what opened it, and kept from the window's edges.
const GAP_PX = 4
const MARGIN_PX = 8
// What a click can focus by itself, so the menu leaves focus to it.
const FOCUSABLE = 'a[href], button, input, select, textarea, [tabindex], [contenteditable="true"]'

// Menu of actions on one block (docs/03 §3), opened from its handle or with Ctrl/⌘+/.
// - `groups`: `{ label, items }`; items are `{ id, label, shortcut?, checked?, disabled? }`,
//   with `checked` set only on choices (Turn into).
// - `anchor`: viewport `{ left, top, bottom }` of what opened it.
// - `onRun(id)`: runs an item; the caller closes the menu.
// - `onClose(returnFocus)`: closes it; `returnFocus` is false after a click elsewhere.
export function BlockMenu({ groups, anchor, onRun, onClose }) {
  const items = groups.flatMap((group) => group.items)
  const [index, setIndex] = useState(() =>
    Math.max(
      0,
      items.findIndex((item) => !item.disabled),
    ),
  )
  const menu = useRef(null)
  const pointer = useRef(null)

  // Below the anchor, or above it when there is no room; inside the window either way.
  useLayoutEffect(() => {
    const element = menu.current
    // Layout size: the opening scale animation would make the visible box read small.
    const { offsetWidth: width, offsetHeight: height } = element
    const below = anchor.bottom + GAP_PX
    const fitsBelow = below + height <= window.innerHeight - MARGIN_PX
    const top = fitsBelow ? below : Math.max(MARGIN_PX, anchor.top - GAP_PX - height)
    const left = Math.max(MARGIN_PX, Math.min(anchor.left, window.innerWidth - width - MARGIN_PX))
    element.style.top = `${top}px`
    element.style.left = `${left}px`
    element.style.setProperty('--menu-origin', fitsBelow ? 'top left' : 'bottom left')
  }, [anchor])

  useEffect(() => {
    menu.current?.querySelectorAll('[data-item]')[index]?.focus()
  }, [index])

  // A click elsewhere, a scroll or a resize closes it; its handle toggles it itself. Focus
  // goes back to the text unless the click put it somewhere that takes focus.
  useEffect(() => {
    const hasFocus = () => Boolean(menu.current?.contains(document.activeElement))
    const outside = (event) => {
      if (event.target instanceof Node && menu.current?.contains(event.target)) return
      if (event.target.closest?.('[data-block-handle]')) return
      onClose(hasFocus() && !event.target.closest?.(FOCUSABLE))
    }
    const away = () => onClose(hasFocus())
    document.addEventListener('pointerdown', outside, true)
    window.addEventListener('scroll', outside, true)
    window.addEventListener('resize', away)
    return () => {
      document.removeEventListener('pointerdown', outside, true)
      window.removeEventListener('scroll', outside, true)
      window.removeEventListener('resize', away)
    }
  }, [onClose])

  // Focus moved elsewhere without a click, e.g. Ctrl/⌘+K opening the palette.
  const onBlur = (event) => {
    if (event.relatedTarget && !menu.current?.contains(event.relatedTarget)) onClose(false)
  }

  const activate = (item) => {
    if (!item.disabled) onRun(item.id)
  }

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    const last = items.length - 1
    const moves = {
      ArrowDown: index === last ? 0 : index + 1,
      ArrowUp: index === 0 ? last : index - 1,
      Home: 0,
      End: last,
    }
    if (event.key in moves) {
      event.preventDefault()
      setIndex(moves[event.key])
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      activate(items[index])
    } else if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault()
      onClose(true)
    } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      // Type-ahead: the next item starting with the typed letter.
      const letter = event.key.toLowerCase()
      const order = [...items.slice(index + 1), ...items.slice(0, index + 1)]
      const match = order.find((item) => item.label.toLowerCase().startsWith(letter))
      if (match) setIndex(items.indexOf(match))
    }
  }

  return (
    <div
      ref={menu}
      role="menu"
      aria-label="Block options"
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      // Clicks never move focus off the highlighted item.
      onMouseDown={(event) => event.preventDefault()}
      className="menu-enter fixed z-50 max-h-[70vh] w-64 overflow-y-auto rounded-xl border border-stone-200 bg-white py-1.5 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      {groups.map((group, groupIndex) => (
        <Fragment key={group.label}>
          {groupIndex > 0 && (
            <div
              role="separator"
              className="my-1.5 border-t border-stone-200 dark:border-stone-700"
            />
          )}
          <div role="group" aria-label={group.label}>
            <p
              aria-hidden="true"
              className="px-4 pt-1 pb-1 text-xs font-medium text-stone-500 dark:text-stone-400"
            >
              {group.label}
            </p>
            {group.items.map((item) => {
              const itemIndex = items.indexOf(item)
              const active = itemIndex === index
              const choice = item.checked !== undefined
              return (
                <div
                  key={item.id}
                  data-item
                  role={choice ? 'menuitemradio' : 'menuitem'}
                  aria-checked={choice ? item.checked : undefined}
                  aria-disabled={item.disabled || undefined}
                  aria-keyshortcuts={item.shortcut?.aria}
                  tabIndex={-1}
                  onClick={() => activate(item)}
                  onMouseMove={(event) => {
                    // Real pointer movement only, not the move WebKit fakes after a scroll.
                    const point = `${event.clientX},${event.clientY}`
                    if (point === pointer.current) return
                    pointer.current = point
                    if (!active) setIndex(itemIndex)
                  }}
                  className={`mx-1.5 flex items-center gap-2 rounded-lg border-l-2 px-2.5 py-1.5 text-sm outline-none transition-colors duration-[120ms] ${
                    active
                      ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                      : 'border-transparent'
                  } ${
                    item.disabled
                      ? 'cursor-default text-stone-400 dark:text-stone-500'
                      : 'cursor-pointer text-stone-800 dark:text-stone-100'
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className="w-4 shrink-0 text-indigo-600 dark:text-indigo-300"
                  >
                    {item.checked ? '✓' : ''}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{item.label}</span>
                  {item.shortcut && (
                    <kbd className="shrink-0 font-sans text-xs text-stone-500 dark:text-stone-400">
                      {item.shortcut.label}
                    </kbd>
                  )}
                </div>
              )
            })}
          </div>
        </Fragment>
      ))}
    </div>
  )
}
