// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import {
  ReviewMarks,
  reviewRanges,
  setReviewKinds,
  showReview,
  steppedReview,
} from '../extensions/reviewMarks.js'
import { MarkdownCodec } from '../markdownCodec.js'

// jsdom has no layout, so scrolling is a no-op.
window.scrollBy = () => {}
const codec = new MarkdownCodec()
const TEXT =
  'One <mark data-c="c2">first</mark> and <mark data-c="c1">second</mark>.\n\nThen <mark data-c="c3">third</mark>.\n'
let editor

afterEach(() => editor?.destroy())

function open(markdownText = TEXT, onOpen = vi.fn()) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), ReviewMarks.configure({ onOpen })],
    content: codec.parse(markdownText),
  })
  return onOpen
}

const caretAt = (pos) =>
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)))
const icons = () => [...editor.view.dom.querySelectorAll('[data-review-icon]')]
const passage = (id) => editor.view.dom.querySelector(`mark[data-c="${id}"] span`)
const key = (name) =>
  editor.view.someProp('handleKeyDown', (f) =>
    f(editor.view, new KeyboardEvent('keydown', { key: name, altKey: true })),
  )

describe('reviewRanges', () => {
  it('lists each passage in page order, by comment id', () => {
    open()
    const ranges = reviewRanges(editor.state.doc)
    expect(ranges.map((range) => range.id)).toEqual(['c2', 'c1', 'c3'])
    const [first] = ranges
    expect(editor.state.doc.textBetween(first.from, first.to)).toBe('first')
  })

  it('keeps the Markdown as written', () => {
    open()
    expect(codec.serialize(editor.getJSON())).toBe(TEXT)
  })
})

describe('ReviewMarks', () => {
  it('puts a labelled comment icon after each passage, a suggestion one once known', () => {
    open()
    expect(icons().map((icon) => icon.textContent)).toEqual(['💬', '💬', '💬'])
    setReviewKinds(editor, [{ id: 'c1', suggestion: { old: 'second', new: '2nd' } }])
    expect(icons().map((icon) => icon.getAttribute('aria-label'))).toEqual([
      'Comment',
      'Suggested change',
      'Comment',
    ])
    expect(passage('c1').className).toBe('review-suggestion')
    expect(passage('c2').className).toBe('review-comment')
  })

  it('opens the comment of a clicked passage or icon', () => {
    const onOpen = open()
    const pos = reviewRanges(editor.state.doc)[1].from + 1
    editor.view.someProp('handleClick', (f) => f(editor.view, pos, new MouseEvent('click')))
    expect(onOpen).toHaveBeenLastCalledWith('c1')
    const icon = icons()[2]
    editor.view.someProp('handleClick', (f) => f(editor.view, 1, { target: icon }))
    expect(onOpen).toHaveBeenLastCalledWith('c3')
  })

  it('steps with Alt+↓/↑ from the caret, wrapping around', () => {
    const onOpen = open()
    caretAt(1)
    expect(key('ArrowDown')).toBe(true)
    expect(onOpen).toHaveBeenLastCalledWith('c2')
    const end = editor.state.doc.content.size - 1
    caretAt(end)
    key('ArrowDown')
    expect(onOpen).toHaveBeenLastCalledWith('c2')
    key('ArrowUp')
    expect(onOpen).toHaveBeenLastCalledWith('c3')
    caretAt(1)
    key('ArrowUp')
    expect(onOpen).toHaveBeenLastCalledWith('c3')
  })

  it('leaves Alt+↓ alone on a page with no comments', () => {
    const onOpen = open('Plain.\n')
    expect(steppedReview(editor.state, 1)).toBeNull()
    expect(key('ArrowDown')).toBeFalsy()
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('outlines and selects the shown passage, and touches nothing when it already shows', () => {
    open()
    showReview(editor, 'c1')
    expect(passage('c1').classList.contains('is-active')).toBe(true)
    const { from, to } = editor.state.selection
    expect(editor.state.doc.textBetween(from, to)).toBe('second')
    showReview(editor, null)
    expect(passage('c1').classList.contains('is-active')).toBe(false)
    const dispatch = vi.spyOn(editor.view, 'dispatch')
    showReview(editor, null)
    setReviewKinds(editor, [])
    expect(dispatch).not.toHaveBeenCalled()
  })
})
