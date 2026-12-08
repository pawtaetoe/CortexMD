// A page's file as the link API sends it, split as vault-core's `Envelope` splits it
// (crates/vault-core/src/notes/envelope.rs): frontmatter, body and the closing review block.
// Joining the three gives the file back byte for byte.

const FENCE = '---'
const REVIEW_START = '<!-- cortex-review:start -->'
const REVIEW_END = '<!-- cortex-review:end -->'
const ENTRY_OPEN = '### ['
const MODE_OPEN = ' (`mode: '
const DIFF_FENCE = '```diff'

const lineText = (line) => line.replace(/[\r\n]+$/, '')

export function splitNote(text) {
  const fence = frontmatterLength(text)
  const frontmatter = fence === null ? '' : text.slice(0, fence)
  const rest = text.slice(frontmatter.length)
  const start = reviewStart(rest)
  return start === null
    ? { frontmatter, body: rest, review: '' }
    : { frontmatter, body: rest.slice(0, start), review: rest.slice(start) }
}

export const joinNote = ({ frontmatter, body, review }) => `${frontmatter}${body}${review}`

// Length of the leading `---` block, its closing fence's line break included; null if none.
function frontmatterLength(text) {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? []
  if (lines.length === 0 || lineText(lines[0]) !== FENCE) return null
  let offset = lines[0].length
  for (const line of lines.slice(1)) {
    offset += line.length
    if (lineText(line) === FENCE) return offset
  }
  return null
}

// Start of a review block that begins a line and runs to the end of the file.
function reviewStart(text) {
  const start = text.lastIndexOf(REVIEW_START)
  if (start < 0) return null
  const atLineStart = start === 0 || text[start - 1] === '\n'
  const close = text.indexOf(REVIEW_END, start)
  if (close < 0) return null
  const closesFile = text.slice(close + REVIEW_END.length).trim() === ''
  return atLineStart && closesFile ? start : null
}

// `### [c1] “title” (`mode: …`)` as `{ id, title }`, or null.
function parseHeading(line) {
  if (!line.startsWith(ENTRY_OPEN)) return null
  const close = line.indexOf(']')
  if (close < 0) return null
  const id = line.slice(ENTRY_OPEN.length, close)
  if (!/^c\d+$/.test(id)) return null
  const rest = line.slice(close + 1).trim()
  const mode = rest.lastIndexOf(MODE_OPEN)
  return { id, title: (mode < 0 ? rest : rest.slice(0, mode)).trim() }
}

// `> **writer:** text` as `[writer, text]`, or null.
function speakerLine(line) {
  const match = /^> \*\*([^*]+?):\*\* (.*)$/.exec(line)
  return match ? [match[1], match[2]] : null
}

// The review block's open threads in file order: `[{ id, title, comments: [{ writer, text }] }]`,
// read as vault-core's `thread` reads them.
export function threadsOf(review) {
  const end = review.lastIndexOf(REVIEW_END)
  const lines = (end < 0 ? review : review.slice(0, end)).split('\n').map(lineText)
  const threads = []
  let thread = null
  let speaking = false
  let inDiff = false
  for (const line of lines) {
    const heading = parseHeading(line.trimEnd())
    if (heading) {
      thread = { ...heading, comments: [] }
      threads.push(thread)
      speaking = false
      inDiff = false
      continue
    }
    if (!thread) continue
    if (inDiff || line.trimEnd() === DIFF_FENCE) {
      inDiff = !inDiff || line.trimEnd() !== '```'
      speaking = false
      continue
    }
    const said = speakerLine(line)
    const more = line.startsWith('> ') ? line.slice(2) : line === '>' ? '' : null
    if (said) {
      thread.comments.push({ writer: said[0], text: said[1] })
      speaking = true
    } else if (more !== null && speaking) {
      thread.comments.at(-1).text += `\n${more}`
    } else {
      speaking = false
    }
  }
  return threads
}
