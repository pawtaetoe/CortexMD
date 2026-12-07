import { useSyncExternalStore } from 'react'

// The phone layout (docs/03 §5): a narrow touch screen gets bottom navigation, with the
// sidebar as a page of its own. A narrow desktop window keeps the sidebar.
export const COMPACT_QUERY = '(max-width: 767px) and (pointer: coarse)'

// Android and iOS, whose apps have no folder picker, file manager or agent endpoint.
export const isMobile = /Android|iPhone|iPad/i.test(globalThis.navigator?.userAgent ?? '')

const query = () => globalThis.window?.matchMedia?.(COMPACT_QUERY) ?? null

function subscribe(onChange) {
  const list = query()
  list?.addEventListener?.('change', onChange)
  return () => list?.removeEventListener?.('change', onChange)
}

const isCompact = () => Boolean(query()?.matches)

// Whether the phone layout applies now, following rotation and resizing.
export function useCompact() {
  return useSyncExternalStore(subscribe, isCompact, () => false)
}
