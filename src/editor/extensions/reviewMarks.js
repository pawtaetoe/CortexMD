import { Extension } from '@tiptap/core'
import { Plugin, PluginKey, TextSelection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { REVIEW_KINDS, cardKind } from '../../review/cards.js'

export const REVIEW_MARKS_KEY = new PluginKey('reviewMarks')

// The editor side of review highlights (docs/03 §3, §4 item 1). `ReviewHighlight` reads and
// writes the `<mark data-c>` Markdown; this tints each passage by its comment's kind, puts the
// kind's icon after it, and opens its card.
// - `onOpen(id)`: shows comment `id`'s card, on a click on its passage or icon, or Alt+↓/↑
//   stepping to the next or previous passage from the caret.
// Kinds come from `setReviewKinds`; `showReview` marks the passage whose card is shown.
export const ReviewMarks = Extension.create({
  name: 'reviewMarks',

  addOptions() {
    return { onOpen: () => {} }
  },

  addKeyboardShortcuts() {
    const step = (direction) => {
      const id = steppedReview(this.editor.state, direction)
      if (!id) return false
      this.options.onOpen(id)
      return true
    }
    return { 'Alt-ArrowDown': () => step(1), 'Alt-ArrowUp': () => step(-1) }
  },

  addProseMirrorPlugins() {
    const { onOpen } = this.options
    return [
      new Plugin({
        key: REVIEW_MARKS_KEY,
        state: {
          init: (_, state) => decorate({ kinds: new Map(), active: null }, state.doc),
          apply(tr, value) {
            const next = tr.getMeta(REVIEW_MARKS_KEY)
            if (!tr.docChanged && !next) return value
            return decorate({ ...value, ...next }, tr.doc)
          },
        },
        props: {
          decorations: (state) => REVIEW_MARKS_KEY.getState(state).decorations,
          handleClick(view, pos, event) {
            const icon = event.target?.closest?.('[data-review-icon]')
            const id = icon?.dataset.reviewIcon ?? reviewAt(view.state.doc, pos)
            if (id) onOpen(id)
            // The caret still lands where clicked.
            return false
          },
        },
      }),
    ]
  },
})

// Each review passage as `{ id, from, to }`, in document order.
export function reviewRanges(doc) {
  const ranges = []
  doc.descendants((node, pos) => {
    if (!node.isText) return true
    const mark = node.marks.find((candidate) => candidate.type.name === 'reviewHighlight')
    if (!mark) return false
    const id = mark.attrs.commentId
    const last = ranges.at(-1)
    if (last?.id === id && last.to === pos) last.to = pos + node.nodeSize
    else ranges.push({ id, from: pos, to: pos + node.nodeSize })
    return false
  })
  return ranges
}

// Comment ids in the order their passages first appear.
export function reviewOrder(doc) {
  return [...new Set(reviewRanges(doc).map((range) => range.id))]
}

// Sets each comment's kind from its card: 'suggestion' when it proposes a change. No
// transaction when nothing changes, as one can make other plugins touch the text.
export function setReviewKinds(editor, cards) {
  const kinds = new Map(cards.map((card) => [card.id, cardKind(card)]))
  const current = REVIEW_MARKS_KEY.getState(editor.state).kinds
  const same =
    kinds.size === current.size && [...kinds].every(([id, kind]) => current.get(id) === kind)
  if (!same) editor.view.dispatch(editor.state.tr.setMeta(REVIEW_MARKS_KEY, { kinds }))
}

// Marks comment `id`'s passage as the one shown, selecting it and scrolling to it; `null`
// marks none. The editor keeps its focus where it is.
export function showReview(editor, id) {
  if (!id && !REVIEW_MARKS_KEY.getState(editor.state).active) return
  const range = id && reviewRanges(editor.state.doc).find((candidate) => candidate.id === id)
  const tr = editor.state.tr.setMeta(REVIEW_MARKS_KEY, { active: id })
  if (range) tr.setSelection(TextSelection.create(tr.doc, range.from, range.to)).scrollIntoView()
  editor.view.dispatch(tr)
}

// The comment after (`direction` 1) or before (-1) the caret, wrapping around; null with none.
export function steppedReview(state, direction) {
  const firsts = []
  for (const range of reviewRanges(state.doc)) {
    if (!firsts.some((first) => first.id === range.id)) firsts.push(range)
  }
  if (firsts.length === 0) return null
  const at = state.selection.from
  const next =
    direction > 0
      ? (firsts.find((range) => range.from > at) ?? firsts[0])
      : (firsts.findLast((range) => range.to < at) ?? firsts.at(-1))
  return next.id
}

function reviewAt(doc, pos) {
  const $pos = doc.resolve(pos)
  const marks = [...($pos.nodeAfter?.marks ?? []), ...$pos.marks()]
  return marks.find((mark) => mark.type.name === 'reviewHighlight')?.attrs.commentId ?? null
}

function decorate({ kinds, active }, doc) {
  const decorations = []
  const ranges = reviewRanges(doc)
  ranges.forEach((range, index) => {
    const kind = kinds.get(range.id) ?? 'comment'
    const shown = range.id === active ? ' is-active' : ''
    decorations.push(Decoration.inline(range.from, range.to, { class: `review-${kind}${shown}` }))
    // One icon per comment, after its last passage.
    const later = ranges.slice(index + 1).some((other) => other.id === range.id)
    if (!later) {
      decorations.push(
        Decoration.widget(range.to, () => reviewIcon(range.id, kind), {
          side: 1,
          key: `${range.id}:${kind}`,
          ignoreSelection: true,
        }),
      )
    }
  })
  return { kinds, active, decorations: DecorationSet.create(doc, decorations) }
}

function reviewIcon(id, kind) {
  const { icon, label } = REVIEW_KINDS[kind]
  const element = document.createElement('span')
  element.className = 'review-icon'
  element.dataset.reviewIcon = id
  element.contentEditable = 'false'
  element.setAttribute('role', 'img')
  element.setAttribute('aria-label', label)
  element.title = `${label}: click to open, or Alt+↓ and Alt+↑ to step through`
  element.textContent = icon
  return element
}
