import { useEffect, useState } from 'react'
import { smallButton } from '../panels/settingsControls.js'
import { errorMessage } from '../vault/vault.js'
import { githubAdminInfo, removeAdminToken, setAdminToken } from './admin.js'
import { ActionNote } from './admin/AdminSection.jsx'
import { TokenField } from './TokenField.jsx'

// Settings → GitHub's admin token (docs/04 §2), apart from the work token and never shown
// again once saved, with Manage repositories once one is.
// - `onManage()`: opens the Repository admin tab.
export function AdminTokenSettings({ onManage }) {
  // `{ info }` as githubAdminInfo gives it, or `{ error }`; null until read.
  const [loaded, setLoaded] = useState(null)
  const [busy, setBusy] = useState(false)
  // `{ kind: 'done' | 'error', text }` after a change.
  const [note, setNote] = useState(null)

  useEffect(() => {
    let current = true
    fetchInfo().then((found) => current && setLoaded(found))
    return () => {
      current = false
    }
  }, [])

  const run = async (action, done) => {
    setBusy(true)
    setNote(null)
    try {
      setLoaded({ info: await action() })
      setNote({ kind: 'done', text: done })
      return true
    } catch (error) {
      setNote({ kind: 'error', text: errorMessage(error) })
      return false
    } finally {
      setBusy(false)
    }
  }

  const info = loaded?.info
  return (
    <div className="space-y-2 border-t border-stone-200 pt-4 dark:border-stone-800">
      <h3 className="text-sm font-semibold text-stone-900 dark:text-stone-100">Admin token</h3>
      <p className="text-xs text-stone-500 dark:text-stone-400">
        A second token, only for managing repositories: settings, people, secrets and automation.
        Give it the repo scope, plus admin:repo_hook for webhooks.
      </p>
      {loaded?.error ? (
        <div role="alert" className="flex items-center gap-3 text-xs">
          <span className="min-w-0 flex-1">Couldn’t read the admin token. {loaded.error}</span>
          <button type="button" className={smallButton} onClick={() => fetchInfo().then(setLoaded)}>
            Retry
          </button>
        </div>
      ) : !info ? (
        // Space kept for the field, so nothing moves when it loads.
        <div className="h-8" />
      ) : (
        <>
          <TokenField
            label="Admin token (classic)"
            hint="Kept apart from the work token, in this device’s credential store."
            placeholder="ghp_…"
            saved={info.token !== 'none'}
            savedText={info.login ? `Admin token saved for ${info.login}` : 'Admin token saved'}
            busy={busy}
            onSave={(token) => run(() => setAdminToken(token), 'Saved the admin token.')}
            onRemove={() => run(removeAdminToken, 'Removed the admin token from this device.')}
          />
          {info.token === 'session' && (
            <p className="text-xs text-amber-800 dark:text-amber-300">
              This system has no credential store, so the admin token lasts until CortexMD quits.
            </p>
          )}
          {info.token !== 'none' && (
            <button type="button" onClick={onManage} className={smallButton}>
              Manage repositories
            </button>
          )}
        </>
      )}
      <ActionNote note={note} />
    </div>
  )
}

// The admin token's state as section state; never rejects.
const fetchInfo = () =>
  githubAdminInfo().then(
    (info) => ({ info }),
    (error) => ({ error: errorMessage(error) }),
  )
