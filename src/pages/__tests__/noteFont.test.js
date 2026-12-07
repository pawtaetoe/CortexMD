import { describe, expect, it } from 'vitest'
import {
  DEFAULT_FONT,
  choosePageFont,
  fontFor,
  fontStyleVars,
  loadFontDefaults,
  loadPageFonts,
  saveFontDefaults,
  savePageFonts,
} from '../noteFont.js'

function memoryStorage(initial = {}) {
  const data = { ...initial }
  return {
    getItem: (key) => data[key] ?? null,
    setItem: (key, value) => {
      data[key] = value
    },
  }
}

describe('note fonts', () => {
  it('default to the sans font at medium size, ignoring unknown stored values', () => {
    expect(loadFontDefaults(memoryStorage())).toEqual(DEFAULT_FONT)
    const storage = memoryStorage({ 'cortexmd.noteFont': '{"style":"comic","size":"l"}' })
    expect(loadFontDefaults(storage)).toEqual({ style: 'sans', size: 'l' })
    expect(loadFontDefaults(memoryStorage({ 'cortexmd.noteFont': '{oops' }))).toEqual(DEFAULT_FONT)
  })

  it('keep defaults and per-page choices per vault', () => {
    const storage = memoryStorage()
    saveFontDefaults({ style: 'serif', size: 's' }, storage)
    expect(loadFontDefaults(storage)).toEqual({ style: 'serif', size: 's' })
    savePageFonts('/a', { 'p.md': { style: 'mono' } }, storage)
    expect(loadPageFonts('/a', storage)).toEqual({ 'p.md': { style: 'mono' } })
    expect(loadPageFonts('/b', storage)).toEqual({})
  })

  it('give a page its own choice over the default, and drop a choice equal to it', () => {
    const defaults = { style: 'sans', size: 'm' }
    let pages = choosePageFont({}, 'p.md', 'style', 'serif', defaults)
    pages = choosePageFont(pages, 'p.md', 'size', 'l', defaults)
    expect(fontFor(pages, 'p.md', defaults)).toEqual({ style: 'serif', size: 'l' })
    expect(fontFor(pages, 'other.md', defaults)).toEqual(defaults)
    pages = choosePageFont(pages, 'p.md', 'style', 'sans', defaults)
    pages = choosePageFont(pages, 'p.md', 'size', 'm', defaults)
    expect(pages).toEqual({})
    expect(choosePageFont(pages, 'p.md', 'style', 'comic', defaults)).toBe(pages)
  })

  it('show as CSS variables, code taking the Mono face at full size', () => {
    const vars = fontStyleVars({ style: 'serif', size: 'l' })
    expect(vars['--note-font']).toContain('serif')
    expect(vars['--note-font-size']).toBe('1.125rem')
    expect(vars['--note-code-font']).toBeUndefined()
    const mono = fontStyleVars({ style: 'mono', size: 'm' })
    expect(mono['--note-code-font']).toBe(mono['--note-font'])
    expect(mono['--note-code-size']).toBe('1em')
  })

  it('drop stored per-page choices that hold nothing known', () => {
    const storage = memoryStorage({
      'cortexmd.pageFonts:/a': '{"p.md":{"style":"comic"},"q.md":{"size":"s"}}',
    })
    expect(loadPageFonts('/a', storage)).toEqual({ 'q.md': { size: 's' } })
    expect(loadPageFonts('/b', memoryStorage({ 'cortexmd.pageFonts:/b': '[1]' }))).toEqual({})
  })
})
