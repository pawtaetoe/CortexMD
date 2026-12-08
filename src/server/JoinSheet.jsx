import { useState } from 'react'
import { ConfirmSheet, sheetField } from '../ui/ConfirmSheet.jsx'
import { joinServer } from './account.js'

// "Join <host>?" for an invite or sign-in link (docs/06 §3), its code filled in. Nothing pairs
// until Join; a failure keeps the sheet open, saying why.
// - `link`: `{ server, host, code }` as account.js `readJoinLink` gives it.
// - `current`: the server settings now (vault.js `serverInfo`), to say when joining leaves
//   another server; null when unknown.
// - `onJoined(info)`: paired, with the settings after.
export function JoinSheet({ link, current, onJoined, onClose }) {
  const [code, setCode] = useState(link.code)
  const [deviceName, setDeviceName] = useState('')
  const leaving = current?.deviceId && current.url && current.url !== link.server
  const effect = leaving
    ? `This device pairs with ${link.host} and stops syncing with ${hostOf(current.url)}. Its pages from there stay on this device.`
    : `This device pairs with ${link.host}, and its Server pages show in the sidebar.`
  return (
    <ConfirmSheet
      title={`Join ${link.host}?`}
      effect={effect}
      confirmLabel="Join"
      tone="primary"
      ready={Boolean(code.trim() && deviceName.trim())}
      onConfirm={async () => onJoined(await joinServer(link.server, code, deviceName))}
      onClose={onClose}
    >
      <label className="block text-sm text-stone-600 dark:text-stone-300">
        <span className="block">This device’s name</span>
        <input
          autoFocus
          value={deviceName}
          placeholder="Laptop"
          onChange={(event) => setDeviceName(event.target.value)}
          className={sheetField}
        />
      </label>
      <label className="block text-sm text-stone-600 dark:text-stone-300">
        <span className="block">Code</span>
        <input
          value={code}
          onChange={(event) => setCode(event.target.value)}
          spellCheck={false}
          autoCapitalize="characters"
          autoComplete="off"
          className={`${sheetField} font-mono`}
        />
      </label>
    </ConfirmSheet>
  )
}

const hostOf = (url) => {
  try {
    return new URL(url).host
  } catch {
    return url
  }
}
