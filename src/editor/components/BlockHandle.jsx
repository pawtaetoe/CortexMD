import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { findBlock, isIssueTask, linkTaskToIssue, taskTitle } from '../../github/taskToIssue.js'
import { IS_APPLE } from '../../panels/palette.js'
import {
  blockAt,
  blockRange,
  blocksMarkdown,
  canMoveBlocks,
  deleteBlocks,
  duplicateBlocks,
  isListItem,
  liveBlock,
  moveBlocks,
  startBlockDrag,
} from '../blockCommands.js'
import { BlockSelection } from '../blockSelection.js'
import { BlockIcon } from '../BlockIcon.jsx'
import { OPEN_BLOCK_MENU } from '../extensions/blockKeys.js'
import { foldable, foldedSelection, isFolded, toggleFold } from '../extensions/headingFolds.js'
import { caretLines, lineItems, runLineItem } from '../tableMenu.js'
import {
  TURN_INTO_ITEMS,
  isBlockType,
  turnBlockInto,
  turnBlocksInto,
  turnIntoItems,
  turnTargets,
} from '../turnInto.js'
import { BlockMenu } from './BlockMenu.jsx'
import { NotePicker } from './NotePicker.jsx'

const HANDLE_PX = 24
// Between the handle and the block's left edge.
const HANDLE_GAP_PX = 4
// A foldable heading's caret sits between them (`.fold-caret` in styles.css).
const FOLD_CARET_PX = 20
// How long "Copied" stays up.
const NOTICE_MS = 2000

// Shown as `apple` or `other`; `keys` follow the platform modifier for screen readers.
const shortcut = (apple, other, keys) => ({
  label: IS_APPLE ? apple : other,
  aria: `${IS_APPLE ? 'Meta' : 'Control'}+${keys}`,
})
const SHORTCUTS = {
  duplicate: shortcut('⌘D', 'Ctrl+D', 'D'),
  up: shortcut('⇧⌘↑', 'Ctrl+Shift+↑', 'Shift+ArrowUp'),
  down: shortcut('⇧⌘↓', 'Ctrl+Shift+↓', 'Shift+ArrowDown'),
}

// The ⋮⋮ handle beside the hovered block and its menu (docs/03 §3), around the editor.
// `codec` turns a block into Markdown for "Copy as Markdown"; the editor's
// `openBlockMenu` event (Ctrl/⌘+/) opens the menu from the keyboard.
// - `transfer(range, to)`: takes blocks out of the note (see `transferBlocks`), resolving to
//   where they went; null while the note cannot take such a write.
// - `notePath`: the open note's path, which Move to… never offers.
// - `onError(error)`: shows a failed Turn into page, Move to… or Turn into issue.
// - `issues` (optional): `{ repos, create(repo, title) }` for Turn into issue on a to-do,
//   `repos` the mirrored ones and `create` resolving to the queued issue's name.
export function BlockHandle({
  editor,
  codec,
  transfer = null,
  notePath,
  onError,
  issues = null,
  children,
}) {
  const wrapper = useRef(null)
  const [spot, setSpot] = useState(null)
  const [menu, setMenu] = useState(null)
  const [picker, setPicker] = useState(null)
  // Which repository a to-do's issue goes to: `{ node, anchor }`.
  const [repoMenu, setRepoMenu] = useState(null)
  const [notice, setNotice] = useState(null)

  // Where the handle goes for `block`, relative to the wrapper.
  const spotFor = useCallback(
    (block) => {
      const place = handlePlace(editor.view, block)
      if (!place) return null
      const origin = wrapper.current.getBoundingClientRect()
      return { block, left: place.left - origin.left, top: place.top - origin.top }
    },
    [editor],
  )

  const openMenu = useCallback(
    (block) => {
      const next = spotFor(block)
      if (!next) return
      setSpot(next)
      const origin = wrapper.current.getBoundingClientRect()
      const top = origin.top + next.top
      setMenu({ block, anchor: { left: origin.left + next.left, top, bottom: top + HANDLE_PX } })
    },
    [spotFor],
  )

  useEffect(() => {
    if (!editor) return undefined
    editor.on(OPEN_BLOCK_MENU, openMenu)
    return () => editor.off(OPEN_BLOCK_MENU, openMenu)
  }, [editor, openMenu])

  // Typing hides the handle; any edit makes its place stale.
  useEffect(() => {
    if (!editor) return undefined
    const hide = () => setSpot((current) => (menu ? current : null))
    editor.view.dom.addEventListener('keydown', hide)
    editor.on('update', hide)
    return () => {
      editor.view.dom.removeEventListener('keydown', hide)
      editor.off('update', hide)
    }
  }, [editor, menu])

  // Each notice is new, so a repeat restarts the timer and is announced again.
  const notices = useRef(0)
  const announce = (text) => {
    notices.current += 1
    setNotice({ text, id: notices.current })
  }

  useEffect(() => {
    if (!notice) return undefined
    const timer = setTimeout(() => setNotice(null), NOTICE_MS)
    return () => clearTimeout(timer)
  }, [notice])

  // The handle follows the pointer once per frame at most: finding the block reads layout.
  const pointer = useRef({ frame: 0, x: 0, y: 0 })
  useEffect(() => () => cancelAnimationFrame(pointer.current.frame), [])
  const onMouseMove = (event) => {
    if (!editor || menu || event.target.closest('[data-block-handle]')) return
    pointer.current.x = event.clientX
    pointer.current.y = event.clientY
    if (pointer.current.frame) return
    pointer.current.frame = requestAnimationFrame(() => {
      pointer.current.frame = 0
      const view = editor.view
      const bounds = view.dom.getBoundingClientRect()
      // The gutter counts as the line beside it.
      const left = Math.min(Math.max(pointer.current.x, bounds.left + 1), bounds.right - 1)
      const found = view.posAtCoords({ left, top: pointer.current.y })
      const block = found && blockAt(view.state.doc, found.inside >= 0 ? found.inside : found.pos)
      setSpot((current) => {
        if (block?.node === current?.block.node && block?.pos === current?.block.pos) return current
        return block ? spotFor(block) : null
      })
    })
  }
  // Where the handle last stood, so it fades out there instead of flying off.
  const [shownAt, setShownAt] = useState(null)
  if (spot && spot !== shownAt) setShownAt(spot)

  const closeMenu = useCallback(
    (returnFocus) => {
      setMenu(null)
      if (returnFocus) editor.commands.focus()
    },
    [editor],
  )

  const runItem = (id) => {
    const block = liveBlock(editor.state.doc, menu.block)
    setMenu(null)
    setSpot(null)
    if (!block) return editor.commands.focus()
    const range = menuRange(editor.state, block)
    if (id === 'copy') {
      const markdown = blocksMarkdown(codec, editor.state.doc, range)
      navigator.clipboard
        .writeText(markdown)
        .then(() => announce('Copied as Markdown'))
        .catch(() => announce('Couldn’t copy. Select the text and copy it instead.'))
      return editor.commands.focus()
    }
    const lines = caretLines(editor.state)
    if (lines && runLineItem(editor, lines, id)) return editor.commands.focus()
    if (id === 'moveTo') return setPicker({ range, doc: editor.state.doc, anchor: menu.anchor })
    if (id === 'page') {
      moveOut(range, { kind: 'newPage' }, 'Turned into a page')
      return editor.commands.focus()
    }
    if (id === 'issue') {
      if (issues.repos.length > 1) return setRepoMenu({ node: block.node, anchor: menu.anchor })
      toIssue(block.node, issues.repos[0])
      return editor.commands.focus()
    }
    const actions = {
      duplicate: () => duplicateBlocks(editor, range),
      delete: () => deleteBlocks(editor, range),
      up: () => moveBlocks(editor, range, -1),
      down: () => moveBlocks(editor, range, 1),
      fold: () => toggleFold(editor.view, block.pos),
    }
    // The menu offered only the types that apply.
    const turnInto = TURN_INTO_ITEMS.find((item) => `turn:${item.id}` === id)
    if (turnInto && isSelected(editor.state, block)) turnBlocksInto(editor, range, turnInto)
    else if (turnInto) turnBlockInto(editor, block, turnInto)
    else actions[id]?.()
    editor.commands.focus()
  }

  const moveOut = (range, to, done) => {
    transfer(range, to)
      .then(() => announce(done))
      .catch(onError)
  }

  // Queues the to-do `node` as an issue in `repo`, then links its line to it; a to-do
  // edited meanwhile keeps the edit, and the issue stays.
  const toIssue = (node, repo) => {
    const title = taskTitle({ node })
    issues
      .create(repo, title)
      .then((issue) => {
        const block = findBlock(editor.state.doc, node)
        if (!block) return announce('Created the issue. The to-do changed meanwhile, so it stays.')
        linkTaskToIssue(editor, block, issue)
        announce('Turned into an issue')
      })
      .catch(onError)
  }

  const pickRepo = (id) => {
    const { node } = repoMenu
    setRepoMenu(null)
    toIssue(node, id.slice('repo:'.length))
    editor.commands.focus()
  }

  const closePicker = useCallback(() => {
    setPicker(null)
    editor.commands.focus()
  }, [editor])

  const pickNote = (note) => {
    const { range, doc } = picker
    closePicker()
    if (editor.state.doc !== doc) {
      return onError({ message: 'The note changed while you chose. Try Move to… again.' })
    }
    moveOut(range, { kind: 'note', path: note.path }, `Moved to ${note.title}`)
  }

  const onDragStart = (event) => {
    const block = spot && liveBlock(editor.state.doc, spot.block)
    if (!block) return event.preventDefault()
    // A folded heading takes its hidden section along.
    const section = foldedSelection(editor.state, block.pos)
    if (section) editor.view.dispatch(editor.state.tr.setSelection(section))
    startBlockDrag(editor.view, block, event.dataTransfer)
    const dom = editor.view.nodeDOM(block.pos)
    if (dom instanceof Element) event.dataTransfer.setDragImage(dom, 0, 0)
  }

  // A drop outside the note leaves nothing behind for the next drag.
  const onDragEnd = () => {
    const { dragging } = editor.view
    setTimeout(() => {
      if (editor.view.dragging === dragging) editor.view.dragging = null
    }, 50)
    setSpot(null)
    // A folded heading not dropped in the note is selected alone again, so the next key
    // never replaces its hidden section.
    const { selection, doc } = editor.state
    if (
      selection instanceof BlockSelection &&
      foldedSelection(editor.state, selection.anchorBlock)?.eq(selection)
    ) {
      const heading = BlockSelection.create(doc, selection.anchorBlock)
      editor.view.dispatch(editor.state.tr.setSelection(heading))
    }
  }

  return (
    <div
      ref={wrapper}
      onMouseMove={onMouseMove}
      onMouseLeave={() => !menu && setSpot(null)}
      // The left padding is the gutter the handles sit in.
      className="relative -ml-12 pl-12"
    >
      {children}
      {/* A plain box around the button is what lifts: WebKit does not reliably start a drag
          from a draggable button (as in Sidebar.jsx). Unselectable, so a press never starts
          a text selection instead. */}
      <div
        data-block-handle
        draggable
        onDragStart={onDragStart}
        onDragEnd={onDragEnd}
        // It jumps to the next block rather than sliding, so a press lands on it at once.
        style={
          shownAt ? { transform: `translate(${shownAt.left}px, ${shownAt.top}px)` } : undefined
        }
        className={`absolute top-0 left-0 transition-opacity duration-[120ms] ease-out select-none ${
          spot ? 'opacity-100' : 'pointer-events-none opacity-0'
        }`}
      >
        <button
          type="button"
          tabIndex={-1}
          aria-hidden={!spot || undefined}
          aria-label="Block options. Drag to move."
          aria-haspopup="menu"
          aria-expanded={Boolean(menu)}
          title="Drag to move · Click for options"
          onClick={() => (menu ? closeMenu(true) : spot && openMenu(spot.block))}
          className={`flex h-6 w-6 cursor-grab items-center justify-center rounded-md text-stone-400 transition-colors duration-[120ms] ease-out hover:bg-stone-100 hover:text-stone-600 active:cursor-grabbing dark:text-stone-500 dark:hover:bg-stone-800 dark:hover:text-stone-300 ${
            menu ? 'bg-stone-100 text-stone-600 dark:bg-stone-800 dark:text-stone-300' : ''
          }`}
        >
          <span aria-hidden="true" className="text-base leading-none tracking-[-0.2em]">
            ⋮⋮
          </span>
        </button>
      </div>
      {menu && liveBlock(editor.state.doc, menu.block) && (
        <BlockMenuFor
          editor={editor}
          codec={codec}
          canTransfer={Boolean(transfer)}
          canIssue={Boolean(issues?.repos.length)}
          menu={menu}
          onRun={runItem}
          onClose={closeMenu}
        />
      )}
      {repoMenu && (
        <BlockMenu
          groups={[
            {
              label: 'Create issue in',
              items: issues.repos.map((repo) => ({ id: `repo:${repo}`, label: repo })),
            },
          ]}
          anchor={repoMenu.anchor}
          label="Create issue in"
          onRun={pickRepo}
          onClose={(returnFocus) => {
            setRepoMenu(null)
            if (returnFocus) editor.commands.focus()
          }}
        />
      )}
      {picker && (
        <NotePicker
          anchor={picker.anchor}
          exclude={notePath}
          onPick={pickNote}
          onClose={closePicker}
        />
      )}
      <p
        role="status"
        className="pointer-events-none fixed bottom-6 left-1/2 z-50 -translate-x-1/2"
      >
        {notice && (
          <span
            key={notice.id}
            className="fade-enter block rounded-lg bg-stone-900 px-3 py-1.5 text-sm text-white shadow-lg dark:bg-stone-100 dark:text-stone-900"
          >
            {notice.text}
          </span>
        )}
      </p>
    </div>
  )
}

// Whether `block` is one of the selected blocks themselves, not a block nested in one.
const isSelected = ({ selection }, block) =>
  selection instanceof BlockSelection && selection.blocks().some((each) => each.pos === block.pos)

// The menu's block, or every selected block when it is one of them.
const menuRange = (state, block) =>
  isSelected(state, block)
    ? { from: state.selection.from, to: state.selection.to }
    : blockRange(block)

// The blocks the menu's Turn into changes.
const menuTargets = (state, block) =>
  isSelected(state, block) ? turnTargets(state.doc, menuRange(state, block)) : [block]

// The menu's items for `menu.block`, or the whole block selection when it is one of
// them, with what does not apply disabled or left out. `canTransfer`: whether Turn into
// page and Move to… can run; blocks without content have nothing to move. `canIssue`:
// whether a to-do may become an issue.
function BlockMenuFor({ editor, codec, canTransfer, canIssue, menu, onRun, onClose }) {
  const { block, anchor } = menu
  const { state } = editor
  const { doc } = state
  const range = menuRange(state, block)
  // Dry runs for each type: once per menu, not on every render.
  const turnInto = useMemo(() => {
    const targets = menuTargets(state, block)
    return turnIntoItems(editor, targets, menuRange(state, block)).map((item) => ({
      id: `turn:${item.id}`,
      label: item.title,
      icon: <BlockIcon id={item.id} />,
      checked: targets.every((each) => isBlockType(state.doc, each, item)),
    }))
  }, [editor, state, block])
  const empty = !blocksMarkdown(codec, doc, range).trim()
  // Folding and a table's rows and columns are the menu's block's own.
  const several = range.to - range.from > block.node.nodeSize
  const fold = !several &&
    foldable(editor.state, block.pos) && {
      id: 'fold',
      label: isFolded(editor.state, block.pos) ? 'Expand section' : 'Collapse section',
    }
  const actions = [
    ...(fold ? [fold] : []),
    { id: 'duplicate', label: 'Duplicate', shortcut: SHORTCUTS.duplicate },
    { id: 'copy', label: 'Copy as Markdown' },
    {
      id: 'up',
      label: 'Move up',
      shortcut: SHORTCUTS.up,
      disabled: !canMoveBlocks(doc, range, -1),
    },
    {
      id: 'down',
      label: 'Move down',
      shortcut: SHORTCUTS.down,
      disabled: !canMoveBlocks(doc, range, 1),
    },
    { id: 'page', label: 'Turn into page', disabled: !canTransfer || empty },
    { id: 'moveTo', label: 'Move to…', disabled: !canTransfer || empty },
    ...(canIssue && !several && isIssueTask(block)
      ? [{ id: 'issue', label: 'Turn into issue…' }]
      : []),
    { id: 'delete', label: 'Delete' },
  ]
  // With the caret in this table, its row and column too: the keyboard way to them.
  const lines = caretLines(editor.state)
  const tableLines = !several && lines?.row.tablePos === block.pos ? lines : null
  const groups = [
    ...(turnInto.length ? [{ label: 'Turn into', items: turnInto }] : []),
    ...(tableLines
      ? [
          { label: 'Row', items: lineItems(doc, tableLines.row) },
          { label: 'Column', items: lineItems(doc, tableLines.column) },
        ]
      : []),
    { label: 'Actions', items: actions },
  ]
  return (
    <BlockMenu
      groups={groups}
      anchor={anchor}
      label={several ? 'Options for the selected blocks' : undefined}
      onRun={onRun}
      onClose={onClose}
    />
  )
}

// Viewport spot for the handle: left of the block (of a list item's marker), centred on
// its first line.
function handlePlace(view, block) {
  const dom = view.nodeDOM(block.pos)
  if (!(dom instanceof Element)) return null
  const edge = (isListItem(block.node) ? dom.parentElement : dom).getBoundingClientRect().left
  const line = firstLine(view, block, dom)
  const caret = foldable(view.state, block.pos) ? FOLD_CARET_PX : 0
  return {
    left: edge - HANDLE_GAP_PX - caret - HANDLE_PX,
    top: (line.top + line.bottom) / 2 - HANDLE_PX / 2,
  }
}

// The block's first line of text, or its top for blocks without text.
function firstLine(view, block, dom) {
  let textPos = block.node.isTextblock ? block.pos + 1 : null
  block.node.descendants((child, offset) => {
    if (textPos !== null) return false
    if (child.isTextblock) textPos = block.pos + 1 + offset + 1
    return !child.isTextblock
  })
  if (textPos !== null) return view.coordsAtPos(textPos)
  const rect = dom.getBoundingClientRect()
  return { top: rect.top, bottom: rect.top + Math.min(rect.height, HANDLE_PX) }
}
