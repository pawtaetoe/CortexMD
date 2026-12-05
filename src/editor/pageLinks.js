// Notes shown when nothing is typed yet.
const RECENT_LIMIT = 8

// `[[target]]` of a note path: the path without `.md` (docs/01 §1).
export const linkTarget = (path) => path.replace(/\.md$/, '')

// Where a link may be typed: not in code, where `[[` and `@` are literal.
export function linkAllowedAt($pos) {
  if ($pos.parent.type.spec.code) return false
  const after = $pos.parent.childAfter($pos.parentOffset).node
  return !after?.marks.some((mark) => mark.type.spec.code)
}

// Picker choices for `query`: matching notes other than `currentPath`, then "Create" for a
// title no note has yet.
// - `notes`: `{ path, title }` hits, best first, possibly repeating a path.
export function pagePickerItems(query, notes, currentPath) {
  const seen = new Set([currentPath])
  const matches = []
  for (const note of notes) {
    if (seen.has(note.path)) continue
    seen.add(note.path)
    matches.push({
      id: `note:${note.path}`,
      kind: 'note',
      path: note.path,
      title: note.title,
      hint: linkTarget(note.path),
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

// The note path a `[[target]]` or `[[target#heading]]` points at.
export const targetPath = (target) => `${target.split('#')[0].trim()}.md`

// What a link to `target` shows: the note's title, else the last part of its path.
// - `titles`: note path to title.
export function linkTitle(target, titles) {
  const path = targetPath(target)
  return titles.get(path) ?? path.slice(0, -'.md'.length).split('/').pop()
}

// Whether `paragraph` holds one wikilink and nothing else but spaces: a page link line,
// shown as a page block (docs/03 §3).
export function isPageLinkLine(paragraph) {
  if (paragraph.type.name !== 'paragraph') return false
  let links = 0
  let other = false
  paragraph.forEach((child) => {
    if (child.type.name === 'wikilink') links += 1
    else if (!child.isText || child.text.trim()) other = true
  })
  return links === 1 && !other
}

// Replaces the typed `[[query` or `@query` at `range` with a link to `path`, then a space
// unless `trailingSpace` is false.
export function insertPageLink(editor, range, path, { trailingSpace = true } = {}) {
  const link = { type: 'wikilink', attrs: { target: linkTarget(path) } }
  return editor
    .chain()
    .focus()
    .insertContentAt(range, trailingSpace ? [link, { type: 'text', text: ' ' }] : [link])
    .run()
}
