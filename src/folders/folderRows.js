import { OPTIONAL_PROPERTIES, STATUSES, tagsOf } from '../editor/components/PropertyBar.jsx'

// A page's sub-pages as Table rows and Kanban cards (docs/03 §4 item 3). Each note is
// `{ path, title, icon, rev, properties }`, `properties` its frontmatter, as `folderView`
// gives it.

// Shown elsewhere (the title and icon in the first column) or never (cover, page id).
const NOT_COLUMNS = new Set(['title', 'icon', 'cover', 'id'])
// Keys the property bar knows lead, in its order; the rest follow by name.
const LEADING = ['status', 'tags', 'type', ...OPTIONAL_PROPERTIES.map(({ key }) => key)]
const LABELS = {
  type: 'Type',
  author: 'Author',
  ...Object.fromEntries(OPTIONAL_PROPERTIES.map(({ key, label }) => [key, label])),
}
const DATE_KEYS = { date: 'date', end: 'date', time: 'time', end_time: 'time' }

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true })

// The Table's columns after the title: each frontmatter key some note has, as `{ key, label }`.
export function tableColumns(notes) {
  const keys = new Set()
  for (const note of notes) {
    for (const key of Object.keys(note.properties ?? {})) if (!NOT_COLUMNS.has(key)) keys.add(key)
  }
  const rank = (key) => {
    const at = LEADING.indexOf(key)
    return at < 0 ? LEADING.length : at
  }
  return [...keys]
    .sort((a, b) => rank(a) - rank(b) || collator.compare(a, b))
    .map((key) => ({ key, label: columnLabel(key) }))
}

// A frontmatter key as the property bar names it, else as written.
export function columnLabel(key) {
  return LABELS[key] ?? key
}

// A status in words: the property bar's label, else as written; '' is "No status".
export function statusLabel(status) {
  if (!status) return 'No status'
  return STATUSES.find((option) => option.value === status)?.label ?? status
}

// How a cell of `key` holding `value` is shown and edited:
// - 'status', 'access' (write_policy): a pick from the property bar's lists.
// - 'tags': chips; 'date', 'time': the platform's pickers.
// - 'check': a yes/no box; 'text': a line of text, numbers kept numbers.
// - 'list': any other list or map, shown as text and left to the Markdown file.
export function cellKind(key, value) {
  if (key === 'status') return 'status'
  if (key === 'write_policy') return 'access'
  if (key === 'tags') return 'tags'
  if (DATE_KEYS[key]) return DATE_KEYS[key]
  if (typeof value === 'boolean') return 'check'
  if (value !== null && typeof value === 'object') return 'list'
  return 'text'
}

// A value as plain text: lists joined, maps as JSON, nothing as ''.
export function cellText(value) {
  if (value === null || value === undefined) return ''
  if (Array.isArray(value)) return value.map(cellText).join(', ')
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}

// The value to write for `text` typed over `previous`: none when blank, a number when the
// key held one and the text still reads as one, else the text.
export function typedValue(text, previous) {
  const trimmed = text.trim()
  if (!trimmed) return null
  const number = Number(trimmed)
  return typeof previous === 'number' && Number.isFinite(number) ? number : trimmed
}

// `notes` ordered by `sort` (`{ key, dir }`, `key` 'title' or a column, `dir` 1 or -1).
// Status follows its workflow order; empty cells go last either way.
export function sortRows(notes, { key, dir }) {
  const statusRank = (value) => {
    const at = STATUSES.findIndex((status) => status.value === value)
    return at < 0 ? STATUSES.length : at
  }
  const keyed = notes.map((note) => {
    const value = key === 'title' ? note.title : note.properties?.[key]
    return { note, text: key === 'tags' ? tagsOf(note.properties).join(', ') : cellText(value) }
  })
  return keyed
    .sort((a, b) => {
      const empty = (a.text ? 0 : 1) - (b.text ? 0 : 1)
      if (empty || !a.text) return empty || collator.compare(a.note.title, b.note.title)
      const order =
        key === 'status'
          ? statusRank(a.text) - statusRank(b.text) || collator.compare(a.text, b.text)
          : collator.compare(a.text, b.text)
      return dir * order || collator.compare(a.note.title, b.note.title)
    })
    .map(({ note }) => note)
}

// A note's `status` as text; '' when it has none, or not as plain text.
export function statusOf(note) {
  const status = note.properties?.status
  return typeof status === 'string' || typeof status === 'number' ? String(status) : ''
}

// The Kanban's columns, `{ value, label, notes }`, grouped by `status`: the five statuses in
// workflow order, then any other values found, by name, then "No status" (value ''). Each
// keeps `notes`' order.
export function boardColumns(notes) {
  const groups = new Map(STATUSES.map((status) => [status.value, []]))
  const others = new Set()
  const none = []
  for (const note of notes) {
    const status = statusOf(note)
    if (!status) none.push(note)
    else {
      if (!groups.has(status)) {
        groups.set(status, [])
        others.add(status)
      }
      groups.get(status).push(note)
    }
  }
  const known = STATUSES.map(({ value }) => value)
  const rest = [...others].sort(collator.compare)
  return [...known, ...rest, ''].map((value) => ({
    value,
    label: statusLabel(value),
    notes: value ? groups.get(value) : none,
  }))
}

// The status of the column `by` (-1 or 1) from `status`'s in `columns`; null past either end.
export function neighbourStatus(columns, status, by) {
  const at = columns.findIndex((column) => column.value === status)
  return columns[at + by]?.value ?? null
}
