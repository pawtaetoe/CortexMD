import StarterKit from '@tiptap/starter-kit'
import { TaskItem, TaskList } from '@tiptap/extension-list'
import { Callout } from './callout.js'
import { FileEmbed } from './fileEmbed.js'
import { LineStartBlockMath, StrictInlineMath } from './math.js'
import { CanonicalParagraph } from './paragraph.js'
import { ReviewHighlight } from './reviewHighlight.js'
import { CanonicalTable, TableCell, TableHeader, TableRow } from './table.js'
import { Wikilink } from './wikilink.js'

// Single extension list shared by the editor UI and the Markdown codec.
export function createExtensions() {
  return [
    StarterKit.configure({ paragraph: false }),
    CanonicalParagraph,
    TaskList,
    TaskItem.configure({ nested: true }),
    CanonicalTable,
    TableRow,
    TableHeader,
    TableCell,
    StrictInlineMath,
    LineStartBlockMath,
    Callout,
    Wikilink,
    FileEmbed,
    ReviewHighlight,
  ]
}
