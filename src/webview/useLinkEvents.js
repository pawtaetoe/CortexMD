import { useEffect } from 'react'
import { useStableCallback } from '../ui/useStableCallback.js'

// Wait before opening the stream again after the server closed it.
const REOPEN_DELAY_MS = 5000

// The link's live updates (`api/events`): `onChange(paths)` for each `change`, and
// `onChange(null)` (anything may have changed) when the stream comes back after a break.
// A closed stream asks `onClosed()`, which reads the tree again and so finds a session that
// ended or a link that went.
export function useLinkEvents(api, onChange, onClosed) {
  const changed = useStableCallback(onChange)
  const closed = useStableCallback(onClosed)

  useEffect(() => {
    if (typeof EventSource === 'undefined') return undefined
    let source = null
    let timer = null
    let broken = false
    const open = () => {
      source = new EventSource(api.eventsUrl())
      source.addEventListener('change', (event) => {
        try {
          const { paths } = JSON.parse(event.data)
          changed(Array.isArray(paths) && paths.length ? paths : null)
        } catch {
          changed(null)
        }
      })
      source.addEventListener('open', () => {
        if (broken) changed(null)
        broken = false
      })
      source.addEventListener('error', () => {
        broken = true
        if (source.readyState !== EventSource.CLOSED) return
        closed()
        timer = setTimeout(open, REOPEN_DELAY_MS)
      })
    }
    open()
    return () => {
      clearTimeout(timer)
      source?.close()
    }
  }, [api, changed, closed])
}
