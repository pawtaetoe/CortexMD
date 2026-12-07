import { describe, expect, it } from 'vitest'
import {
  boardColumns,
  cellKind,
  cellText,
  neighbourStatus,
  sortRows,
  tableColumns,
  typedValue,
} from '../folderRows.js'

const note = (title, properties = {}) => ({
  path: `board/${title.toLowerCase()}.md`,
  title,
  icon: null,
  rev: 'r1',
  properties,
})

describe('tableColumns', () => {
  it('lists every key some page has once, known keys first, then by name', () => {
    const notes = [
      note('A', { title: 'A', zeta: 1, status: 'active', icon: '🎯' }),
      note('B', { alpha: 'x', tags: ['t'], cover: 'c.png', id: 'abc', date: '2026-12-08' }),
    ]
    expect(tableColumns(notes)).toEqual([
      { key: 'status', label: 'Status' },
      { key: 'tags', label: 'Tags' },
      { key: 'date', label: 'Date' },
      { key: 'alpha', label: 'alpha' },
      { key: 'zeta', label: 'zeta' },
    ])
  })

  it('has no columns for pages with no frontmatter', () => {
    expect(tableColumns([note('A'), { ...note('B'), properties: undefined }])).toEqual([])
  })
})

describe('cellKind', () => {
  it('edits known keys with the property bar’s editors', () => {
    expect(cellKind('status', 'x')).toBe('status')
    expect(cellKind('write_policy', 'read_only')).toBe('access')
    expect(cellKind('tags', ['a'])).toBe('tags')
    expect(cellKind('date', '2026-12-08')).toBe('date')
    expect(cellKind('end_time', '10:00')).toBe('time')
  })

  it('goes by the value for other keys', () => {
    expect(cellKind('done', true)).toBe('check')
    expect(cellKind('owners', ['a', 'b'])).toBe('list')
    expect(cellKind('meta', { a: 1 })).toBe('list')
    expect(cellKind('points', 3)).toBe('text')
    expect(cellKind('owner', null)).toBe('text')
  })
})

describe('cellText', () => {
  it('shows values as plain text', () => {
    expect(cellText(null)).toBe('')
    expect(cellText(undefined)).toBe('')
    expect(cellText(['a', 2])).toBe('a, 2')
    expect(cellText({ a: 1 })).toBe('{"a":1}')
    expect(cellText(false)).toBe('false')
  })
})

describe('typedValue', () => {
  it('removes a blanked value', () => {
    expect(typedValue('   ', 'x')).toBeNull()
  })

  it('keeps a number a number while it reads as one', () => {
    expect(typedValue(' 5 ', 3)).toBe(5)
    expect(typedValue('five', 3)).toBe('five')
  })

  it('keeps text text, even when it reads as a number', () => {
    expect(typedValue('42', 'x')).toBe('42')
    expect(typedValue(' plan ', undefined)).toBe('plan')
  })
})

describe('sortRows', () => {
  const notes = [
    note('Beta', { status: 'done', points: 10 }),
    note('alpha', { status: 'backlog', points: 9 }),
    note('Gamma', {}),
    note('Delta', { status: 'active', points: 2 }),
  ]
  const titles = (rows) => rows.map((row) => row.title)

  it('sorts by title either way, ignoring case', () => {
    expect(titles(sortRows(notes, { key: 'title', dir: 1 }))).toEqual([
      'alpha',
      'Beta',
      'Delta',
      'Gamma',
    ])
    expect(titles(sortRows(notes, { key: 'title', dir: -1 }))).toEqual([
      'Gamma',
      'Delta',
      'Beta',
      'alpha',
    ])
  })

  it('sorts status in workflow order, empty cells last either way', () => {
    expect(titles(sortRows(notes, { key: 'status', dir: 1 }))).toEqual([
      'Delta',
      'alpha',
      'Beta',
      'Gamma',
    ])
    expect(titles(sortRows(notes, { key: 'status', dir: -1 }))).toEqual([
      'Beta',
      'alpha',
      'Delta',
      'Gamma',
    ])
  })

  it('sorts numbers by value, not as text', () => {
    expect(titles(sortRows(notes, { key: 'points', dir: 1 }))).toEqual([
      'Delta',
      'alpha',
      'Beta',
      'Gamma',
    ])
  })
})

describe('boardColumns', () => {
  it('groups by status: the five in order, others by name, then No status', () => {
    const columns = boardColumns([
      note('A', { status: 'done' }),
      note('B', { status: 'waiting' }),
      note('C'),
      note('D', { status: 'done' }),
      note('E', { status: 'blocked' }),
      note('F', { status: ['odd'] }),
    ])
    expect(columns.map(({ value, label }) => [value, label])).toEqual([
      ['active', 'Active'],
      ['review', 'Review'],
      ['backlog', 'Backlog'],
      ['done', 'Done'],
      ['archived', 'Archived'],
      ['blocked', 'blocked'],
      ['waiting', 'waiting'],
      ['', 'No status'],
    ])
    expect(columns[3].notes.map((card) => card.title)).toEqual(['A', 'D'])
    expect(columns.at(-1).notes.map((card) => card.title)).toEqual(['C', 'F'])
  })
})

describe('neighbourStatus', () => {
  const columns = boardColumns([])
  it('steps one column either way, and nowhere past the ends', () => {
    expect(neighbourStatus(columns, 'review', 1)).toBe('backlog')
    expect(neighbourStatus(columns, 'review', -1)).toBe('active')
    expect(neighbourStatus(columns, 'archived', 1)).toBe('')
    expect(neighbourStatus(columns, 'active', -1)).toBeNull()
    expect(neighbourStatus(columns, '', 1)).toBeNull()
  })
})
