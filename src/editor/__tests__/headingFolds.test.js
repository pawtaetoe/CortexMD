// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it } from 'vitest'
import { BlockSelection } from '../blockSelection.js'
import { BlockKeys } from '../extensions/blockKeys.js'
import {
  FOLDS_CHANGED,
  HeadingFolds,
  headingKeys,
  isFolded,
  sectionRange,
  toggleFold,
} from '../extensions/headingFolds.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { replaceDocument } from '../replaceDocument.js'

const codec = new MarkdownCodec()
let editor
let reported

afterEach(() => editor?.destroy())

function open(markdownText, folded = []) {
  reported = []
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), BlockKeys, HeadingFolds.configure({ folded })],
    content: codec.parse(markdownText),
  })
  editor.on(FOLDS_CHANGED, (keys) => reported.push(keys))
}

const markdown = () => codec.serialize(editor.getJSON())

// The folded heading at `pos` selected with its hidden section, as a drag of it selects;
// null when it is not folded or hides nothing.
function foldedSelection(state, pos) {
  const section = isFolded(state, pos) && sectionRange(state.doc, pos)
  if (!section) return null
  const last = state.doc.resolve(section.to).nodeBefore
  return BlockSelection.create(state.doc, pos, section.to - last.nodeSize)
}
// Position of the first node whose text is `text`, or the text position inside it.
function posOf(text, { inside = false } = {}) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    if (found === null && node.isTextblock && node.textContent === text) found = pos
    return found === null
  })
  return inside ? found + 1 : found
}
// A key pressed in the editor, through its key handlers.
function press(key, init = {}) {
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init })
  editor.view.someProp('handleKeyDown', (handle) => handle(editor.view, event))
}
const select = (pos) =>
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)))
const fold = (text) => toggleFold(editor.view, posOf(text))
const folded = (text) => isFolded(editor.state, posOf(text))
const hidden = () =>
  [...editor.view.dom.querySelectorAll('.is-folded-away')].map((el) => el.textContent)
// The texts of the blocks the heading `text` folds away.
function sectionOf(text) {
  const range = sectionRange(editor.state.doc, posOf(text))
  if (!range) return []
  const texts = []
  for (let pos = range.from; pos < range.to;) {
    const node = editor.state.doc.nodeAt(pos)
    texts.push(node.textContent)
    pos += node.nodeSize
  }
  return texts
}

const NESTED = '# A\n\na\n\n## B\n\nb\n\n### C\n\nc\n\n## D\n\nd\n\n# E\n\ne\n'

describe('heading sections', () => {
  it('run to the next heading of the same or a higher level', () => {
    open(NESTED)
    expect(sectionOf('A')).toEqual(['a', 'B', 'b', 'C', 'c', 'D', 'd'])
    expect(sectionOf('B')).toEqual(['b', 'C', 'c'])
    expect(sectionOf('C')).toEqual(['c'])
    expect(sectionOf('D')).toEqual(['d'])
  })

  it('run to the end of the note after the last heading', () => {
    open(NESTED)
    expect(sectionOf('E')).toEqual(['e'])
  })

  it('are empty for a heading followed by one of its level', () => {
    open('## One\n\n## Two\n\ntext\n')
    expect(sectionRange(editor.state.doc, posOf('One'))).toBeNull()
  })

  it('stay inside the callout holding the heading', () => {
    open('> [!INFO]\n> intro\n>\n> ## Inside\n>\n> in callout\n\nafter\n')
    expect(sectionOf('Inside')).toEqual(['in callout'])
  })
})

describe('heading keys', () => {
  it('give level, how many alike come before, and text, for H1–H3 only', () => {
    open('# Plan\n\n## Plan\n\n## Plan\n\n#### Deep\n\ntext\n')
    expect(headingKeys(editor.state.doc).map(({ key }) => key)).toEqual([
      '1:0:Plan',
      '2:0:Plan',
      '2:1:Plan',
    ])
  })

  it('survive edits elsewhere in the note', () => {
    open(NESTED, ['2:0:B'])
    expect(folded('B')).toBe(true)
    editor
      .chain()
      .setTextSelection(posOf('a', { inside: true }))
      .insertContent(' more')
      .run()
    expect(folded('B')).toBe(true)
    expect(reported).toEqual([])
  })

  it('ignore stored keys whose heading is gone', () => {
    open(NESTED, ['2:0:Gone'])
    expect(hidden()).toEqual([])
  })
})

describe('folding', () => {
  it('hides the section only, leaving the Markdown as it was', () => {
    open(NESTED)
    fold('B')
    expect(hidden()).toEqual(['b', 'C', 'c'])
    expect(markdown()).toBe(NESTED)
    expect(reported).toEqual([['2:0:B']])
  })

  it('keeps a folded heading inside a folded section folded', () => {
    open(NESTED)
    fold('C')
    fold('A')
    fold('A')
    expect(folded('C')).toBe(true)
    expect(hidden()).toEqual(['c'])
  })

  it('moves a caret in the section to the end of the heading', () => {
    open(NESTED)
    select(posOf('b', { inside: true }))
    fold('B')
    expect(folded('B')).toBe(true)
    expect(editor.state.selection.from).toBe(posOf('B', { inside: true }) + 1)
  })

  it('labels the caret button and toggles from it', () => {
    open(NESTED)
    const button = () => editor.view.nodeDOM(posOf('B')).querySelector('button.fold-caret')
    expect(button().getAttribute('aria-expanded')).toBe('true')
    expect(button().getAttribute('aria-label')).toBe('Collapse section')
    button().click()
    expect(folded('B')).toBe(true)
    expect(button().getAttribute('aria-expanded')).toBe('false')
    expect(button().getAttribute('aria-label')).toBe('Expand section')
  })

  it('names each heading by its text and describes its caret with it', () => {
    open(NESTED)
    const heading = editor.view.nodeDOM(posOf('B'))
    expect(heading.getAttribute('aria-label')).toBe('B')
    const button = heading.querySelector('button.fold-caret')
    expect(button.getAttribute('aria-describedby')).toBe(heading.id)
  })

  it('makes only the caret of the heading holding the text caret a tab stop', () => {
    open(NESTED)
    const caretOf = (text) => editor.view.nodeDOM(posOf(text)).querySelector('button.fold-caret')
    select(posOf('a', { inside: true }))
    expect(caretOf('A').tabIndex).toBe(-1)
    select(posOf('B', { inside: true }))
    expect(caretOf('A').tabIndex).toBe(-1)
    expect(caretOf('B').tabIndex).toBe(0)
    select(posOf('b', { inside: true }))
    expect(caretOf('B').tabIndex).toBe(-1)
  })

  it('shows no caret on H4 and below', () => {
    open('#### Deep\n\ntext\n')
    expect(editor.view.dom.querySelector('.fold-caret')).toBeNull()
  })
})

describe('folds after edits', () => {
  it('unfold when the caret lands in the section', () => {
    open(NESTED, ['2:0:B'])
    select(posOf('c', { inside: true }))
    expect(folded('B')).toBe(false)
    expect(hidden()).toEqual([])
  })

  it('unfold when block selection grows from the heading into the section', () => {
    open(NESTED, ['2:0:B'])
    select(posOf('B', { inside: true }))
    press('Escape')
    press('ArrowDown', { shiftKey: true })
    expect(folded('B')).toBe(false)
    expect(editor.state.selection.blocks().map(({ node }) => node.textContent)).toEqual(['B', 'b'])
  })

  it('unfold when a text selection reaches from the heading into the section', () => {
    open(NESTED, ['2:0:B'])
    const { doc } = editor.state
    const tr = editor.state.tr.setSelection(
      TextSelection.create(doc, posOf('B', { inside: true }), posOf('b', { inside: true })),
    )
    editor.view.dispatch(tr)
    expect(folded('B')).toBe(false)
  })

  it('stay while the heading is selected with its whole section, as for a drag', () => {
    open(NESTED, ['2:0:B'])
    editor.view.dispatch(editor.state.tr.setSelection(foldedSelection(editor.state, posOf('B'))))
    expect(folded('B')).toBe(true)
  })

  it('unfold only the outer section when the caret lands on a folded heading in it', () => {
    open(NESTED, ['1:0:A', '3:0:C'])
    select(posOf('C', { inside: true }))
    expect(folded('A')).toBe(false)
    expect(folded('C')).toBe(true)
  })

  it('stay when typing into the folded heading, reporting its new key', () => {
    open(NESTED, ['2:0:B'])
    select(posOf('B', { inside: true }) + 1)
    editor.commands.insertContent('ee')
    expect(folded('Bee')).toBe(true)
    expect(reported.at(-1)).toEqual(['2:0:Bee'])
  })

  it('stay on the heading when Enter at its start splits a block off before it', () => {
    open(NESTED, ['2:0:B'])
    select(posOf('B', { inside: true }))
    const blocks = editor.state.doc.childCount
    press('Enter')
    expect(editor.state.doc.childCount).toBe(blocks + 1)
    expect(folded('B')).toBe(true)
    expect(hidden()).toEqual(['b', 'C', 'c'])
    expect(reported).toEqual([])
  })

  it('show the section on Delete at the end of the heading, joining nothing', () => {
    open(NESTED, ['2:0:B'])
    select(posOf('B', { inside: true }) + 1)
    press('Delete')
    expect(folded('B')).toBe(false)
    expect(markdown()).toBe(NESTED)
  })

  it('stay when another app changes the note on both sides of the heading', () => {
    open(NESTED, ['2:0:B'])
    replaceDocument(
      editor,
      codec.parse(NESTED.replace('\na\n', '\naX\n').replace('\nd\n', '\ndX\n')),
    )
    expect(markdown()).toContain('aX')
    expect(folded('B')).toBe(true)
    expect(hidden()).toEqual(['b', 'C', 'c'])
    expect(reported).toEqual([])
  })

  it('hide a block added to the section by another change', () => {
    open(NESTED, ['2:0:B'])
    const { from, to } = sectionRange(editor.state.doc, posOf('B'))
    expect(from).toBeLessThan(to)
    editor.view.dispatch(
      editor.state.tr.insert(
        to,
        editor.schema.nodes.paragraph.create(null, editor.schema.text('n')),
      ),
    )
    expect(hidden()).toEqual(['b', 'C', 'c', 'n'])
  })

  it('unfold the section when its heading is deleted', () => {
    open(NESTED, ['2:0:B'])
    const pos = posOf('B')
    editor.view.dispatch(editor.state.tr.delete(pos, pos + editor.state.doc.nodeAt(pos).nodeSize))
    expect(hidden()).toEqual([])
    expect(reported.at(-1)).toEqual([])
  })

  it('unfold when the heading turns into text', () => {
    open(NESTED, ['2:0:B'])
    editor
      .chain()
      .setTextSelection(posOf('B', { inside: true }))
      .setParagraph()
      .run()
    expect(hidden()).toEqual([])
  })
})

describe('keyboard moves', () => {
  const moveUp = () => press('ArrowUp', { ctrlKey: true, shiftKey: true })

  it('show a folded section a block moves into, inside a callout', () => {
    open('> [!TIP]\n> ## H\n>\n> h\n\nP\n', ['2:0:H'])
    select(posOf('P', { inside: true }))
    moveUp()
    expect(markdown()).toBe('> [!TIP]\n> ## H\n>\n> h\n>\n> P\n')
    expect(folded('H')).toBe(false)
  })

  it('leave a folded heading elsewhere folded when a block steps out of a quote', () => {
    open('## H\n\nh\n\n# T\n\n> q1\n>\n> q2\n', ['2:0:H'])
    select(posOf('q1', { inside: true }))
    moveUp()
    expect(markdown()).toBe('## H\n\nh\n\n# T\n\nq1\n\n> q2\n')
    expect(folded('H')).toBe(true)
  })

  it('move a folded heading alone into a callout, unfolding it', () => {
    open('> [!TIP]\n> one\n\n## H\n\nh\n', ['2:0:H'])
    select(posOf('H', { inside: true }))
    moveUp()
    expect(markdown()).toBe('> [!TIP]\n> one\n>\n> ## H\n\nh\n')
    expect(hidden()).toEqual([])
  })
})

describe('dragging a folded heading', () => {
  it('selects it with its hidden section', () => {
    open(NESTED, ['2:0:B'])
    const selection = foldedSelection(editor.state, posOf('B'))
    expect(selection.blocks().map(({ node }) => node.textContent)).toEqual(['B', 'b', 'C', 'c'])
    expect(foldedSelection(editor.state, posOf('D'))).toBeNull()
  })

  it('stays folded where it is dropped with its section', () => {
    open(NESTED, ['2:0:B'])
    const { from, to } = foldedSelection(editor.state, posOf('B'))
    const slice = editor.state.doc.slice(from, to)
    // As ProseMirror drops a moved slice: delete, insert, select what landed.
    const tr = editor.state.tr.delete(from, to)
    const at = tr.doc.content.size
    tr.insert(at, slice.content)
    tr.setSelection(TextSelection.between(tr.doc.resolve(at), tr.doc.resolve(tr.doc.content.size)))
    editor.view.dispatch(tr.setMeta('uiEvent', 'drop'))
    expect(markdown()).toBe('# A\n\na\n\n## D\n\nd\n\n# E\n\ne\n\n## B\n\nb\n\n### C\n\nc\n')
    expect(folded('B')).toBe(true)
    expect(hidden()).toEqual(['b', 'C', 'c'])
  })
})
