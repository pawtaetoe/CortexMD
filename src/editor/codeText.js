import { setBlockType } from '@tiptap/pm/commands'
import { linkEnd } from './extensions/link.js'
import { toWikilinkMarkdown } from './extensions/wikilink.js'

// The Markdown of the inline nodes that code, which holds only text, would drop.
const MARKDOWN = {
  wikilink: ({ attrs }) => toWikilinkMarkdown(attrs),
  inlineMath: ({ attrs }) => `$${attrs.latex}$`,
  hardBreak: () => '\n',
}

// The link `node` is part of, if its address is not its text.
const linkOf = (node) =>
  node?.marks.find(
    ({ type, attrs }) => type.name === 'link' && (attrs.title || attrs.href !== node.text),
  )
// Whether two neighbours are parts of one link.
const sameLink = (link, node) => Boolean(link && linkOf(node)?.eq(link))

// Writes the links, equations and line breaks of the text blocks from `from` to `to` as their
// Markdown, before the blocks become code. Whether there were any.
export function writeAsText(tr, from, to = from) {
  const steps = tr.steps.length
  const blocks = []
  tr.doc.nodesBetween(from, to, (node, pos) => {
    if (node.isTextblock && !node.type.spec.code) blocks.push({ node, start: pos + 1 })
    return !node.isTextblock
  })
  // Last first: each change leaves the positions before it as they were.
  for (const { node, start } of blocks.reverse()) {
    let end = start + node.content.size
    for (let index = node.childCount - 1; index >= 0; index -= 1) {
      const child = node.child(index)
      const at = end - child.nodeSize
      const link = linkOf(child)
      if (link && !sameLink(link, node.maybeChild(index + 1)))
        tr.insertText(linkEnd(link.attrs), end)
      if (!child.isText) tr.insertText(MARKDOWN[child.type.name]?.(child) ?? '', at, end)
      if (link && !sameLink(link, index > 0 ? node.child(index - 1) : null)) tr.insertText('[', at)
      end = at
    }
  }
  return tr.steps.length > steps
}

// A command turning the selected text blocks into `type`, code with their links as Markdown.
export const setBlock =
  (type, attrs) =>
  ({ state, tr, dispatch }) => {
    const set = setBlockType(type, attrs)
    if (!set(state)) return false
    if (type.spec.code && dispatch) writeAsText(tr, tr.selection.from, tr.selection.to)
    return set(state, dispatch)
  }
