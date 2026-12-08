import {
  isSpaceSide,
  onSide,
  plainPath,
  sideLabel,
  sideOf,
  spaceOf,
  spaceSide,
} from '../vault/sides.js'

// Notes shown when nothing is typed yet.
const RECENT_LIMIT = 8

// A link into a space from outside it: `[[@<slug>/<path>]]` (docs/06 §5).
const SPACE_LINK = /^@([^/]+)\/(.+)$/

// `[[target]]` of a note path from the page at `from` (the note itself when left out): the
// path inside its side's vault without `.md` (docs/01 §1), with `@<slug>/` in front for a
// space page linked from outside that space.
export function linkTarget(path, from = path) {
  const target = plainPath(path).replace(/\.md$/, '')
  const slug = spaceOf(path)
  return slug !== null && sideOf(from) !== sideOf(path) ? `@${slug}/${target}` : target
}

// The same as `linkTarget` from outside its space, for a space page; null for other pages.
export function spaceLinkTarget(path) {
  const slug = spaceOf(path)
  return slug === null ? null : `@${slug}/${linkTarget(path)}`
}

// Where a link may be typed: not in code, where `[[` and `@` are literal.
export function linkAllowedAt($pos) {
  if ($pos.parent.type.spec.code) return false
  const after = $pos.parent.childAfter($pos.parentOffset).node
  return !after?.marks.some((mark) => mark.type.spec.code)
}

// Picker choices for `query`: matching notes other than `currentPath`, then "Create" for a
// title no note has yet. A page in a space offers only that space's pages, as its links
// never reach outside it (docs/06 §5).
// - `notes`: `{ path, title }` hits, best first, possibly repeating a path.
export function pagePickerItems(query, notes, currentPath) {
  const seen = new Set([currentPath])
  const matches = []
  const inSpace = isSpaceSide(sideOf(currentPath))
  for (const note of notes) {
    if (seen.has(note.path)) continue
    seen.add(note.path)
    if (inSpace && sideOf(note.path) !== sideOf(currentPath)) continue
    const side = sideOf(note.path)
    matches.push({
      id: `note:${note.path}`,
      kind: 'note',
      path: note.path,
      title: note.title,
      hint:
        side === 'local' ? linkTarget(note.path) : `${sideLabel(side)} · ${linkTarget(note.path)}`,
    })
  }
  const title = query.trim()
  const listed = title ? matches : matches.slice(0, RECENT_LIMIT)
  const exists = listed.some((item) => item.title.toLowerCase() === title.toLowerCase())
  if (!title || exists) return listed
  return [
    ...listed,
    { id: 'create', kind: 'create', title: `Create “${title}”`, hint: 'New sub-page', name: title },
  ]
}

// The note path a `[[target]]` or `[[target#heading]]` points at, inside its side's vault.
export const targetPath = (target) => `${target.split('#')[0].trim()}.md`

// The page a `[[target]]` in the page at `from` opens:
// - `[[@slug/path]]`: that page in the space, from anywhere; missing while it isn't open.
// - In a space: the page in the same space, never outside it.
// - Else on `from`'s own side if it has one there, else on the other side if that has one,
//   else (missing) on its own side.
// - `titles`: page path to title, every open root's pages.
export function linkedPath(target, titles, from) {
  const path = targetPath(target)
  const space = SPACE_LINK.exec(path)
  if (space) return onSide(spaceSide(space[1]), space[2])
  const side = sideOf(from)
  const own = onSide(side, path)
  if (isSpaceSide(side)) return own
  const other = onSide(side === 'server' ? 'local' : 'server', path)
  return titles.has(own) || !titles.has(other) ? own : other
}

// Whether `[[target]]` links into a space from outside it.
export const isSpaceLink = (target) => SPACE_LINK.test(target)

// Whether `[[target]]` is a link projected for a guest or link holder to a page they can't
// see, or to none, `[[?<token>]]`; `?` is never in a page name (docs/06 §10, Link Projection).
export const isNoAccessLink = (target) => target.startsWith('?')

// What a link to `target` from the page at `from` shows: the page's title, else the last
// part of its path.
export function linkTitle(target, titles, from) {
  const path = linkedPath(target, titles, from)
  return titles.get(path) ?? plainPath(path).slice(0, -'.md'.length).split('/').pop()
}

// Whether `paragraph` holds one wikilink and nothing else but spaces: a page link line,
// shown as a page block (docs/03 §3). An issue chip alone stays a chip.
export function isPageLinkLine(paragraph) {
  if (paragraph.type.name !== 'paragraph') return false
  let links = 0
  let other = false
  paragraph.forEach((child) => {
    if (child.type.name === 'wikilink' && !child.attrs.target.startsWith('gh:')) links += 1
    else if (!child.isText || child.text.trim()) other = true
  })
  return links === 1 && !other
}

// Replaces the typed `[[query` or `@query` at `range` with a link to `path` from the page at
// `from`, then a space unless `trailingSpace` is false.
export function insertPageLink(editor, range, path, { from = path, trailingSpace = true } = {}) {
  const link = { type: 'wikilink', attrs: { target: linkTarget(path, from) } }
  return editor
    .chain()
    .focus()
    .insertContentAt(range, trailingSpace ? [link, { type: 'text', text: ' ' }] : [link])
    .run()
}
