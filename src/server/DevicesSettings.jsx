import { useEffect, useState } from 'react'
import {
  ActionNote,
  Loaded,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from '../github/admin/AdminSection.jsx'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { smallButton } from '../panels/settingsControls.js'
import { badge } from '../ui/badge.js'
import { ConfirmSheet } from '../ui/ConfirmSheet.jsx'
import { copyText } from '../ui/clipboard.js'
import { deviceCode, devices, revokeDevice, whenText } from './account.js'

// The longest a code lives (docs/06 §3), so a clock running behind never shows more.
const CODE_LIFE_MS = 10 * 60 * 1000

// Settings → Devices (docs/06 §3): the devices paired as this user, this one marked, each
// revocable, and Add device, showing a 10-minute pairing code for another.
// - `onSignedOut(info)`: this device revoked itself, with vault.js `serverInfo` after.
export function DevicesSettings({ onSignedOut }) {
  const data = useAdminData('devices', devices)
  const { busy, note, run, say } = useAdminAction()
  const [sheet, setSheet] = useState(null)
  // `{ code, expiresAt }` while a code shows.
  const [code, setCode] = useState(null)

  const revoke = (device) =>
    setSheet({
      title: `Revoke ${device.name}?`,
      effect: device.current
        ? 'This device signs out of the server. Its Server pages stay here, but stop syncing until you pair it again.'
        : `${device.name} can’t reach the server until it is paired again. Pages on it stay there.`,
      confirmLabel: device.current ? 'Revoke and sign out' : 'Revoke',
      onConfirm: async () => {
        const info = await revokeDevice(device.deviceId)
        if (info) {
          onSignedOut(info)
          return
        }
        say(`Revoked ${device.name}.`)
        data.reload()
      },
    })
  const addDevice = () => run(async () => setCode(await deviceCode()))

  return (
    <SettingsSection
      id="devices-heading"
      title="Devices"
      description="Phones and computers signed in as you. Revoke one you no longer use or have lost."
    >
      <Loaded ready={data.ready} retry={data.retry} what="your devices" rows={2}>
        {(list) => (
          <ul aria-label="Devices" className={rowList}>
            {list.map((device) => (
              <li key={device.deviceId} className={row}>
                <span className="min-w-0 flex-1">
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="truncate font-medium">{device.name}</span>
                    {device.current && <span className={badge}>This device</span>}
                  </span>
                  <span className={`${muted} block`}>
                    {device.lastSeenAt
                      ? `Last seen ${whenText(device.lastSeenAt)}`
                      : `Added ${whenText(device.createdAt)}`}
                  </span>
                </span>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => revoke(device)}
                  className={smallButton}
                >
                  Revoke…
                </button>
              </li>
            ))}
          </ul>
        )}
      </Loaded>
      {code ? (
        <PairingCode
          key={code.code}
          code={code}
          onNew={addDevice}
          onDone={() => setCode(null)}
          onSay={say}
        />
      ) : (
        <button type="button" disabled={busy} onClick={addDevice} className={smallButton}>
          Add device
        </button>
      )}
      <ActionNote note={note} />
      {sheet && <ConfirmSheet {...sheet} onClose={() => setSheet(null)} />}
    </SettingsSection>
  )
}

// The code to enter on the other device, with the time it has left.
function PairingCode({ code, onNew, onDone, onSay }) {
  const left = useTimeLeft(code.expiresAt)
  const expired = left <= 0
  const minutes = Math.floor(left / 60)
  const seconds = String(left % 60).padStart(2, '0')
  return (
    <div className="fade-enter space-y-2 rounded-lg border border-stone-200 px-3 py-3 dark:border-stone-700">
      <p className="text-xs text-stone-600 dark:text-stone-300">
        On the other device, open Settings → Server, enter this server’s address, then this code and
        a name for that device.
      </p>
      <p
        className={`font-mono text-2xl tracking-wider select-all ${expired ? 'text-stone-400 line-through dark:text-stone-500' : ''}`}
      >
        {code.code}
      </p>
      <p className={`${muted} tabular-nums`}>
        {expired ? 'This code has expired.' : `Works for ${minutes}:${seconds} more`}
      </p>
      <div className="flex flex-wrap gap-2">
        {expired ? (
          <button type="button" onClick={onNew} className={smallButton}>
            New code
          </button>
        ) : (
          <button
            type="button"
            onClick={() =>
              copyText(code.code).then(
                () => onSay('Copied the code.'),
                () => onSay('Couldn’t copy. Select the code and copy it.'),
              )
            }
            className={smallButton}
          >
            Copy code
          </button>
        )}
        <button type="button" onClick={onDone} className={smallButton}>
          Done
        </button>
      </div>
    </div>
  )
}

// Whole seconds until `expiresAt` (unix seconds), never more than a code lives, ticking.
function useTimeLeft(expiresAt) {
  const [now, setNow] = useState(() => Date.now())
  const [shownAt] = useState(() => Date.now())
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [])
  const end = Math.min(expiresAt * 1000, shownAt + CODE_LIFE_MS)
  return Math.max(0, Math.ceil((end - now) / 1000))
}
