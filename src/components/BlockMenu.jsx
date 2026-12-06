import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { isComposing } from '../keys.js'
import { placePopover } from './placePopover.js'

// What a click can focus by itself, so the menu leaves focus to it.
const FOCUSABLE = 'a[href], button, input, select, textarea, [tabindex], [contenteditable="true"]'

// Menu of actions on one block (docs/03 §3), opened from its handle or with Ctrl/⌘+/.
// - `groups`: `{ label?, segmented?, items }`, a group without a label showing no heading;
//   items are `{ id, label, short?, shortcut?, checked?, disabled? }`, with `checked` set
//   only on choices (Turn into). A `segmented` group of choices shows as one strip of
//   their `short` names, which ←/→ also move along.
// - `anchor`: viewport `{ left, top, bottom }` of what opened it.
// - `onRun(id)`: runs an item; the caller closes the menu.
// - `onClose(returnFocus)`: closes it; `returnFocus` is false after a click elsewhere.
// - `label`: its name for screen readers.
// - `opener`: the button that opened it, which closes it itself on a second click.
// - `footer`: shown below the items, not focusable.
export function BlockMenu({
  groups,
  anchor,
  onRun,
  onClose,
  label = 'Block options',
  opener,
  footer,
}) {
  const items = groups.flatMap((group) => group.items)
  const [index, setIndex] = useState(() =>
    Math.max(
      0,
      items.findIndex((item) => !item.disabled),
    ),
  )
  const menu = useRef(null)
  const pointer = useRef(null)

  // Placed again when a footer arrives and makes it taller.
  const hasFooter = Boolean(footer)
  useLayoutEffect(() => placePopover(menu.current, anchor), [anchor, hasFooter])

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
      if (event.target instanceof Node && opener?.contains(event.target)) return
      onClose(hasFocus() && !event.target.closest?.(FOCUSABLE))
    }
    const away = () => onClose(hasFocus())
    // A scroll that left its opener in place, e.g. a page reflowing under a pinned
    // button, keeps it open.
    const scrolled = (event) => {
      const box = opener?.getBoundingClientRect()
      const still =
        box && Math.abs(box.left - anchor.left) < 1 && Math.abs(box.top - anchor.top) < 1
      if (!still) outside(event)
    }
    document.addEventListener('pointerdown', outside, true)
    window.addEventListener('scroll', scrolled, true)
    window.addEventListener('resize', away)
    return () => {
      document.removeEventListener('pointerdown', outside, true)
      window.removeEventListener('scroll', scrolled, true)
      window.removeEventListener('resize', away)
    }
  }, [onClose, opener, anchor])

  // Focus moved elsewhere without a click, e.g. Ctrl/⌘+K opening the palette.
  const onBlur = (event) => {
    if (event.relatedTarget && !menu.current?.contains(event.relatedTarget)) onClose(false)
  }

  const activate = (item) => {
    if (!item.disabled) onRun(item.id)
  }

  // What every item does, whatever it looks like.
  const itemProps = (item) => {
    const itemIndex = items.indexOf(item)
    const choice = item.checked !== undefined
    return {
      'data-item': true,
      role: choice ? 'menuitemradio' : 'menuitem',
      'aria-checked': choice ? item.checked : undefined,
      'aria-disabled': item.disabled || undefined,
      tabIndex: -1,
      onClick: () => activate(item),
      onMouseMove: (event) => {
        // Real pointer movement only, not the move WebKit fakes after a scroll.
        const point = `${event.clientX},${event.clientY}`
        if (point === pointer.current) return
        pointer.current = point
        if (itemIndex !== index) setIndex(itemIndex)
      },
    }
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
    // Along a strip, the arrows beside it stay in it.
    const strip = groups.find((group) => group.segmented && group.items.includes(items[index]))
    if (strip) {
      const at = strip.items.indexOf(items[index])
      const step = (by) =>
        items.indexOf(strip.items[Math.min(Math.max(at + by, 0), strip.items.length - 1)])
      moves.ArrowLeft = step(-1)
      moves.ArrowRight = step(1)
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
      aria-label={label}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      // Clicks never move focus off the highlighted item.
      onMouseDown={(event) => event.preventDefault()}
      className="menu-enter fixed z-50 max-h-[70vh] w-64 overflow-y-auto rounded-xl border border-stone-200 bg-white py-1.5 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      {groups.map((group, groupIndex) => (
        <Fragment key={group.label ?? groupIndex}>
          {groupIndex > 0 && (
            <div
              role="separator"
              className="my-1.5 border-t border-stone-200 dark:border-stone-700"
            />
          )}
          <div role="group" aria-label={group.label}>
            {group.label && (
              <p
                aria-hidden="true"
                className="px-4 pt-1 pb-1 text-xs font-medium text-stone-500 dark:text-stone-400"
              >
                {group.label}
              </p>
            )}
            {group.segmented && (
              <div className="mx-2.5 my-1 flex gap-0.5 rounded-lg bg-stone-100 p-0.5 dark:bg-stone-800">
                {group.items.map((item) => (
                  <div
                    key={item.id}
                    {...itemProps(item)}
                    aria-label={item.label}
                    title={item.label}
                    className={`flex-1 cursor-pointer rounded-md py-1 text-center text-sm outline-none transition-colors duration-[120ms] ${
                      item.checked
                        ? 'bg-white font-medium text-stone-900 shadow-sm dark:bg-stone-600 dark:text-stone-50'
                        : 'text-stone-600 hover:text-stone-900 dark:text-stone-300 dark:hover:text-stone-50'
                    } ${
                      items.indexOf(item) === index
                        ? 'ring-2 ring-indigo-400 ring-inset dark:ring-indigo-300'
                        : ''
                    }`}
                  >
                    {item.short ?? item.label}
                  </div>
                ))}
              </div>
            )}
            {!group.segmented &&
              group.items.map((item) => {
                const itemIndex = items.indexOf(item)
                const active = itemIndex === index
                return (
                  <div
                    key={item.id}
                    {...itemProps(item)}
                    aria-keyshortcuts={item.shortcut?.aria}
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
      {footer && (
        <div className="mt-1.5 border-t border-stone-200 px-4 pt-2 pb-1 text-xs text-stone-500 dark:border-stone-700 dark:text-stone-400">
          {footer}
        </div>
      )}
    </div>
  )
}
