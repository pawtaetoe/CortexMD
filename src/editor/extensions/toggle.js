import { Details, DetailsContent, DetailsSummary } from '@tiptap/extension-details'
import { Fragment } from '@tiptap/pm/model'
import { TextSelection } from '@tiptap/pm/state'
import { blockTokens } from './blockTokens.js'

const OPEN_PATTERN = /^<details>[ \t]*\n<summary>(.*?)<\/summary>[ \t]*(?:\n|$)/
const NESTED_OPEN = /^<details>[ \t]*$/
const CLOSE = /^<\/details>[ \t]*$/
const FENCE = /^(`{3,}|~{3,})/

// Lines of `src` up to the `</details>` closing the toggle opened before it, skipping
// nested toggles and fenced code. `null` if it is never closed.
function bodyUntilClose(src) {
  const lines = src.split('\n')
  let depth = 1
  // The open fence's run; only the same mark, at least as long, on a line of its own closes it.
  let openFence = null
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index]
    const run = FENCE.exec(line)?.[1]
    if (openFence === null && run) {
      openFence = run
      continue
    }
    if (openFence !== null) {
      const closes =
        run?.[0] === openFence[0] &&
        run.length >= openFence.length &&
        /^[ \t]*$/.test(line.slice(run.length))
      if (closes) openFence = null
      continue
    }
    if (NESTED_OPEN.test(line)) depth += 1
    if (CLOSE.test(line)) depth -= 1
    if (depth === 0) {
      const body = lines.slice(0, index).join('\n')
      const closeEnd = lines.slice(0, index + 1).join('\n').length
      // The closing line's newline belongs to the toggle.
      return { body, length: closeEnd + (index < lines.length - 1 ? 1 : 0) }
    }
  }
  return null
}

// A toggle title from text block `block`: its plain text runs only. `offset` into the block
// becomes `caret` in the title, skipping what is left out before it.
export function toggleTitle(block, offset) {
  const title = []
  let caret = 0
  block.content.forEach((child, at) => {
    if (!child.isText) return
    title.push(child)
    caret += Math.min(Math.max(offset - at, 0), child.nodeSize)
  })
  return { title: Fragment.from(title), caret }
}

// Toggle stored as `<details>`, `<summary>Title</summary>`, blank line, body, blank line,
// `</details>` (docs/03 §3). Open or closed is view state only and never saved.
export const Toggle = Details.extend({
  addOptions() {
    return {
      ...this.parent(),
      persist: true,
      renderToggleButton: ({ element, isOpen }) => {
        element.setAttribute('aria-label', 'Show or hide the section')
        element.setAttribute('aria-expanded', String(isOpen))
      },
    }
  },

  markdownTokenizer: {
    name: 'details',
    level: 'block',
    start: (src) => src.match(/^<details>/m)?.index ?? -1,
    tokenize: (src, _tokens, lexer) => {
      const open = OPEN_PATTERN.exec(src)
      if (!open) return undefined
      const rest = bodyUntilClose(src.slice(open[0].length))
      if (!rest) return undefined
      return {
        type: 'details',
        raw: src.slice(0, open[0].length + rest.length),
        summary: lexer.inlineTokens(open[1]),
        tokens: blockTokens(lexer, rest.body),
      }
    },
  },

  parseMarkdown: (token, helpers) => {
    const parseBlockChildren = helpers.parseBlockChildren ?? helpers.parseChildren
    const body = parseBlockChildren(token.tokens ?? [])
    return helpers.createNode('details', { open: false }, [
      helpers.createNode('detailsSummary', {}, helpers.parseInline(token.summary)),
      helpers.createNode(
        'detailsContent',
        {},
        body.length ? body : [helpers.createNode('paragraph')],
      ),
    ])
  },

  renderMarkdown: (node, h) => {
    const [summary, content] = node.content ?? []
    const title = h.renderChildren(summary?.content ?? [])
    const blocks = content?.content ?? []
    const isEmpty = blocks.every((child) => child.type === 'paragraph' && !child.content?.length)
    const body = isEmpty ? '' : `${h.renderChildren(blocks, '\n\n')}\n\n`
    return `<details>\n<summary>${title}</summary>\n\n${body}</details>`
  },

  addCommands() {
    return {
      ...this.parent(),
      // Turns the caret's text block into an open toggle titled with its text; the caret
      // keeps its place in the text.
      setToggle:
        () =>
        ({ state, tr, dispatch }) => {
          const { $from } = state.selection
          const block = $from.parent
          if (!block.isTextblock || block.type.spec.code) return false
          const { details, detailsSummary, detailsContent, paragraph } = state.schema.nodes
          const index = $from.index($from.depth - 1)
          if (!$from.node($from.depth - 1).canReplaceWith(index, index + 1, details)) return false
          const { title, caret } = toggleTitle(block, $from.parentOffset)
          const toggle = details.create({ open: true }, [
            detailsSummary.create(null, title),
            detailsContent.create(null, paragraph.create()),
          ])
          if (dispatch) {
            const start = $from.before()
            tr.replaceWith(start, $from.after(), toggle)
            tr.setSelection(TextSelection.create(tr.doc, start + 2 + caret))
          }
          return true
        },
    }
  },
})

// Their own `:::` Markdown syntax is dropped: the toggle writes both parts.
const NO_MARKDOWN = { markdownTokenizer: null, parseMarkdown: null, renderMarkdown: null }
export const ToggleSummary = DetailsSummary.extend(NO_MARKDOWN)
export const ToggleContent = DetailsContent.extend(NO_MARKDOWN)
