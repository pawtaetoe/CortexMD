// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { PageLinks } from '../../editor/extensions/pageLinkView.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { githubBriefs, onGitHubChanged } from '../github.js'
import { ISSUE_CHIPS } from '../issueChip.js'
import { resetBriefs } from '../issueBriefs.js'

vi.mock('../github.js', async (actual) => ({
  ...(await actual()),
  githubBriefs: vi.fn(),
  onGitHubChanged: vi.fn(async () => () => {}),
}))

const codec = new MarkdownCodec()
const FIRST = {
  issue: 'o/r#12',
  state: 'open',
  title: 'Fix the sync loop',
  assignees: ['alice'],
  updated_at: '2026-12-01T10:00:00Z',
}
let editor

beforeEach(() => {
  resetBriefs()
  vi.clearAllMocks()
})

afterEach(() => editor?.destroy())

async function open(markdownText, onIssue = vi.fn()) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), PageLinks.configure({ onIssue, issues: ISSUE_CHIPS })],
    content: codec.parse(markdownText),
  })
  // The briefs are read once, after the render asks for them.
  await vi.waitFor(() => expect(githubBriefs).toHaveBeenCalled())
  await Promise.resolve()
  return onIssue
}

const chips = () => [...editor.view.dom.querySelectorAll('a.issue-chip')]

describe('issue chips', () => {
  it('show the issue’s state, number, title and assignee from the mirror', async () => {
    githubBriefs.mockResolvedValue([FIRST])
    await open('See [[gh:o/r#12]] today\n')
    await vi.waitFor(() => expect(chips()[0].textContent).toContain('Fix the sync loop'))
    const [chip] = chips()
    expect(githubBriefs).toHaveBeenCalledWith(['o/r#12'])
    expect(chip.dataset.state).toBe('open')
    expect(chip.querySelector('.issue-chip-number').textContent).toBe('#12')
    expect(chip.querySelector('.issue-chip-assignee').textContent).toBe('@alice')
    // State in words too, never colour alone.
    expect(chip.querySelector('.sr-only').textContent).toBe('Open issue ')
    expect(chip.classList.contains('is-missing')).toBe(false)
  })

  it('fall back to the plain reference when the mirror doesn’t hold the issue', async () => {
    githubBriefs.mockResolvedValue([null])
    await open('[[gh:o/r#99]]\n')
    await vi.waitFor(() => expect(chips()[0].classList.contains('is-missing')).toBe(true))
    expect(chips()[0].textContent).toBe('o/r#99')
    // A chip alone on its line stays a chip, not a page block.
    expect(editor.view.dom.querySelector('p').classList.contains('page-link-line')).toBe(false)
  })

  it('open the issue on click and keep the Markdown as written', async () => {
    githubBriefs.mockResolvedValue([FIRST])
    const onIssue = await open('See [[gh:o/r#12]]\n')
    const pos = 5
    expect(editor.state.doc.nodeAt(pos).type.name).toBe('wikilink')
    editor.view.someProp('handleClickOn', (f) =>
      f(editor.view, pos, editor.state.doc.nodeAt(pos), pos, new MouseEvent('click'), true),
    )
    expect(onIssue).toHaveBeenCalledWith('o/r#12')
    expect(codec.serialize(editor.getJSON())).toBe('See [[gh:o/r#12]]\n')
  })

  it('read the mirror again when it changes', async () => {
    let changed
    onGitHubChanged.mockImplementation(async (handler) => {
      changed = handler
      return () => {}
    })
    githubBriefs.mockResolvedValue([FIRST])
    await open('[[gh:o/r#12]]\n')
    await vi.waitFor(() => expect(chips()[0].dataset.state).toBe('open'))
    githubBriefs.mockResolvedValue([{ ...FIRST, state: 'closed' }])
    changed()
    await vi.waitFor(() => expect(chips()[0].dataset.state).toBe('closed'))
    expect(chips()[0].querySelector('.issue-chip-state').textContent).toBe('✓')
  })
})
