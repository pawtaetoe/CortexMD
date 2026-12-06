import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react'

// Picker shown while typing after a trigger (`/`, `[[`, `@`); the editor keeps focus and
// forwards keys here.
// - `items`: `{ id, title, hint }` choices.
// - `onPick(item)`: acts on the chosen item.
// - `listboxId`: id the editor's `aria-controls` points at.
// - `label`: the list's accessible name; `emptyText` is announced when nothing matches.
// - `onActiveChange(optionId)`: the highlighted option's id, or null when there is none.
// - `icon(item)`: optional picture shown in a tile before each item.
export const SuggestionList = forwardRef(function SuggestionList(
  { items, onPick, listboxId, label, emptyText, onActiveChange, icon },
  ref,
) {
  const [active, setActive] = useState({ items, index: 0 })
  // A new filter result restarts the highlight at the top.
  const index = active.items === items ? active.index : 0
  const move = (step) =>
    setActive({ items, index: (index + step + items.length) % Math.max(items.length, 1) })
  const list = useRef(null)
  const pointer = useRef(null)
  const optionId = (item) => `${listboxId}-${item.id}`
  const activeId = items[index] ? optionId(items[index]) : null

  // Keep the highlighted option visible and announced.
  useEffect(() => {
    list.current?.children[index]?.scrollIntoView({ block: 'nearest' })
    onActiveChange(activeId)
  }, [index, items, activeId, onActiveChange])

  useImperativeHandle(ref, () => ({
    // Returns true when the key was handled, so the editor ignores it.
    onKeyDown(event) {
      // With nothing to pick, keys move the caret as usual.
      if (items.length === 0) return false
      if (event.key === 'ArrowDown') {
        move(1)
        return true
      }
      if (event.key === 'ArrowUp') {
        move(-1)
        return true
      }
      if (event.key === 'Enter' && items[index]) {
        onPick(items[index])
        return true
      }
      return false
    },
  }))

  // E.g. a `/` inside a path matches nothing: show no panel, only tell screen readers.
  if (items.length === 0) {
    return (
      <p role="status" className="sr-only">
        {emptyText}
      </p>
    )
  }

  return (
    <div
      // Clicks and scrollbar drags must not take focus from the editor.
      onMouseDown={(event) => event.preventDefault()}
      className="fade-enter w-72 overflow-hidden rounded-xl border border-stone-200 bg-white py-1.5 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <ul
        ref={list}
        id={listboxId}
        role="listbox"
        aria-label={label}
        className="max-h-80 overflow-y-auto"
      >
        {items.map((item, itemIndex) => (
          <li
            key={item.id}
            id={optionId(item)}
            role="option"
            aria-selected={itemIndex === index}
            onClick={() => onPick(item)}
            // Real pointer movement only: WebKit sends a mousemove at the same spot after
            // the list scrolls, which must not move the keyboard highlight.
            onMouseMove={(event) => {
              const point = `${event.clientX},${event.clientY}`
              if (point === pointer.current) return
              pointer.current = point
              if (itemIndex !== index) setActive({ items, index: itemIndex })
            }}
            className={`mx-1.5 flex cursor-pointer items-center gap-2.5 rounded-lg border-l-2 px-2.5 py-1.5 transition-colors duration-[120ms] ${
              itemIndex === index
                ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                : 'border-transparent'
            }`}
          >
            {icon && (
              <span className="flex size-9 shrink-0 items-center justify-center rounded-md border border-stone-200 bg-white text-stone-600 dark:border-stone-700 dark:bg-stone-800 dark:text-stone-300">
                {icon(item)}
              </span>
            )}
            <span className="flex min-w-0 flex-col">
              <span className="truncate text-sm font-medium text-stone-800 dark:text-stone-100">
                {item.title}
              </span>
              <span className="truncate text-xs text-stone-500 dark:text-stone-400">
                {item.hint}
              </span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  )
})
