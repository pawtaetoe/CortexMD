import { useCallback, useEffect, useState } from 'react'
import { copyText } from '../ui/clipboard.js'
import {
  agentAccessInfo,
  agentMcpConfig,
  errorMessage,
  newAgentToken,
  setAgentAccess,
  setAgentPort,
} from '../vault/vault.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'

const MIN_PORT = 1024
const MAX_PORT = 65535
const SWITCH = [
  { id: 'on', label: 'On' },
  { id: 'off', label: 'Off' },
]

// Settings → Agent access: the local MCP endpoint agents on this device use (docs/02 §6),
// its switch, port and status, the client config to copy, and a new token.
export function AgentAccessSettings() {
  // `{ info }` as agentAccessInfo gives it, or `{ error }`; null until loaded.
  const [loaded, setLoaded] = useState(null)
  // The port as typed; null shows the endpoint's own.
  const [typed, setTyped] = useState(null)
  const [busy, setBusy] = useState(false)
  // `{ kind: 'done' | 'error', text }` after an action.
  const [note, setNote] = useState(null)

  const load = useCallback(async () => setLoaded(await fetchInfo()), [])
  useEffect(() => {
    let current = true
    fetchInfo().then((found) => current && setLoaded(found))
    return () => {
      current = false
    }
  }, [])

  // Runs one change at a time; `done` says what happened, in the note under the controls.
  const run = async (action, done) => {
    if (busy) return
    setBusy(true)
    setNote(null)
    try {
      const info = await action()
      if (info) {
        setLoaded({ info })
        setTyped(null)
      }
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
          <p>Couldn’t read the agent access settings. {loaded.error}</p>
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
        <div className="h-36" />
      </Section>
    )
  }

  const { info } = loaded
  const port = typed ?? String(info.port)
  const wanted = Number(port)
  const portValid = /^\d+$/.test(port) && wanted >= MIN_PORT && wanted <= MAX_PORT
  const portChanged = portValid && wanted !== info.port
  const applyPort = (event) => {
    event.preventDefault()
    if (portChanged) run(() => setAgentPort(wanted))
  }
  const toggle = (id) => {
    if ((id === 'on') !== info.enabled) run(() => setAgentAccess(id === 'on'))
  }
  const copyConfig = () => run(() => copyText(agentMcpConfig()), 'Copied the MCP config.')
  const renewToken = () =>
    run(newAgentToken, 'New token made. Copy the MCP config again for your agents.')

  return (
    <Section>
      <SegmentedControl
        label="Agent access"
        options={SWITCH}
        value={info.enabled ? 'on' : 'off'}
        onChange={toggle}
      />
      <p role="status" className="flex items-center gap-1.5 text-xs">
        <span aria-hidden="true" className={`size-1.5 shrink-0 rounded-full ${DOT[info.status]}`} />
        <span className="text-stone-600 dark:text-stone-300">{statusText(info)}</span>
      </p>
      <form onSubmit={applyPort} className="flex items-end gap-2">
        <label className="min-w-0 flex-1 space-y-1 text-xs text-stone-600 dark:text-stone-300">
          <span className="block">Port</span>
          <input
            type="text"
            inputMode="numeric"
            value={port}
            aria-invalid={!portValid}
            aria-describedby={portValid ? undefined : 'agent-port-hint'}
            onChange={(event) => setTyped(event.target.value.trim())}
            className={field}
          />
        </label>
        <button type="submit" disabled={busy || !portChanged} className={smallButton}>
          Apply
        </button>
      </form>
      {!portValid && (
        <p id="agent-port-hint" className="text-xs text-red-700 dark:text-red-300">
          Choose a port from {MIN_PORT} to {MAX_PORT}.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" disabled={busy} onClick={copyConfig} className={smallButton}>
          Copy MCP config
        </button>
        <button type="button" disabled={busy} onClick={renewToken} className={smallButton}>
          New token
        </button>
      </div>
      {!info.tokenSaved && (
        <p className="text-xs text-amber-800 dark:text-amber-300">
          This system has no credential store, so the token changes each time CortexMD starts. Copy
          the MCP config again after a restart.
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
      aria-labelledby="agent-access-heading"
      className="mt-4 space-y-2 border-t border-stone-200 pt-3 dark:border-stone-700"
    >
      <h2 id="agent-access-heading" className="text-sm text-stone-600 dark:text-stone-300">
        Agent access
      </h2>
      <p className="text-xs text-stone-500 dark:text-stone-400">
        Lets agents on this device, such as Claude Code, read and edit your notes.
      </p>
      {children}
    </section>
  )
}

// The endpoint's settings as panel state; never rejects.
const fetchInfo = () =>
  agentAccessInfo().then(
    (info) => ({ info }),
    (error) => ({ error: errorMessage(error) }),
  )

function statusText({ status, port }) {
  switch (status) {
    case 'running':
      return `Running on port ${port}`
    case 'portInUse':
      return `Port ${port} is in use by another app. Choose another port.`
    case 'failed':
      return `Couldn’t start on port ${port}. Choose another port.`
    default:
      return 'Off'
  }
}

const DOT = {
  running: 'bg-emerald-500',
  portInUse: 'bg-amber-500',
  failed: 'bg-red-500',
  off: 'bg-stone-400',
}

const field =
  'w-full rounded-md border border-stone-200 bg-white px-2 py-1 text-sm text-stone-900 outline-none transition-colors duration-[120ms] focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 aria-[invalid=true]:border-red-400 dark:border-stone-700 dark:bg-stone-900 dark:text-stone-100 dark:focus-visible:ring-indigo-900'

const smallButton =
  'shrink-0 rounded-md border border-stone-200 px-2 py-1 text-xs transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-50 dark:border-stone-700 dark:hover:bg-stone-800'
