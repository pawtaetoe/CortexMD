import { useEffect, useState } from 'react'
import { smallButton } from '../../panels/settingsControls.js'
import { ConfirmSheet } from '../../ui/ConfirmSheet.jsx'
import { errorMessage } from '../../vault/vault.js'
import { adminRepos } from '../admin.js'
import { RepoPicker } from '../RepoPicker.jsx'
import { Actions } from './Actions.jsx'
import { AdminSection } from './AdminSection.jsx'
import { Collaborators } from './Collaborators.jsx'
import { DeployKeys } from './DeployKeys.jsx'
import { RepoSettings } from './RepoSettings.jsx'
import { Rulesets } from './Rulesets.jsx'
import { Secrets } from './Secrets.jsx'
import { Webhooks } from './Webhooks.jsx'

const SWITCHING = {
  verb: 'Manage',
  typedHint: 'Not in the list; GitHub checks the admin token reaches it',
  noMatch: 'No repositories match. Type owner/name to manage another.',
  noneLeft: 'The admin token administers no other repository.',
}

// The areas, top to bottom (docs/04 §5).
const SECTIONS = [
  [
    'Settings',
    'Description, topics, visibility, default branch, features and merging.',
    RepoSettings,
  ],
  ['Collaborators', 'Who has access, and with which role.', Collaborators],
  ['Secrets & variables', 'Values workflows and Dependabot read. Secrets are write-only.', Secrets],
  ['Branch rulesets', 'Rules branches must follow, such as requiring a pull request.', Rulesets],
  ['Actions', 'Workflow runs, and starting a workflow by hand.', Actions],
  ['Webhooks', 'Addresses GitHub tells about events in this repository.', Webhooks],
  ['Deploy keys', 'SSH keys that reach only this repository.', DeployKeys],
]

// The Repository admin tab (docs/04 §5): a picker over the repositories the admin token
// administers, then each area, loading as it comes into sight. Every change reaches GitHub at
// once; nothing is queued.
// - `tokenSet`: an admin token is saved; without one, it only points to Settings.
// - `repo`: the repository managed, or null; `onRepo(name)`: another was picked.
// - `onSettings()`: opens Settings.
export function AdminView({ tokenSet, repo, onRepo, onSettings }) {
  // Read on opening, which also asks a locked phone to unlock.
  const [choices, setChoices] = useState(PENDING)
  // The confirmation asked for, as ConfirmSheet's props, or null.
  const [asking, setAsking] = useState(null)

  const loadChoices = () => {
    setChoices(PENDING)
    fetchChoices().then(setChoices)
  }
  useEffect(() => {
    if (!tokenSet) return undefined
    let current = true
    fetchChoices().then((found) => current && setChoices(found))
    return () => {
      current = false
    }
  }, [tokenSet])

  if (!tokenSet) {
    return (
      <Page>
        <p className="text-sm text-stone-600 dark:text-stone-300">
          Add an admin token in Settings → GitHub to manage repositories.
        </p>
        <button type="button" onClick={onSettings} className={`${smallButton} mt-3`}>
          Open Settings
        </button>
      </Page>
    )
  }

  return (
    <Page>
      <div className="space-y-2">
        <p className="truncate text-lg font-medium text-stone-800 dark:text-stone-100">
          {repo ?? 'No repository picked yet'}
        </p>
        <RepoPicker
          label={repo ? 'Manage another repository' : 'Repository to manage'}
          chosen={repo ? [repo] : []}
          choices={choices}
          busy={false}
          onLoad={() => choices.problem && loadChoices()}
          onAdd={(name) => {
            onRepo(name)
            return true
          }}
          wording={SWITCHING}
        />
        {choices.problem && (
          <div role="alert" className="flex items-center gap-3 text-sm">
            <span aria-hidden="true">⚠</span>
            <span className="min-w-0 flex-1">
              Couldn’t list the repositories. {choices.problem.message}
            </span>
            <button type="button" onClick={loadChoices} className={smallButton}>
              Retry
            </button>
          </div>
        )}
      </div>
      {repo ? (
        // Keyed by repository, so each area starts afresh for another.
        <div key={repo} className="mt-10 space-y-12">
          {SECTIONS.map(([title, description, Area]) => (
            <AdminSection key={title} title={title} description={description}>
              <Area repo={repo} confirm={setAsking} />
            </AdminSection>
          ))}
        </div>
      ) : (
        <p className="mt-6 text-sm text-stone-500 dark:text-stone-400">
          Pick a repository above to see its settings, people, secrets and automation.
        </p>
      )}
      {asking && <ConfirmSheet {...asking} onClose={() => setAsking(null)} />}
    </Page>
  )
}

function Page({ children }) {
  return (
    <div className="mx-auto w-full max-w-3xl px-4 pt-10 pb-24 md:px-12">
      <h1 className="text-2xl font-semibold text-stone-900 dark:text-stone-100">
        Repository admin
      </h1>
      <p className="mt-1 mb-6 text-sm text-stone-500 dark:text-stone-400">
        Changes reach GitHub at once with the admin token. Nothing is queued.
      </p>
      {children}
    </div>
  )
}

const PENDING = { status: 'pending', repos: [], more: false, problem: null }

// The picker's repositories as state; never rejects.
const fetchChoices = () =>
  adminRepos().then(
    (repos) => ({ status: 'ready', repos, more: repos.length >= 500, problem: null }),
    (error) => ({
      ...PENDING,
      status: 'ready',
      problem: { kind: 'failed', message: errorMessage(error) },
    }),
  )
