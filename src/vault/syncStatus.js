import { useEffect, useState } from 'react'
import { onSyncStatus, serverStatus } from './vault.js'

// The Server side's sync status as the window shows it (docs/03 §4), from vault.js
// `serverStatus` and the `onSyncStatus` updates.

const SYNCED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// "Last synced …", or that it hasn't yet.
export function lastSyncedText(status) {
  if (status?.lastSynced) return `Last synced ${SYNCED.format(new Date(status.lastSynced * 1000))}`
  return 'Not synced yet'
}

// What the Server heading's indicator shows: `{ kind, label }`, `kind` 'syncing', 'offline',
// 'attention' (the user has something to do) or 'synced'; null when there is nothing to say.
export function syncView(status) {
  if (!status) return null
  if (status.state === 'syncing') return { kind: 'syncing', label: 'Syncing…' }
  if (status.state === 'updateRequired') {
    return { kind: 'attention', label: 'Update CortexMD to keep syncing' }
  }
  if (status.reach === 'refused') {
    return {
      kind: 'attention',
      label: 'The server no longer accepts this device. Pair it again in Settings.',
    }
  }
  if (status.state === 'failed') {
    return { kind: 'attention', label: 'Couldn’t sync. CortexMD tries again on the next change.' }
  }
  if (status.reach === 'offline') {
    return {
      kind: 'offline',
      label: `Offline. Server pages stay editable and sync when the server is back. ${lastSyncedText(status)}.`,
    }
  }
  if (status.lastSynced) return { kind: 'synced', label: lastSyncedText(status) }
  return null
}

// Sync's status while `active` (the Server side is open), kept current; null until known
// and while inactive.
export function useSyncStatus(active) {
  const [status, setStatus] = useState(null)
  useEffect(() => {
    if (!active) return
    let current = true
    // An update heard first is newer than the answer to the first ask.
    let heard = false
    const stop = onSyncStatus((next) => {
      heard = true
      if (current) setStatus(next)
    })
    serverStatus().then(
      (first) => current && !heard && setStatus(first),
      () => {},
    )
    return () => {
      current = false
      stop.then((unlisten) => unlisten())
    }
  }, [active])
  return active ? status : null
}
