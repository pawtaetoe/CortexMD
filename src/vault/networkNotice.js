import { readStored, writeStored } from './deviceStore.js'

// Network drives aren't supported as vault folders (docs/03 §5): said when one is picked,
// and in a notice each vault can dismiss for good on this device.
const keyFor = (root) => `cortexmd.networkNotice:${root}`

// What the warning says about the vault folder named `name`.
export const networkSummary = (name) =>
  `“${name}” is on a network drive. CortexMD doesn’t support vaults there: edits can be lost if the connection drops or another computer changes the same files. To keep them safe, move the folder to a drive in this computer.`

// Whether the open `vault` (`{ root, network }`) shows the notice.
export function showsNetworkNotice(vault, storage = window.localStorage) {
  return Boolean(vault?.network) && readStored(storage, keyFor(vault.root)) !== true
}

export function dismissNetworkNotice(root, storage = window.localStorage) {
  writeStored(storage, keyFor(root), true)
}
