// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { PagePicker } from '../../editor/extensions/pagePicker.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { SLASH_ITEMS, availableSlashItems, runSlashItem } from '../../editor/slashCommands.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout: every text range sits at the top left, one line high.
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE
Element.prototype.scrollIntoView = () => {}

const codec = new MarkdownCodec()
let root, container, editor

function Harness({ options }) {
  const instance = useEditor({
    extensions: [...createExtensions(), PagePicker.configure(options)],
    content: codec.parse('See \n'),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return <EditorContent editor={instance} />
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  editor = null
})

async function mount(options) {
  await act(async () => root.render(<Harness options={options} />))
  act(() => editor.commands.focus('end'))
}

const markdown = () => codec.serialize(editor.getJSON())
const note = (path, title) => ({ path, title })
const options = () => document.querySelectorAll('[role="option"]')

// Types `text` at the caret the way a keyboard does.
function type(text) {
  const { view } = editor
  act(() => {
    for (const char of text) {
      const { from, to } = view.state.selection
      const handled = view.someProp('handleTextInput', (f) => f(view, from, to, char))
      if (!handled) view.dispatch(view.state.tr.insertText(char, from, to))
    }
  })
}

function enter() {
  act(() => {
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
  })
}

describe('PagePicker', () => {
  it('searches as you type after [[ and links the chosen note', async () => {
    const findNotes = vi.fn(async () => [note('projects/sync.md', 'Sync')])
    await mount({ currentPath: 'essays/current.md', findNotes })
    type('[[syn')
    await vi.waitFor(() => expect(options()).toHaveLength(2))
    expect(findNotes).toHaveBeenLastCalledWith('syn')
    enter()
    expect(markdown()).toBe('See [[projects/sync]] \n')
  })

  it('links a note picked after @', async () => {
    await mount({ findNotes: async () => [note('projects/sync.md', 'Sync')] })
    type('@syn')
    await vi.waitFor(() => expect(options()).toHaveLength(2))
    enter()
    expect(markdown()).toBe('See [[projects/sync]] \n')
  })

  it('ends an @ mention at a space', async () => {
    const findNotes = vi.fn(async () => [])
    await mount({ findNotes })
    type('@Brand new')
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(options()).toHaveLength(0)
  })

  it('creates a sub-page from a [[ title with spaces and links it', async () => {
    const createPage = vi.fn(async () => ({ path: 'essays/current/brand-new.md' }))
    await mount({ currentPath: 'essays/current.md', findNotes: async () => [], createPage })
    type('[[Brand new')
    await vi.waitFor(() => expect(options()).toHaveLength(1))
    enter()
    await vi.waitFor(() => expect(markdown()).toBe('See [[essays/current/brand-new]] \n'))
    expect(createPage).toHaveBeenCalledWith('Brand new')
  })

  it('reports a failed search and shows nothing', async () => {
    const onError = vi.fn()
    const failure = { code: 'IO', message: 'Disk error' }
    await mount({ findNotes: async () => Promise.reject(failure), onError })
    type('[[x')
    await vi.waitFor(() => expect(onError).toHaveBeenCalledWith(failure))
    expect(options()).toHaveLength(0)
  })

  it('makes a page from the slash menu, links it on its own line and opens it', async () => {
    const createPage = vi.fn(async () => ({ path: 'current/untitled.md' }))
    const openPage = vi.fn()
    await mount({ currentPath: 'current.md', createPage, openPage })
    act(() => editor.commands.setContent(codec.parse('/page\n')))
    const page = SLASH_ITEMS.find((item) => item.id === 'page')
    expect(availableSlashItems(editor)).toContain(page)
    act(() => runSlashItem(editor, { from: 1, to: 6 }, page))
    await vi.waitFor(() => expect(markdown()).toBe('[[current/untitled]]\n'))
    expect(createPage).toHaveBeenCalledWith('')
    expect(openPage).toHaveBeenCalledWith('current/untitled.md')
  })

  it('opens the picker from the slash menu’s Link to page', async () => {
    await mount({ findNotes: async () => [note('sync.md', 'Sync')] })
    const linkPage = SLASH_ITEMS.find((item) => item.id === 'linkPage')
    act(() => runSlashItem(editor, { from: 5, to: 5 }, linkPage))
    await vi.waitFor(() => expect(options()).toHaveLength(1))
    enter()
    expect(markdown()).toBe('See [[sync]] \n')
  })

  it('stays closed after a word, so an email address is not a mention', async () => {
    const findNotes = vi.fn(async () => [])
    await mount({ findNotes })
    type('me@example')
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(findNotes).not.toHaveBeenCalled()
  })
})
