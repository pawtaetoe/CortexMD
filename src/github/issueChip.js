import { issueNumber, parseIssue } from './github.js'
import { briefOf, onBriefs } from './issueBriefs.js'

// `[[gh:owner/repo#12]]` in a note (docs/04 §3, References): a chip with the issue's state,
// number, title and assignee from the mirror, offline too; plain text when the mirror doesn't
// hold it. The Markdown stays the wikilink.

const PREFIX = 'gh:'

// The issue a wikilink `target` names, as `owner/repo#12`; null for a page link.
export function issueTarget(target) {
  if (!target?.startsWith(PREFIX)) return null
  const issue = target.slice(PREFIX.length).trim()
  return parseIssue(issue) ? issue : null
}

// The wikilink target linking to `issue`.
export const issueLink = (issue) => `${PREFIX}${issue}`

// Keeps `dom` showing `issue`'s chip until the returned function is called.
export function mountIssueChip(dom, issue) {
  const render = () => renderChip(dom, issue, briefOf(issue))
  render()
  return onBriefs(render)
}

// The `issues` option of the editor's `PageLinks` (pageLinkView.js).
export const ISSUE_CHIPS = { target: issueTarget, mount: mountIssueChip }

function renderChip(dom, issue, brief) {
  dom.classList.add('issue-chip')
  dom.classList.toggle('is-missing', !brief)
  dom.replaceChildren()
  if (!brief) {
    dom.textContent = issue
    dom.title =
      brief === null ? 'Not in the GitHub mirror yet. Refresh to bring it in.' : `Open ${issue}`
    return
  }
  const closed = brief.state === 'closed'
  dom.dataset.state = brief.state
  const state = part('issue-chip-state', closed ? '✓' : '○')
  state.setAttribute('aria-hidden', 'true')
  const assignee = brief.assignees[0]
  dom.append(
    state,
    part('sr-only', closed ? 'Closed issue ' : 'Open issue '),
    part('issue-chip-number', issueNumber(brief.issue)),
    part('issue-chip-title', brief.title),
    ...(assignee ? [part('issue-chip-assignee', `@${assignee}`)] : []),
  )
  dom.title = `${closed ? 'Closed' : 'Open'} · ${issue} · ${brief.title}`
}

function part(className, text) {
  const span = document.createElement('span')
  span.className = className
  span.textContent = text
  return span
}
