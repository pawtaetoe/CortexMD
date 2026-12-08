import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { TagEditor } from '../editor/components/PropertyBar.jsx'
import { PropertyMenu } from '../editor/components/PropertyMenu.jsx'
import { smallButton } from '../panels/settingsControls.js'
import { AddToPeersOffer, PeerPicks, isPeerLogin, usePeers } from '../peers/PeerPicks.jsx'
import { useCompact } from '../ui/compact.js'
import { isComposing } from '../ui/keys.js'
import { trapTab } from '../ui/trapTab.js'
import { errorMessage } from '../vault/vault.js'
import {
  commentOnIssue,
  createIssueNote,
  editGitHubIssue,
  githubIssue,
  githubProjects,
  issueNumber,
  parseIssue,
  resolveIssueEdit,
  setIssueStatus,
} from './github.js'
import { StatePill, StatusPill, TypePill, statusOptions } from './issuePills.jsx'
import { OpNotices } from './OpNotices.jsx'

const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// One issue from the mirror (docs/04 §3, Views): its title, state, labels, assignees and
// Status to change, body, sub-issues as a checklist, comments to add to, and its queued
// changes with any conflict to settle. A side sheet on desktop, a bottom sheet on a phone.
// Edits queue and reach GitHub on the next refresh.
// - `issue`: `owner/repo#12`; `version` goes up when the mirror changed, reading it again.
// - `onOpenIssue(issue)`: shows another, a sub-issue or parent.
// - `onOpenNote(entry)`: opens the note Create linked note made, `{ path, title }`.
// - `statusMoves`: this token may move project items.
export function IssueDetail({ issue, version, statusMoves, onOpenIssue, onOpenNote, onClose }) {
  const compact = useCompact()
  const dialog = useRef(null)
  // `{ detail }` or `{ error }`; null until read.
  const [loaded, setLoaded] = useState(null)
  const [projects, setProjects] = useState([])
  const [busy, setBusy] = useState(null)
  const [failure, setFailure] = useState('')
  const repo = parseIssue(issue)?.repo
  const { peers, reload: reloadPeers } = usePeers()
  // An assignee typed by hand, offered for Peers; `news` says what the offer did.
  const [offer, setOffer] = useState(null)
  const [news, setNews] = useState('')

  const load = useCallback(
    () =>
      githubIssue(issue).then(
        (detail) => setLoaded({ detail }),
        (error) => setLoaded({ error: errorMessage(error) }),
      ),
    [issue],
  )
  useEffect(() => {
    load()
  }, [load, version])
  useEffect(() => {
    if (!repo) return
    githubProjects(repo).then(setProjects, () => setProjects([]))
  }, [repo, version])
  useEffect(() => dialog.current?.focus(), [issue])

  // One change at a time; the mirror's change event reads the issue again.
  const run = async (what, action) => {
    if (busy) return false
    setBusy(what)
    setFailure('')
    setNews('')
    try {
      await action()
      await load()
      return true
    } catch (error) {
      setFailure(errorMessage(error))
      return false
    } finally {
      setBusy(null)
    }
  }

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    if (event.key === 'Escape') {
      event.preventDefault()
      onClose()
    } else if (event.key === 'Tab') {
      trapTab(event, dialog.current)
    }
  }

  const detail = loaded?.detail
  const summary = detail?.summary
  const edit = (what, change) => run(what, () => editGitHubIssue(issue, change, summary.updated_at))

  const panel = (
    <div
      ref={dialog}
      role="dialog"
      aria-modal={compact || undefined}
      aria-labelledby="issue-heading"
      tabIndex={-1}
      onKeyDown={onKeyDown}
      className={`flex flex-col bg-white outline-none dark:bg-stone-900 ${
        compact
          ? 'sheet-up-enter max-h-[85vh] w-full rounded-t-2xl border-t border-stone-200 pb-[env(safe-area-inset-bottom)] shadow-2xl shadow-stone-900/20 dark:border-stone-700 dark:shadow-black/50'
          : 'sheet-enter fixed top-11 right-0 bottom-0 z-20 w-96 border-l border-stone-200 dark:border-stone-700'
      }`}
    >
      <header className="flex items-center gap-2 border-b border-stone-200 px-4 py-2 dark:border-stone-700">
        <h2 id="issue-heading" className="min-w-0 flex-1 truncate text-sm font-semibold">
          {repo} <span className="font-normal text-stone-500">{issueNumber(issue)}</span>
        </h2>
        <button type="button" onClick={onClose} aria-label="Close issue" className={iconButton}>
          <span aria-hidden="true">×</span>
        </button>
      </header>
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4 text-sm">
        {loaded?.error ? (
          <div role="alert" className="space-y-2">
            <p>Couldn’t read this issue. {loaded.error}</p>
            <button type="button" onClick={load} className={smallButton}>
              Retry
            </button>
          </div>
        ) : !detail ? (
          // Static, the shape of what comes.
          <div aria-hidden="true" className="space-y-2">
            <div className="h-6 w-3/4 rounded-md bg-stone-100 dark:bg-stone-800" />
            <div className="h-24 rounded-md bg-stone-100 dark:bg-stone-800" />
          </div>
        ) : (
          <>
            <OpNotices
              ops={detail.ops}
              busy={busy}
              onResolve={(opId, keep) => run(opId, () => resolveIssueEdit(opId, keep))}
            />
            <TitleField
              key={summary.updated_at}
              title={summary.title}
              onCommit={(title) => edit('title', { title })}
            />
            <div className="flex flex-wrap items-center gap-2">
              <StatePill state={summary.state} />
              {detail.issue_type && <TypePill name={detail.issue_type} />}
              <button
                type="button"
                disabled={Boolean(busy)}
                onClick={() =>
                  edit('state', { state: summary.state === 'open' ? 'closed' : 'open' })
                }
                className={smallButton}
              >
                {summary.state === 'open' ? 'Close issue' : 'Reopen issue'}
              </button>
            </div>
            <Field label="Labels">
              {(id) => (
                <TagEditor
                  id={id}
                  tags={summary.labels}
                  onChange={(labels) => edit('labels', { labels })}
                />
              )}
            </Field>
            <Field label="Assignees">
              {(id) => (
                <TagEditor
                  id={id}
                  tags={summary.assignees}
                  onChange={(assignees) => {
                    const typed = assignees.find(
                      (login) => !summary.assignees.includes(login) && !isPeerLogin(peers, login),
                    )
                    setOffer(typed ?? null)
                    edit('assignees', { assignees })
                  }}
                />
              )}
            </Field>
            <PeerPicks
              peers={peers}
              taken={summary.assignees}
              disabled={Boolean(busy)}
              onPick={(login) => edit('assignees', { assignees: [...summary.assignees, login] })}
              onChanged={reloadPeers}
            />
            {offer && (
              <AddToPeersOffer
                login={offer}
                onDone={(text) => {
                  setOffer(null)
                  setNews(text)
                  if (text) reloadPeers()
                }}
              />
            )}
            {detail.statuses.map((status) => (
              <StatusField
                key={status.project_id}
                status={status}
                project={projects.find((project) => project.id === status.project_id)}
                canMove={statusMoves}
                onChange={(next) =>
                  run('status', () => setIssueStatus(issue, status.project_id, next || null))
                }
              />
            ))}
            {detail.parent && (
              <p className="text-xs text-stone-500 dark:text-stone-400">
                Part of{' '}
                <button
                  type="button"
                  onClick={() => onOpenIssue(detail.parent)}
                  className={linkButton}
                >
                  {detail.parent}
                </button>
              </p>
            )}
            <section aria-label="Description" className="whitespace-pre-wrap break-words">
              {visibleBody(detail.body) || (
                <span className="text-stone-500 dark:text-stone-400">No description.</span>
              )}
            </section>
            {detail.sub_issues.length > 0 && (
              <SubIssues issues={detail.sub_issues} onOpen={onOpenIssue} />
            )}
            <Comments
              comments={detail.comments}
              busy={busy === 'comment'}
              onAdd={(body) => run('comment', () => commentOnIssue(issue, body))}
            />
            <button
              type="button"
              disabled={Boolean(busy)}
              onClick={() =>
                run('note', async () => {
                  onOpenNote(await createIssueNote(issue))
                })
              }
              className={smallButton}
            >
              Create linked note
            </button>
          </>
        )}
        {/* Always there, so a failure coming or going never shifts the sheet. */}
        <p
          aria-live="polite"
          className={`min-h-4 text-xs ${failure ? 'text-red-700 dark:text-red-300' : 'text-stone-500 dark:text-stone-400'}`}
        >
          {failure || news}
        </p>
      </div>
    </div>
  )

  if (!compact) return panel
  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        onClose()
      }}
    >
      {panel}
    </div>
  )
}

// The title, written when left or on Enter; Escape puts it back.
function TitleField({ title, onCommit }) {
  const [draft, setDraft] = useState(title)
  const commit = () => {
    const next = draft.trim()
    if (next && next !== title) onCommit(next)
    else setDraft(title)
  }
  return (
    <input
      aria-label="Title"
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (isComposing(event)) return
        if (event.key === 'Enter') {
          event.preventDefault()
          commit()
        } else if (event.key === 'Escape' && draft !== title) {
          event.preventDefault()
          event.stopPropagation()
          setDraft(title)
        }
      }}
      className="w-full rounded-md bg-transparent px-1 py-0.5 text-lg font-semibold outline-none transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:bg-stone-100 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:hover:bg-stone-800 dark:focus-visible:bg-stone-800 dark:focus-visible:ring-indigo-900"
    />
  )
}

function Field({ label, children }) {
  const id = useId()
  return (
    <div className="space-y-1">
      <label htmlFor={id} className="block text-xs text-stone-500 dark:text-stone-400">
        {label}
      </label>
      {children(id)}
    </div>
  )
}

// The issue's Status on one project, changed from its menu when the token may.
function StatusField({ status, project, canMove, onChange }) {
  const labelId = useId()
  return (
    <div className="space-y-1">
      <p id={labelId} className="text-xs text-stone-500 dark:text-stone-400">
        Status · {status.project}
      </p>
      <PropertyMenu
        labelledBy={labelId}
        value={status.status}
        options={statusOptions(project?.status_options ?? [status.status])}
        renderValue={(option) => <StatusPill name={option.label} />}
        onChange={onChange}
        readOnly={!canMove || !project?.can_update}
      />
    </div>
  )
}

// Sub-issues as a checklist with their progress; done is closed on GitHub.
function SubIssues({ issues, onOpen }) {
  const done = issues.filter((sub) => sub.state === 'closed').length
  const headingId = useId()
  return (
    <section aria-labelledby={headingId} className="space-y-2">
      <h3 id={headingId} className="flex items-center gap-2 text-xs font-medium">
        Sub-issues
        <span className="font-normal text-stone-500 dark:text-stone-400">
          {done} of {issues.length} done
        </span>
      </h3>
      <div
        role="progressbar"
        aria-labelledby={headingId}
        aria-valuemin={0}
        aria-valuemax={issues.length}
        aria-valuenow={done}
        className="h-1.5 overflow-hidden rounded-full bg-stone-100 dark:bg-stone-800"
      >
        <div
          className="h-full origin-left rounded-full bg-emerald-500 transition-transform duration-[160ms]"
          style={{ transform: `scaleX(${done / issues.length})` }}
        />
      </div>
      <ul className="space-y-1">
        {issues.map((sub) => (
          <li key={sub.issue} className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={sub.state === 'closed'}
              readOnly
              aria-label={`${sub.title}, ${sub.state === 'closed' ? 'closed' : 'open'}`}
              tabIndex={-1}
              className="pointer-events-none size-4 accent-emerald-600"
            />
            <button
              type="button"
              onClick={() => onOpen(sub.issue)}
              className={`${linkButton} min-w-0 truncate text-left ${sub.state === 'closed' ? 'text-stone-500 line-through dark:text-stone-400' : ''}`}
            >
              {sub.title}
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}

function Comments({ comments, busy, onAdd }) {
  const [draft, setDraft] = useState('')
  const headingId = useId()
  const add = async (event) => {
    event.preventDefault()
    const body = draft.trim()
    if (body && (await onAdd(body))) setDraft('')
  }
  return (
    <section aria-labelledby={headingId} className="space-y-2">
      <h3 id={headingId} className="text-xs font-medium">
        Comments
      </h3>
      <ul className="space-y-2">
        {comments.map((comment) => (
          <li key={comment.id} className="rounded-lg bg-stone-50 px-3 py-2 dark:bg-stone-800/60">
            <p className="text-xs text-stone-500 dark:text-stone-400">
              {comment.author ? `@${comment.author}` : 'You'} ·{' '}
              {comment.pending ? 'Waiting to send' : WHEN.format(new Date(comment.created_at))}
            </p>
            <p className="mt-1 break-words whitespace-pre-wrap">{comment.body}</p>
          </li>
        ))}
      </ul>
      <form onSubmit={add} className="space-y-2">
        <textarea
          aria-label="Add a comment"
          placeholder="Add a comment"
          value={draft}
          rows={3}
          onChange={(event) => setDraft(event.target.value)}
          className="w-full resize-y rounded-md border border-stone-200 bg-white px-2 py-1 text-sm outline-none transition-colors duration-[120ms] focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-900 dark:focus-visible:ring-indigo-900"
        />
        <button type="submit" disabled={busy || !draft.trim()} className={smallButton}>
          Comment
        </button>
      </form>
    </section>
  )
}

// The body without the marker CortexMD adds to find an issue it created.
const visibleBody = (body) => body.replace(/\n*<!-- cortex-op:[^>]*-->\s*$/, '').trim()

const iconButton =
  'grid size-7 place-items-center rounded-md text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800 dark:hover:text-stone-100'

const linkButton =
  'rounded text-indigo-700 underline decoration-indigo-300 underline-offset-2 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-indigo-300 dark:decoration-indigo-700'
