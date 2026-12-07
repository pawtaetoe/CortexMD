import { readStored, writeStored } from '../vault/deviceStore.js'

// Pages pinned to the top of the sidebar, per vault and per device: a personal shortcut,
// so the notes' files never change for it.
const keyFor = (root) => `cortexmd.pins:${root}`

// The pinned paths of the vault at `root`, in the order they were pinned.
export function loadPins(root, storage = window.localStorage) {
  const pins = readStored(storage, keyFor(root))
  return Array.isArray(pins) ? pins.filter((pin) => typeof pin === 'string') : []
}

export function savePins(root, pins, storage = window.localStorage) {
  writeStored(storage, keyFor(root), pins)
}

// `pins` with `path` added at the end, or taken out if it was there.
export function togglePin(pins, path) {
  return pins.includes(path) ? pins.filter((pin) => pin !== path) : [...pins, path]
}

// The listed notes for `pins`, in pin order; a pin whose page isn't listed (deleted by
// another app, or not yet in the list) isn't shown.
export function pinnedNotes(pins, items) {
  const byPath = new Map(items.map((item) => [item.path, item]))
  return pins.map((pin) => byPath.get(pin)).filter(Boolean)
}
