import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { chooseVaultFolder, errorMessage, openChosenVault } from '../vault.js'
import { placePopover } from './placePopover.js'

// The open vault's folder, and choosing another one to open instead (docs/03 §5).
// - `vault`: `{ root, name }` of the open vault.
// - `anchor`: viewport `{ left, top, bottom }` of the vault button; `opener` is the button.
// - `picking`: opens the folder picker straight away (the palette's Open vault folder…).
// - `onOpen(open)`: switches vaults with `open` (vault.js `openChosenVault`); resolves once
//   the new vault shows, rejecting with an error to show here.
// - `onCurrent()`: the open folder was picked, which keeps it as the user's choice.
// - `onClose()`: closes it; focus goes back to the vault button.
export function VaultPanel({ vault, anchor, opener, picking = false, onOpen, onCurrent, onClose }) {
  // 'idle' | 'checking' | 'confirm' | 'refused' | 'opening', with what each shows.
  const [step, setStep] = useState({ kind: picking ? 'checking' : 'idle' })
  const panel = useRef(null)
  const question = useId()
  // A picker or open that ends after the panel closed changes nothing here.
  const live = useRef(false)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])
  const show = useCallback((next) => live.current && setStep(next), [])

  useLayoutEffect(() => placePopover(panel.current, anchor), [anchor, step])
  useEffect(() => panel.current?.focus(), [])
  // Focus that fell to the page, as its button went or was disabled, comes back here.
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body
    if (lost) panel.current?.focus()
  }, [step])

  // A click elsewhere closes it, unless a folder is being picked or opened; so does Esc.
  const opening = step.kind === 'opening'
  const busy = opening || step.kind === 'checking'
  useEffect(() => {
    if (busy) return undefined
    const outside = (event) => {
      const target = event.target
      const inside = panel.current?.contains(target) || opener?.contains(target)
      if (target instanceof Node && inside) return
      onClose()
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [onClose, opener, busy])

  const open = useCallback(
    async (name) => {
      setStep({ kind: 'opening', name })
      try {
        await onOpen(openChosenVault)
      } catch (error) {
        show({ kind: 'refused', message: errorMessage(error) })
      }
    },
    [onOpen, show],
  )

  const choose = useCallback(async () => {
    setStep({ kind: 'checking' })
    let choice
    try {
      choice = await chooseVaultFolder()
    } catch (error) {
      return show({ kind: 'refused', message: errorMessage(error) })
    }
    if (!live.current) return
    if (!choice) return setStep({ kind: 'idle' })
    if (choice.status === 'refused') return setStep({ kind: 'refused', message: choice.message })
    if (choice.status === 'current') {
      onCurrent?.()
      return setStep({ kind: 'idle', note: `“${choice.name}” is already open.` })
    }
    if (choice.status === 'confirm') return setStep({ kind: 'confirm', ...choice })
    return open(choice.name)
  }, [onCurrent, open, show])

  // The palette asked for the picker; it opens once.
  const started = useRef(false)
  useEffect(() => {
    if (!picking || started.current) return
    started.current = true
    choose()
  }, [picking, choose])

  return (
    <div
      ref={panel}
      role="dialog"
      aria-label="Vault folder"
      aria-busy={busy}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || busy) return
        event.preventDefault()
        onClose()
      }}
      className="menu-enter fixed z-50 w-80 rounded-xl border border-stone-200 bg-white p-4 shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <p className="truncate text-sm font-semibold">{vault?.name}</p>
      <p className="mt-0.5 text-xs break-all text-stone-500 dark:text-stone-400">{vault?.root}</p>
      <div className="mt-3 text-sm">
        {/* Always present, so what it says next is read out. */}
        <p
          role="status"
          className={step.note || opening ? 'mb-2 text-stone-600 dark:text-stone-300' : 'sr-only'}
        >
          {opening ? `Opening “${step.name}”…` : (step.note ?? '')}
        </p>
        {step.kind === 'idle' && (
          <button type="button" className={primaryButton} onClick={choose}>
            Open another folder…
          </button>
        )}
        {step.kind === 'checking' && (
          <p className="text-stone-500 dark:text-stone-400">
            Choose a folder in the window that opened…
          </p>
        )}
        {step.kind === 'confirm' && (
          <div className="space-y-3">
            <p id={question}>
              Use “{step.name}” as your vault? CortexMD will show its {step.notes}
              {step.more ? '+' : ''} Markdown {step.notes === 1 && !step.more ? 'file' : 'files'} as
              pages and keep their history in a hidden .cortex folder inside it.
            </p>
            <div className="flex gap-2">
              {/* The answer the user came for has focus. */}
              <button
                type="button"
                autoFocus
                aria-describedby={question}
                className={primaryButton}
                onClick={() => open(step.name)}
              >
                Use this folder
              </button>
              <button
                type="button"
                className={plainButton}
                onClick={() => setStep({ kind: 'idle' })}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {step.kind === 'refused' && (
          <div className="space-y-3">
            <p role="alert" className="text-red-700 dark:text-red-300">
              {step.message}
            </p>
            <div className="flex gap-2">
              <button type="button" className={primaryButton} onClick={choose}>
                Choose another folder…
              </button>
              <button type="button" className={plainButton} onClick={onClose}>
                Cancel
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

const primaryButton =
  'rounded-md bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400'
const plainButton =
  'rounded-md border border-stone-200 px-3 py-1.5 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:border-stone-700 dark:hover:bg-stone-800'
