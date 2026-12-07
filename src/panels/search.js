import { useEffect, useMemo, useState } from 'react'
import { errorMessage, searchNotes } from '../vault/vault.js'
import { SIDE_LABELS, sideOf } from '../vault/sides.js'

// Wait after the last keystroke before searching.
const SEARCH_DELAY_MS = 150
// One shared value, so an empty query does not hand callers a new array every render.
const IDLE = Object.freeze({ status: 'idle', results: Object.freeze([]) })

// Searches notes as `query` changes, ignoring answers to older queries.
// Returns `{ status: 'idle' | 'pending' | 'ready' | 'error', results, error? }`. While
// `pending`, `results` are the previous query's, so lists can keep them on screen.
export function useNoteSearch(query) {
  const text = query.trim()
  const [search, setSearch] = useState({ query: '', ...IDLE })

  useEffect(() => {
    if (!text) {
      return undefined
    }
    let current = true
    const timer = setTimeout(async () => {
      try {
        const results = await searchNotes(text)
        if (current) setSearch({ query: text, status: 'ready', results })
      } catch (error) {
        if (current) {
          setSearch({ query: text, status: 'error', results: [], error: errorMessage(error) })
        }
      }
    }, SEARCH_DELAY_MS)
    return () => {
      current = false
      clearTimeout(timer)
    }
  }, [text])

  const stale = search.query !== text
  return useMemo(() => {
    if (!text) return IDLE
    return stale ? { status: 'pending', results: search.results } : search
  }, [text, stale, search])
}

// Snippet line for a search hit, naming the attachment when the text was found in one, and
// the hit's side, Server or Local, while `labelSides`.
export function searchDetail(result, labelSides = false) {
  const detail = result.attachment ? `In ${result.attachment}: ${result.snippet}` : result.snippet
  return labelSides ? `${SIDE_LABELS[sideOf(result.path)]} · ${detail}` : detail
}
