import { useEffect, useState } from 'react'
import { DEFAULT_FONT, FONT_SIZES, FONT_STYLES } from '../pages/noteFont.js'
import { NOTE_WIDTHS } from '../pages/noteWidth.js'
import { REVIEW_COMMANDS } from '../panels/palette.js'
import { READ_ONLY_HINT } from '../pages/readOnlyHint.js'
import { isMobile } from '../ui/compact.js'
import { pageInfo } from '../vault/vault.js'
import { BlockMenu } from '../editor/components/BlockMenu.jsx'

// What a page's ⋯ menu offers, in groups (Notion's page menu, for a Markdown vault).
// `writes`: needs a vault that can be written; history is kept by its writer, so it does too.
// `desktop`: a phone's vault is private to the app, so no file manager shows it.
// `tabs`: only where there are tabs, the desktop layout.
// `spaces`: only for a page that can become a space, one of the user's own Server pages.
export const PAGE_ACTIONS = [
  [{ id: 'new-tab', label: 'Open in new tab', tabs: true }],
  [
    { id: 'copy-path', label: 'Copy file path' },
    { id: 'copy-contents', label: 'Copy page contents' },
  ],
  [
    { id: 'pin', label: 'Pin to sidebar' },
    { id: 'duplicate', label: 'Duplicate', writes: true },
    { id: 'rename', label: 'Rename', writes: true },
    { id: 'sub-page', label: 'Add sub-page', writes: true },
    { id: 'move', label: 'Move to…', writes: true },
    { id: 'make-space', label: 'Make into a space…', writes: true, spaces: true },
  ],
  [
    { id: 'history', label: 'Version history', writes: true },
    { id: 'reveal', label: 'Show in file manager', desktop: true },
  ],
  [{ id: 'bin', label: 'Move to Bin', writes: true }],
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
// - `page`: the open page's `{ type, properties }` (NoteEditor `pageRef.menu()`): its type,
//   shown in the footer, and its menu properties, each set as `set-<key>`; null otherwise.
// - `copyOf`: for a conflict copy whose page is listed, that page's path, so the menu leads
//   with `compare` (docs/03 §2, Overlap).
// - `pinned`: whether the page is pinned, so `pin` reads as Unpin.
// - `readOnly`: the page can't be changed, so only what leaves it as it is shows, and the
//   footer says why: `readOnlyHint`, the vault's reason unless given.
// - `tabs`: the desktop layout's tabs show, so the page can open in a new one.
// - `reviewable`: the page is the open document, so it offers the palette's Request agent
//   review commands (REVIEW_COMMANDS, by their ids).
// - `spaceable`: the page can become a shared space (docs/06 §6), so it offers Make into a
//   space….
// - `onRun(id)`: runs one of PAGE_ACTIONS, the caller closing the menu, or one of the
//   above.
export function PageMenu({
  path,
  anchor,
  opener,
  width,
  font = DEFAULT_FONT,
  missing = [],
  page = null,
  copyOf = null,
  pinned = false,
  readOnly = false,
  readOnlyHint = READ_ONLY_HINT,
  tabs = false,
  reviewable = false,
  spaceable = false,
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
  const footer = (info || readOnly || page?.type) && (
    <>
      {readOnly && <p>{readOnlyHint}</p>}
      {page?.type && <p>Type: {page.type}</p>}
      {info && (
        <>
          <p>Last edited {EDITED.format(new Date(info.modified * 1000))}</p>
          <p>
            {info.words} {info.words === 1 ? 'word' : 'words'}
          </p>
        </>
      )}
    </>
  )
  const [open, copy, edit, find, bin] = PAGE_ACTIONS.map((items) => ({
    items: items
      .filter(
        (item) =>
          !(readOnly && item.writes) &&
          !(isMobile && item.desktop) &&
          !(item.tabs && !tabs) &&
          !(item.spaces && !spaceable),
      )
      .map((item) =>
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
  // Each with its value; a read-only vault shows them without a way to change them.
  const settable = {
    label: 'Properties',
    items: (page?.properties ?? []).map(({ key, label, shown }) => ({
      id: `set-${key}`,
      label,
      value: shown || 'Empty',
      disabled: readOnly,
    })),
  }
  const properties = {
    label: 'Add property',
    items: missing.map(({ key, label }) => ({ id: `property-${key}`, label })),
  }
  // Keeping one version is what a conflict copy is for.
  const compare = { items: [{ id: 'compare', label: 'Compare with original…' }] }
  // The palette's Request agent review commands, run as there.
  const review = { items: REVIEW_COMMANDS.map(({ id, title }) => ({ id, label: title })) }
  // Actions first, as the first item takes focus; Move to Bin stays last.
  const groups = [
    ...(copyOf && !readOnly ? [compare] : []),
    open,
    copy,
    edit,
    ...(reviewable && !readOnly ? [review] : []),
    settable,
    ...(missing.length && !readOnly ? [properties] : []),
    find,
    strip,
    fontStrip('style', 'Font', FONT_STYLES),
    fontStrip('size', 'Text size', FONT_SIZES),
    bin,
  ].filter((group) => group.items.length)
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
