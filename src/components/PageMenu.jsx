import { useEffect, useState } from 'react'
import { DEFAULT_FONT, FONT_SIZES, FONT_STYLES } from '../noteFont.js'
import { NOTE_WIDTHS } from '../noteWidth.js'
import { pageInfo } from '../vault.js'
import { BlockMenu } from './BlockMenu.jsx'

// What a page's ⋯ menu offers, in groups (Notion's page menu, for a Markdown vault).
export const PAGE_ACTIONS = [
  [
    { id: 'copy-path', label: 'Copy file path' },
    { id: 'copy-contents', label: 'Copy page contents' },
  ],
  [
    { id: 'pin', label: 'Pin to sidebar' },
    { id: 'duplicate', label: 'Duplicate' },
    { id: 'rename', label: 'Rename' },
    { id: 'sub-page', label: 'Add sub-page' },
    { id: 'move', label: 'Move to…' },
  ],
  [
    { id: 'history', label: 'Version history' },
    { id: 'reveal', label: 'Show in file manager' },
  ],
  [{ id: 'bin', label: 'Move to Bin' }],
]

const EDITED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// The ⋯ menu of the page at `path`, from the sidebar or the page itself; ends with when it
// was last edited and its length.
// - `anchor`, `opener`, `onClose(returnFocus)`: as for BlockMenu.
// - `width`: the notes' width id (noteWidth.js), chosen on a strip as `width-<id>`.
// - `font`: the page's `{ style, size }` (noteFont.js), chosen as `font-style-<id>` and
//   `font-size-<id>`.
// - `missing`: `{ key, label }` of properties the open page could show, added as
//   `property-<key>`; empty for other pages.
// - `pinned`: whether the page is pinned, so `pin` reads as Unpin.
// - `onRun(id)`: runs one of PAGE_ACTIONS, the caller closing the menu, or one of the
//   above.
export function PageMenu({
  path,
  anchor,
  opener,
  width,
  font = DEFAULT_FONT,
  missing = [],
  pinned = false,
  onRun,
  onClose,
}) {
  const [info, setInfo] = useState(null)
  useEffect(() => {
    let current = true
    pageInfo(path).then(
      (found) => current && setInfo(found),
      // Without it the menu simply has no footer.
      () => {},
    )
    return () => {
      current = false
    }
  }, [path])
  const footer = info && (
    <>
      <p>Last edited {EDITED.format(new Date(info.modified * 1000))}</p>
      <p>
        {info.words} {info.words === 1 ? 'word' : 'words'}
      </p>
    </>
  )
  const [copy, edit, find, bin] = PAGE_ACTIONS.map((items) => ({
    items: items.map((item) =>
      item.id === 'pin' && pinned ? { ...item, label: 'Unpin from sidebar' } : item,
    ),
  }))
  const strip = {
    label: 'Page width',
    segmented: true,
    items: NOTE_WIDTHS.map(({ id, label, short }) => ({
      id: `width-${id}`,
      label: `${label} width`,
      short,
      checked: id === width,
    })),
  }
  const fontStrip = (kind, label, options) => ({
    label,
    segmented: true,
    items: options.map((option) => ({
      id: `font-${kind}-${option.id}`,
      label: option.label,
      short: option.short,
      checked: option.id === font[kind],
    })),
  })
  const properties = {
    label: 'Add property',
    items: missing.map(({ key, label }) => ({ id: `property-${key}`, label })),
  }
  // Actions first, as the first item takes focus; Move to Bin stays last.
  const groups = [
    copy,
    edit,
    ...(missing.length ? [properties] : []),
    find,
    strip,
    fontStrip('style', 'Font', FONT_STYLES),
    fontStrip('size', 'Text size', FONT_SIZES),
    bin,
  ]
  return (
    <BlockMenu
      label="Page options"
      groups={groups}
      anchor={anchor}
      opener={opener}
      footer={footer}
      onRun={onRun}
      onClose={onClose}
    />
  )
}
