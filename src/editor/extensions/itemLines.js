// Line tests the ordered and task list tokenizers share. Mirrors md-codec's lexer/extensions.rs.

// Backticks after the opening run make it inline code.
export const FENCE_LINE = /^(?:`{3,}[^`\n]*$|~{3,})/

// A heading with text on its line.
export const HEADING_LINE = /^#{1,6}[^\S\n]+\S/

const TABLE_DELIMITER = /^[ \t|:]*-[ \t|:-]*$/

export const indentOf = (line) => line.length - line.trimStart().length

// `line` without its first `size` characters of leading whitespace, or all it has.
export const stripIndent = (line, size) => line.slice(Math.min(indentOf(line), size))

export const startsTable = (line, next) =>
  line.includes('|') && next !== undefined && next.includes('|') && TABLE_DELIMITER.test(next)
