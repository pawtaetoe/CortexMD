import { useEffect, useState } from 'react'

// Whether a comment was written through a link (docs/06 §8): "Guest via link", or
// "<name> (guest via link)". Anyone can type a name, so this never shows whose it is.
const isLinkComment = ({ writer }) =>
  writer === 'Guest via link' || writer.endsWith('(guest via link)')

const NONE = new Set()

// The ids of the page's comments the server says this browser may delete, asked again as
// `threads` change while `enabled`. Any failure, as from a server too old to say, adds none.
export function useOwnComments({ api, identity, path, threads, enabled }) {
  const [own, setOwn] = useState(NONE)

  useEffect(() => {
    const authorKey = identity.savedAuthorKey
    if (!enabled || !authorKey) return undefined
    if (!threads.some((thread) => thread.comments.some(isLinkComment))) return undefined
    let live = true
    api.ownComments(path, authorKey).then(
      (answer) => {
        if (live && Array.isArray(answer?.ids)) setOwn(new Set(answer.ids))
      },
      () => {},
    )
    return () => {
      live = false
    }
  }, [api, identity, path, threads, enabled])

  return own
}
