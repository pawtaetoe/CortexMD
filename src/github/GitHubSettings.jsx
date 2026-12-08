import { useCallback, useEffect, useId, useState } from 'react'
import { errorMessage } from '../vault/vault.js'
import { smallButton } from '../panels/settingsControls.js'
import { isMobile } from '../ui/compact.js'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { ActionNote } from './admin/AdminSection.jsx'
import { AdminTokenSettings } from './AdminTokenSettings.jsx'
import { RepoPicker } from './RepoPicker.jsx'
import { TokenField } from './TokenField.jsx'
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
// Refresh now with how the last refresh went; then the admin token.
// - `onManage()`: opens the Repository admin tab.
export function GitHubSettings({ onManage }) {
  // `{ info }` as githubInfo gives it, or `{ error }`; null until loaded.
  const [loaded, setLoaded] = useState(null)
  const [status, setStatus] = useGitHubStatus()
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
  const saveToken = async (token) => {
    const saved = await run(() => setGitHubToken(token), 'Saved the token. Refreshing…')
    if (saved) setChoices(NO_CHOICES)
    return saved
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
      <TokenField
        label="Personal access token (classic)"
        hint="Give it the repo and project scopes. It is kept in this device’s credential store."
        placeholder="ghp_…"
        saved={info.token !== 'none'}
        savedText="Token saved"
        busy={busy}
        onSave={saveToken}
        onRemove={removeToken}
      />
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
      <ActionNote note={note} />
      <AdminTokenSettings onManage={onManage} />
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
