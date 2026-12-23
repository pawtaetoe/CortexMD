import { Fragment, Slice } from '@tiptap/pm/model'
import { Mapping, ReplaceStep, StepMap, Transform } from '@tiptap/pm/transform'
import { markReplaced } from './replaceDocument.js'

// Blocks compared at most to find where two texts agree again after a change.
const MAX_LOOKAHEAD = 1000

// Three-way merge into the open document: what changed from `base` to `theirs` (editor JSON)
// goes in around what the user typed since `base`, which stays as it is, cursor included.
// Returns false, changing nothing, when both changed the same words.
export function mergeDocument(editor, base, theirs) {
  const { tr } = editor.state
  if (!mergeInto(tr, base, theirs)) return false
  if (tr.docChanged) editor.view.dispatch(markReplaced(tr))
  return true
}

// The same merge on a document no longer in an editor; null when both changed the same words.
export function mergedDocument(doc, base, theirs) {
  const transform = new Transform(doc)
  return mergeInto(transform, base, theirs) ? transform.doc : null
}

function mergeInto(transform, base, theirs) {
  const [old, next] = [base, theirs].map((json) => transform.doc.type.schema.nodeFromJSON(json))
  const typed = changes(old, transform.doc)
  const incoming = changes(old, next)
  if (incoming.some((change) => typed.some((mine) => clash(mine, change)))) return false
  const mapping = mappingOf(typed)
  // Last first, so the positions of the changes before it still hold.
  return incoming.reverse().every(({ from, to, content }) => {
    // Text both sides add at one spot keeps theirs first, as the server's merge does.
    const start = mapping.map(from, from === to ? -1 : 1)
    const end = mapping.map(to, -1)
    return !transform.maybeStep(new ReplaceStep(start, end, new Slice(content, 0, 0))).failed
  })
}

const clash = (a, b) => a.from < b.to && b.from < a.to

// Positions of the old document, in the document its `changes` made.
const mappingOf = (list) =>
  new Mapping([
    new StepMap(list.flatMap(({ from, to, content }) => [from, to - from, content.size])),
  ])

// What turns `old` into `next`, in order: `{ from, to, content }`, each a stretch of whole
// blocks or of one block's text. `start` is where `old`'s content starts.
function changes(old, next, start = 0) {
  if (old.inlineContent) return textChange(old.content, next.content, start)
  const found = []
  const count = { old: old.childCount, next: next.childCount }
  let pos = start
  let i = 0
  let j = 0
  while (i < count.old || j < count.next) {
    if (i < count.old && j < count.next && old.child(i).eq(next.child(j))) {
      pos += old.child(i).nodeSize
      i += 1
      j += 1
      continue
    }
    const until = resume(old, next, i, j)
    // Blocks of one kind pair up in order, so only the words that differ change.
    while (i < until.old && j < until.next && canPair(old.child(i), next.child(j))) {
      found.push(...changes(old.child(i), next.child(j), pos + 1))
      pos += old.child(i).nodeSize
      i += 1
      j += 1
    }
    const from = pos
    for (; i < until.old; i += 1) pos += old.child(i).nodeSize
    const added = []
    for (; j < until.next; j += 1) added.push(next.child(j))
    if (pos > from || added.length) found.push({ from, to: pos, content: Fragment.from(added) })
  }
  return found
}

// A toggle being open is view state, never saved, so it is no change.
const canPair = (a, b) =>
  !a.isLeaf && (a.sameMarkup(b) || (a.type === b.type && a.type.name === 'details'))

// The nearest pair of equal blocks after `i` and `j`, or both ends.
function resume(old, next, i, j) {
  const ends = { old: old.childCount, next: next.childCount }
  const reach = Math.min(ends.old - i + ends.next - j, MAX_LOOKAHEAD)
  for (let distance = 1; distance < reach; distance += 1) {
    for (let skipped = 0; skipped <= distance; skipped += 1) {
      const a = i + skipped
      const b = j + distance - skipped
      if (a < ends.old && b < ends.next && old.child(a).eq(next.child(b))) {
        return { old: a, next: b }
      }
    }
  }
  return ends
}

// The one stretch of text that differs, or nothing.
function textChange(old, next, start) {
  const from = old.findDiffStart(next)
  if (from === null) return []
  let { a: to, b: nextTo } = old.findDiffEnd(next)
  // Repeated text can make the two ends cross the start; push both past it.
  const overlap = from - Math.min(to, nextTo)
  if (overlap > 0) {
    to += overlap
    nextTo += overlap
  }
  return [{ from: start + from, to: start + to, content: next.cut(from, nextTo) }]
}
