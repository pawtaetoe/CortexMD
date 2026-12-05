import { Mark } from '@tiptap/core'

// `<mark data-c="c1">passage</mark>` anchor written by kb_review_note.
const MARK_PATTERN = /^<mark data-c="(c\d+)">([\s\S]*?)<\/mark>/

// Inline anchor tying a passage to a review comment.
export const ReviewHighlight = Mark.create({
  name: 'reviewHighlight',
  inclusive: false,

  addAttributes() {
    return {
      commentId: { default: null },
    }
  },

  parseHTML() {
    return [{ tag: 'mark[data-c]', getAttrs: (el) => ({ commentId: el.getAttribute('data-c') }) }]
  },

  renderHTML({ mark }) {
    return ['mark', { 'data-c': mark.attrs.commentId, class: 'review-highlight' }, 0]
  },

  markdownTokenizer: {
    name: 'reviewHighlight',
    level: 'inline',
    start: (src) => src.indexOf('<mark data-c='),
    tokenize: (src, _tokens, lexer) => {
      const match = MARK_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      return {
        type: 'reviewHighlight',
        raw: match[0],
        commentId: match[1],
        tokens: lexer.inlineTokens(match[2]),
      }
    },
  },

  parseMarkdown: (token, helpers) =>
    helpers.applyMark('reviewHighlight', helpers.parseInline(token.tokens ?? []), {
      commentId: token.commentId,
    }),

  renderMarkdown: (node, h) =>
    `<mark data-c="${node.attrs.commentId}">${h.renderChildren(node)}</mark>`,
})
