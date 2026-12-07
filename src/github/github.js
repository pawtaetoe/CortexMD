import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

// Thin wrappers over the GitHub Work tier's commands (src-tauri/src/github_commands.rs).
// Issues are named as `owner/repo#12`, or `owner/repo#local-<uuid>` until GitHub numbers one
// created offline. Reads come from this device's mirror; writes queue and reach GitHub on the
// next refresh. Failures reject as vault.js's do; show them through `errorMessage`.

// Settings → GitHub: `{ token, repos, agentRepos }`, `token` 'none', 'saved' or 'session'
// (no credential store, so it lasts until CortexMD quits). Never the token itself.
export const githubInfo = () => invoke('github_info')

// Keeps the work token and refreshes; resolves as `githubInfo`. Rejects with a message when
// it isn't a token's shape.
export const setGitHubToken = (token) => invoke('github_set_token', { token })

export const removeGitHubToken = () => invoke('github_remove_token')

// The repositories to mirror, or with `agents` the ones agents may write to, as `owner/name`;
// resolves as `githubInfo`, rejects naming one that isn't a repository.
export const setGitHubRepos = (repos, agents) => invoke('github_set_repos', { repos, agents })

// The repositories the token reaches, read from GitHub now: `{ repos: [{ name, private,
// description }], more, problem }`, newest pushed first; `more` when there were more than were
// read; `problem` as a status's when none could be listed.
export const githubAvailableRepos = () => invoke('github_available_repos')

// The words the repository picker shows for its `problem`; typing owner/name still works.
export function pickerProblemText(problem) {
  switch (problem?.kind) {
    case undefined:
      return null
    case 'noToken':
      return 'Save a token above to pick from your repositories, or type owner/name.'
    case 'badToken':
      return 'GitHub refused this token, so your repositories can’t be listed. Replace it above.'
    case 'offline':
      return 'GitHub can’t be reached, so your repositories can’t be listed. Type owner/name instead.'
    case 'rateLimited':
      return 'GitHub asked CortexMD to slow down. Try again in a minute, or type owner/name.'
    default:
      return `Couldn’t list your repositories. ${problem.message ?? ''}`.trim()
  }
}

// `{ refreshing, lastRefreshed, problem, statusMoves }`: `lastRefreshed` unix seconds, null
// until a refresh finishes this session; `problem` null, or `{ kind }` with kind 'noToken',
// 'badToken', 'missingScope' (with `repo`), 'offline', 'rateLimited' or 'failed' (with
// `message`); `statusMoves` true when this token may move project items between columns.
export const githubStatus = () => invoke('github_status')

// Sends queued edits and refreshes now, then resolves as `githubStatus`.
export const refreshGitHub = () => invoke('github_refresh')

// The repository's mirrored projects: `[{ id, owner, number, title, can_update,
// status_options }]`.
export const githubProjects = (repo) => invoke('github_projects', { repo })

// Issues of `repo` newest first: `status` 'open', 'closed' or 'all'; `label` optional. Each
// `{ issue, title, state, labels, assignees, updated_at, pending }`.
export const githubIssues = (repo, status, label) =>
  invoke('github_issues', { repo, status, label: label || null })

// A board: `{ columns: [{ name, issues }] }`, by Status for a `project` id, else the
// repository's open issues by label; `name` null for the column of those without one.
export const githubBoard = (repo, project) =>
  invoke('github_board', { repo, project: project ?? null })

// The issue detail: `{ summary, body, author, milestone, issue_type, created_at, statuses,
// parent, sub_issues, comments, ops }`, `ops` its queued, conflicted or failed edits.
export const githubIssue = (issue) => invoke('github_issue', { issue })

// What each chip shows, in order: `{ issue, state, title, assignees, updated_at }` or null.
export const githubBriefs = (issues) => invoke('github_briefs', { issues })

// Queues a new issue; resolves to `{ op_id, status, target }`, `target` its local name.
export const createGitHubIssue = (repo, title, body = '') =>
  invoke('github_create_issue', { repo, title, body })

// Queues `edit` (`{ title?, state?, labels?, assignees? }`) over the issue as read at
// `baseUpdatedAt`; rejects with STALE_REV when the mirror has a newer one.
export const editGitHubIssue = (issue, edit, baseUpdatedAt) =>
  invoke('github_edit_issue', { issue, edit, baseUpdatedAt })

export const commentOnIssue = (issue, body) => invoke('github_comment', { issue, body })

// Moves the issue to `status` on the project's board; null clears it.
export const setIssueStatus = (issue, project, status) =>
  invoke('github_set_status', { issue, project, status })

// Settles a conflicted edit: 'mine' sends it again over GitHub's values, 'theirs' drops it.
export const resolveIssueEdit = (opId, keep) => invoke('github_resolve', { opId, keep })

// A page linking back to the issue, titled as it; resolves to `{ path, title }`.
export const createIssueNote = (issue) => invoke('github_issue_note', { issue })

// Calls `handler()` whenever the mirror changed. Resolves to a function that stops listening.
export const onGitHubChanged = (handler) => listen('github-changed', () => handler())

// Calls `handler(status)`, as `githubStatus` gives it, whenever it changes.
export const onGitHubStatus = (handler) =>
  listen('github-status', (event) => handler(event.payload))

// The words Settings and the Issues view show for a status's `problem`.
export function problemText(problem) {
  switch (problem?.kind) {
    case undefined:
      return null
    case 'noToken':
      return 'Add a GitHub token to bring in issues.'
    case 'badToken':
      return 'GitHub refused this token. It may have expired or been revoked. Replace it.'
    case 'missingScope':
      return `GitHub refused access to ${problem.repo || 'a repository'}. Check the name, and that the token has the repo and project scopes.`
    case 'offline':
      return 'GitHub can’t be reached. Showing the issues as last refreshed.'
    case 'rateLimited':
      return 'GitHub asked CortexMD to slow down. It will refresh again shortly.'
    default:
      return `Refreshing from GitHub failed. ${problem.message ?? ''}`.trim()
  }
}

// `owner/repo#12` → `{ repo, number }`; null for anything else.
export function parseIssue(text) {
  const match = /^([\w.-]+\/[\w.-]+)#(\d+|local-[0-9a-f-]+)$/i.exec(text ?? '')
  return match && { repo: match[1], number: match[2] }
}

// `#12`, or a placeholder while GitHub hasn't numbered an issue made offline.
export function issueNumber(issue) {
  const number = parseIssue(issue)?.number ?? ''
  return number.startsWith('local-') ? 'new' : `#${number}`
}
