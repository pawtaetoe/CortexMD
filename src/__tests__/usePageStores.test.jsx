// @vitest-environment jsdom
import { act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { foldsWith } from '../folds.js'
import { togglePin } from '../pins.js'
import { usePageStores } from '../usePageStores.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const VAULT = '/home/me/Notes'
// `a.md` with its sub-page `a/b.md`, moved inside `x.md`.
const MOVES = [
  { from: 'a.md', to: 'x/a.md' },
  { from: 'a/b.md', to: 'x/a/b.md' },
]

let root, container
// The hook's latest result; `stores.x` reads it at the time.
const latest = { current: null }
const stores = new Proxy({}, { get: (_, key) => latest.current[key] })

function Probe({ vault }) {
  const value = usePageStores(vault)
  useEffect(() => {
    latest.current = value
  })
  return null
}

async function mount(vault = VAULT) {
  await act(async () => root.render(<Probe vault={vault} />))
}

// A pin, a recent, a font choice and a fold on `a.md`, and the same on `a/b.md`.
function setUp() {
  act(() => {
    stores.setPins((pins) => togglePin(togglePin(pins, 'a.md'), 'a/b.md'))
    stores.setRecents(['a/b.md', 'c.md', 'a.md'])
    stores.fonts.choose('a.md', 'style', 'mono')
    stores.fonts.choose('a/b.md', 'size', 'l')
    stores.setFolds((folds) => foldsWith(foldsWith(folds, 'a.md', ['1:0:A']), 'a/b.md', ['2:0:B']))
  })
}

const stored = (kind) => JSON.parse(localStorage.getItem(`cortexmd.${kind}:${VAULT}`))

beforeEach(async () => {
  localStorage.clear()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  await mount()
  setUp()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('usePageStores', () => {
  it('moves a page’s pin, recent, font and folds with it, sub-pages included', () => {
    act(() => stores.afterMoves(MOVES))
    expect(stores.pins).toEqual(['x/a.md', 'x/a/b.md'])
    expect(stores.recents).toEqual(['x/a/b.md', 'c.md', 'x/a.md'])
    expect(stores.fonts.fontOf('x/a.md').style).toBe('mono')
    expect(stores.fonts.fontOf('x/a/b.md').size).toBe('l')
    expect(stores.fonts.fontOf('a.md').style).toBe('sans')
    expect(stores.folds).toEqual({ 'x/a.md': ['1:0:A'], 'x/a/b.md': ['2:0:B'] })
    expect(stored('pins')).toEqual(['x/a.md', 'x/a/b.md'])
    expect(stored('pageFonts')).toEqual({ 'x/a.md': { style: 'mono' }, 'x/a/b.md': { size: 'l' } })
  })

  it('forgets a binned page and its sub-pages, keeping the rest', () => {
    act(() => stores.forget('a.md'))
    expect(stores.pins).toEqual([])
    expect(stores.recents).toEqual(['c.md'])
    expect(stores.fonts.fontOf('a.md').style).toBe('sans')
    expect(stores.fonts.fontOf('a/b.md').size).toBe('m')
    expect(stores.folds).toEqual({})
    expect(stored('recent')).toEqual(['c.md'])
    expect(stored('folds')).toEqual({})
  })

  it('drops what the notes list no longer has', () => {
    act(() => stores.keepListed(new Set(['a.md', 'c.md'])))
    expect(stores.pins).toEqual(['a.md'])
    expect(stores.recents).toEqual(['c.md', 'a.md'])
    expect(stores.fonts.fontOf('a.md').style).toBe('mono')
    expect(stores.fonts.fontOf('a/b.md').size).toBe('m')
    expect(stores.folds).toEqual({ 'a.md': ['1:0:A'] })
  })

  it('keeps the same values when the list still has every page', () => {
    const { pins, recents, folds } = stores
    act(() => stores.keepListed(new Set(['a.md', 'a/b.md', 'c.md'])))
    expect(stores.pins).toBe(pins)
    expect(stores.recents).toBe(recents)
    expect(stores.folds).toBe(folds)
  })

  it('reads pins and recents saved before, and keeps each vault’s apart', async () => {
    localStorage.setItem('cortexmd.pins:/work', JSON.stringify(['w.md']))
    localStorage.setItem('cortexmd.recent:/work', JSON.stringify(['r.md']))
    await mount('/work')
    expect(stores.pins).toEqual(['w.md'])
    expect(stores.recents).toEqual(['r.md'])
    expect(stores.folds).toEqual({})
    await mount(VAULT)
    expect(stores.pins).toEqual(['a.md', 'a/b.md'])
  })
})
