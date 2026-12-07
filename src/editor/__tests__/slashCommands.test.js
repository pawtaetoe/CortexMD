// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import {
  SLASH_ITEMS,
  availableSlashItems,
  filterSlashItems,
  runSlashItem,
  slashAllowedAt,
} from '../slashCommands.js'

const codec = new MarkdownCodec()
const ids = (items) => items.map((item) => item.id)
let editor

afterEach(() => editor?.destroy())

const item = (id) => SLASH_ITEMS.find((candidate) => candidate.id === id)

// An editor holding `markdown`, as if its `/x` had just been typed, caret after it.
function typedSlash(markdown) {
  editor = new Editor({ extensions: createExtensions(), content: codec.parse(markdown) })
  let from = null
  editor.state.doc.descendants((node, pos) => {
    const at = node.isText ? node.text.indexOf('/x') : -1
    if (at >= 0 && from === null) from = pos + at
  })
  editor.commands.setTextSelection(from + 2)
  return { from, to: from + 2 }
}

function insert(id, markdown = 'Intro\n\n/x') {
  const range = typedSlash(markdown)
  runSlashItem(editor, range, item(id))
  return codec.serialize(editor.getJSON())
}

// Ids offered with the caret after `/x` in `markdown`.
function offered(markdown) {
  const range = typedSlash(markdown)
  return slashAllowedAt(editor.state.doc.resolve(range.from))
    ? ids(availableSlashItems(editor))
    : []
}

// "Page" needs the page picker, which these editors leave out (see PagePicker.test.jsx).
// Page and File need the page picker and file import, not set up here.
// A due date goes only on a to-do.
const ALL = ids(SLASH_ITEMS).filter((id) => !['page', 'file', 'dueDate'].includes(id))
const LISTS = ['bulletList', 'orderedList', 'taskList']

describe('where the menu opens', () => {
  it('offers every block in a plain paragraph', () => {
    expect(offered('Intro\n\n/x')).toEqual(ALL)
    expect(offered('Intro\n\nPlan /x')).toEqual(ALL)
  })

  it('stays closed in code, inline code and table cells', () => {
    expect(offered('```\n/x\n```')).toEqual([])
    expect(offered('Run `npm /x` now')).toEqual([])
    // A code span that starts with the slash, after plain text.
    expect(offered('Run `/x` now')).toEqual([])
    expect(offered('| a | b |\n| --- | --- |\n| /x | c |')).toEqual([])
  })

  const LIST_CONTEXTS = [
    '- one\n- Plan /x',
    '- one\n\n  Plan /x',
    '- [ ] one\n- [ ] Plan /x',
    '1. one\n2. Plan /x',
    '- one\n  - Plan /x',
    '> [!INFO]\n> - one\n> - Plan /x',
  ]

  it('offers no list types, divider or table inside a list', () => {
    for (const markdown of LIST_CONTEXTS) {
      const items = offered(markdown)
      expect(items, markdown).not.toContain('divider')
      expect(items, markdown).not.toContain('table')
      expect(
        items.filter((id) => LISTS.includes(id)),
        markdown,
      ).toEqual([])
    }
  })

  // Whatever is offered must save and reload unchanged, keeping the blocks around it.
  it.each([
    ...LIST_CONTEXTS,
    'one\n\nPlan /x',
    '> one\n>\n> Plan /x',
    '> [!INFO]\n> one\n>\n> Plan /x',
  ])('every block offered in %j survives a save and reload', (markdown) => {
    // The space typed before the slash ends a line; Markdown drops it on reload.
    const trimLines = (text) => text.replace(/ +$/gm, '')
    for (const id of offered(markdown)) {
      const saved = trimLines(insert(id, markdown))
      const reloaded = trimLines(codec.serialize(codec.parse(saved)))
      expect(reloaded, `${id} in ${markdown}`).toBe(saved)
      expect(saved, `${id} in ${markdown}`).toMatch(/one/)
    }
  })

  it('offers headings and code inside a callout', () => {
    expect(offered('> [!INFO]\n> /x')).toEqual(expect.arrayContaining(['heading1', 'codeBlock']))
  })
})

describe('filterSlashItems', () => {
  it('lists every block for an empty query', () => {
    expect(filterSlashItems('')).toEqual(SLASH_ITEMS)
  })

  it('matches titles and keywords, title prefixes first', () => {
    // "Divider" matches through its `hr` keyword, after the title matches.
    expect(ids(filterSlashItems('h'))).toEqual(['heading1', 'heading2', 'heading3', 'divider'])
    expect(ids(filterSlashItems('todo'))).toEqual(['taskList'])
    expect(ids(filterSlashItems('list'))).toEqual(['bulletList', 'orderedList', 'taskList'])
    expect(ids(filterSlashItems('heading 2'))).toEqual(['heading2'])
    expect(ids(filterSlashItems('CODE'))).toEqual(['codeBlock'])
  })

  it('returns nothing for an unknown query', () => {
    expect(filterSlashItems('zzz')).toEqual([])
  })
})

describe('runSlashItem', () => {
  it.each([
    ['text', { type: 'paragraph' }],
    ['heading1', { type: 'heading', attrs: { level: 1 } }],
    ['heading2', { type: 'heading', attrs: { level: 2 } }],
    ['heading3', { type: 'heading', attrs: { level: 3 } }],
    ['bulletList', { type: 'bulletList' }],
    ['orderedList', { type: 'orderedList' }],
    ['taskList', { type: 'taskList' }],
    ['toggle', { type: 'details' }],
    ['quote', { type: 'blockquote' }],
    ['callout', { type: 'callout', attrs: { kind: 'INFO' } }],
    ['divider', { type: 'horizontalRule' }],
    ['codeBlock', { type: 'codeBlock' }],
  ])('%s replaces the typed /query with its block', (id, expected) => {
    insert(id)
    const [intro, block] = editor.getJSON().content
    expect(intro).toEqual({ type: 'paragraph', content: [{ type: 'text', text: 'Intro' }] })
    expect(block).toMatchObject(expected)
    expect(JSON.stringify(block)).not.toContain('/x')
  })

  it.each([
    ['bulletList', '- Plan'],
    ['taskList', '- [ ] Plan'],
    ['callout', '> [!INFO]\n> Plan'],
    // The text becomes the toggle's title, and the caret stays at its end.
    ['toggle', '<details>\n<summary>Plan </summary>\n\n</details>'],
    // Code keeps the space typed before the slash.
    ['codeBlock', '```\nPlan \n```'],
  ])('%s saves as Markdown', (id, expected) => {
    expect(insert(id, 'Intro\n\nPlan /x').trimEnd()).toBe(`Intro\n\n${expected}`)
  })

  it('inserts a 3 × 3 table with a header row', () => {
    const markdown = insert('table')
    const rows = markdown.split('\n').filter((line) => line.startsWith('|'))
    expect(rows).toHaveLength(4)
  })

  it('keeps the text before the slash on the same line', () => {
    expect(insert('heading2', 'Intro\n\nPlan /x').trimEnd()).toBe('Intro\n\n## Plan')
  })

  it('leaves the text alone when the block cannot go here', () => {
    const range = typedSlash('- one\n- /x')
    expect(runSlashItem(editor, range, item('quote'))).toBe(false)
    expect(codec.serialize(editor.getJSON()).trimEnd()).toBe('- one\n- /x')
  })

  it('changes only the caret block inside a callout', () => {
    expect(insert('heading2', '> [!INFO]\n> First\n>\n> Plan /x').trimEnd()).toBe(
      '> [!INFO]\n> First\n>\n> ## Plan',
    )
  })

  it('undoes the whole insert in one step', () => {
    insert('heading1')
    editor.commands.undo()
    expect(codec.serialize(editor.getJSON()).trimEnd()).toBe('Intro\n\n/x')
  })
})

describe('Due date', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(2026, 11, 7, 23, 30))
  })
  afterEach(() => vi.useRealTimers())

  const selected = () => {
    const { from, to } = editor.state.selection
    return editor.state.doc.textBetween(from, to)
  }

  it('is offered only on a to-do’s own line', () => {
    expect(offered('- [ ] Pay rent /x')).toContain('dueDate')
    expect(offered('- [x] one\n  - [ ] Nested /x')).toContain('dueDate')
    const elsewhere = [
      'Pay /x',
      '- Pay /x',
      '1. Pay /x',
      '- [ ] one\n\n  More /x',
      '- [ ] Pay\\\n  rent /x',
    ]
    for (const markdown of elsewhere) {
      expect(offered(markdown), markdown).not.toContain('dueDate')
    }
  })

  it('adds today’s date as a dated task, selected to type over', () => {
    expect(insert('dueDate', '- [ ] Pay rent /x').trimEnd()).toBe('- [ ] Pay rent 📅 2026-12-07')
    expect(selected()).toBe('2026-12-07')
    editor.commands.insertContent('2026-12-24')
    expect(codec.serialize(editor.getJSON()).trimEnd()).toBe('- [ ] Pay rent 📅 2026-12-24')
  })

  it('spaces the date from the text on both sides', () => {
    expect(insert('dueDate', '- [ ] Pay/x').trimEnd()).toBe('- [ ] Pay 📅 2026-12-07')
    expect(insert('dueDate', '- [ ] Pay /x#home').trimEnd()).toBe('- [ ] Pay 📅 2026-12-07 #home')
    expect(insert('dueDate', '- [ ] /x').trimEnd()).toBe('- [ ] 📅 2026-12-07')
    expect(selected()).toBe('2026-12-07')
  })

  it('keeps the date out of the marks the text ends in', () => {
    expect(insert('dueDate', '- [ ] **Pay rent/x**').trimEnd()).toBe(
      '- [ ] **Pay rent** 📅 2026-12-07',
    )
    expect(insert('dueDate', '- [ ] *Pay rent/x*').trimEnd()).toBe('- [ ] *Pay rent* 📅 2026-12-07')
    expect(insert('dueDate', '- [ ] Pay [rent](http://a.b)/x').trimEnd()).toBe(
      '- [ ] Pay [rent](http://a.b) 📅 2026-12-07',
    )
  })

  it('selects a date the to-do already has rather than adding a second', () => {
    const dated = [
      ['- [ ] Pay rent 📅 2026-12-24 /x', '- [ ] Pay rent 📅 2026-12-24'],
      ['- [ ] Pay/x rent 📅 2026-12-24 #home', '- [ ] Pay rent 📅 2026-12-24 #home'],
      ['- [ ] **Pay** 📅2026-12-24 /x', '- [ ] **Pay** 📅2026-12-24'],
      // The Calendar reads the last one.
      ['- [ ] 📅 2026-12-01 Pay 📅 2026-12-24 /x', '- [ ] 📅 2026-12-01 Pay 📅 2026-12-24'],
      // The last one it reads, past one that is no real day.
      ['- [ ] Pay 📅 2026-12-24 or 📅 2026-02-30 /x', '- [ ] Pay 📅 2026-12-24 or 📅 2026-02-30'],
    ]
    for (const [markdown, expected] of dated) {
      expect(insert('dueDate', markdown).trimEnd(), markdown).toBe(expected)
      expect(selected(), markdown).toBe('2026-12-24')
    }
  })

  it('adds a date when the marker on the line has none the Calendar reads', () => {
    const undated = [
      ['- [ ] Pay 📅 soon /x', '- [ ] Pay 📅 soon 📅 2026-12-07'],
      ['- [ ] Pay 📅 2026-12-24x /x', '- [ ] Pay 📅 2026-12-24x 📅 2026-12-07'],
      ['- [ ] Pay 📅 2026-02-30 /x', '- [ ] Pay 📅 2026-02-30 📅 2026-12-07'],
      ['- [ ] Pay 📅 2026-13-01 /x', '- [ ] Pay 📅 2026-13-01 📅 2026-12-07'],
      // Closed by `**` or `](`, so not followed by a space.
      ['- [ ] **Pay 📅 2026-12-24** /x', '- [ ] **Pay 📅 2026-12-24** 📅 2026-12-07'],
      [
        '- [ ] [Pay 📅 2026-12-24](http://a.b) /x',
        '- [ ] [Pay 📅 2026-12-24](http://a.b) 📅 2026-12-07',
      ],
    ]
    for (const [markdown, expected] of undated) {
      expect(insert('dueDate', markdown).trimEnd(), markdown).toBe(expected)
      expect(selected(), markdown).toBe('2026-12-07')
    }
  })

  it('survives a save and reload, and undoes in one step', () => {
    const saved = insert('dueDate', '- [x] Book flights /x')
    expect(codec.serialize(codec.parse(saved))).toBe(saved)
    editor.commands.undo()
    expect(codec.serialize(editor.getJSON()).trimEnd()).toBe('- [x] Book flights /x')
  })
})
