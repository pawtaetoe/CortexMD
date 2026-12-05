import { BlockMath, InlineMath } from '@tiptap/extension-mathematics'

// Pandoc rule: `$` hugs non-space content; closing `$` not followed by a digit.
export const INLINE_MATH_PATTERN = /^\$([^\s$](?:[^$\n]*[^\s$])?)\$(?![0-9$])/

// Inline math that never swallows prose like "$5 and $10".
export const StrictInlineMath = InlineMath.extend({
  markdownTokenizer: {
    name: 'inlineMath',
    level: 'inline',
    start: (src) => src.indexOf('$'),
    tokenize: (src) => {
      const match = INLINE_MATH_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      return { type: 'inlineMath', raw: match[0], latex: match[1] }
    },
  },
})

// Upstream starts block math at any `$$`, splitting paragraphs mid-line.
export const LineStartBlockMath = BlockMath.extend({
  markdownTokenizer: {
    ...BlockMath.config.markdownTokenizer,
    start: (src) => src.match(/^\$\$/m)?.index ?? -1,
  },
})
