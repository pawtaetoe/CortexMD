import { useCallback, useEffect, useState } from 'react'
import { smallButton } from '../panels/settingsControls.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'
import { readStored, writeStored } from '../vault/deviceStore.js'
import { errorMessage } from '../vault/vault.js'
import {
  githubBoard,
  githubInfo,
  githubIssues,
  githubProjects,
  problemText,
  refreshGitHub,
  setIssueStatus,
} from './github.js'
import { IssueBoard } from './IssueBoard.jsx'
import { IssueList } from './IssueList.jsx'
import { lastRefreshedText } from './useGitHub.js'

const VIEWS = [
  { id: 'list', label: 'List' },
  { id: 'board', label: 'Board' },
]
const STATES = [
  { id: 'open', label: 'Open' },
  { id: 'closed', label: 'Closed' },
  { id: 'all', label: 'All' },
]
// What the view showed last, and the filters saved, kept on the device.
const SHOWN_KEY = 'cortexmd.issues'
const FILTERS_KEY = 'cortexmd.issueFilters'

// The Issues view (docs/04 §3, Views): one mirrored repository's issues as a List, filtered
// by state and label with filters kept on the device, or a Board by a project's Status or
// by label. The issue detail opens beside it.
// - `version`: goes up when the mirror changed; `status`: the mirror's, as `githubStatus`.
// - `onOpenIssue(issue)`: shows the issue detail; `onSettings()`: opens Settings.
// - `onManage(repo)`: opens Repository admin for the shown repository; given only while an
//   admin token is set.
export function IssuesView({
  version,
  status,
  onStatus,
  onOpenIssue,
  onSettings,
  onManage,
  onNews,
}) {
  // `{ repos }` from the settings, or `{ error }`; null until read.
  const [settings, setSettings] = useState(null)
  const [shown, setShown] = useState(() => readShown())
  const [filters, setFilters] = useState(() => readFilters())
  const [projects, setProjects] = useState([])
  // `{ issues }` or `{ board }` for `key`, or `{ error }`; null until read.
  const [data, setData] = useState(null)
  const [refreshing, setRefreshing] = useState(false)

  useEffect(() => {
    githubInfo().then(
      (info) => setSettings({ repos: info.repos }),
      (error) => setSettings({ error: errorMessage(error) }),
    )
  }, [version])

  const repos = settings?.repos ?? []
  const repo = repos.includes(shown.repo) ? shown.repo : repos[0]
  const project = projects.find((each) => each.id === shown.project) ?? null
  const change = (next) =>
    setShown((current) => {
      const updated = { ...current, ...next }
      writeStored(window.localStorage, SHOWN_KEY, updated)
      return updated
    })

  useEffect(() => {
    if (!repo) return
    githubProjects(repo).then(setProjects, () => setProjects([]))
  }, [repo, version])

  // The newest read wins; the last result stays until the next arrives.
  const { view, state, label } = shown
  const key = repo && JSON.stringify([view, repo, state, label, project?.id ?? null])
  const load = useCallback(() => {
    if (!key) return undefined
    let current = true
    const read =
      view === 'board'
        ? githubBoard(repo, project?.id).then((board) => ({ key, board }))
        : githubIssues(repo, state, label.trim()).then((issues) => ({ key, issues }))
    read.then(
      (result) => current && setData(result),
      (error) => current && setData({ key, error: errorMessage(error) }),
    )
    return () => {
      current = false
    }
  }, [key, view, repo, state, label, project])
  useEffect(() => load(), [load, version])

  const refresh = async () => {
    setRefreshing(true)
    try {
      onStatus(await refreshGitHub())
    } finally {
      setRefreshing(false)
    }
  }
  const move = (issue, value) => {
    onNews?.(`Moved ${issue.title} to ${value || 'No status'}`)
    setIssueStatus(issue.issue, project.id, value || null).catch((error) =>
      setData((current) => ({ ...current, moveError: errorMessage(error) })),
    )
  }
  const saveFilter = () => {
    const filter = { repo, state: shown.state, label: shown.label.trim() }
    const next = [...filters.filter((each) => filterName(each) !== filterName(filter)), filter]
    setFilters(next)
    writeStored(window.localStorage, FILTERS_KEY, next)
  }
  const removeFilter = (filter) => {
    const next = filters.filter((each) => each !== filter)
    setFilters(next)
    writeStored(window.localStorage, FILTERS_KEY, next)
  }

  const problem = problemText(status?.problem)
  const ready = data?.key === key ? data : null
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="sticky top-0 z-10 flex h-11 shrink-0 items-center gap-3 bg-white px-3 dark:bg-stone-950">
        <h1 className="text-sm font-semibold">Issues</h1>
        {repos.length > 0 && (
          <>
            <label className="sr-only" htmlFor="issues-repo">
              Repository
            </label>
            <select
              id="issues-repo"
              value={repo}
              onChange={(event) => change({ repo: event.target.value, project: null })}
              className={select}
            >
              {repos.map((each) => (
                <option key={each}>{each}</option>
              ))}
            </select>
            <SegmentedControl
              label="Show issues as"
              options={VIEWS}
              value={shown.view}
              onChange={(view) => change({ view })}
            />
          </>
        )}
        <span className="ml-auto hidden text-xs text-stone-500 sm:inline dark:text-stone-400">
          {lastRefreshedText(status)}
        </span>
        {onManage && repo && (
          <button
            type="button"
            title={`Manage ${repo} on GitHub`}
            onClick={() => onManage(repo)}
            className={smallButton}
          >
            Manage
          </button>
        )}
        <button
          type="button"
          disabled={refreshing || status?.refreshing}
          onClick={refresh}
          className={smallButton}
        >
          Refresh
        </button>
      </div>
      {problem && (
        <p className="mx-6 mt-2 shrink-0 rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">
          {problem}
        </p>
      )}
      {settings?.error ? (
        <p role="alert" className="px-6 pt-4 text-sm">
          Couldn’t read the GitHub settings. {settings.error}
        </p>
      ) : settings && repos.length === 0 ? (
        <div className="px-6 pt-6 text-sm text-stone-600 dark:text-stone-300">
          <p>No repositories are brought in yet.</p>
          <button
            type="button"
            onClick={onSettings}
            className="mt-2 rounded-md bg-indigo-600 px-3 py-1.5 font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400"
          >
            Open Settings
          </button>
        </div>
      ) : (
        <>
          <div className="flex shrink-0 flex-wrap items-center gap-2 px-6 pt-4 pb-3">
            {shown.view === 'list' ? (
              <>
                <SegmentedControl
                  label="Issue state"
                  options={STATES}
                  value={shown.state}
                  onChange={(state) => change({ state })}
                />
                <label className="sr-only" htmlFor="issues-label">
                  Label
                </label>
                <input
                  id="issues-label"
                  type="search"
                  placeholder="Label"
                  value={shown.label}
                  onChange={(event) => change({ label: event.target.value })}
                  className={`${select} w-32`}
                />
                <button type="button" onClick={saveFilter} className={smallButton}>
                  Save filter
                </button>
                <SavedFilters
                  filters={filters.filter((each) => each.repo === repo)}
                  onApply={(filter) => change({ state: filter.state, label: filter.label })}
                  onRemove={removeFilter}
                />
              </>
            ) : (
              <>
                <label className="sr-only" htmlFor="issues-board">
                  Board
                </label>
                <select
                  id="issues-board"
                  value={project?.id ?? ''}
                  onChange={(event) => change({ project: event.target.value || null })}
                  className={select}
                >
                  <option value="">Open issues by label</option>
                  {projects.map((each) => (
                    <option key={each.id} value={each.id}>
                      {each.title} by Status
                    </option>
                  ))}
                </select>
                {project && !status?.statusMoves && (
                  <span className="text-xs text-stone-500 dark:text-stone-400">
                    Cards move once the token has the project scope.
                  </span>
                )}
              </>
            )}
          </div>
          {ready?.moveError && (
            <p
              role="alert"
              className="mx-6 mb-3 shrink-0 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
            >
              <span aria-hidden="true">⚠ </span>
              Couldn’t move the card. {ready.moveError}
            </p>
          )}
          {ready?.error ? (
            <div role="alert" className="mx-6 flex items-center gap-3 text-sm">
              <span className="min-w-0 flex-1">Couldn’t read the issues. {ready.error}</span>
              <button type="button" onClick={load} className={smallButton}>
                Retry
              </button>
            </div>
          ) : !ready ? (
            // Static, the shape of the rows to come.
            <div aria-hidden="true" className="space-y-2 px-6">
              {[0, 1, 2].map((row) => (
                <div key={row} className="h-8 rounded-md bg-stone-100 dark:bg-stone-800" />
              ))}
            </div>
          ) : ready.board ? (
            <IssueBoard
              board={ready.board}
              project={project}
              canMove={Boolean(status?.statusMoves)}
              onOpen={onOpenIssue}
              onMove={move}
            />
          ) : ready.issues.length === 0 ? (
            <p className="px-6 text-sm text-stone-600 dark:text-stone-300">
              {status?.lastRefreshed || status?.problem
                ? 'No issues match.'
                : 'No issues yet. Refresh to bring them in.'}
            </p>
          ) : (
            <IssueList issues={ready.issues} onOpen={onOpenIssue} />
          )}
        </>
      )}
    </div>
  )
}

function SavedFilters({ filters, onApply, onRemove }) {
  if (!filters.length) return null
  return (
    <ul aria-label="Saved filters" className="flex flex-wrap gap-1">
      {filters.map((filter) => (
        <li
          key={filterName(filter)}
          className="flex items-center rounded-md bg-stone-100 text-xs dark:bg-stone-800"
        >
          <button
            type="button"
            onClick={() => onApply(filter)}
            className="rounded-l-md py-1 pr-1 pl-2 transition-colors duration-[120ms] hover:bg-stone-200 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-700"
          >
            {filterName(filter)}
          </button>
          <button
            type="button"
            aria-label={`Remove filter ${filterName(filter)}`}
            onClick={() => onRemove(filter)}
            className="rounded-r-md px-1.5 py-1 text-stone-500 transition-colors duration-[120ms] hover:bg-stone-200 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-700 dark:hover:text-stone-100"
          >
            <span aria-hidden="true">×</span>
          </button>
        </li>
      ))}
    </ul>
  )
}

// "Open · bug", as a saved filter shows.
const filterName = ({ state, label }) =>
  [STATES.find((each) => each.id === state)?.label ?? state, label].filter(Boolean).join(' · ')

function readShown() {
  const stored = readStored(window.localStorage, SHOWN_KEY) ?? {}
  return {
    repo: typeof stored.repo === 'string' ? stored.repo : null,
    view: stored.view === 'board' ? 'board' : 'list',
    state: STATES.some((each) => each.id === stored.state) ? stored.state : 'open',
    label: typeof stored.label === 'string' ? stored.label : '',
    project: typeof stored.project === 'string' ? stored.project : null,
  }
}

function readFilters() {
  const stored = readStored(window.localStorage, FILTERS_KEY)
  if (!Array.isArray(stored)) return []
  return stored.filter((each) => typeof each?.repo === 'string' && typeof each.state === 'string')
}

const select =
  'rounded-md border border-stone-200 bg-white px-2 py-1 text-sm text-stone-900 outline-none transition-colors duration-[120ms] focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-900 dark:text-stone-100 dark:focus-visible:ring-indigo-900'
