import { copyText } from '../ui/clipboard.js'
import { plainPath, sideOf, spaceOf } from '../vault/sides.js'

// Agents run outside the app, so asking for a review copies a prompt for the user's agent
// (docs/02 §1, docs/03 §4 item 1); the agent reads the page itself for its rev_hash.

const MODE_STEPS = {
  comment_only:
    'Comment only: point out problems and ask questions, without rewriting anything. Leave out `suggestion`.',
  suggest:
    'Comment, and where a passage should change, give its replacement text as `suggestion` (one line).',
}

// The page's path as an agent's MCP tools name it (docs/02 §6): Server pages as they are,
// space pages under `@<slug>/` (docs/06 §4), Local ones under `@local/` while the Server
// side is open too.
export function agentPath(path, serverActive) {
  if (sideOf(path) === 'server') return plainPath(path)
  const slug = spaceOf(path)
  if (slug !== null) return `@${slug}/${plainPath(path)}`
  return serverActive ? `@local/${path}` : path
}

// The prompt asking for a review of the page at `path` titled `title`, in `mode`
// ('comment_only' or 'suggest').
export function reviewPrompt({ path, title, mode, serverActive }) {
  const page = agentPath(path, serverActive)
  return [
    `Please review the CortexMD page “${title}” (${page}) with the kb_review_note tool, mode ${mode}.`,
    `1. Read it with kb_read for its text and rev_hash.`,
    `2. ${MODE_STEPS[mode]}`,
    '3. Quote each passage exactly from one line of the text, with a few more words if it repeats.',
    '4. Send every annotation in one kb_review_note call with that rev_hash. Change the page no other way.',
  ].join('\n')
}

// Request agent review: sets the open page's `review_mode` through its `saver` and copies
// the prompt. Call it during the click or key press, as WebKit only copies then.
export function requestReview({ saver, path, title, mode, serverActive }) {
  if (saver.base.properties?.review_mode !== mode) saver.setProperty('review_mode', mode)
  return copyText(reviewPrompt({ path, title, mode, serverActive }))
}
