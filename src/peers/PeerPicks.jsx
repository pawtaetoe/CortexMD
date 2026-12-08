import { useCallback, useEffect, useId, useState } from 'react'
import { field, smallButton } from '../panels/settingsControls.js'
import { addPeer, editPeer, listPeers } from '../server/account.js'
import { errorMessage } from '../vault/vault.js'
import { PeerForm } from './PeerForm.jsx'

// Peers in the GitHub tier's people pickers (docs/04 §1, People From Peers): those with a
// GitHub username first, to pick with no username search; those without offer Add GitHub
// username, saved to the peer. A username typed by hand is followed by Add to Peers.

// The user's Peers (account.js `listPeers`), [] until read or when they can't be;
// `reload()` reads them again.
export function usePeers() {
  const [peers, setPeers] = useState([])
  const reload = useCallback(
    () =>
      listPeers().then(
        (list) => setPeers(list.peers),
        () => {},
      ),
    [],
  )
  useEffect(() => {
    reload()
  }, [reload])
  return { peers, reload }
}

// Whether `login` is a peer's GitHub username, in any case.
export const isPeerLogin = (peers, login) =>
  peers.some((peer) => peer.githubLogin?.toLowerCase() === login.toLowerCase())

// Peers to pick, as buttons; nothing shows without any.
// - `taken`: usernames already chosen, left out.
// - `onPick(login)`: a peer's username was picked.
// - `onChanged()`: a peer got a username, so the list is read again.
export function PeerPicks({ peers, taken = [], disabled, onPick, onChanged }) {
  const [naming, setNaming] = useState(null)
  const [login, setLogin] = useState('')
  const [failure, setFailure] = useState('')
  const id = useId()
  const takenNow = new Set(taken.map((each) => each.toLowerCase()))
  const named = peers.filter(
    (peer) => peer.githubLogin && !takenNow.has(peer.githubLogin.toLowerCase()),
  )
  const unnamed = peers.filter((peer) => !peer.githubLogin)
  if (!named.length && !unnamed.length) return null

  const saveLogin = async (event) => {
    event.preventDefault()
    setFailure('')
    try {
      const peer = await editPeer(naming.id, { githubLogin: login })
      setNaming(null)
      setLogin('')
      onChanged?.()
      if (peer.githubLogin) onPick(peer.githubLogin)
    } catch (error) {
      setFailure(errorMessage(error))
    }
  }

  return (
    <div className="space-y-1.5">
      <p id={`${id}-peers`} className="text-xs text-stone-500 dark:text-stone-400">
        Peers
      </p>
      <ul aria-labelledby={`${id}-peers`} className="flex flex-wrap gap-1.5">
        {named.map((peer) => (
          <li key={peer.id}>
            <button
              type="button"
              disabled={disabled}
              onClick={() => onPick(peer.githubLogin)}
              className={pick}
            >
              {peer.name}
              <span className="text-stone-500 dark:text-stone-400">@{peer.githubLogin}</span>
            </button>
          </li>
        ))}
        {unnamed.map((peer) => (
          <li key={peer.id}>
            <button
              type="button"
              disabled={disabled}
              aria-label={`Add GitHub username for ${peer.name}`}
              onClick={() => {
                setNaming(peer)
                setLogin('')
                setFailure('')
              }}
              className={`${pick} text-stone-500 dark:text-stone-400`}
            >
              {peer.name}
              <span>Add GitHub username</span>
            </button>
          </li>
        ))}
      </ul>
      {naming && (
        <form onSubmit={saveLogin} className="flex flex-wrap items-end gap-2">
          <label className="min-w-0 flex-1 space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">{naming.name}’s GitHub username</span>
            <input
              autoFocus
              value={login}
              spellCheck={false}
              autoCapitalize="off"
              autoComplete="off"
              onChange={(event) => setLogin(event.target.value)}
              className={field}
            />
          </label>
          <button type="submit" disabled={!login.trim()} className={smallButton}>
            Save and pick
          </button>
          <button type="button" onClick={() => setNaming(null)} className={smallButton}>
            Cancel
          </button>
        </form>
      )}
      <p aria-live="polite" className="min-h-4 text-xs text-red-700 dark:text-red-300">
        {failure}
      </p>
    </div>
  )
}

// A quiet offer to keep a hand-typed GitHub username as a peer.
// - `login`: the username; `onDone(text)`: closed, with what happened to say, or ''.
export function AddToPeersOffer({ login, onDone }) {
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState('')
  const save = async ({ name, email, githubLogin }) => {
    setBusy(true)
    setFailure('')
    try {
      const peer = await addPeer(name, email, githubLogin)
      onDone(`Added ${peer.name} to Peers.`)
      return true
    } catch (error) {
      setFailure(errorMessage(error))
      return false
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="fade-enter space-y-2 rounded-lg bg-stone-50 px-3 py-2 text-xs dark:bg-stone-800/60">
      {open ? (
        <PeerForm
          initial={{ name: login, email: '', githubLogin: login }}
          submitLabel="Add to Peers"
          busy={busy}
          onSubmit={save}
          onCancel={() => onDone('')}
        />
      ) : (
        <p className="flex flex-wrap items-center gap-2 text-stone-600 dark:text-stone-300">
          <span className="min-w-0 flex-1">Keep @{login} in your Peers to pick next time?</span>
          <button type="button" onClick={() => setOpen(true)} className={smallButton}>
            Add to Peers
          </button>
          <button type="button" onClick={() => onDone('')} className={smallButton}>
            Not now
          </button>
        </p>
      )}
      {failure && (
        <p role="alert" className="text-red-700 dark:text-red-300">
          {failure}
        </p>
      )}
    </div>
  )
}

const pick =
  'inline-flex min-h-8 items-center gap-1.5 rounded-md border border-stone-200 px-2 text-xs transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-50 dark:border-stone-700 dark:hover:bg-stone-800'
