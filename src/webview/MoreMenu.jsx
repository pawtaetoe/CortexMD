import { useCallback, useState } from 'react'
import { BlockMenu } from '../editor/components/BlockMenu.jsx'
import { QUIET_BUTTON } from './styles.js'

// A "More" button whose menu holds actions a narrow bar has no room for.
// - `items`: `{ id, label }`; `onRun(id)` runs one, after focus is back on the button.
// - `label`: the menu's name for screen readers.
export function MoreMenu({ items, onRun, label, className = '' }) {
  const [opener, setOpener] = useState(null)
  const [anchor, setAnchor] = useState(null)

  const close = useCallback(
    (returnFocus) => {
      setAnchor(null)
      if (returnFocus) opener?.focus()
    },
    [opener],
  )

  return (
    <>
      <button
        ref={setOpener}
        type="button"
        aria-haspopup="menu"
        aria-expanded={anchor !== null}
        onClick={() => (anchor ? close(false) : setAnchor(opener.getBoundingClientRect()))}
        className={`${QUIET_BUTTON} shrink-0 ${className}`}
      >
        More <span aria-hidden="true">▾</span>
      </button>
      {anchor && (
        <BlockMenu
          groups={[{ items }]}
          anchor={anchor}
          opener={opener}
          label={label}
          onRun={(id) => {
            // Focus first, so a dialog the action opens returns it here.
            close(true)
            onRun(id)
          }}
          onClose={close}
        />
      )}
    </>
  )
}
