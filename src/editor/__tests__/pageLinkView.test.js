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

function open(markdownText, onOpen = vi.fn(), titles = TITLES, options = {}) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    editable: options.editable ?? true,
    extensions: [
      ...createExtensions(),
      PageLinks.configure({ titles, onOpen, hrefFor: options.hrefFor ?? null }),
    ],
    content: codec.parse(markdownText),
  })
  return onOpen
}

const links = () => [...editor.view.dom.querySelectorAll('a.wikilink')]
const clickOn = (pos, init = {}) =>
  editor.view.someProp('handleClickOn', (f) =>
    f(editor.view, pos, editor.state.doc.nodeAt(pos), pos, new MouseEvent('click', init), true),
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

  it('shows a projected link as an inert No access, alias and token unseen', () => {
    const onOpen = open('See [[?Zk3q9TfLm2xa|Salary review]]\n\n[[?Q0aa11bb22cc]]\n')
    expect(links().map((link) => link.textContent)).toEqual(['No access', 'No access'])
    expect(links().every((link) => link.classList.contains('is-no-access'))).toBe(true)
    expect(editor.view.dom.textContent).not.toContain('Salary')
    expect(clickOn(5)).toBe(true)
    expect(onOpen).not.toHaveBeenCalled()
    expect(codec.serialize(editor.getJSON())).toBe(
      'See [[?Zk3q9TfLm2xa|Salary review]]\n\n[[?Q0aa11bb22cc]]\n',
    )
  })

  it('keeps the Markdown as written', () => {
    open('[[cortex/sync]]\n')
    expect(codec.serialize(editor.getJSON())).toBe('[[cortex/sync]]\n')
  })

  it('opens the linked page on click', () => {
    const onOpen = open('[[cortex/sync#Merge]]\n')
    expect(clickOn(1)).toBe(true)
    expect(onOpen).toHaveBeenCalledWith('cortex/sync.md', 'Sync design', undefined)
  })

  it.each([
    ['Ctrl+click', { ctrlKey: true }, 'background'],
    ['Ctrl+Shift+click', { ctrlKey: true, shiftKey: true }, 'foreground'],
  ])('opens the linked page in a new tab on %s', (_, init, tab) => {
    const onOpen = open('[[cortex]]\n')
    clickOn(1, init)
    expect(onOpen).toHaveBeenCalledWith('cortex.md', 'CortexMD', tab)
  })

  it('opens the linked page in a background tab on a middle-click, pasting nothing', () => {
    const onOpen = open('See [[cortex]]\n')
    const press = new MouseEvent('mousedown', { button: 1, bubbles: true, cancelable: true })
    links()[0].dispatchEvent(press)
    const click = new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true })
    links()[0].dispatchEvent(click)
    expect(press.defaultPrevented).toBe(true)
    expect(click.defaultPrevented).toBe(true)
    expect(onOpen).toHaveBeenCalledExactlyOnceWith('cortex.md', 'CortexMD', 'background')
  })

  it('leaves a middle-click on text alone', () => {
    const onOpen = open('See [[cortex]]\n')
    const click = new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true })
    editor.view.dom.querySelector('p').dispatchEvent(click)
    expect(click.defaultPrevented).toBe(false)
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('opens the selected link with Enter', () => {
    const onOpen = open('[[cortex]]\n')
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 1)))
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
    expect(onOpen).toHaveBeenCalledWith('cortex.md', 'CortexMD', undefined)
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

  describe('with addresses', () => {
    const hrefFor = (path) => `#${encodeURIComponent(path)}`
    const addressed = (editable) => (markdownText) =>
      open(markdownText, vi.fn(), TITLES, { hrefFor, editable })
    // A click as the browser sends it, on the first link, that only ProseMirror's handler sees.
    const clickLink = (init) => {
      const event = new MouseEvent('click', { bubbles: true, cancelable: true, ...init })
      links()[0].dispatchEvent(event)
      const handled = editor.view.someProp('handleClickOn', (f) =>
        f(editor.view, 1, editor.state.doc.nodeAt(1), 1, event, true),
      )
      return { event, handled }
    }

    it('gives links to shown pages an address, and none to missing or No access ones', () => {
      addressed(false)('[[cortex/sync]] [[later]] [[?Zk3q9TfLm2xa]]\n')
      expect(links().map((link) => link.getAttribute('href'))).toEqual([
        '#cortex%2Fsync.md',
        null,
        null,
      ])
    })

    it('leaves a modified or middle-click on a read-only link to the browser', () => {
      const onOpen = addressed(false)('[[cortex]]\n')
      const { event, handled } = clickLink({ ctrlKey: true })
      expect(handled).toBeFalsy()
      expect(event.defaultPrevented).toBe(false)
      const middle = new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true })
      links()[0].dispatchEvent(middle)
      expect(middle.defaultPrevented).toBe(false)
      expect(onOpen).not.toHaveBeenCalled()
    })

    it('opens a read-only link in place on a plain click', () => {
      const onOpen = addressed(false)('[[cortex]]\n')
      expect(clickLink({}).handled).toBe(true)
      expect(onOpen).toHaveBeenCalledWith('cortex.md', 'CortexMD', undefined)
    })

    it('keeps the browser from following a link in an editable page, opening it itself', () => {
      const onOpen = addressed(true)('[[cortex]]\n')
      const { event } = clickLink({ ctrlKey: true })
      expect(event.defaultPrevented).toBe(true)
      expect(onOpen).toHaveBeenCalledWith('cortex.md', 'CortexMD', 'background')
      expect(links()[0].draggable).toBe(false)
    })
  })
})
