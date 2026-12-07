import { TURN_INTO_ITEMS, turnBlockInto } from '../editor/turnInto.js'
import { issueLink } from './issueChip.js'

// Task to Issue (docs/04 §3, References): a `- [ ]` to-do becomes `- [[gh:owner/repo#…]]`,
// a bullet with the issue's chip, as GitHub now tracks whether it's done.

const BULLET = TURN_INTO_ITEMS.find((item) => item.id === 'bulletList')

// The to-do's text, the new issue's title.
export const taskTitle = (block) => block.node.firstChild?.textContent.trim() ?? ''

// Whether `block` is a to-do with text, which can become an issue.
export const isIssueTask = (block) =>
  block.node.type.name === 'taskItem' && Boolean(taskTitle(block))

// `node` where it is now in `doc`, untouched since it was read; null once edited or gone.
export function findBlock(doc, node) {
  let found = null
  doc.descendants((child, pos) => {
    if (found) return false
    if (child === node) found = { node, pos }
    return !found
  })
  return found
}

// Turns the to-do at `block` into a bullet linking to `issue`, in place of its text.
export function linkTaskToIssue(editor, block, issue) {
  const text = block.node.firstChild
  const from = block.pos + 2
  const link = editor.schema.nodes.wikilink.create({ target: issueLink(issue) })
  editor.view.dispatch(editor.state.tr.replaceWith(from, from + text.content.size, link))
  const item = editor.state.doc.nodeAt(block.pos)
  return turnBlockInto(editor, { node: item, pos: block.pos }, BULLET)
}
