import { Extension } from '@tiptap/core'
import { Plugin, PluginKey, Selection, TextSelection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { blockAt } from '../blockCommands.js'
import { BlockSelection } from '../blockSelection.js'
import { REPLACED_DOCUMENT } from '../replaceDocument.js'

export const HEADING_FOLDS_KEY = new PluginKey('headingFolds')
// Editor event with the folded headings' keys, after they change.
export const FOLDS_CHANGED = 'foldsChanged'
const MAX_LEVEL = 3
// Numbers each editor, so its headings' ids are unique on the page.
let editors = 0

// Collapsible H1–H3 sections (docs/03 §3), shown with decorations only, so the document and
// its Markdown never change. `folded`: keys of the headings folded when the note opens
// (see `headingKeys`).
export const HeadingFolds = Extension.create({
  name: 'headingFolds',
  // Before the default keys, so Delete at a folded heading's end shows its section first.
  priority: 1000,

  addOptions() {
    return { folded: [] }
  },

  addKeyboardShortcuts() {
    // Delete at the end of a folded heading shows its section, rather than joining a block
    // the user cannot see into the heading.
    const reveal = () => {
      const { state, view } = this.editor
      const pos = textCaretHeading(state)
      const { $from, empty } = state.selection
      if (pos === null || !empty || $from.parentOffset < $from.parent.content.size) return false
      if (!isFolded(state, pos)) return false
      view.dispatch(state.tr.setMeta(HEADING_FOLDS_KEY, { unfold: [pos] }))
      return true
    }
    return { Delete: reveal, 'Mod-Delete': reveal }
  },

  addProseMirrorPlugins() {
    const { editor } = this
    const initial = this.options.folded
    editors += 1
    const prefix = `folding-heading-${editors}`
    return [
      new Plugin({
        key: HEADING_FOLDS_KEY,
        state: {
          init: (_, { doc }) => {
            const folded = headingKeys(doc)
              .filter(({ key }) => initial.includes(key))
              .map(({ pos }) => pos)
            return { folded, decorations: decorate(doc, folded, prefix) }
          },
          apply(tr, value, before) {
            const change = tr.getMeta(HEADING_FOLDS_KEY)
            if (!tr.docChanged && !change) return value
            let folded = tr.docChanged ? mapFolds(value.folded, tr, before.doc) : value.folded
            if (change?.fold !== undefined && canFold(tr.doc, change.fold)) {
              folded = [...folded, change.fold]
            }
            if (change?.unfold) folded = folded.filter((pos) => !change.unfold.includes(pos))
            folded = [...new Set(folded)].sort((a, b) => a - b)
            if (!tr.docChanged && folded.join() === value.folded.join()) return value
            // Edits that leave every heading and folded section alone only move the decorations.
            if (
              tr.docChanged &&
              !change &&
              folded.length === value.folded.length &&
              !reshapes(before.doc, tr.doc, folded)
            ) {
              return { folded, decorations: value.decorations.map(tr.mapping, tr.doc), moved: true }
            }
            return { folded, decorations: decorate(tr.doc, folded, prefix) }
          },
        },
        // A selection reaching into a folded section (arrow keys, Shift+↓, undo, a jump) unfolds
        // it; one holding the heading with its whole section, as a drag does, leaves it folded.
        appendTransaction(trs, _before, state) {
          if (!trs.some((tr) => tr.selectionSet || tr.docChanged)) return null
          const { from, to, empty } = state.selection
          const reached = HEADING_FOLDS_KEY.getState(state).folded.filter((pos) => {
            const section = sectionRange(state.doc, pos)
            if (!section) return false
            if (empty) return from >= section.from && from < section.to
            const last = Selection.findFrom(state.doc.resolve(section.to), -1, true)
            const whole = from <= pos + 1 && to >= (last?.to ?? section.to)
            return from < section.to && to > section.from && !whole
          })
          return reached.length ? state.tr.setMeta(HEADING_FOLDS_KEY, { unfold: reached }) : null
        },
        props: {
          decorations: (state) => {
            const { decorations } = HEADING_FOLDS_KEY.getState(state)
            // The heading holding the text caret shows its fold caret too.
            const pos = textCaretHeading(state)
            if (pos === null) return decorations
            const current = Decoration.node(pos, pos + state.doc.nodeAt(pos).nodeSize, {
              class: 'has-text-caret',
            })
            return decorations.add(state.doc, [current])
          },
        },
        view: (view) => {
          let reported = foldedKeys(view.state).join('\n')
          // Only the caret of the heading holding the text caret is a tab stop, so Tab never
          // jumps to the top of a long note.
          let tabStop = null
          const syncTabStop = () => {
            const pos = textCaretHeading(view.state)
            const button = pos === null ? null : view.nodeDOM(pos)?.querySelector('.fold-caret')
            if (button === tabStop) return
            if (tabStop) tabStop.tabIndex = -1
            if (button) button.tabIndex = 0
            tabStop = button ?? null
          }
          syncCarets(view)
          syncTabStop()
          return {
            update(updated, previous) {
              const value = HEADING_FOLDS_KEY.getState(updated.state)
              if (value !== HEADING_FOLDS_KEY.getState(previous) && !value.moved) {
                syncCarets(updated)
                const keys = foldedKeys(updated.state)
                if (keys.join('\n') !== reported) {
                  reported = keys.join('\n')
                  editor.emit(FOLDS_CHANGED, keys)
                }
              }
              syncTabStop()
            },
          }
        },
      }),
    ]
  },
})

// Whether the node at `pos` is an H1–H3 that is a block of its own (not in a list item).
export function canFold(doc, pos) {
  const node = doc.nodeAt(pos)
  return (
    node?.type.name === 'heading' && node.attrs.level <= MAX_LEVEL && blockAt(doc, pos)?.pos === pos
  )
}

// Whether this editor folds headings and the one at `pos` can fold.
export const foldable = (state, pos) =>
  HEADING_FOLDS_KEY.getState(state) !== undefined && canFold(state.doc, pos)

export const isFolded = (state, pos) =>
  HEADING_FOLDS_KEY.getState(state)?.folded.includes(pos) ?? false

// `{ from, to }` of what the heading at `pos` folds away: the blocks after it up to the next
// heading of the same or a higher level, or the end of its note, quote or callout. Null
// when there are none.
export function sectionRange(doc, pos) {
  const heading = doc.nodeAt(pos)
  const $pos = doc.resolve(pos)
  const parent = $pos.parent
  const from = pos + heading.nodeSize
  let to = from
  for (let index = $pos.index() + 1; index < parent.childCount; index += 1) {
    const child = parent.child(index)
    if (child.type.name === 'heading' && child.attrs.level <= heading.attrs.level) break
    to += child.nodeSize
  }
  return to > from ? { from, to } : null
}

// Each foldable heading as `{ pos, key }`. The key, `level:index:text`, counts earlier
// headings of the same level and text, so it survives edits elsewhere in the note.
export function headingKeys(doc) {
  const seen = new Map()
  const headings = []
  doc.descendants((node, pos) => {
    if (node.type.name === 'heading' && canFold(doc, pos)) {
      const { level } = node.attrs
      const text = node.textContent
      const index = seen.get(`${level}:${text}`) ?? 0
      seen.set(`${level}:${text}`, index + 1)
      headings.push({ pos, key: `${level}:${index}:${text}` })
    }
    return !node.isTextblock
  })
  return headings
}

// Folds or unfolds the heading at `pos`. Folding moves a selection in its section to the
// end of the heading, so the section stays folded.
export function toggleFold(view, pos) {
  const { state } = view
  if (!canFold(state.doc, pos)) return false
  const folded = isFolded(state, pos)
  const tr = state.tr.setMeta(HEADING_FOLDS_KEY, folded ? { unfold: [pos] } : { fold: pos })
  const section = sectionRange(state.doc, pos)
  const { from, to } = state.selection
  if (!folded && section && from < section.to && to > section.from) {
    tr.setSelection(TextSelection.create(tr.doc, pos + state.doc.nodeAt(pos).nodeSize - 1))
  }
  view.dispatch(tr)
  return true
}

// The folded heading at `pos` selected with its hidden section, so a drag carries both;
// null when it is not folded or hides nothing.
export function foldedSelection(state, pos) {
  const section = isFolded(state, pos) && sectionRange(state.doc, pos)
  if (!section) return null
  const last = state.doc.resolve(section.to).nodeBefore
  return BlockSelection.create(state.doc, pos, section.to - last.nodeSize)
}

// Position of the foldable heading holding the text caret, or null.
function textCaretHeading(state) {
  const { $from } = state.selection
  if ($from.parent.type.name !== 'heading' || !canFold(state.doc, $from.before())) return null
  return $from.before()
}

// The keys of the headings at `folded` in `doc`.
const keysAt = (doc, folded) =>
  headingKeys(doc)
    .filter(({ pos }) => folded.includes(pos))
    .map(({ key }) => key)

const foldedKeys = (state) => {
  const { folded } = HEADING_FOLDS_KEY.getState(state)
  return folded.length ? keysAt(state.doc, folded) : []
}

// Folds after `tr`: a heading deleted, or no longer an H1–H3, unfolds its section.
function mapFolds(folded, tr, before) {
  // Another app's change or a restored version replaces one span, perhaps across folded
  // headings, so they keep their folds by key.
  if (tr.getMeta(REPLACED_DOCUMENT)) {
    const keys = keysAt(before, folded)
    return headingKeys(tr.doc)
      .filter(({ key }) => keys.includes(key))
      .map(({ pos }) => pos)
  }
  const kept = []
  const lost = []
  for (const pos of folded) {
    // Followed by its text's start, so a block split off before it, or text typed at its
    // start, leaves the fold on it.
    const mapped = tr.mapping.mapResult(pos + 1, 1)
    const $mapped = tr.doc.resolve(mapped.pos)
    const at = !mapped.deletedAcross && $mapped.depth > 0 ? $mapped.before() : null
    if (at !== null && canFold(tr.doc, at)) kept.push(at)
    else lost.push(pos)
  }
  // A dragged heading dropped with its section stays folded where it landed.
  if (lost.length && tr.getMeta('uiEvent') === 'drop') {
    const { from, to } = tr.selection
    tr.doc.nodesBetween(from, to, (node, pos) => {
      if (lost.some((old) => sameSection(before, old, tr.doc, pos))) kept.push(pos)
      return !node.isTextblock
    })
  }
  return kept
}

// Whether the heading at `pos` in `doc` and its section equal those at `oldPos` in `before`.
function sameSection(before, oldPos, doc, pos) {
  if (!canFold(doc, pos) || !doc.nodeAt(pos).eq(before.nodeAt(oldPos))) return false
  const old = sectionRange(before, oldPos)
  if (!old) return true
  const start = pos + doc.nodeAt(pos).nodeSize
  const end = start + (old.to - old.from)
  return end <= doc.content.size && doc.slice(start, end).eq(before.slice(old.from, old.to))
}

// Whether the change from `before` to `doc` reaches a heading or a folded section, so the
// decorations must be built again.
function reshapes(before, doc, folded) {
  const start = before.content.findDiffStart(doc.content)
  if (start === null) return false
  const ends = before.content.findDiffEnd(doc.content)
  const end = Math.max(start, ends.b)
  if (hasHeading(before, start, Math.max(start, ends.a)) || hasHeading(doc, start, end)) {
    return true
  }
  return folded.some((pos) => {
    const to = sectionRange(doc, pos)?.to ?? pos + doc.nodeAt(pos).nodeSize
    return start <= to && end >= pos
  })
}

function hasHeading(doc, from, to) {
  let found = false
  doc.nodesBetween(from, to, (node) => {
    found ||= node.type.name === 'heading'
    return !found && !node.isTextblock
  })
  return found
}

// A fold caret on each foldable heading; folded ones hide their section. Each heading is
// named by its text alone, not its caret's label, and describes its caret.
function decorate(doc, folded, prefix) {
  const decorations = []
  headingKeys(doc).forEach(({ pos }, index) => {
    const heading = doc.nodeAt(pos)
    decorations.push(
      Decoration.widget(pos + 1, caretWidget, {
        side: -1,
        key: 'fold-caret',
        ignoreSelection: true,
        stopEvent: () => true,
      }),
    )
    const attrs = { id: `${prefix}-${index}` }
    if (heading.textContent) attrs['aria-label'] = heading.textContent
    const isFolded = folded.includes(pos)
    if (isFolded) attrs['data-folded'] = 'true'
    decorations.push(Decoration.node(pos, pos + heading.nodeSize, attrs))
    const section = isFolded && sectionRange(doc, pos)
    for (let at = section?.from ?? 0; section && at < section.to;) {
      const size = doc.nodeAt(at).nodeSize
      decorations.push(Decoration.node(at, at + size, { class: 'is-folded-away' }))
      at += size
    }
  })
  return DecorationSet.create(doc, decorations)
}

// The caret button, kept across updates so its turn animates; `syncCarets` labels it.
function caretWidget(view, getPos) {
  const slot = document.createElement('span')
  slot.className = 'fold-caret-slot'
  slot.contentEditable = 'false'
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'fold-caret'
  button.tabIndex = -1
  // A click leaves the text caret where it is.
  button.addEventListener('mousedown', (event) => event.preventDefault())
  button.addEventListener('click', () => {
    const pos = getPos()
    if (pos !== undefined) toggleFold(view, pos - 1)
  })
  slot.append(button)
  return slot
}

// Each caret's label and state follow its heading's fold; its heading describes it.
function syncCarets(view) {
  for (const button of view.dom.querySelectorAll('.fold-caret')) {
    const heading = button.closest('h1, h2, h3')
    const folded = heading?.hasAttribute('data-folded') ?? false
    const label = folded ? 'Expand section' : 'Collapse section'
    if (button.getAttribute('aria-label') !== label) {
      button.setAttribute('aria-label', label)
      button.setAttribute('aria-expanded', String(!folded))
      button.title = label
    }
    if (heading?.id && button.getAttribute('aria-describedby') !== heading.id) {
      button.setAttribute('aria-describedby', heading.id)
    }
  }
}
