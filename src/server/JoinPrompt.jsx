import { useEffect, useRef, useState } from 'react'
import { errorMessage, serverInfo } from '../vault/vault.js'
import { onJoinLink, takeJoinLink } from './account.js'
import { JoinSheet } from './JoinSheet.jsx'

// Asks "Join <host>?" when a `cortexmd://join` link opens the app (docs/06 §3), at launch
// or while it runs.
// - `onJoined(info)`: paired, with vault.js `serverInfo` after; `onNews(text)` reads it out.
// - `onProblem(text)`: a link arrived that can't be used, saying why.
export function JoinPrompt({ onJoined, onNews, onProblem }) {
  // `{ link, current }` while asking; `current` the settings before.
  const [asking, setAsking] = useState(null)
  // The latest, so a new callback never restarts listening.
  const problem = useRef(onProblem)
  useEffect(() => {
    problem.current = onProblem
  })

  useEffect(() => {
    let live = true
    const take = async () => {
      try {
        const link = await takeJoinLink()
        if (!link || !live) return
        const current = await serverInfo().catch(() => null)
        if (live) setAsking({ link, current })
      } catch (error) {
        if (live) problem.current(`Couldn’t open that link. ${errorMessage(error)}`)
      }
    }
    take()
    const stop = onJoinLink(take)
    return () => {
      live = false
      stop.then((unlisten) => unlisten())
    }
  }, [])

  if (!asking) return null
  return (
    <JoinSheet
      key={`${asking.link.server}:${asking.link.code}`}
      link={asking.link}
      current={asking.current}
      onJoined={(info) => {
        onJoined(info)
        onNews(`Joined ${asking.link.host}. Its pages show under Server.`)
      }}
      onClose={() => setAsking(null)}
    />
  )
}
