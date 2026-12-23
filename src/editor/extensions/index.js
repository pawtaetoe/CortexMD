import StarterKit from '@tiptap/starter-kit'
import { Callout } from './callout.js'
import { HighlightedCodeBlock } from './codeBlock.js'
import { FileEmbed } from './fileEmbed.js'
import { CanonicalHardBreak } from './hardBreak.js'
import { CanonicalLink } from './link.js'
import { CanonicalListItem } from './listItem.js'
import { LineStartBlockMath, StrictInlineMath } from './math.js'
import { CanonicalOrderedList } from './orderedList.js'
import { CanonicalParagraph } from './paragraph.js'
import { PlainLink } from './plainLink.js'
import { ReviewHighlight } from './reviewHighlight.js'
import { CanonicalTable, TableCell, TableHeader, TableRow } from './table.js'
import { CanonicalTaskItem, CanonicalTaskList } from './taskList.js'
import { Toggle, ToggleContent, ToggleSummary } from './toggle.js'
import { Wikilink } from './wikilink.js'

// Single extension list shared by the editor UI and the Markdown codec.
export function createExtensions() {
  return [
    // The drop line takes its colour from `.drop-cursor` in styles.css.
    StarterKit.configure({
      paragraph: false,
      codeBlock: false,
      hardBreak: false,
      link: false,
      listItem: false,
      orderedList: false,
      dropcursor: { color: false, width: 2, class: 'drop-cursor' },
    }),
    CanonicalParagraph,
    CanonicalHardBreak,
    CanonicalLink,
    CanonicalListItem,
    CanonicalOrderedList,
    HighlightedCodeBlock,
    CanonicalTaskList,
    CanonicalTaskItem.configure({ nested: true }),
    CanonicalTable,
    TableRow,
    TableHeader,
    TableCell,
    StrictInlineMath,
    LineStartBlockMath,
    Callout,
    Toggle,
    ToggleSummary,
    ToggleContent,
    Wikilink,
    FileEmbed,
    ReviewHighlight,
    PlainLink,
  ]
}
