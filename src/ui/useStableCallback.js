import { useCallback, useLayoutEffect, useRef } from 'react'

// `callback` as one function for the component's life, calling the latest rendered
// `callback`, so memoized children it is passed to don't re-render when it is remade.
// For event handlers only: during render it would call the one before.
export function useStableCallback(callback) {
  const latest = useRef(callback)
  useLayoutEffect(() => {
    latest.current = callback
  })
  return useCallback((...args) => latest.current(...args), [])
}
