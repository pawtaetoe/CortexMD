import { useCallback, useEffect, useId, useState } from 'react'
import { errorMessage } from '../vault/vault.js'
import { field, smallButton } from '../panels/settingsControls.js'
import { isMobile } from '../ui/compact.js'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { RepoPicker } from './RepoPicker.jsx'
import {
  githubAvailableRepos,
  githubInfo,
  problemText,
  refreshGitHub,
  removeGitHubToken,
  setGitHubRepos,
  setGitHubToken,
} from './github.js'
import { lastRefreshedText, useGitHubStatus } from './useGitHub.js'

// Settings → GitHub (docs/04 §2): the work token, kept in the credential store and never
// shown again once saved; the repositories to mirror; the ones agents may write to; and
// Refresh now with how the last refresh went.
export function GitHubSettings() {
  // `{ info }` as githubInfo gives it, or `{ error }`; null until loaded.
  const [loaded, setLoaded] = useState(null)
  const [status, setStatus] = useGitHubStatus()
  // The token field: shown with no token, or after Replace.
  const [replacing, setReplacing] = useState(false)
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  // `{ kind: 'done' | 'error', text }` after an action.
  const [note, setNote] = useState(null)
  // The repositories the pickers offer, read from GitHub when one is first focused.
  const [choices, setChoices] = useState(NO_CHOICES)

  const load = useCallback(async () => setLoaded(await fetchInfo()), [])
  // Asks GitHub again only when nothing was read yet, or reading failed.
  const loadChoices = () => {
    if (choices.status === 'pending' || (choices.status === 'ready' && !choices.problem)) return
    setChoices({ ...NO_CHOICES, status: 'pending' })
    fetchChoices().then(setChoices)
  }
  useEffect(() => {
    let current = true
    fetchInfo().then((found) => current && setLoaded(found))
    return () => {
      current = false
    }
  }, [])

  // Runs one change at a time; `done` says what happened, in the note under the controls.
  const run = async (action, done) => {
    if (busy) return false
    setBusy(true)
    setNote(null)
    try {
      const info = await action()
      if (info) setLoaded({ info })
      if (done) setNote({ kind: 'done', text: done })
      return true
    } catch (error) {
      setNote({ kind: 'error', text: errorMessage(error) })
      return false
    } finally {
      setBusy(false)
    }
  }

  if (loaded?.error) {
    return (
      <Section>
        <div role="alert" className="space-y-2 text-xs">
          <p>Couldn’t read the GitHub settings. {loaded.error}</p>
          <button type="button" className={smallButton} onClick={load}>
            Retry
          </button>
        </div>
      </Section>
    )
  }
  if (!loaded) {
    return (
      <Section>
        {/* Space kept for the controls, so the panel doesn't grow when they load. */}
        <div className="h-40" />
      </Section>
    )
  }

  const { info } = loaded
  const editing = info.token === 'none' || replacing
  const saveToken = async (event) => {
    event.preventDefault()
    if (!token.trim()) return
    const saved = await run(() => setGitHubToken(token), 'Saved the token. Refreshing…')
    // The typed token leaves the page either way once it was sent.
    setToken('')
    if (saved) {
      setReplacing(false)
      setChoices(NO_CHOICES)
    }
  }
  const removeToken = async () => {
    if (await run(removeGitHubToken, 'Removed the token from this device.')) {
      setChoices(NO_CHOICES)
    }
  }
  const saveRepos = (repos, agents) => run(() => setGitHubRepos(repos, agents))
  const refresh = () =>
    run(async () => {
      setStatus(await refreshGitHub())
    })
  const problem = problemText(status?.problem)

  return (
    <Section>
      {editing ? (
        <form onSubmit={saveToken} className="space-y-1">
          <label className="block space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">Personal access token (classic)</span>
            <span className="flex items-end gap-2">
              <input
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={token}
                placeholder="ghp_…"
                onChange={(event) => setToken(event.target.value)}
                className={field}
              />
              <button type="submit" disabled={busy || !token.trim()} className={smallButton}>
                Save
              </button>
            </span>
          </label>
          <p className="text-xs text-stone-500 dark:text-stone-400">
            Give it the repo and project scopes. It is kept in this device’s credential store.
          </p>
          {replacing && (
            <button
              type="button"
              className={smallButton}
              onClick={() => {
                setReplacing(false)
                setToken('')
              }}
            >
              Cancel
            </button>
          )}
        </form>
      ) : (
        <div className="flex items-center gap-2">
          <p className="min-w-0 flex-1 text-xs text-stone-600 dark:text-stone-300">
            Token saved <span aria-hidden="true">••••••••</span>
          </p>
          <button
            type="button"
            disabled={busy}
            onClick={() => setReplacing(true)}
            className={smallButton}
          >
            Replace
          </button>
          <button type="button" disabled={busy} onClick={removeToken} className={smallButton}>
            Remove
          </button>
        </div>
      )}
      {info.token === 'session' && (
        <p className="text-xs text-amber-800 dark:text-amber-300">
          This system has no credential store, so the token lasts until CortexMD quits.
        </p>
      )}
      <RepoList
        label="Repositories to bring in"
        repos={info.repos}
        choices={choices}
        busy={busy}
        onLoad={loadChoices}
        onChange={(repos) => saveRepos(repos, false)}
      />
      {/* Phones have no agent endpoint (docs/02 §6). */}
      {!isMobile && (
        <RepoList
          label="Agents may change issues in"
          repos={info.agentRepos}
          choices={choices}
          busy={busy}
          onLoad={loadChoices}
          onChange={(repos) => saveRepos(repos, true)}
        />
      )}
      <div className="flex items-center gap-2">
        <p role="status" className="min-w-0 flex-1 text-xs text-stone-600 dark:text-stone-300">
          {lastRefreshedText(status)}
        </p>
        <button
          type="button"
          disabled={busy || status?.refreshing || info.token === 'none'}
          onClick={refresh}
          className={smallButton}
        >
          Refresh now
        </button>
      </div>
      {problem && (
        <p className="text-xs text-amber-800 dark:text-amber-300" data-testid="github-problem">
          {problem}
        </p>
      )}
      {/* Always there, so a note coming or going never shifts the panel. */}
      <p
        aria-live="polite"
        className={`min-h-4 text-xs ${note?.kind === 'error' ? 'text-red-700 dark:text-red-300' : 'text-stone-500 dark:text-stone-400'}`}
      >
        {note?.text}
      </p>
    </Section>
  )
}

// Repositories as removable pills, with a picker to add one (RepoPicker).
function RepoList({ label, repos, choices, busy, onLoad, onChange }) {
  const id = useId()
  return (
    <div className="space-y-1">
      <p id={id} className="text-xs text-stone-600 dark:text-stone-300">
        {label}
      </p>
      {repos.length > 0 && (
        <ul aria-labelledby={id} className="flex flex-wrap gap-1">
          {repos.map((repo) => (
            <li
              key={repo}
              className="flex items-center gap-1 rounded-md bg-stone-100 py-0.5 pr-0.5 pl-1.5 text-xs dark:bg-stone-800"
            >
              {repo}
              <button
                type="button"
                disabled={busy}
                aria-label={`Remove ${repo}`}
                onClick={() => onChange(repos.filter((kept) => kept !== repo))}
                className="grid size-5 place-items-center rounded text-stone-500 transition-colors duration-[120ms] hover:bg-stone-200 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-700 dark:hover:text-stone-100"
              >
                <span aria-hidden="true">×</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <RepoPicker
        label={`Add to ${label.toLowerCase()}`}
        chosen={repos}
        choices={choices}
        busy={busy}
        onLoad={onLoad}
        onAdd={(repo) => onChange([...repos, repo])}
      />
    </div>
  )
}

function Section({ children }) {
  return (
    <SettingsSection
      id="github-heading"
      title="GitHub"
      description="Brings issues into CortexMD and keeps a copy on this device, so they work offline."
    >
      {children}
    </SettingsSection>
  )
}

const NO_CHOICES = { status: 'idle', repos: [], more: false, problem: null }

// The pickers' repositories as state; never rejects.
const fetchChoices = () =>
  githubAvailableRepos().then(
    (found) => ({ status: 'ready', ...found }),
    (error) => ({
      ...NO_CHOICES,
      status: 'ready',
      problem: { kind: 'failed', message: errorMessage(error) },
    }),
  )

// The settings as section state; never rejects.
const fetchInfo = () =>
  githubInfo().then(
    (info) => ({ info }),
    (error) => ({ error: errorMessage(error) }),
  )
