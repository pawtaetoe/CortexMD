import { useEffect, useState } from 'react'

// `[value, setValue]` kept on the device for the vault at `root`: read with `load(root)`
// (`empty` without a vault), saved with `save(root, value)` as it changes. Another vault
// loads its own.
export function useVaultState(root, load, save, empty) {
  const [value, setValue] = useState(() => (root ? load(root) : empty))
  const [valueFor, setValueFor] = useState(root)
  if (root !== valueFor) {
    setValueFor(root)
    setValue(root ? load(root) : empty)
  }
  useEffect(() => {
    if (root) save(root, value)
  }, [root, value, save])
  return [value, setValue]
}
