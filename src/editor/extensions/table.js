import { Table, TableCell, TableHeader, TableRow } from '@tiptap/extension-table'

// Upstream wraps tables in newlines, adding blank lines on first save.
export const CanonicalTable = Table.extend({
  renderMarkdown(node, h, ctx) {
    return this.parent(node, h, ctx).replace(/^\n+|\n+$/g, '')
  },
})

export { TableCell, TableHeader, TableRow }
