// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { githubBoard, githubInfo, githubIssues, githubProjects, setIssueStatus } from '../github.js'
import { IssuesView } from '../IssuesView.jsx'

vi.mock('../github.js', async (actual) => ({
  ...(await actual()),
  githubBoard: vi.fn(),
  githubInfo: vi.fn(),
  githubIssues: vi.fn(),
  githubProjects: vi.fn(),
  refreshGitHub: vi.fn(),
  setIssueStatus: vi.fn(),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const issue = (number, title, extra = {}) => ({
  issue: `o/r#${number}`,
  title,
  state: 'open',
  labels: [],
  assignees: [],
  updated_at: `2026-12-0${number}T10:00:00Z`,
  pending: false,
  ...extra,
})
const FIRST = issue(1, 'First', { labels: ['bug'], assignees: ['alice'] })
const SECOND = issue(2, 'Second', { pending: true })
const ROADMAP = {
  id: 'P_1',
  owner: 'o',
  number: 1,
  title: 'Roadmap',
  can_update: true,
  status_options: ['Todo', 'In Progress', 'Done'],
}
const STATUS = { refreshing: false, lastRefreshed: 1_800_000_000, problem: null, statusMoves: true }

let root, container, props

async function render(extra = {}) {
  props = {
    version: 0,
    status: STATUS,
    onStatus: vi.fn(),
    onOpenIssue: vi.fn(),
    onSettings: vi.fn(),
    onNews: vi.fn(),
    ...extra,
  }
  await act(async () => root.render(<IssuesView {...props} />))
}

beforeEach(() => {
  vi.clearAllMocks()
  window.localStorage.clear()
  githubInfo.mockResolvedValue({ token: 'saved', repos: ['o/r'], agentRepos: [] })
  githubIssues.mockResolvedValue([FIRST, SECOND])
  githubProjects.mockResolvedValue([ROADMAP])
  githubBoard.mockResolvedValue({
    columns: [
      { name: 'Todo', issues: [FIRST] },
      { name: 'In Progress', issues: [] },
      { name: 'Done', issues: [] },
      { name: null, issues: [SECOND] },
    ],
  })
  setIssueStatus.mockResolvedValue({})
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const radio = (group, name) =>
  [...container.querySelectorAll(`[role="radiogroup"][aria-label="${group}"] [role="radio"]`)].find(
    (each) => each.textContent === name,
  )
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const click = (element) =>
  act(async () => {
    element.click()
  })
const column = (name) =>
  [...container.querySelectorAll('section')].find((each) =>
    each.querySelector('h2')?.textContent.startsWith(name),
  )
const cards = (name) =>
  [...column(name).querySelectorAll('[data-card]')].map((each) => each.dataset.card)
const select = (id, value) =>
  act(async () => {
    const element = container.querySelector(`#${id}`)
    element.value = value
    element.dispatchEvent(new Event('change', { bubbles: true }))
  })

describe('IssuesView, List', () => {
  it('lists the open issues newest first, with pills and pending marked', async () => {
    await render()
    expect(githubIssues).toHaveBeenCalledWith('o/r', 'open', '')
    const rows = [...container.querySelectorAll('[data-issue]')]
    expect(rows.map((row) => row.dataset.issue)).toEqual(['o/r#2', 'o/r#1'])
    expect(rows[0].textContent).toContain('Pending')
    expect(container.textContent).toContain('bug')
    expect(container.textContent).toContain('@alice')
    await click(rows[1])
    expect(props.onOpenIssue).toHaveBeenCalledWith('o/r#1')
  })

  it('filters by state and label, and keeps a saved filter on the device', async () => {
    await render()
    await click(radio('Issue state', 'Closed'))
    expect(githubIssues).toHaveBeenLastCalledWith('o/r', 'closed', '')
    const label = container.querySelector('#issues-label')
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(label, 'bug')
      label.dispatchEvent(new Event('input', { bubbles: true }))
    })
    expect(githubIssues).toHaveBeenLastCalledWith('o/r', 'closed', 'bug')
    await click(button('Save filter'))
    expect(JSON.parse(window.localStorage.getItem('cortexmd.issueFilters'))).toEqual([
      { repo: 'o/r', state: 'closed', label: 'bug' },
    ])
    await click(radio('Issue state', 'Open'))
    await click(button('Closed · bug'))
    expect(githubIssues).toHaveBeenLastCalledWith('o/r', 'closed', 'bug')
  })

  it('points to Settings while no repository is brought in', async () => {
    githubInfo.mockResolvedValue({ token: 'none', repos: [], agentRepos: [] })
    await render()
    await click(button('Open Settings'))
    expect(props.onSettings).toHaveBeenCalled()
  })
})

describe('IssuesView, Board', () => {
  it('shows a project’s Status columns and queues a move when a card is dragged', async () => {
    await render()
    await click(radio('Show issues as', 'Board'))
    await select('issues-board', 'P_1')
    expect(githubBoard).toHaveBeenLastCalledWith('o/r', 'P_1')
    expect(cards('Todo')).toEqual(['o/r#1'])
    expect(cards('No status')).toEqual(['o/r#2'])
    const drag = (type, element) => {
      const event = new Event(type, { bubbles: true, cancelable: true })
      event.dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
      act(() => element.dispatchEvent(event))
    }
    drag('dragstart', column('Todo').querySelector('[draggable]'))
    drag('dragover', column('Done'))
    drag('drop', column('Done'))
    expect(setIssueStatus).toHaveBeenCalledWith('o/r#1', 'P_1', 'Done')
    expect(props.onNews).toHaveBeenCalledWith('Moved First to Done')
  })

  it('moves a card a column over with Alt+arrow keys', async () => {
    await render()
    await click(radio('Show issues as', 'Board'))
    await select('issues-board', 'P_1')
    const card = container.querySelector('[data-card="o/r#1"]')
    act(() =>
      card.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'ArrowRight', altKey: true, bubbles: true }),
      ),
    )
    expect(setIssueStatus).toHaveBeenCalledWith('o/r#1', 'P_1', 'In Progress')
  })

  it('only shows cards by label, and when the token can’t move them', async () => {
    await render({ status: { ...STATUS, statusMoves: false } })
    await click(radio('Show issues as', 'Board'))
    expect(githubBoard).toHaveBeenLastCalledWith('o/r', undefined)
    await select('issues-board', 'P_1')
    expect(container.querySelector('[data-card="o/r#1"]').parentElement.draggable).toBe(false)
    expect(container.textContent).toContain('Cards move once the token has the project scope.')
  })
})

describe('IssuesView, Manage', () => {
  it('offers no Manage without an admin token', async () => {
    await render()
    expect(button('Manage')).toBeUndefined()
  })

  it('manages the shown repository while an admin token is set', async () => {
    await render({ onManage: vi.fn() })
    await click(button('Manage'))
    expect(props.onManage).toHaveBeenCalledWith('o/r')
  })
})
