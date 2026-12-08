import { useCallback, useEffect, useState } from 'react'
import { me } from '../server/account.js'
import { onSide, rememberSpaceNames, spaceOf, spaceSide } from '../vault/sides.js'
import { listSpaces, onPresence, onSpacesChanged, spacePresence } from '../vault/spaces.js'

const NO_SPACES = Object.freeze([])

// The spaces this device has while `active` (the Server side is open), kept current from
// `spaces-changed`; [] until read, when inactive, or when they can't be read. `reload()`
// reads them again.
export function useSpaces(active) {
  const [spaces, setSpaces] = useState(NO_SPACES)
  const reload = useCallback(
    () =>
      listSpaces().then(
        (list) => {
          rememberSpaceNames(list)
          setSpaces(list)
        },
        // Without it the sidebar shows no spaces, as before any were made.
        () => {},
      ),
    [],
  )
  useEffect(() => {
    if (!active) return undefined
    reload()
    const stop = onSpacesChanged(reload).catch(() => () => {})
    return () => {
      stop.then((unlisten) => unlisten())
    }
  }, [active, reload])
  return { spaces: active ? spaces : NO_SPACES, reload }
}

// Who this device is signed in as while `active` (account.js `me`): null until known, when
// inactive, or when it can't be read, so guest-only limits wait for it.
export function useAccount(active) {
  const [account, setAccount] = useState(null)
  useEffect(() => {
    if (!active) return undefined
    let current = true
    me().then(
      (found) => current && setAccount(found),
      () => {},
    )
    return () => {
      current = false
    }
  }, [active])
  return active ? account : null
}

// A page of space `slug` as the app names it, whether `path` came named so or plain, inside
// the space.
export const spacePage = (slug, path) =>
  spaceOf(path) === slug ? path : onSide(spaceSide(slug), path)

// Who else is editing each page of `spaces` now (docs/06 §8): page path to
// `[{ user, name }]`, only pages someone is editing.
export function usePresence(spaces) {
  const slugs = spaces.map((space) => space.slug).join('\n')
  const [editing, setEditing] = useState(() => new Map())
  useEffect(() => {
    if (!slugs) return undefined
    let current = true
    const show = (slug, path, users) =>
      setEditing((now) => {
        const next = new Map(now)
        const page = spacePage(slug, path)
        if (users.length) next.set(page, users)
        else next.delete(page)
        return next
      })
    const stop = onPresence(({ slug, path, users }) => current && show(slug, path, users)).catch(
      () => () => {},
    )
    for (const slug of slugs.split('\n')) {
      spacePresence(slug).then(
        (pages) => current && pages.forEach((page) => show(slug, page.path, page.users)),
        // Without it, dots show as heartbeats arrive.
        () => {},
      )
    }
    return () => {
      current = false
      stop.then((unlisten) => unlisten())
      setEditing(new Map())
    }
  }, [slugs])
  return slugs ? editing : NO_PRESENCE
}

const NO_PRESENCE = new Map()

// "Alice is editing", "Alice and Bob are editing", "Alice, Bob and Carol are editing",
// "Alice, Bob and 2 others are editing".
export function editingText(users) {
  const names = users.map((each) => each.name)
  if (names.length === 1) return `${names[0]} is editing`
  if (names.length === 2) return `${names[0]} and ${names[1]} are editing`
  const last = names.length === 3 ? names[2] : `${names.length - 2} others`
  return `${names[0]}, ${names[1]} and ${last} are editing`
}
