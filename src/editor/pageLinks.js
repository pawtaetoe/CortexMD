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

// Replaces the typed `[[query` or `@query` at `range` with a link to `path`, then a space.
export function insertPageLink(editor, range, path) {
  return editor
    .chain()
    .focus()
    .insertContentAt(range, [
      { type: 'wikilink', attrs: { target: linkTarget(path) } },
      { type: 'text', text: ' ' },
    ])
    .run()
}
