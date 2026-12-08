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
import { readJoinLink, signIn } from '../server/account.js'
import { JoinSheet } from '../server/JoinSheet.jsx'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'
import { SettingsSection } from './SettingsSection.jsx'
import { SWITCH, field, smallButton } from './settingsControls.js'

// Settings → Server (docs/03 §4): the switch, the server's address (or a pasted invite link,
// which opens the Join sheet), pairing this device with a code from `cortex-server pair` or
// a sign-in email, whether the server answers, and Sync now.
// - `onChange(info)`: the server was turned on or off or paired, as vault.js `serverInfo`
//   gives it, so the sidebar can show or hide the Server side.
// - `onInfo(info)`: the settings shown, each time they are read or change.
export function ServerSettings({ onChange, onInfo }) {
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
  // A pasted invite link being confirmed, as `readJoinLink` gives it.
  const [joining, setJoining] = useState(null)
  // The sign-in email form: closed (null), or the address as typed.
  const [email, setEmail] = useState(null)
  // The address of a server that said it can't send email, so Sign in hides for it.
  const [noEmail, setNoEmail] = useState(null)

  const info = loaded?.info
  useEffect(() => {
    if (info) onInfo?.(info)
  }, [info, onInfo])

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

  const { status } = loaded
  const url = typedUrl ?? info.url ?? ''
  const urlChanged = url.trim() !== (info.url ?? '')
  // An invite or sign-in link pasted where the address goes.
  const pastedLink = url.trim().toLowerCase().startsWith('cortexmd:')
  const paired = Boolean(info.deviceId)
  const refused = status?.reach === 'refused'
  const unpaired = info.enabled && info.url && (!paired || refused)
  const toggle = (id) => {
    const on = id === 'on'
    if (on !== info.enabled && !pastedLink) run(() => setServer(on, url.trim() || null))
  }
  const saveUrl = async (event) => {
    event.preventDefault()
    if (pastedLink) {
      setNote(null)
      try {
        setJoining(await readJoinLink(url))
      } catch (error) {
        setNote({ kind: 'error', text: errorMessage(error) })
      }
    } else if (urlChanged) {
      run(() => setServer(info.enabled, url.trim() || null), 'Saved the address.')
    }
  }
  const joined = async (next) => {
    const host = joining.host
    setLoaded({ info: next, status: await serverStatus().catch(() => null) })
    setTypedUrl(null)
    onChange?.(next)
    setNote({ kind: 'done', text: `Joined ${host}. Its pages show under Server.` })
  }
  const sendSignIn = (event) => {
    event.preventDefault()
    if (busy) return
    setBusy(true)
    setNote(null)
    signIn(info.url, email)
      .then(
        () => {
          setEmail(null)
          setNote({
            kind: 'done',
            text: 'Check your email for a sign-in link. It works for 15 minutes.',
          })
        },
        (error) => {
          if (error?.code === 'POLICY_DENIED') {
            setNoEmail(info.url)
            setEmail(null)
          }
          setNote({ kind: 'error', text: errorMessage(error) })
        },
      )
      .finally(() => setBusy(false))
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
            aria-describedby="server-address-hint"
            onChange={(event) => setTypedUrl(event.target.value)}
            className={field}
          />
        </label>
        <button type="submit" disabled={busy || !urlChanged} className={smallButton}>
          {pastedLink ? 'Join…' : 'Save'}
        </button>
      </form>
      <p id="server-address-hint" className="text-xs text-stone-500 dark:text-stone-400">
        Got an invite link? Paste it here to join that server.
      </p>
      {unpaired && (
        <form onSubmit={pair} className="space-y-2">
          <p className="text-xs text-stone-500 dark:text-stone-400">
            On the server, run <code>cortex-server pair</code> with your user name, then enter the
            code it prints. Or add this device from Settings → Devices on one already paired.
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
      {unpaired && noEmail !== info.url && email === null && (
        <button type="button" disabled={busy} onClick={() => setEmail('')} className={smallButton}>
          Sign in with email
        </button>
      )}
      {unpaired && noEmail !== info.url && email !== null && (
        <form onSubmit={sendSignIn} className="space-y-2">
          <label className="block space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">Your email on this server</span>
            <input
              type="email"
              autoComplete="email"
              autoFocus
              value={email}
              onChange={(event) => setEmail(event.target.value)}
              className={field}
            />
          </label>
          <div className="flex gap-2">
            <button type="submit" disabled={busy || !email.trim()} className={smallButton}>
              {busy ? 'Sending…' : 'Send sign-in link'}
            </button>
            <button type="button" onClick={() => setEmail(null)} className={smallButton}>
              Cancel
            </button>
          </div>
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
      {joining && (
        <JoinSheet
          link={joining}
          current={info}
          onJoined={joined}
          onClose={() => setJoining(null)}
        />
      )}
    </Section>
  )
}

function Section({ children }) {
  return (
    <SettingsSection
      id="server-heading"
      title="Server"
      description="Keeps a Server side beside your Local pages, shared through your own CortexMD server."
    >
      {children}
    </SettingsSection>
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
