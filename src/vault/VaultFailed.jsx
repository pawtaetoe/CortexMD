import { useId, useRef, useState } from 'react'
import { noteToReopen } from '../pages/lastNote.js'
import { isMobile } from '../ui/compact.js'
import {
  errorMessage,
  listNotes,
  openKnownVault,
  readNote,
  reopenVault,
  showUnavailableFolder,
} from './vault.js'
import { switchVault } from './vaultSwitch.js'
import { VaultList, useKnownVaults } from './VaultList.jsx'
import { VaultPanel, plainButton, primaryButton } from './VaultPanel.jsx'

// The whole window when no vault could open at launch (docs/03 §5): which folder, why, and
// ways out, with the other vaults opened before. Nothing else shows, as there are no notes.
// - `failure`: `{ root, name, reason, missing }` as vault.js `vaultInfo` gives it.
// - `onOpened(result)`: a vault opened, with `switchVault`'s result.
export function VaultFailed({ failure, onOpened }) {
  // What is opening, `{ name, retry }`, `{}` from the picker (it says so itself), or null;
  // `message` says why it or the file manager failed.
  const [opening, setOpening] = useState(null)
  const [message, setMessage] = useState('')
  // The folder picker, from Choose another folder: `{ anchor, opener }` while open.
  const [picker, setPicker] = useState(null)
  // list_vaults leaves out the failed folder, which has its own Try again.
  const { vaults, problem, setProblem, load, forget } = useKnownVaults(null, true)
  const heading = useId()
  const why = useId()
  const retryButton = useRef(null)

  // Opens the vault `openNext` opens as `next`; nothing is open here, so nothing needs
  // saving first.
  const open = async (next, openNext) => {
    setOpening(next)
    const steps = { flushOpen: async () => {}, open: openNext, listNotes, readNote, noteToReopen }
    try {
      onOpened(await switchVault(steps))
    } catch (error) {
      setOpening(null)
      throw error
    }
  }

  // Opens `next` (`{ name, retry }`) with `openNext`, saying why if it fails.
  const attempt = async (next, openNext) => {
    if (opening) return
    setMessage('')
    setProblem('')
    try {
      await open(next, openNext)
    } catch (error) {
      setMessage(errorMessage(error))
      // A listed vault that failed shows as unavailable once the list loads again.
      if (!next.retry) load()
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

  const said = message || problem
  // The card's top stays put, so the list loading late grows it downward.
  return (
    <main className="view-enter grid h-full content-start justify-items-center overflow-y-auto pt-[15vh] bg-stone-50 px-6 pb-10 text-stone-800 dark:bg-stone-900 dark:text-stone-200">
      <section
        aria-labelledby={heading}
        aria-describedby={why}
        aria-busy={Boolean(opening)}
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
          className={said ? 'mt-3 text-sm text-red-700 dark:text-red-300' : 'sr-only'}
        >
          {said}
        </p>
        <p role="status" className={opening?.retry === false ? 'mt-3 text-sm' : 'sr-only'}>
          {opening?.retry === false ? `Opening “${opening.name}”…` : ''}
        </p>
        <div className="mt-6 flex flex-wrap gap-2">
          <button
            ref={retryButton}
            type="button"
            autoFocus
            aria-disabled={Boolean(opening)}
            className={primaryButton}
            onClick={() => attempt({ name: failure.name, retry: true }, reopenVault)}
          >
            {opening?.retry ? 'Opening…' : 'Try again'}
          </button>
          {/* A phone's vault is the app's own folder, which no picker or file manager shows. */}
          {!isMobile && (
            <button
              type="button"
              aria-haspopup="dialog"
              aria-expanded={Boolean(picker)}
              className={plainButton}
              onClick={choose}
            >
              Choose another folder…
            </button>
          )}
          {!failure.missing && !isMobile && (
            <button type="button" className={plainButton} onClick={reveal}>
              Show in file manager
            </button>
          )}
        </div>
        {vaults.length > 0 && (
          <div className="mt-6 border-t border-stone-200 pt-4 dark:border-stone-700">
            <h2 className="mb-2 text-sm font-medium">Vaults you opened before</h2>
            <VaultList
              vaults={vaults}
              inert={Boolean(opening)}
              onOpen={(each) =>
                attempt({ name: each.name, retry: false }, () => openKnownVault(each.root))
              }
              onForget={(gone) => {
                // An older failure would hide why the Remove failed, if it does.
                setMessage('')
                forget(gone)
              }}
              fallback={retryButton}
              className="-mx-2"
            />
          </div>
        )}
      </section>
      {picker && (
        <VaultPanel
          vault={null}
          anchor={picker.anchor}
          opener={picker.opener}
          picking
          onOpen={(openNext) => open({}, openNext)}
          onClose={() => {
            picker.opener.focus()
            setPicker(null)
          }}
        />
      )}
    </main>
  )
}
