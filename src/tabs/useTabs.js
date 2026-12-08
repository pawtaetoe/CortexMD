import { useEffect, useRef } from 'react'
import { useVaultState } from '../vault/useVaultState.js'
import { loadTabs, saveTabs, startTabs } from './tabs.js'

const ONE_TAB = startTabs()
const oneTab = () => startTabs()
const keepNone = () => {}

// The tabs of the vault at `root` (tabs.js state), kept on the device while `enabled` (the
// desktop layout); otherwise one tab that is never kept, as phones have no tabs.
// Returns `{ tabs, setTabs, tabsNow }`, `tabsNow` a ref to the latest for async steps.
export function useTabs(root, enabled) {
  const [tabs, setTabs] = useVaultState(
    root,
    enabled ? loadTabs : oneTab,
    enabled ? saveTabs : keepNone,
    ONE_TAB,
  )
  const tabsNow = useRef(tabs)
  useEffect(() => {
    tabsNow.current = tabs
  }, [tabs])
  return { tabs, setTabs, tabsNow }
}
