import { useCallback, useEffect, useState } from 'react'
import { App } from './App.jsx'
import { VaultFailed } from './components/VaultFailed.jsx'
import { vaultInfo } from './vault.js'

// The app for the open vault. A switch to another vault starts it afresh, already showing
// the new vault's pages and last note, so the change is one short fade. If no vault could
// open at launch, the window says why instead, until one does.
export function VaultSession() {
  // `generation` counts switches; `initial` is what `switchVault` loaded, null at launch;
  // `failed` the folder that couldn't open, while no vault is open; `known` once launch
  // has said which.
  const [session, setSession] = useState({
    generation: 0,
    vault: null,
    initial: null,
    failed: null,
    known: false,
  })

  useEffect(() => {
    let current = true
    vaultInfo().then(
      (info) =>
        current &&
        setSession((shown) =>
          info.status === 'failed'
            ? { ...shown, failed: info, known: true }
            : { ...shown, vault: info, known: true },
        ),
      // The sidebar shows the app's name instead; everything else works.
      () => current && setSession((shown) => ({ ...shown, known: true })),
    )
    return () => {
      current = false
    }
  }, [])

  const switched = useCallback(({ info, items, last }) => {
    setSession((shown) => ({
      generation: shown.generation + 1,
      vault: info,
      initial: { items, last },
      failed: null,
      known: true,
    }))
  }, [])

  // A local call, answered within a frame or two: nothing shows meanwhile rather than a
  // sidebar that would give way to the failure screen.
  if (!session.known) return null
  return (
    <>
      {session.failed ? (
        <VaultFailed failure={session.failed} onOpened={switched} />
      ) : (
        <App
          key={session.generation}
          vault={session.vault}
          initial={session.initial}
          onSwitched={switched}
        />
      )}
      <p role="status" className="sr-only">
        {session.generation > 0 && session.vault ? `Opened ${session.vault.name}` : ''}
      </p>
    </>
  )
}
