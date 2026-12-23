import { useEffect, useState } from 'react'
import { withinTime } from './withinTime.js'

// Pause after typing before searching.
const SEARCH_DELAY_MS = 250

// Search within the shared pages, held by the view so the phone sheet keeps it when it closes.
// - `answer`: `{ query, hits }` last shown, `{ query, error }` after a failure, or null.
// - `wanted`: the trimmed query; empty shows the page tree instead.
// - A lost link or session goes to `onLost(error)`.
export function useSearch(api, onLost) {
  const [query, setQuery] = useState('')
  const [answer, setAnswer] = useState(null)
  const [attempt, setAttempt] = useState(0)
  const wanted = query.trim()

  useEffect(() => {
    if (!wanted) return undefined
    let live = true
    const timer = setTimeout(async () => {
      try {
        const hits = await withinTime(api.search(wanted))
        if (live) setAnswer({ query: wanted, hits })
      } catch (error) {
        if (!live) return
        if (error?.locked || error?.notFound) onLost(error)
        else setAnswer({ query: wanted, error })
      }
    }, SEARCH_DELAY_MS)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [api, wanted, attempt, onLost])

  // The old error goes, so "Searching…" shows and Try again can't be pressed twice.
  const retry = () => {
    setAnswer(null)
    setAttempt((count) => count + 1)
  }
  return { query, setQuery, wanted, answer, retry }
}
