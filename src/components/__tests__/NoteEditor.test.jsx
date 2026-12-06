// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { NoteEditor } from '../NoteEditor.jsx'

vi.mock('../../vault.js', async (importOriginal) => ({
  ...(await importOriginal()),
  linkedFrom: vi.fn(async () => []),
  saveNote: vi.fn(),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(async () => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  await act(async () =>
    root.render(
      <NoteEditor
        path="plan.md"
        title="Plan"
        initialNote={{ body: '> [!INFO]\n> Body\n', properties: {}, rev: 'r1' }}
        onHistoryOpenChange={() => {}}
        onOpen={() => {}}
        onTitleSaved={() => {}}
        onNoteCreated={() => {}}
        titles={new Map()}
        icons={new Map()}
        onPageMenu={() => {}}
      />,
    ),
  )
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

// jsdom has no layout: the editor's bottom edge is at 0.
const press = (target) =>
  act(() => {
    target.dispatchEvent(
      new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0, clientY: 40 }),
    )
  })

const body = () => container.querySelector('.note-content')
const lastBlock = () => body().lastElementChild

describe('NoteEditor, a press below the text', () => {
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
