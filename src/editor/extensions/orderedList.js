import { OrderedList } from '@tiptap/extension-list'

const upstream = OrderedList.config.markdownTokenizer
const MARKER_LINE = /^\s*(?:\d+|[ivxlcdmIVXLCDM]+|[a-zA-Z]{1,2})[.)]\s/

// Upstream strips one space too few from an item's indented lines (it leaves out
// the `.`), so a continuation line gained a space on every save (B7 bug 1).
// Shifting those lines left by one first strips the right amount.
const shiftIndentedLine = (line) =>
  line.startsWith('  ') && !MARKER_LINE.test(line) ? line.slice(1) : line

// Upstream leaves an empty item (`1.`) with no content and an item opening with a
// block without its leading paragraph; the writer then threw or put the block on
// the marker line (B7 bug 12). Bullet items get one, so ordered items do too.
const withLeadingParagraph = (item) => {
  if (item.type !== 'listItem' || item.content?.[0]?.type === 'paragraph') {
    return item
  }
  return { ...item, content: [{ type: 'paragraph', content: [] }, ...(item.content ?? [])] }
}

export const CanonicalOrderedList = OrderedList.extend({
  parseMarkdown(token, helpers) {
    const list = this.parent(token, helpers)
    return list?.content ? { ...list, content: list.content.map(withLeadingParagraph) } : list
  },

  markdownTokenizer: {
    ...upstream,
    tokenize(src, tokens, lexer) {
      const lines = src.split('\n')
      const token = upstream.tokenize(lines.map(shiftIndentedLine).join('\n'), tokens, lexer)
      if (!token) {
        return token
      }
      // The lexer advances by `raw`, so it must be the source's own lines.
      const consumed = token.raw.split('\n').length
      return { ...token, raw: lines.slice(0, consumed).join('\n') }
    },
  },
})
