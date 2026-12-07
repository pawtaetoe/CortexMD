import { describe, expect, it, vi } from 'vitest'
import {
  canMoveTo,
  discardPage,
  isWithin,
  keyedAfterMoves,
  keyedListed,
  keyedWithout,
  keyMover,
  movedPath,
  movesFromRenames,
  parentOf,
  pathsAfterMoves,
  pathsListed,
  pathsWithout,
  relocatePage,
} from '../pageMoves.js'

describe('per-page device state', () => {
  const pages = { 'a.md': 'mono', 'a/b.md': 'large', 'c.md': 'small' }

  it('follows moved pages, sub-pages included', () => {
    // A page's moves list each sub-page too.
    const moves = [
      { from: 'a.md', to: 'x/a.md' },
      { from: 'a/b.md', to: 'x/a/b.md' },
    ]
    expect(keyedAfterMoves(pages, moves)).toEqual({
      'x/a.md': 'mono',
      'x/a/b.md': 'large',
      'c.md': 'small',
    })
  })

  it('forgets a binned page with its sub-pages', () => {
    expect(keyedWithout(pages, 'a.md')).toEqual({ 'c.md': 'small' })
  })

  it('keeps only listed pages, unchanged when all are', () => {
    expect(keyedListed(pages, new Set(['c.md']))).toEqual({ 'c.md': 'small' })
    expect(keyedListed(pages, new Set(['a.md', 'a/b.md', 'c.md']))).toBe(pages)
  })
})

describe('movesFromRenames', () => {
  it('finds each listed page moved by renamed pages and folders, in the order made', () => {
    const renamed = [
      { from: 'Plan: Q3.md', to: 'Plan- Q3.md' },
      { from: 'Plan- Q3/Tasks?.md', to: 'Plan- Q3/Tasks-.md' },
      { from: 'notes', to: 'notes-2' },
    ]
    const paths = [
      'Plan- Q3.md',
      'Plan- Q3/Tasks-.md',
      'Plan- Q3/ok.md',
      'notes-2/x.md',
      'Notes.md',
    ]
    expect(movesFromRenames(paths, renamed)).toEqual([
      { from: 'Plan: Q3.md', to: 'Plan- Q3.md' },
      { from: 'Plan: Q3/Tasks?.md', to: 'Plan- Q3/Tasks-.md' },
      { from: 'Plan: Q3/ok.md', to: 'Plan- Q3/ok.md' },
      { from: 'notes/x.md', to: 'notes-2/x.md' },
    ])
    expect(movesFromRenames(paths, [])).toEqual([])
  })

  it('leaves a page truly named like a renamed non-UTF-8 name where it is', () => {
    // vault-core escapes the bytes of an old name that isn't UTF-8.
    const renamed = [
      { from: 'caf\\xE8.md', to: 'caf\u{fffd}-2.md' },
      { from: 'caf\\xE9.md', to: 'caf\u{fffd}-3.md' },
    ]
    const paths = [
      'caf\u{fffd}-2.md',
      'caf\u{fffd}-3.md',
      'caf\u{fffd}-3/child.md',
      'caf\u{fffd}.md',
    ]
    const moves = movesFromRenames(paths, renamed)
    expect(pathsAfterMoves(['caf\u{fffd}.md'], moves)).toEqual(['caf\u{fffd}.md'])
    expect(moves).toEqual([
      { from: 'caf\\xE8.md', to: 'caf\u{fffd}-2.md' },
      { from: 'caf\\xE9.md', to: 'caf\u{fffd}-3.md' },
      { from: 'caf\\xE9/child.md', to: 'caf\u{fffd}-3/child.md' },
    ])
  })
})

describe('per-page device path lists', () => {
  it('follow moved pages, sub-pages included, in their order', () => {
    const moves = [
      { from: 'a.md', to: 'x/a.md' },
      { from: 'a/b.md', to: 'x/a/b.md' },
    ]
    expect(pathsAfterMoves(['a/b.md', 'c.md', 'a.md'], moves)).toEqual([
      'x/a/b.md',
      'c.md',
      'x/a.md',
    ])
  })

  it('drop a binned page with its sub-pages, keeping pages that only share a prefix', () => {
    expect(pathsWithout(['a/b.md', 'c.md', 'a.md', 'ab.md'], 'a.md')).toEqual(['c.md', 'ab.md'])
  })

  it('keep only listed pages, the same list when all are', () => {
    const paths = ['a.md', 'gone.md', 'b.md']
    expect(pathsListed(paths, new Set(['a.md', 'b.md']))).toEqual(['a.md', 'b.md'])
    expect(pathsListed(paths, new Set(paths))).toBe(paths)
  })
})

describe('page move rules', () => {
  it('knows a page’s sub-pages and parent', () => {
    expect(isWithin('a/b/c.md', 'a.md')).toBe(true)
    expect(isWithin('A.md', 'a.md')).toBe(true)
    expect(isWithin('ab.md', 'a.md')).toBe(false)
    expect(parentOf('a/b/c.md')).toBe('a/b.md')
    expect(parentOf('a.md')).toBeNull()
  })

  it('refuses moves into the page itself, its sub-pages, or where it already is', () => {
    expect(canMoveTo('a/b.md', 'c.md')).toBe(true)
    expect(canMoveTo('a/b.md', null)).toBe(true)
    expect(canMoveTo('a.md', null)).toBe(false)
    expect(canMoveTo('a/b.md', 'A.md')).toBe(false)
    expect(canMoveTo('a.md', 'a.md')).toBe(false)
    expect(canMoveTo('a.md', 'a/b.md')).toBe(false)
  })

  it('maps a path through the moves', () => {
    const moves = [
      { from: 'a.md', to: 'c/a.md' },
      { from: 'a/b.md', to: 'c/a/b.md' },
    ]
    expect(movedPath('a/b.md', moves)).toBe('c/a/b.md')
    expect(movedPath('x.md', moves)).toBe('x.md')
  })

  it('maps a sidebar row key, a folder with no page by the page holding it', () => {
    const moves = [
      { from: 'a.md', to: 'c/a 2.md' },
      { from: 'a/b/d.md', to: 'c/a 2/b/d.md' },
    ]
    const movedKey = keyMover(moves)
    expect(movedKey('a.md')).toBe('c/a 2.md')
    expect(movedKey('a/b')).toBe('c/a 2/b')
    expect(movedKey('a/b/e')).toBe('c/a 2/b/e')
    // Not inside a moved page: a folder sharing a prefix, or one the page only left.
    expect(movedKey('ab/x')).toBe('ab/x')
    expect(keyMover([{ from: 'a/b/d.md', to: 'd.md' }])('a/b')).toBe('a/b')
  })
})

describe('relocatePage', () => {
  const moves = { moves: [{ from: 'a.md', to: 'c/a.md' }], notice: null }
  const api = () => ({
    readNote: vi.fn(async (path) => ({ path, rev: 'disk' })),
    movePage: vi.fn(async () => moves),
  })
  // A saver whose exclusive runs the write over its base, as NoteSaver does.
  const saver = () => ({
    exclusive: vi.fn(async (write) => write({ path: 'open', rev: 'editor' })),
  })

  it('reads the page and moves it when no note is open', async () => {
    const calls = api()
    expect(await relocatePage('a.md', 'c.md', null, calls)).toBe(moves)
    expect(calls.movePage).toHaveBeenCalledWith(
      'a.md',
      { path: 'a.md', rev: 'disk' },
      'c.md',
      undefined,
    )
  })

  it('moves the open page from the editor’s base, with its saves held and retargeted', async () => {
    const calls = api()
    const open = { path: 'a.md', saver: saver(), retarget: vi.fn() }
    expect(await relocatePage('a.md', null, open, calls)).toBe(moves)
    expect(open.saver.exclusive).toHaveBeenCalledOnce()
    expect(calls.readNote).not.toHaveBeenCalled()
    expect(calls.movePage).toHaveBeenCalledWith(
      'a.md',
      { path: 'open', rev: 'editor' },
      null,
      undefined,
    )
    // Saves made after the move go to the new path.
    expect(open.retarget).toHaveBeenCalledWith('c/a.md')
  })

  it('holds another open note’s saves too, as its links may be rewritten', async () => {
    const calls = api()
    const open = { path: 'notes.md', saver: saver(), retarget: vi.fn() }
    await relocatePage('a.md', 'c.md', open, calls)
    expect(open.saver.exclusive).toHaveBeenCalledOnce()
    expect(calls.movePage).toHaveBeenCalledWith(
      'a.md',
      { path: 'a.md', rev: 'disk' },
      'c.md',
      undefined,
    )
    expect(open.retarget).not.toHaveBeenCalled()
  })

  it('passes a refusal on', async () => {
    const calls = api()
    calls.movePage.mockRejectedValue({ code: 'STALE_REV' })
    await expect(relocatePage('a.md', 'c.md', null, calls)).rejects.toEqual({ code: 'STALE_REV' })
  })
})

describe('discardPage', () => {
  const api = () => ({
    readNote: vi.fn(async (path) => ({ path, rev: 'disk' })),
    binPage: vi.fn(async () => {}),
  })
  const editing = (path) => ({
    path,
    saver: {
      exclusive: vi.fn(async (write) => write({ path: 'open', rev: 'editor' })),
      close: vi.fn(),
    },
  })

  it('bins the open page from the editor’s base and stops its saves', async () => {
    const calls = api()
    const open = editing('a.md')
    await discardPage('a.md', open, calls)
    expect(calls.binPage).toHaveBeenCalledWith('a.md', { path: 'open', rev: 'editor' })
    expect(calls.readNote).not.toHaveBeenCalled()
    expect(open.saver.close).toHaveBeenCalledOnce()
  })

  it('stops the saves of an open sub-page, binned with its parent', async () => {
    const calls = api()
    const open = editing('a/b.md')
    await discardPage('a.md', open, calls)
    expect(calls.binPage).toHaveBeenCalledWith('a.md', { path: 'a.md', rev: 'disk' })
    expect(open.saver.close).toHaveBeenCalledOnce()
  })

  it('leaves another open note alone', async () => {
    const calls = api()
    const open = editing('notes.md')
    await discardPage('a.md', open, calls)
    expect(open.saver.exclusive).not.toHaveBeenCalled()
    expect(calls.binPage).toHaveBeenCalledWith('a.md', { path: 'a.md', rev: 'disk' })
  })

  it('keeps saving if the Bin refuses', async () => {
    const calls = api()
    calls.binPage.mockRejectedValue({ code: 'STALE_REV' })
    const open = editing('a.md')
    await expect(discardPage('a.md', open, calls)).rejects.toEqual({ code: 'STALE_REV' })
    expect(open.saver.close).not.toHaveBeenCalled()
  })
})
