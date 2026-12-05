import { Selection } from '@tiptap/pm/state'
import { blockAt } from './blockCommands.js'

// Whole blocks selected together (docs/03 §3): a run of siblings from the `anchor` block to
// the `head` block, both given by the position just before them. It hides the text caret;
// the blocks show as selected instead.
export class BlockSelection extends Selection {
  constructor(doc, anchor, head) {
    const first = Math.min(anchor, head)
    const last = Math.max(anchor, head)
    super(doc.resolve(first), doc.resolve(last + doc.nodeAt(last).nodeSize))
    this.anchorBlock = anchor
    this.headBlock = head
  }

  // The selection, or null when `anchor` and `head` are not sibling blocks.
  static create(doc, anchor, head = anchor) {
    if (!isBlockStart(doc, anchor) || !isBlockStart(doc, head)) return null
    const $anchor = doc.resolve(anchor)
    const $head = doc.resolve(head)
    if ($anchor.depth !== $head.depth || $anchor.start() !== $head.start()) return null
    return new BlockSelection(doc, anchor, head)
  }

  // Each selected block as `{ node, pos }`, in document order.
  blocks() {
    const blocks = []
    let pos = this.from
    while (pos < this.to) {
      const node = this.$from.doc.nodeAt(pos)
      blocks.push({ node, pos })
      pos += node.nodeSize
    }
    return blocks
  }

  map(doc, mapping) {
    const anchor = mapping.mapResult(this.anchorBlock, 1)
    const head = mapping.mapResult(this.headBlock, 1)
    const kept =
      !anchor.deleted && !head.deleted && BlockSelection.create(doc, anchor.pos, head.pos)
    return kept || Selection.near(doc.resolve(mapping.map(this.from)))
  }

  eq(other) {
    return (
      other instanceof BlockSelection &&
      other.anchorBlock === this.anchorBlock &&
      other.headBlock === this.headBlock
    )
  }

  toJSON() {
    return { type: 'block', anchor: this.anchorBlock, head: this.headBlock }
  }

  static fromJSON(doc, json) {
    return BlockSelection.create(doc, json.anchor, json.head) ?? Selection.atStart(doc)
  }
}

BlockSelection.prototype.visible = false

// A module reloaded during development would register the id twice.
try {
  Selection.jsonID('block', BlockSelection)
} catch {
  // Already registered.
}

const isBlockStart = (doc, pos) =>
  pos >= 0 && pos < doc.content.size && blockAt(doc, pos)?.pos === pos
