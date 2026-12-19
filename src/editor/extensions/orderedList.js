import { OrderedList } from '@tiptap/extension-list'

const upstream = OrderedList.config.markdownTokenizer
const MARKER_LINE = /^\s*(?:\d+|[ivxlcdmIVXLCDM]+|[a-zA-Z]{1,2})[.)]\s/

// Upstream strips one space too few from an item's indented lines (it leaves out
// the `.`), so a continuation line gained a space on every save (B7 bug 1).
// Shifting those lines left by one first strips the right amount.
const shiftIndentedLine = (line) =>
  line.startsWith('  ') && !MARKER_LINE.test(line) ? line.slice(1) : line

export const CanonicalOrderedList = OrderedList.extend({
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
