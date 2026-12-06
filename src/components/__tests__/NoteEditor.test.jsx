// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { toggleFold } from '../../editor/extensions/headingFolds.js'
import { linkedFrom } from '../../vault.js'
import { NoteEditor } from '../NoteEditor.jsx'

vi.mock('../../vault.js', async (importOriginal) => ({
  ...(await importOriginal()),
  linkedFrom: vi.fn(async () => []),
  saveNote: vi.fn(),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

async function mount({ body = '> [!INFO]\n> Body\n', ...props } = {}) {
  await act(async () =>
    root.render(
      <NoteEditor
        path="plan.md"
        title="Plan"
        initialNote={{ body, properties: {}, rev: 'r1' }}
        onHistoryOpenChange={() => {}}
        onOpen={() => {}}
        onTitleSaved={() => {}}
        onNoteCreated={() => {}}
        titles={new Map([['plan.md', 'Plan']])}
        icons={new Map()}
        onPageMenu={() => {}}
        {...props}
      />,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

// jsdom has no layout: the editor's bottom edge is at 0 unless stubbed.
const press = (target, clientY = 40) =>
  act(() => {
    target.dispatchEvent(
      new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0, clientY }),
    )
  })

const body = () => container.querySelector('.note-content')
const lastBlock = () => body().lastElementChild

describe('NoteEditor, a press below the text', () => {
  beforeEach(() => mount())

  // The space that fills the pane under a short note, and the article's own padding.
  it.each([
    ['the pane below the note', () => container.querySelector('article').parentElement],
    ['the article', () => container.querySelector('article')],
  ])('on %s starts a new line at the end', (_name, target) => {
    const blocks = body().childElementCount
    press(target())
    expect(body().childElementCount).toBe(blocks + 1)
    expect(lastBlock().tagName).toBe('P')
    expect(lastBlock().textContent).toBe('')
    expect(body().contains(document.activeElement)).toBe(true)
  })

  it('on something in the article does nothing', () => {
    const blocks = body().childElementCount
    const title = container.querySelector('article :is(input, textarea)')
    press(title)
    expect(body().childElementCount).toBe(blocks)
  })
})

describe('NoteEditor, a press below the text with Linked from entries', () => {
  beforeEach(async () => {
    linkedFrom.mockResolvedValue([{ path: 'zeta.md', title: 'Zeta', snippet: 'See [[plan]]' }])
    await mount({ body: 'Intro\n' })
    // The text ends at 100px; the section sits from 120px to 200px under it.
    body().getBoundingClientRect = () => ({ top: 60, bottom: 100 })
    section().getBoundingClientRect = () => ({ top: 120, bottom: 200 })
  })

  const section = () => container.querySelector('section[aria-label="Linked from"]')
  const doc = () => body().editor.state.doc

  // Beside the section on the article's padding, and below it.
  it.each([
    ['beside the section', 150],
    ['below the section', 260],
  ])('%s adds an empty line at the end of the note’s text', (_name, clientY) => {
    press(container.querySelector('article'), clientY)
    expect(doc().childCount).toBe(2)
    expect(doc().firstChild.textContent).toBe('Intro')
    expect(doc().lastChild.type.name).toBe('paragraph')
    expect(doc().lastChild.content.size).toBe(0)
    expect(body().editor.state.selection.from).toBe(doc().content.size - 1)
    expect(section().querySelectorAll('li')).toHaveLength(1)
  })

  it('beside the text adds nothing', () => {
    press(container.querySelector('article'), 80)
    expect(doc().childCount).toBe(1)
    expect(doc().textContent).toBe('Intro')
  })

  it('on the section or an entry adds nothing', () => {
    press(section())
    press(section().querySelector('li button'))
    expect(body().childElementCount).toBe(1)
    expect(body().textContent).toBe('Intro')
  })
})

describe('NoteEditor, fold changes', () => {
  it('pass on a pending change at once through foldsRef, and only once', async () => {
    const onFoldsChange = vi.fn()
    const foldsRef = { current: null }
    await mount({ body: '## Plan\n\nText\n', onFoldsChange, foldsRef })
    act(() => toggleFold(body().editor.view, 0))
    // Waiting out the pause, as typing in a folded heading changes its key.
    expect(onFoldsChange).not.toHaveBeenCalled()
    act(() => foldsRef.current())
    expect(onFoldsChange).toHaveBeenCalledExactlyOnceWith(['2:0:Plan'])
    act(() => root.unmount())
    root = createRoot(container)
    expect(onFoldsChange).toHaveBeenCalledOnce()
    expect(foldsRef.current).toBeNull()
  })
})
