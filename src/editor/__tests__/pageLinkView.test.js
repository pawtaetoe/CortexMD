// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { PageLinks, setPageTitles } from '../extensions/pageLinkView.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
const TITLES = new Map([
  ['cortex.md', 'CortexMD'],
  ['cortex/sync.md', 'Sync design'],
])
let editor

afterEach(() => editor?.destroy())

function open(markdownText, onOpen = vi.fn(), titles = TITLES) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), PageLinks.configure({ titles, onOpen })],
    content: codec.parse(markdownText),
  })
  return onOpen
}

const links = () => [...editor.view.dom.querySelectorAll('a.wikilink')]
const clickOn = (pos) =>
  editor.view.someProp('handleClickOn', (f) =>
    f(editor.view, pos, editor.state.doc.nodeAt(pos), pos, new MouseEvent('click'), true),
  )

describe('PageLinks', () => {
  it("shows each link's page title; an alias wins", () => {
    open('See [[cortex/sync]] and [[cortex|home]]\n')
    expect(links().map((link) => link.textContent)).toEqual(['Sync design', 'home'])
  })

  it('marks a line holding only a link as a page block', () => {
    open('[[cortex]]\n\nSee [[cortex]]\n')
    const lines = [...editor.view.dom.querySelectorAll('p')]
    expect(lines.map((line) => line.classList.contains('page-link-line'))).toEqual([true, false])
  })

  it('keeps the Markdown as written', () => {
    open('[[cortex/sync]]\n')
    expect(codec.serialize(editor.getJSON())).toBe('[[cortex/sync]]\n')
  })

  it('opens the linked page on click', () => {
    const onOpen = open('[[cortex/sync#Merge]]\n')
    expect(clickOn(1)).toBe(true)
    expect(onOpen).toHaveBeenCalledWith('cortex/sync.md', 'Sync design')
  })

  it('opens the selected link with Enter', () => {
    const onOpen = open('[[cortex]]\n')
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 1)))
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
    expect(onOpen).toHaveBeenCalledWith('cortex.md', 'CortexMD')
  })

  it('shows a link to a missing page as such and does not open it', () => {
    const onOpen = open('[[later]]\n')
    expect(links()[0].classList.contains('is-missing')).toBe(true)
    expect(links()[0].textContent).toBe('later')
    clickOn(1)
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('follows new titles, e.g. after a rename', () => {
    open('[[later]]\n')
    setPageTitles(editor, new Map([...TITLES, ['later.md', 'Later on']]))
    expect(links()[0].textContent).toBe('Later on')
    expect(links()[0].classList.contains('is-missing')).toBe(false)
  })

  it("marks links with the page's icon, and follows icon changes", () => {
    open('[[cortex]] and [[cortex/sync]]\n')
    expect(links().map((link) => link.dataset.icon)).toEqual([undefined, undefined])
    setPageTitles(editor, TITLES, new Map([['cortex.md', '🧠']]))
    expect(links().map((link) => link.dataset.icon)).toEqual(['🧠', undefined])
    setPageTitles(editor, TITLES, new Map())
    expect(links()[0].hasAttribute('data-icon')).toBe(false)
  })
})
