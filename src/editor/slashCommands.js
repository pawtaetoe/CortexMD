import { todayIso } from '../calendar/calendarDates.js'
import { setBlock as setBlockAs } from './codeText.js'
import { insertDueDate } from './dueDate.js'

// Changes only the caret's block; already being that block counts as done. Tiptap's
// setNode would instead lift the block out of every wrapper (list, callout) when the
// change is not allowed in place.
const setBlock =
  (typeName, attrs = {}) =>
  (chain) =>
    chain.command((props) => {
      const { schema, selection } = props.state
      const type = schema.nodes[typeName]
      if (selection.$from.parent.hasMarkup(type, attrs)) return true
      return setBlockAs(type, attrs)(props)
    })

// Blocks the `/` menu inserts, and a to-do's due date (docs/03 §3); `run` replaces the typed
// `/query` with the block.
// `inList: false` items are not offered inside a list: toggling a list type would rewrite
// the whole surrounding list.
export const SLASH_ITEMS = [
  {
    id: 'text',
    title: 'Text',
    hint: 'Plain paragraph',
    keywords: ['paragraph', 'plain'],
    run: setBlock('paragraph'),
  },
  ...[1, 2, 3].map((level) => ({
    id: `heading${level}`,
    title: `Heading ${level}`,
    hint: ['Large', 'Medium', 'Small'][level - 1] + ' section heading',
    keywords: [`h${level}`, 'title'],
    run: setBlock('heading', { level }),
  })),
  {
    id: 'bulletList',
    title: 'Bulleted list',
    hint: 'Simple list with bullets',
    keywords: ['unordered', 'ul', 'bullet'],
    inList: false,
    run: (chain) => chain.toggleBulletList(),
  },
  {
    id: 'orderedList',
    title: 'Numbered list',
    hint: 'List with numbers',
    keywords: ['ordered', 'ol'],
    inList: false,
    run: (chain) => chain.toggleOrderedList(),
  },
  {
    id: 'taskList',
    title: 'To-do list',
    hint: 'Checklist of tasks',
    keywords: ['todo', 'task', 'checkbox'],
    inList: false,
    run: (chain) => chain.toggleTaskList(),
  },
  {
    id: 'dueDate',
    title: 'Due date',
    hint: 'Today’s date on this to-do, for the Calendar',
    keywords: ['date', 'deadline', 'calendar', 'today', 'when'],
    // Only on a to-do's own line; the date stays selected to type over.
    run: (chain) => chain.command(({ tr, dispatch }) => insertDueDate(tr, dispatch, todayIso())),
  },
  {
    id: 'toggle',
    title: 'Toggle',
    hint: 'Section you can collapse',
    keywords: ['details', 'collapse', 'expand'],
    // Its HTML lines inside a list item do not survive the Markdown round trip.
    inList: false,
    run: (chain) => chain.setToggle(),
  },
  {
    id: 'quote',
    title: 'Quote',
    hint: 'Quoted passage',
    keywords: ['blockquote'],
    run: (chain) => chain.wrapIn('blockquote'),
  },
  {
    id: 'callout',
    title: 'Callout',
    hint: 'Highlighted note',
    keywords: ['info', 'tip', 'warning', 'admonition'],
    run: (chain) => chain.setCallout('INFO'),
  },
  {
    id: 'divider',
    title: 'Divider',
    hint: 'Line between sections',
    keywords: ['hr', 'rule', 'separator'],
    // A rule inside a list item does not survive the Markdown round trip.
    inList: false,
    run: (chain) => chain.setHorizontalRule(),
  },
  {
    id: 'codeBlock',
    title: 'Code',
    hint: 'Code block',
    keywords: ['snippet', 'pre'],
    run: setBlock('codeBlock'),
  },
  {
    id: 'math',
    title: 'Math equation',
    hint: 'LaTeX equation on its own line',
    keywords: ['latex', 'katex', 'formula', 'equation', 'tex'],
    // An equation inside a list item does not survive the Markdown round trip.
    inList: false,
    run: (chain) => chain.setMathBlock(),
  },
  {
    id: 'mermaid',
    title: 'Mermaid diagram',
    hint: 'Flowchart or diagram from text',
    keywords: ['diagram', 'chart', 'flowchart', 'graph'],
    run: setBlock('codeBlock', { language: 'mermaid' }),
  },
  {
    id: 'page',
    title: 'Page',
    hint: 'New page inside this one',
    keywords: ['subpage', 'sub-page', 'new', 'child'],
    // Offered only where the page picker, which creates pages, is set up.
    run: (chain) =>
      chain.command(
        ({ editor, commands }) =>
          'createSubPageLink' in editor.commands && commands.createSubPageLink(),
      ),
  },
  {
    id: 'linkPage',
    title: 'Link to page',
    hint: 'Link an existing page',
    keywords: ['wikilink', 'mention', 'reference'],
    // Typing `[[` opens the page picker.
    run: (chain) => chain.insertContent('[['),
  },
  {
    id: 'file',
    title: 'File',
    hint: 'Image, PDF or any file from your computer',
    keywords: ['image', 'picture', 'photo', 'pdf', 'attachment', 'upload', 'embed'],
    // Offered only where file import is set up.
    run: (chain) =>
      chain.command(
        ({ editor, commands }) => 'chooseFiles' in editor.commands && commands.chooseFiles(),
      ),
  },
  {
    id: 'table',
    title: 'Table',
    hint: '3 × 3 table with a header row',
    keywords: ['grid'],
    // A table's indentation inside a numbered item changes on reload.
    inList: false,
    run: (chain) => chain.insertTable({ rows: 3, cols: 3, withHeaderRow: true }),
  },
]

// Whether a `/` just after `$pos` opens the menu. Not in code (block or inline), where
// `/` is literal, nor in table cells, whose Markdown holds one line of inline text.
export function slashAllowedAt($pos) {
  if ($pos.parent.type.spec.code) return false
  // The slash's own marks: `$pos.marks()` would report the text before it.
  const slash = $pos.parent.childAfter($pos.parentOffset).node
  if (slash?.marks.some((mark) => mark.type.spec.code)) return false
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if ($pos.node(depth).type.spec.tableRole) return false
  }
  return true
}

// Items that apply at the caret, checked by a dry run.
export function availableSlashItems(editor, items = SLASH_ITEMS) {
  const inList = isInList(editor.state.selection.$from)
  return items.filter((item) => !(inList && item.inList === false) && canRun(editor, item))
}

function canRun(editor, item) {
  return item.run(editor.can().chain()).run()
}

function isInList($pos) {
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if (['listItem', 'taskItem'].includes($pos.node(depth).type.name)) return true
  }
  return false
}

// Items whose title or keywords match `query`; title-prefix matches come first.
export function filterSlashItems(query, items = SLASH_ITEMS) {
  const needle = query.trim().toLowerCase()
  if (!needle) return items
  const words = (item) => [item.title.toLowerCase(), ...item.keywords]
  const matches = items.filter((item) =>
    words(item).some(
      (word) =>
        word.startsWith(needle) || word.split(/\s+/).some((part) => part.startsWith(needle)),
    ),
  )
  const prefixed = (item) => item.title.toLowerCase().startsWith(needle)
  return [...matches.filter(prefixed), ...matches.filter((item) => !prefixed(item))]
}

// Deletes the typed `/query` and inserts the item's block in one undo step. Returns false,
// changing nothing, when the block cannot go here.
export function runSlashItem(editor, range, item) {
  if (!item.run(editor.can().chain().deleteRange(range)).run()) return false
  return item.run(editor.chain().focus().deleteRange(range)).run()
}
