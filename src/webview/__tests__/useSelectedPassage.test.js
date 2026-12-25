// @vitest-environment jsdom
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { Editor } from '@tiptap/core'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { codec, loadCodecFrom } from '../codec.js'
import { placeOf, selectedPassage } from '../useSelectedPassage.js'

loadCodecFrom(readFileSync(join(import.meta.dirname, '../codec/md_codec_bg.wasm')))

let editor

const open = (markdown) => {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

// The passage from the first text holding `start` to the `end` after it, both included; `skip`
// passes over that many texts first.
const select = (start, end = start, skip = 0) => {
  const walker = document.createTreeWalker(editor.view.dom, NodeFilter.SHOW_TEXT)
  const next = (words) => {
    while (!walker.currentNode.data?.includes(words)) if (!walker.nextNode()) throw words
    return [walker.currentNode, walker.currentNode.data.indexOf(words)]
  }
  for (let passed = 0; passed < skip; passed += 1) {
    next(start)
    walker.nextNode()
  }
  const from = next(start)
  const [node, at] = next(end)
  const selection = document.getSelection()
  selection.setBaseAndExtent(...from, node, at + end.length)
  return selection
}
const passage = (...words) => selectedPassage(select(...words), editor.view)

beforeEach(() => {
  Range.prototype.getBoundingClientRect = () => 'rect'
})

afterEach(() => {
  editor?.destroy()
  document.body.replaceChildren()
  delete Range.prototype.getBoundingClientRect
})

describe('selectedPassage', () => {
  it('offers a passage within one paragraph, trimmed', () => {
    open('This is the plan now.\n')
    expect(passage(' the plan ')).toMatchObject({ text: 'the plan', from: 9, to: 17 })
  })

  it('refuses a passage across lines', () => {
    open('one\n\ntwo\n')
    expect(passage('one', 'two')).toEqual({
      text: null,
      rect: 'rect',
      problem: 'Select text within one paragraph to comment.',
    })
  })

  it('counts characters, not UTF-16 units, up to 5,000', () => {
    open(`${'😀'.repeat(5000)}\n`)
    expect(passage('😀'.repeat(5000)).text).toHaveLength(10_000)
    editor.destroy()
    open(`${'😀'.repeat(5001)}\n`)
    expect(passage('😀'.repeat(5001))).toEqual({
      text: null,
      rect: 'rect',
      problem: 'Select at most 5,000 characters to comment.',
    })
  })

  it.each([
    ['a page link', 'The plan is in [[plan]] now.\n', ['plan', 'plan', 1]],
    ['words around a page link', 'The plan is in [[plan]] now.\n', ['is in', 'now']],
    ['code', 'Run `make` now.\n', ['make']],
    ['a code block', '```\nmake\n```\n', ['make']],
  ])('refuses %s', (_name, markdown, words) => {
    open(markdown)
    expect(passage(...words)).toEqual({
      text: null,
      rect: 'rect',
      problem: 'Select words outside page links, code and pictures to comment.',
    })
  })

  it('ignores no selection, a blank one and one outside the page', () => {
    open('One  two.\n')
    expect(selectedPassage(null, editor.view)).toBeNull()
    expect(passage('  ')).toBeNull()
    const outside = document.body.appendChild(document.createElement('p'))
    outside.textContent = 'x'
    const selection = document.getSelection()
    selection.selectAllChildren(outside)
    expect(selectedPassage(selection, editor.view)).toBeNull()
    selection.removeAllRanges()
    expect(selectedPassage(selection, editor.view)).toBeNull()
  })
})

describe('placeOf', () => {
  it('counts every place the page shows the words, as the server does', () => {
    // The page `a_comment_goes_on_the_chosen_place_of_its_words` in review.rs reads.
    open(
      'A plan in [[plan]], `plan`, [plan](http://plan/plan), [x](plan) a&amp;plan.\n\n| **plan** |\n| --- |\n| plan |\n',
    )
    const nth = [0, 2, 3, 4, 5]
    // Texts of links and code are passed over, as those can't be chosen.
    const shown = [0, 3, 4, 5, 6].map((skip) => passage('plan', 'plan', skip))
    expect(shown.map((each) => placeOf(editor.state.doc, each, 'plan'))).toEqual(
      nth.map((each) => ({ nth: each, of: 6 })),
    )
  })

  it('names no place once the words there changed', () => {
    open('A plan, a plan.\n')
    expect(placeOf(editor.state.doc, { from: 1, to: 5 }, 'plan')).toEqual({ nth: 0, of: 0 })
  })
})
