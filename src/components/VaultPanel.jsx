import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { networkSummary } from '../networkNotice.js'
import {
  chooseVaultFolder,
  errorMessage,
  forgetVault,
  listVaults,
  openChosenVault,
  openKnownVault,
} from '../vault.js'
import { usePopover } from './usePopover.js'

// The list as last loaded, so the panel opens at its size; null until one loads.
let known = null

// The last list with `vault` marked open and first, until the list loads again.
function seed(vault) {
  if (!vault) return []
  const rest = (known ?? [])
    .filter((each) => each.root !== vault.root)
    .map((each) => ({ ...each, open: false }))
  return [{ root: vault.root, name: vault.name, open: true, unavailable: null }, ...rest]
}

// The vaults opened on this device, switching to one, and choosing another folder to open
// (docs/03 §5).
// - `vault`: `{ root, name }` of the open vault; null when none could open.
// - `anchor`: viewport `{ left, top, bottom }` of the vault button; `opener` is the button.
// - `picking`: opens the folder picker straight away (the palette's Open vault folder…).
// - `onOpen(open)`: switches vaults with `open` (vault.js `openChosenVault`, or one opening
//   a listed vault); resolves once the new vault shows, rejecting with an error to show here.
// - `onCurrent()`: the open folder was picked, which keeps it as the user's choice.
// - `onClose()`: closes it; focus goes back to the vault button.
export function VaultPanel({ vault, anchor, opener, picking = false, onOpen, onCurrent, onClose }) {
  // 'idle' | 'checking' | 'confirm' | 'refused' | 'opening', with what each shows.
  const [step, setStep] = useState({ kind: picking ? 'checking' : 'idle' })
  const [vaults, setVaults] = useState(() => seed(vault))
  // Why the list couldn't load or change, or a listed vault couldn't open.
  const [problem, setProblem] = useState('')
  const panel = useRef(null)
  const addButton = useRef(null)
  const question = useId()
  const warning = useId()
  const reasons = useId()
  // A picker or open that ends after the panel closed changes nothing here.
  const live = useRef(false)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])
  const show = useCallback((next) => live.current && setStep(next), [])

  const load = useCallback(
    () =>
      listVaults().then(
        (list) => {
          known = list
          if (live.current) setVaults(list)
        },
        (error) => {
          // Only the open vault is known for sure.
          known = null
          if (!live.current) return
          setVaults((list) => list.filter((each) => each.open))
          setProblem(errorMessage(error))
        },
      ),
    [],
  )
  // With no vault open the panel only picks a folder, so it lists none.
  const listing = Boolean(vault)
  useEffect(() => {
    if (listing) load()
  }, [listing, load])

  // A click elsewhere closes it, unless a folder is being picked or opened; so does Esc.
  const opening = step.kind === 'opening'
  const busy = opening || step.kind === 'checking'
  usePopover(panel, { anchor, opener, onClose, holding: busy })

  // A picked folder that fails offers another pick; a listed one goes back to the list,
  // checked again, so it shows why with Remove.
  const open = useCallback(
    async (name, openNext = openChosenVault, listed = false) => {
      setProblem('')
      setStep({ kind: 'opening', name })
      try {
        await onOpen(openNext)
      } catch (error) {
        if (!listed) return show({ kind: 'refused', message: errorMessage(error) })
        if (!live.current) return
        setProblem(errorMessage(error))
        setStep({ kind: 'idle' })
        load()
      }
    },
    [onOpen, show, load],
  )

  // Takes a vault off the list at once; focus moves to the next row's Remove, else the
  // previous one, else Open another folder….
  const forget = async (gone, button) => {
    const buttons = [...panel.current.querySelectorAll('[data-forget]')]
    const at = buttons.indexOf(button)
    ;(buttons[at + 1] ?? buttons[at - 1] ?? addButton.current)?.focus()
    setProblem('')
    if (known) known = known.filter((each) => each.root !== gone.root)
    setVaults((list) => list.filter((each) => each.root !== gone.root))
    try {
      await forgetVault(gone.root)
    } catch (error) {
      if (!live.current) return
      setProblem(errorMessage(error))
      load()
    }
  }

  const choose = useCallback(async () => {
    setStep({ kind: 'checking' })
    let choice
    try {
      choice = await chooseVaultFolder()
    } catch (error) {
      return show({ kind: 'refused', message: errorMessage(error) })
    }
    if (!live.current) return
    // Cancelled: with no vault open, the idle panel would only repeat this, so it closes.
    if (!choice) return vault ? setStep({ kind: 'idle' }) : onClose()
    if (choice.status === 'refused') {
      return setStep({ kind: 'refused', message: errorMessage(choice) })
    }
    if (choice.status === 'current') {
      onCurrent?.()
      return setStep({ kind: 'idle', note: `“${choice.name}” is already open.` })
    }
    if (choice.status === 'confirm') return setStep({ kind: 'confirm', ...choice })
    return open(choice.name)
  }, [vault, onCurrent, onClose, open, show])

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
      aria-label="Vaults"
      aria-busy={busy}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || busy) return
        event.preventDefault()
        onClose()
      }}
      className="menu-enter fixed z-50 w-80 rounded-xl border border-stone-200 bg-white p-4 shadow-lg shadow-stone-900/10 outline-none dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      {/* Stays through every step, so the panel keeps its size; scrolls when long, so
          Open another folder… stays in view. */}
      {vaults.length > 0 && (
        <ul
          aria-label="Vaults on this device"
          inert={step.kind !== 'idle'}
          className={`-mx-2 mb-3 max-h-[min(60vh,24rem)] space-y-0.5 overflow-y-auto overscroll-contain transition-opacity duration-[120ms] ${step.kind === 'idle' ? '' : 'opacity-60'}`}
        >
          {vaults.map((each, at) => (
            <li key={each.root} className="flex items-start gap-1">
              {each.open || each.unavailable ? (
                <div aria-current={each.open || undefined} className={row}>
                  <VaultName vault={each} reasonId={`${reasons}-${at}`} />
                </div>
              ) : (
                <button
                  type="button"
                  className={`${row} transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800`}
                  onClick={() => open(each.name, () => openKnownVault(each.root), true)}
                >
                  <VaultName vault={each} />
                </button>
              )}
              {!each.open && (
                <button
                  type="button"
                  data-forget
                  aria-label={`Remove ${each.name} from the list`}
                  aria-describedby={each.unavailable ? `${reasons}-${at}` : undefined}
                  title="Remove from the list. The folder and its notes stay as they are."
                  className="mt-1 shrink-0 rounded px-1.5 py-0.5 text-stone-500 transition-colors duration-[120ms] hover:bg-stone-200/70 hover:text-stone-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-700 dark:hover:text-stone-100"
                  onClick={(event) => forget(each, event.currentTarget)}
                >
                  {each.unavailable ? 'Remove' : <span aria-hidden="true">×</span>}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {/* Always present, so a failure is read out. */}
      <p
        role="alert"
        className={problem ? 'mb-3 text-sm text-red-700 dark:text-red-300' : 'sr-only'}
      >
        {problem}
      </p>
      <div className="text-sm">
        {/* Always present, so what it says next is read out. */}
        <p
          role="status"
          className={step.note || opening ? 'mb-2 text-stone-600 dark:text-stone-300' : 'sr-only'}
        >
          {opening ? `Opening “${step.name}”…` : (step.note ?? '')}
        </p>
        {step.kind === 'idle' && (
          <button ref={addButton} type="button" className={primaryButton} onClick={choose}>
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
            {step.network && (
              <p id={warning} className="text-amber-800 dark:text-amber-300">
                {networkSummary(step.name)}
              </p>
            )}
            <div className="flex gap-2">
              {/* The answer the user came for has focus. */}
              <button
                type="button"
                autoFocus
                aria-describedby={step.network ? `${question} ${warning}` : question}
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

// A listed vault: its name, marked if open, its folder, and why it can't open, if it can't,
// with `reasonId` so Remove can be described by it.
function VaultName({ vault, reasonId }) {
  return (
    <>
      <span className="flex items-center gap-1.5 font-medium">
        <span className="truncate">{vault.name}</span>
        {vault.open && (
          <span className="text-xs font-normal text-indigo-600 dark:text-indigo-400">
            <span aria-hidden="true">✓</span> Open
          </span>
        )}
        {vault.unavailable && (
          <span className="text-xs font-normal text-stone-500 dark:text-stone-400">
            Unavailable
          </span>
        )}
      </span>
      <span className="mt-0.5 block text-xs break-all text-stone-500 dark:text-stone-400">
        {vault.root}
      </span>
      {vault.unavailable && (
        <span id={reasonId} className="mt-1 block text-xs text-stone-600 dark:text-stone-300">
          {vault.unavailable}
        </span>
      )}
    </>
  )
}

const row = 'block min-w-0 flex-1 rounded-md px-2 py-1.5 text-left text-sm'

export const primaryButton =
  'rounded-md bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400'
export const plainButton =
  'rounded-md border border-stone-200 px-3 py-1.5 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:border-stone-700 dark:hover:bg-stone-800'
