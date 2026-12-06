import { useCallback, useEffect, useState } from 'react'
import { App } from './App.jsx'
import { vaultInfo } from './vault.js'

// The app for the open vault. A switch to another vault starts it afresh, already showing
// the new vault's pages and last note, so the change is one short fade.
export function VaultSession() {
  // `generation` counts switches; `initial` is what `switchVault` loaded, null at launch.
  const [session, setSession] = useState({ generation: 0, vault: null, initial: null })

  useEffect(() => {
    let current = true
    vaultInfo().then(
      (vault) => current && setSession((shown) => ({ ...shown, vault })),
      // The sidebar shows the app's name instead; everything else works.
      () => {},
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
    }))
  }, [])

  return (
    <>
      <App
        key={session.generation}
        vault={session.vault}
        initial={session.initial}
        onSwitched={switched}
      />
      <p role="status" className="sr-only">
        {session.generation > 0 && session.vault ? `Opened ${session.vault.name}` : ''}
      </p>
    </>
  )
}
