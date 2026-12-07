import { readPerPage, readStored, writeStored } from '../vault/deviceStore.js'

// The notes' typeface and text size (docs/03 §4): a default for every note, set in
// Settings, and per-page choices from a page's ⋯ menu. Both are per device, so the
// notes' files never change for them.
export const FONT_STYLES = [
  {
    id: 'sans',
    label: 'Sans font',
    short: 'Sans',
    family: "Inter, ui-sans-serif, system-ui, -apple-system, 'Segoe UI', sans-serif",
  },
  {
    id: 'serif',
    label: 'Serif font',
    short: 'Serif',
    family: "'Iowan Old Style', Charter, 'Source Serif 4', 'Noto Serif', Georgia, serif",
  },
  {
    id: 'mono',
    label: 'Mono font',
    short: 'Mono',
    family:
      "ui-monospace, 'SF Mono', 'Cascadia Code', 'JetBrains Mono', Menlo, Consolas, monospace",
  },
]
export const FONT_SIZES = [
  { id: 's', label: 'Small text', short: 'S', size: '0.9375rem' },
  { id: 'm', label: 'Medium text', short: 'M', size: '1rem' },
  { id: 'l', label: 'Large text', short: 'L', size: '1.125rem' },
]
const OPTIONS = { style: FONT_STYLES, size: FONT_SIZES }
export const DEFAULT_FONT = { style: 'sans', size: 'm' }
const DEFAULTS_KEY = 'cortexmd.noteFont'
const pagesKey = (root) => `cortexmd.pageFonts:${root}`

const isOption = (kind, id) => OPTIONS[kind]?.some((option) => option.id === id) ?? false

// `{ style, size }` from stored data, the default for anything unknown.
function cleanFont(stored) {
  const font = {}
  for (const kind of Object.keys(OPTIONS))
    if (isOption(kind, stored?.[kind])) font[kind] = stored[kind]
  return font
}

export function loadFontDefaults(storage = window.localStorage) {
  return { ...DEFAULT_FONT, ...cleanFont(readStored(storage, DEFAULTS_KEY)) }
}

export function saveFontDefaults(font, storage = window.localStorage) {
  writeStored(storage, DEFAULTS_KEY, font)
}

// Per-page choices of the vault at `root`: `{ [path]: { style?, size? } }`.
export function loadPageFonts(root, storage = window.localStorage) {
  return readPerPage(storage, pagesKey(root), (font) => {
    const clean = cleanFont(font)
    return Object.keys(clean).length ? clean : null
  })
}

export function savePageFonts(root, pages, storage = window.localStorage) {
  writeStored(storage, pagesKey(root), pages)
}

// The font the page at `path` shows in.
export function fontFor(pages, path, defaults) {
  return { ...defaults, ...(path ? pages[path] : null) }
}

// `pages` with `path`'s `kind` set to `id`; choosing the default drops the choice.
export function choosePageFont(pages, path, kind, id, defaults) {
  if (!isOption(kind, id)) return pages
  const font = { ...pages[path] }
  if (id === defaults[kind]) delete font[kind]
  else font[kind] = id
  const others = { ...pages }
  delete others[path]
  return Object.keys(font).length ? { ...others, [path]: font } : others
}

// The CSS variables that show `font`.
export function fontStyleVars(font) {
  const pick = (kind) =>
    OPTIONS[kind].find((option) => option.id === font[kind]) ??
    OPTIONS[kind].find((option) => option.id === DEFAULT_FONT[kind])
  const style = pick('style')
  return {
    '--note-font': style.family,
    '--note-font-size': pick('size').size,
    // In the Mono font, code is the same face at the same size, not a smaller other mono.
    ...(style.id === 'mono' && { '--note-code-font': style.family, '--note-code-size': '1em' }),
  }
}
