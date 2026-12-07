import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { isComposing } from '../../ui/keys.js'
import { placePopover } from '../../ui/placePopover.js'

// A few common picks; any emoji can be typed or pasted.
const SUGGESTED = [
  '📄', '📝', '📌', '📚', '💡', '🧠', '✅', '🎯',
  '🚀', '🔬', '🛠️', '📅', '💬', '❤️', '⭐', '🔥',
  '🌱', '🎨', '🎵', '🏠', '✈️', '💰', '📈', '🔒',
] // prettier-ignore
// Matches the vault's limit: room for the longest emoji sequences.
const MAX_ICON_CHARS = 16

// The typed text as an icon, or null when it is blank or too long for one.
export function typedIcon(text) {
  const icon = text.trim()
  return icon && [...icon].length <= MAX_ICON_CHARS ? icon : null
}

// Picks a page icon (docs/01 §2, `icon`): suggestions, a field for any emoji, and Remove.
// - `trigger`: the button that opened it, which toggles it and gets focus back on Escape.
// - `icon`: the current icon, or null.
// - `onPick(icon)`: a new icon, or null to remove it; `onClose()` without a change.
export function IconPicker({ trigger, icon, onPick, onClose }) {
  const [draft, setDraft] = useState('')
  const box = useRef(null)
  const typed = typedIcon(draft)

  useLayoutEffect(() => placePopover(box.current, trigger.getBoundingClientRect()), [trigger])

  // A click elsewhere closes it; the trigger's own click does that itself.
  useEffect(() => {
    const outside = (event) => {
      const inside = [box.current, trigger].some((element) => element?.contains(event.target))
      if (!inside) onClose()
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [trigger, onClose])

  const onKeyDown = (event) => {
    if (isComposing(event) || event.key !== 'Escape') return
    event.preventDefault()
    onClose()
    trigger.focus()
  }

  return (
    <div
      ref={box}
      role="dialog"
      aria-label="Page icon"
      onKeyDown={onKeyDown}
      // Tabbing out of the picker closes it.
      onBlur={(event) => {
        if (event.relatedTarget && !box.current.contains(event.relatedTarget)) onClose()
      }}
      className="menu-enter fixed z-50 w-72 rounded-xl border border-stone-200 bg-white p-2 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <form
        className="flex gap-1.5"
        onSubmit={(event) => {
          event.preventDefault()
          if (typed) onPick(typed)
        }}
      >
        <input
          autoFocus
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          placeholder="Any emoji"
          aria-label="Icon"
          className="min-w-0 flex-1 rounded-md border border-stone-200 bg-transparent px-2.5 py-1.5 text-sm outline-none placeholder:text-stone-400 focus-visible:border-indigo-300 dark:border-stone-700 dark:focus-visible:border-indigo-700"
        />
        <button
          type="submit"
          disabled={!typed}
          className="rounded-md px-2.5 text-sm font-medium text-indigo-700 transition-colors duration-[120ms] hover:bg-indigo-50 disabled:text-stone-400 disabled:hover:bg-transparent dark:text-indigo-300 dark:hover:bg-indigo-950 dark:disabled:text-stone-500"
        >
          Use
        </button>
      </form>
      <div role="group" aria-label="Suggested icons" className="mt-2 grid grid-cols-8 gap-0.5">
        {SUGGESTED.map((emoji) => (
          <button
            key={emoji}
            type="button"
            onClick={() => onPick(emoji)}
            aria-pressed={emoji === icon}
            className="flex h-8 items-center justify-center rounded-md text-lg transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 aria-pressed:bg-stone-200 dark:hover:bg-stone-800 dark:aria-pressed:bg-stone-700"
          >
            {emoji}
          </button>
        ))}
      </div>
      {icon && (
        <button
          type="button"
          onClick={() => onPick(null)}
          className="mt-2 w-full rounded-md px-2 py-1.5 text-left text-sm text-stone-600 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-300 dark:hover:bg-stone-800"
        >
          Remove icon
        </button>
      )}
    </div>
  )
}
