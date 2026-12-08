// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { IssueDetail } from '../IssueDetail.jsx'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
Element.prototype.scrollIntoView = () => {}

const ISSUE = 'o/app#3'
const DETAIL = {
  summary: {
    issue: ISSUE,
    title: 'Fix the thing',
    state: 'open',
    labels: [],
    assignees: ['kim'],
    updated_at: '2026-12-01T10:00:00Z',
    pending: false,
  },
  body: '',
  author: 'kim',
  milestone: null,
  issue_type: null,
  created_at: '2026-12-01T09:00:00Z',
  statuses: [],
  parent: null,
  sub_issues: [],
  comments: [],
  ops: [],
}
const PEERS = [
  { id: '1', name: 'Kim', email: 'k@example.com', user: null, githubLogin: 'kim' },
  { id: '2', name: 'Lee', email: 'l@example.com', user: null, githubLogin: 'lee' },
]

let root, container

beforeEach(async () => {
  vi.clearAllMocks()
  const answers = {
    github_issue: DETAIL,
    github_projects: [],
    peers_list: { peers: PEERS, kept: 'device' },
    github_edit_issue: null,
  }
  invoke.mockImplementation((command) => Promise.resolve(answers[command] ?? null))
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  await act(async () =>
    root.render(
      <IssueDetail
        issue={ISSUE}
        version={0}
        statusMoves={false}
        onOpenIssue={vi.fn()}
        onOpenNote={vi.fn()}
        onClose={vi.fn()}
      />,
    ),
  )
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const edits = () => invoke.mock.calls.filter(([command]) => command === 'github_edit_issue')

describe('IssueDetail assignees', () => {
  it('offers peers not yet assigned, adding one picked', async () => {
    expect(button('Kim@kim')).toBeUndefined()
    await act(async () => button('Lee@lee').click())
    expect(edits()[0][1].edit).toEqual({ assignees: ['kim', 'lee'] })
  })

  it('offers Peers for an assignee typed by hand', async () => {
    const field = container.querySelector('#' + CSS.escape(labelFor('Assignees')))
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, 'zed')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () =>
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })),
    )
    expect(edits()[0][1].edit).toEqual({ assignees: ['kim', 'zed'] })
    expect(container.textContent).toContain('Keep @zed in your Peers to pick next time?')
  })
})

// The id of the field a label names.
function labelFor(text) {
  const label = [...container.querySelectorAll('label')].find((each) => each.textContent === text)
  return label.htmlFor
}
