import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { errorMessage, forgetVault, listVaults } from '../vault.js'

// The list as last loaded, so it shows at its size; null until one loads.
let known = null

// The last list with `vault` marked open and first, until the list loads again.
function seed(vault) {
  if (!vault) return []
  const rest = (known ?? [])
    .filter((each) => each.root !== vault.root)
    .map((each) => ({ ...each, open: false }))
  return [{ root: vault.root, name: vault.name, open: true, unavailable: null }, ...rest]
}

// The vaults opened on this device (docs/03 §5), loaded while `listing`, with the open
// `vault` first until then. `problem` says why the list couldn't load or change; `liveRef`
// is false once the caller unmounted, so late answers change nothing.
export function useKnownVaults(vault, listing) {
  const [vaults, setVaults] = useState(() => seed(vault))
  const [problem, setProblem] = useState('')
  const live = useRef(false)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])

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
  useEffect(() => {
    if (listing) load()
  }, [listing, load])

  // Takes a vault off the list at once, putting it back if that fails.
  const forget = useCallback(
    async (gone) => {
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
    },
    [load],
  )

  return { vaults, problem, setProblem, load, forget, liveRef: live }
}

// The listed vaults: one click opens one, unavailable ones say why with only Remove.
// - `inert`: out of reach and dimmed, while something else is picked or opened.
// - `onOpen(vault)`, `onForget(vault)`: a row or its Remove was clicked.
// - `fallback`: takes focus when the last Remove goes.
export function VaultList({ vaults, inert, onOpen, onForget, fallback, className = '' }) {
  const list = useRef(null)
  const reasons = useId()

  // Focus moves to the next row's Remove, else the previous one, else `fallback`.
  const forget = (gone, button) => {
    const buttons = [...list.current.querySelectorAll('[data-forget]')]
    const at = buttons.indexOf(button)
    ;(buttons[at + 1] ?? buttons[at - 1] ?? fallback.current)?.focus()
    onForget(gone)
  }

  return (
    <ul
      ref={list}
      aria-label="Vaults on this device"
      inert={inert}
      className={`space-y-0.5 transition-opacity duration-[120ms] ${inert ? 'opacity-60' : ''} ${className}`}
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
              onClick={() => onOpen(each)}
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
