// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import {
  insertPageLink,
  isPageLinkLine,
  linkAllowedAt,
  linkTarget,
  linkTitle,
  pagePickerItems,
  targetPath,
} from '../pageLinks.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

const markdown = () => codec.serialize(editor.getJSON())
const note = (path, title) => ({ path, title })
const ids = (items) => items.map((item) => item.id)

describe('linkTarget', () => {
  it('drops the .md extension and keeps folders', () => {
    expect(linkTarget('projects/cortex-md/sync.md')).toBe('projects/cortex-md/sync')
  })
})

describe('pagePickerItems', () => {
  const notes = [
    note('projects/sync.md', 'Sync'),
    note('entities/sync-engine.md', 'Sync engine'),
    note('projects/sync.md', 'Sync'),
    note('essays/current.md', 'Current'),
  ]

  it('lists each match once, leaving out the open note, then offers to create', () => {
    const items = pagePickerItems('syn', notes, 'essays/current.md')
    expect(ids(items)).toEqual(['note:projects/sync.md', 'note:entities/sync-engine.md', 'create'])
    expect(items[0]).toMatchObject({ title: 'Sync', hint: 'projects/sync' })
    expect(items[2]).toMatchObject({ title: 'Create “syn”', name: 'syn' })
  })

  it('offers no create when a note already has the title, in any case', () => {
    expect(ids(pagePickerItems(' sync ', notes, null))).not.toContain('create')
  })

  it('shows the first 8 notes and no create for an empty query', () => {
    const many = Array.from({ length: 10 }, (_, i) => note(`entities/n${i}.md`, `N${i}`))
    expect(pagePickerItems('  ', many, null)).toHaveLength(8)
  })

  it('offers only create when nothing matches', () => {
    expect(ids(pagePickerItems('Brand new', [], null))).toEqual(['create'])
  })
})

describe('linkAllowedAt', () => {
  it('allows text but not code', () => {
    editor = new Editor({
      extensions: createExtensions(),
      content: codec.parse('Plain\n\n```\ncode\n```\n\nRun `cmd` now\n'),
    })
    const { doc } = editor.state
    expect(linkAllowedAt(doc.resolve(2))).toBe(true)
    expect(linkAllowedAt(doc.resolve(doc.child(0).nodeSize + 2))).toBe(false)
    const codeSpan = doc.child(0).nodeSize + doc.child(1).nodeSize + 1 + 'Run '.length
    expect(linkAllowedAt(doc.resolve(codeSpan))).toBe(false)
  })
})

describe('insertPageLink', () => {
  it('replaces the typed trigger with a wikilink and a space', () => {
    editor = new Editor({ extensions: createExtensions(), content: codec.parse('See [[syn\n') })
    insertPageLink(editor, { from: 5, to: 10 }, 'projects/sync.md')
    expect(markdown()).toBe('See [[projects/sync]] \n')
  })

  it('can leave out the space, for a link on its own line', () => {
    editor = new Editor({ extensions: createExtensions(), content: codec.parse('x\n') })
    insertPageLink(editor, { from: 1, to: 2 }, 'sync.md', { trailingSpace: false })
    expect(markdown()).toBe('[[sync]]\n')
  })
})

describe('targetPath and linkTitle', () => {
  const titles = new Map([['cortex/sync.md', 'Sync design']])

  it('finds the note a target points at, ignoring a heading', () => {
    expect(targetPath('cortex/sync#Merge')).toBe('cortex/sync.md')
  })

  it("shows the note's title, else the last part of the path", () => {
    expect(linkTitle('cortex/sync#Merge', titles)).toBe('Sync design')
    expect(linkTitle('cortex/later', titles)).toBe('later')
  })
})

describe('isPageLinkLine', () => {
  const firstBlock = (markdownText) =>
    new Editor({ extensions: createExtensions(), content: codec.parse(markdownText) }).state.doc
      .firstChild

  it('is a paragraph with one link and at most spaces around it', () => {
    expect(isPageLinkLine(firstBlock('[[a]]\n'))).toBe(true)
    expect(isPageLinkLine(firstBlock('[[a]] \n'))).toBe(true)
  })

  it('is not a link inside text, two links, a heading or a line without links', () => {
    expect(isPageLinkLine(firstBlock('See [[a]]\n'))).toBe(false)
    expect(isPageLinkLine(firstBlock('[[a]] [[b]]\n'))).toBe(false)
    expect(isPageLinkLine(firstBlock('# [[a]]\n'))).toBe(false)
    expect(isPageLinkLine(firstBlock('Plain\n'))).toBe(false)
  })
})
