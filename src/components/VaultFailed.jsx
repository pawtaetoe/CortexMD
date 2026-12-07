import { useId, useRef, useState } from 'react'
import { noteToReopen } from '../lastNote.js'
import { errorMessage, listNotes, readNote, reopenVault, showUnavailableFolder } from '../vault.js'
import { switchVault } from '../vaultSwitch.js'
import { VaultPanel, plainButton, primaryButton } from './VaultPanel.jsx'

// The whole window when no vault could open at launch (docs/03 §5): which folder, why, and
// ways out. Nothing else shows, as there are no notes to show.
// - `failure`: `{ root, name, reason, missing }` as vault.js `vaultInfo` gives it.
// - `onOpened(result)`: a vault opened, with `switchVault`'s result.
export function VaultFailed({ failure, onOpened }) {
  // While Try again runs; `message` says why it or the file manager failed.
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  // The folder picker, from Choose another folder: `{ anchor, opener }` while open.
  const [picker, setPicker] = useState(null)
  const heading = useId()
  const why = useId()
  const retryButton = useRef(null)

  // Opens the vault `openNext` opens; nothing is open here, so nothing needs saving first.
  const open = async (openNext) => {
    const steps = { flushOpen: async () => {}, open: openNext, listNotes, readNote, noteToReopen }
    onOpened(await switchVault(steps))
  }

  const retry = async () => {
    if (busy) return
    setBusy(true)
    setMessage('')
    try {
      await open(reopenVault)
    } catch (error) {
      setMessage(errorMessage(error))
      setBusy(false)
      // The window took no focus while opening; it comes back once it does.
      requestAnimationFrame(() => retryButton.current?.focus())
    }
  }

  const choose = (event) => {
    const opener = event.currentTarget
    const { left, top, bottom } = opener.getBoundingClientRect()
    setPicker((current) => (current ? null : { opener, anchor: { left, top, bottom } }))
  }

  const reveal = () => {
    setMessage('')
    showUnavailableFolder().catch((error) => setMessage(errorMessage(error)))
  }

  return (
    <main className="view-enter grid h-full place-items-center overflow-y-auto bg-stone-50 px-6 py-10 text-stone-800 dark:bg-stone-900 dark:text-stone-200">
      <section
        aria-labelledby={heading}
        aria-describedby={why}
        aria-busy={busy}
        className="w-full max-w-lg rounded-xl border border-stone-200 bg-white p-6 shadow-sm shadow-stone-900/5 dark:border-stone-700 dark:bg-stone-950 dark:shadow-black/30"
      >
        <h1 id={heading} className="text-lg font-semibold break-words">
          Couldn’t open “{failure.name}”
        </h1>
        <p className="mt-1 text-sm break-all text-stone-500 dark:text-stone-400">{failure.root}</p>
        <p id={why} className="mt-4 leading-relaxed">
          {failure.reason}
        </p>
        {/* Always present, so what it says next is read out. */}
        <p
          role="alert"
          className={message ? 'mt-3 text-sm text-red-700 dark:text-red-300' : 'sr-only'}
        >
          {message}
        </p>
        <div className="mt-6 flex flex-wrap gap-2">
          <button
            ref={retryButton}
            type="button"
            autoFocus
            aria-disabled={busy}
            className={primaryButton}
            onClick={retry}
          >
            {busy ? 'Opening…' : 'Try again'}
          </button>
          <button
            type="button"
            aria-haspopup="dialog"
            aria-expanded={Boolean(picker)}
            className={plainButton}
            onClick={choose}
          >
            Choose another folder…
          </button>
          {!failure.missing && (
            <button type="button" className={plainButton} onClick={reveal}>
              Show in file manager
            </button>
          )}
        </div>
      </section>
      {picker && (
        <VaultPanel
          vault={null}
          anchor={picker.anchor}
          opener={picker.opener}
          picking
          onOpen={open}
          onClose={() => {
            picker.opener.focus()
            setPicker(null)
          }}
        />
      )}
    </main>
  )
}
