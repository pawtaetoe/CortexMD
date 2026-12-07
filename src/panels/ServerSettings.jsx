import { useCallback, useEffect, useState } from 'react'
import {
  errorMessage,
  onSyncStatus,
  pairServer,
  serverInfo,
  serverStatus,
  setServer,
  syncNow,
} from '../vault/vault.js'
import { lastSyncedText, syncView } from '../vault/syncStatus.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'
import { SWITCH, field, smallButton } from './settingsControls.js'

// Settings → Server (docs/03 §4): the switch, the server's address, pairing this device with
// a code from `cortex-server pair`, whether the server answers, and Sync now.
// - `onChange(info)`: the server was turned on or off or paired, as vault.js `serverInfo`
//   gives it, so the sidebar can show or hide the Server side.
export function ServerSettings({ onChange }) {
  // `{ info, status }` as serverInfo and serverStatus give them, or `{ error }`; null until
  // loaded.
  const [loaded, setLoaded] = useState(null)
  // The address, code and device name as typed; null shows the saved address.
  const [typedUrl, setTypedUrl] = useState(null)
  const [code, setCode] = useState('')
  const [deviceName, setDeviceName] = useState('')
  const [busy, setBusy] = useState(false)
  // `{ kind: 'done' | 'error', text }` after an action.
  const [note, setNote] = useState(null)

  const load = useCallback(async () => setLoaded(await fetchServer()), [])
  useEffect(() => {
    let current = true
    fetchServer().then((found) => current && setLoaded(found))
    // Sync's own news (syncing, offline, refused) shows as it happens.
    const stop = onSyncStatus(
      (status) => current && setLoaded((shown) => (shown?.info ? { ...shown, status } : shown)),
    )
    return () => {
      current = false
      stop.then((unlisten) => unlisten())
    }
  }, [])

  // Runs one change at a time; `done` says what happened, in the note under the controls.
  const run = async (action, done) => {
    if (busy) return
    setBusy(true)
    setNote(null)
    try {
      const info = await action()
      const status = await serverStatus().catch(() => null)
      setLoaded({ info, status })
      setTypedUrl(null)
      onChange?.(info)
      if (done) setNote({ kind: 'done', text: done })
    } catch (error) {
      setNote({ kind: 'error', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  if (loaded?.error) {
    return (
      <Section>
        <div role="alert" className="space-y-2 text-xs">
          <p>Couldn’t read the server settings. {loaded.error}</p>
          <button type="button" className={smallButton} onClick={load}>
            Retry
          </button>
        </div>
      </Section>
    )
  }
  if (!loaded) {
    return (
      <Section>
        {/* Space kept for the controls, so the panel doesn't grow when they load. */}
        <div className="h-24" />
      </Section>
    )
  }

  const { info, status } = loaded
  const url = typedUrl ?? info.url ?? ''
  const urlChanged = url.trim() !== (info.url ?? '')
  const paired = Boolean(info.deviceId)
  const refused = status?.reach === 'refused'
  const toggle = (id) => {
    const on = id === 'on'
    if (on !== info.enabled) run(() => setServer(on, url.trim() || null))
  }
  const saveUrl = (event) => {
    event.preventDefault()
    if (urlChanged) run(() => setServer(info.enabled, url.trim() || null), 'Saved the address.')
  }
  const pair = (event) => {
    event.preventDefault()
    run(async () => {
      const next = await pairServer(code, deviceName)
      setCode('')
      return next
    }, 'Paired. Server pages show in the sidebar.')
  }
  const sync = () =>
    run(async () => {
      await syncNow()
      return info
    })

  return (
    <Section>
      <SegmentedControl
        label="Server"
        options={SWITCH}
        value={info.enabled ? 'on' : 'off'}
        onChange={toggle}
      />
      <form onSubmit={saveUrl} className="flex items-end gap-2">
        <label className="min-w-0 flex-1 space-y-1 text-xs text-stone-600 dark:text-stone-300">
          <span className="block">Address</span>
          <input
            type="url"
            value={url}
            placeholder="https://notes.example.com"
            onChange={(event) => setTypedUrl(event.target.value)}
            className={field}
          />
        </label>
        <button type="submit" disabled={busy || !urlChanged} className={smallButton}>
          Save
        </button>
      </form>
      {info.enabled && info.url && (!paired || refused) && (
        <form onSubmit={pair} className="space-y-2">
          <p className="text-xs text-stone-500 dark:text-stone-400">
            On the server, run <code>cortex-server pair</code> with your user name, then enter the
            code it prints.
          </p>
          <label className="block space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">Pairing code</span>
            <input
              type="text"
              autoComplete="off"
              spellCheck={false}
              value={code}
              onChange={(event) => setCode(event.target.value)}
              className={field}
            />
          </label>
          <label className="block space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">This device’s name</span>
            <input
              type="text"
              value={deviceName}
              placeholder="Laptop"
              onChange={(event) => setDeviceName(event.target.value)}
              className={field}
            />
          </label>
          <button
            type="submit"
            disabled={busy || !code.trim() || !deviceName.trim()}
            className={smallButton}
          >
            {busy ? 'Pairing…' : 'Pair'}
          </button>
        </form>
      )}
      {info.enabled && paired && (
        <>
          <p role="status" className="flex items-center gap-1.5 text-xs">
            <span
              aria-hidden="true"
              className={`size-1.5 shrink-0 rounded-full ${dotTone(status)}`}
            />
            <span className="text-stone-600 dark:text-stone-300">{statusText(info, status)}</span>
          </p>
          <div className="flex items-center gap-2">
            <button type="button" disabled={busy} onClick={sync} className={smallButton}>
              Sync now
            </button>
            <span className="text-xs text-stone-500 dark:text-stone-400">
              {status?.state === 'syncing' ? 'Syncing…' : lastSyncedText(status)}
            </span>
          </div>
        </>
      )}
      {paired && !info.tokenSaved && (
        <p className="text-xs text-amber-800 dark:text-amber-300">
          This system has no credential store, so this device must pair again each time CortexMD
          starts.
        </p>
      )}
      {/* Always there, so a note coming or going never shifts the panel. */}
      <p
        aria-live="polite"
        className={`min-h-4 text-xs ${note?.kind === 'error' ? 'text-red-700 dark:text-red-300' : 'text-stone-500 dark:text-stone-400'}`}
      >
        {note?.text}
      </p>
    </Section>
  )
}

function Section({ children }) {
  return (
    <section
      aria-labelledby="server-heading"
      className="mt-4 space-y-2 border-t border-stone-200 pt-3 dark:border-stone-700"
    >
      <h2 id="server-heading" className="text-sm text-stone-600 dark:text-stone-300">
        Server
      </h2>
      <p className="text-xs text-stone-500 dark:text-stone-400">
        Keeps a Server side beside your Local pages, shared through your own CortexMD server.
      </p>
      {children}
    </section>
  )
}

// The server's settings and status as section state; never rejects.
const fetchServer = () =>
  serverInfo().then(
    async (info) => ({ info, status: await serverStatus().catch(() => null) }),
    (error) => ({ error: errorMessage(error) }),
  )

function statusText(info, status) {
  // Something to do first: update CortexMD, or try again after a failure.
  if (status?.state === 'updateRequired' || status?.state === 'failed') {
    return syncView(status).label
  }
  switch (status?.reach) {
    case 'online':
      return `Connected as ${info.user}`
    case 'refused':
      return 'The server no longer accepts this device. Pair it again.'
    default:
      return 'Offline. Server pages stay readable and editable here.'
  }
}

// The status dot: green while syncing works, amber when the user must act.
function dotTone(status) {
  if (status?.state === 'updateRequired' || status?.state === 'failed') return DOT.refused
  return DOT[status?.reach] ?? DOT.offline
}

const DOT = {
  online: 'bg-emerald-500',
  refused: 'bg-amber-500',
  offline: 'bg-stone-400',
}
