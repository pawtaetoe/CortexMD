import { HardBreak } from '@tiptap/extension-hard-break'

// Trailing spaces at a line start make a blank line, and after a space they
// merge with it; a backslash break keeps both. Table cells turn `  \n` into `<br>`.
export const CanonicalHardBreak = HardBreak.extend({
  renderMarkdown(_node, _h, ctx) {
    const previous = ctx.previousNode
    const afterSpaceOrLineStart =
      previous?.type === 'hardBreak' ||
      (previous?.type === 'text' && /[ \t\n]$/.test(previous.text ?? ''))
    return afterSpaceOrLineStart && ctx.parentType !== 'table' ? '\\\n' : '  \n'
  },
})
