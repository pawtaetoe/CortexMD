import { Extension } from '@tiptap/core'
import { isHistoryTransaction } from '@tiptap/pm/history'
import { measureBlocks, playBlocks } from '../blockCommands.js'
import { HEADING_FOLDS_KEY } from './headingFolds.js'

const UI_EVENTS = new Set(['drop', 'paste'])

// Blocks dropped, pasted, or changed by undo or redo slide into place as keyboard moves do,
// and new ones fade in (docs/03 §4). Measured before ProseMirror draws the change, played
// after; keyboard moves animate themselves.
export const BlockMotion = Extension.create({
  name: 'blockMotion',

  // Not `onCreate`, which comes a tick after the first transactions can.
  onBeforeCreate() {
    const { editor } = this
    let pending = null
    const measureChange = ({ transaction, nextState }) => {
      pending = null
      if (!transaction.docChanged) return
      if (!UI_EVENTS.has(transaction.getMeta('uiEvent')) && !isHistoryTransaction(transaction))
        return
      const spans = changedSpans(editor.state.doc, nextState.doc)
      // Text changed inside a block moves nothing, even when the block grows or shrinks.
      if (!spans || (inText(editor.state.doc, spans.before) && inText(nextState.doc, spans.now)))
        return
      pending = { transaction, now: spans.now, before: measureBlocks(editor.view, spans.before) }
    }
    const playChange = ({ transaction, appendedTransactions }) => {
      const change = pending
      pending = null
      if (change?.transaction !== transaction) return
      // Unfolding a section is instant, so blocks it pushes down jump.
      if (appendedTransactions.some((tr) => tr.getMeta(HEADING_FOLDS_KEY))) return
      const scrolled = [transaction, ...appendedTransactions].some((tr) => tr.scrolledIntoView)
      playBlocks(editor.view, change.before, change.now, placedBlocks(transaction), scrolled)
    }
    editor.on('beforeTransaction', measureChange)
    editor.on('transaction', playChange)
  },
})

// `{ before, now }`: the spans of `before` and `after` that differ, or null if none do.
function changedSpans(before, after) {
  const start = before.content.findDiffStart(after.content)
  if (start === null) return null
  const end = before.content.findDiffEnd(after.content)
  // Repeated content makes the ends overlap the start; widen both alike.
  const overlap = Math.max(0, start - Math.min(end.a, end.b))
  return {
    before: { from: start, to: end.a + overlap },
    now: { from: start, to: end.b + overlap },
  }
}

// Whether `span` of `doc` lies inside one textblock.
function inText(doc, { from, to }) {
  const $from = doc.resolve(from)
  return $from.parent.isTextblock && $from.sameParent(doc.resolve(to))
}

// The nodes `tr` inserted whole, leaving out the open edges of each slice it inserted.
function placedBlocks(tr) {
  const placed = new Set()
  const collect = (fragment, openStart, openEnd) =>
    fragment.forEach((node, _, index) => {
      const start = index === 0 ? openStart : 0
      const end = index === fragment.childCount - 1 ? openEnd : 0
      if (!start && !end) placed.add(node)
      else collect(node.content, Math.max(start - 1, 0), Math.max(end - 1, 0))
    })
  for (const { slice } of tr.steps) {
    if (slice) collect(slice.content, slice.openStart, slice.openEnd)
  }
  return placed
}
