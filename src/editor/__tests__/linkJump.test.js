// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { HeadingFolds, isFolded } from '../extensions/headingFolds.js'
import { createExtensions } from '../extensions/index.js'
import { FLASH_MS, LinkFlash, linkSpot, showLink } from '../extensions/linkJump.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => {
  editor?.destroy()
  vi.useRealTimers()
})

function open(content, folded = []) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), HeadingFolds.configure({ folded }), LinkFlash],
    content: typeof content === 'string' ? codec.parse(content) : content,
  })
  return editor.state.doc
}

const paragraph = (...content) => ({ type: 'paragraph', content })
const text = (value) => ({ type: 'text', text: value })
const page = (target) => ({ type: 'wikilink', attrs: { target } })
const glowing = () =>
  [...editor.view.dom.querySelectorAll('.link-flash')].map((el) => el.textContent)

describe('linkSpot', () => {
  it('finds the first link to the page, in any case, with a heading and alias', () => {
    // "Intro" fills 0–7; the second paragraph opens at 7, "See " runs 8–12, [[Other]] is 12,
    // " and " runs 13–18.
    const doc = open('Intro\n\nSee [[Other]] and [[PLAN#Goals|the plan]]\n\nAgain [[plan]]\n')
    expect(linkSpot(doc, 'plan.md', 'See [[Other]] and [[PLAN#Goals|the plan]]')).toEqual({
      caret: 18,
      block: 7,
    })
  })

  it('finds a link in a list item, its block the item’s text', () => {
    // List 0, item 1, its paragraph 2, "Do " 3–6.
    const doc = open('- Do [[plan]]\n')
    expect(linkSpot(doc, 'plan.md', '- Do [[plan]]')).toEqual({ caret: 6, block: 2 })
  })

  it('skips links to other pages with a similar path', () => {
    const doc = open('[[plan-b]] and [[plans/x]]\n')
    expect(linkSpot(doc, 'plan.md', 'Nowhere')).toBeNull()
  })

  it('falls back to the start of the block holding the snippet’s text', () => {
    const doc = open({
      type: 'doc',
      content: [
        paragraph(text('Other')),
        paragraph(text('See '), page('Other'), text(' then [[plan]] soon')),
      ],
    })
    // "Other" fills 0–7; the second paragraph opens at 7.
    const spot = { caret: 8, block: 7 }
    expect(linkSpot(doc, 'plan.md', '- See [[Other]] then [[plan]] soon')).toEqual(spot)
    expect(linkSpot(doc, 'plan.md', '…[[Other]] then [[plan]] so…')).toEqual(spot)
  })

  it('finds nothing without a link or the snippet’s text', () => {
    const doc = open('Nothing here\n')
    expect(linkSpot(doc, 'plan.md', 'See [[plan]]')).toBeNull()
    // A snippet with no text past its list marker matches no block.
    expect(linkSpot(doc, 'plan.md', '- ')).toBeNull()
  })
})

describe('showLink', () => {
  it('puts the caret at the link and makes its block glow for a while', () => {
    vi.useFakeTimers()
    open('Intro\n\nSee [[plan]] here\n')
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]] here' })
    // "Intro" fills 0–7; "See " runs 8–12.
    expect(editor.state.selection.from).toBe(12)
    expect(editor.view.hasFocus()).toBe(true)
    expect(glowing()).toEqual(['See plan here'])
    vi.advanceTimersByTime(FLASH_MS - 1)
    expect(glowing()).toHaveLength(1)
    vi.advanceTimersByTime(1)
    expect(glowing()).toEqual([])
    expect(editor.getJSON()).toEqual(codec.parse('Intro\n\nSee [[plan]] here\n'))
  })

  it('replays the glow on a second jump and gives it its full time', () => {
    vi.useFakeTimers()
    open('See [[plan]]\n\nAgain\n')
    const glowClass = () => editor.view.dom.querySelector('.link-flash').className
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]]' })
    expect(glowClass()).toBe('link-flash')
    vi.advanceTimersByTime(FLASH_MS - 100)
    // Each jump's class names a different animation, so the browser restarts it.
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]]' })
    expect(glowClass()).toBe('link-flash link-flash-again')
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]]' })
    expect(glowClass()).toBe('link-flash')
    vi.advanceTimersByTime(FLASH_MS - 1)
    expect(glowing()).toHaveLength(1)
    vi.advanceTimersByTime(1)
    expect(glowing()).toEqual([])
  })

  it('opens the folded section holding the link', () => {
    open('# Part\n\nSee [[plan]]\n', ['1:0:Part'])
    expect(isFolded(editor.state, 0)).toBe(true)
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]]' })
    expect(isFolded(editor.state, 0)).toBe(false)
    expect(glowing()).toEqual(['See plan'])
  })

  it('puts the caret at the top, with no glow, when the link is gone', () => {
    open('Intro\n\nMore\n')
    showLink(editor, { link: 'plan.md', snippet: 'See [[plan]]' })
    expect(editor.state.selection.from).toBe(1)
    expect(glowing()).toEqual([])
  })
})
