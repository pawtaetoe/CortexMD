import { Extension } from '@tiptap/core'
import { Plugin, Selection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import {
  currentBlock,
  deleteBlocks,
  duplicateBlocks,
  moveBlocks,
  selectedRange,
} from '../blockCommands.js'
import { BlockSelection } from '../blockSelection.js'

// Editor event asking for the block menu, with the block as its argument.
export const OPEN_BLOCK_MENU = 'openBlockMenu'

// Block shortcuts and block selection (docs/03 §3).
export const BlockKeys = Extension.create({
  name: 'blockKeys',
  // Before the default keys, so Enter and Backspace act on selected blocks first.
  priority: 1000,

  addKeyboardShortcuts() {
    const editor = this.editor
    const withRange = (action) => () => {
      const range = selectedRange(editor.state)
      return range ? action(range) : false
    }
    const withBlocks = (action) => () =>
      editor.state.selection instanceof BlockSelection ? action(editor.state.selection) : false
    const select = (selection) => {
      editor.view.dispatch(editor.state.tr.setSelection(selection).scrollIntoView())
      return true
    }
    // Grows or shrinks the selection by the sibling above (-1) or below (1) the head.
    const extend = (step) =>
      withBlocks((selection) => {
        const { doc } = editor.state
        const $head = doc.resolve(selection.headBlock)
        const next =
          step < 0
            ? $head.nodeBefore && selection.headBlock - $head.nodeBefore.nodeSize
            : $head.nodeAfter && selection.headBlock + $head.nodeAfter.nodeSize
        const grown = next !== null && BlockSelection.create(doc, selection.anchorBlock, next)
        return grown ? select(grown) : true
      })
    return {
      // Esc closes an open `/` or `[[` menu first; otherwise it selects the caret's block.
      Escape: () => {
        if (editor.state.selection instanceof BlockSelection || menuOpen(editor.state)) {
          return false
        }
        const block = currentBlock(editor.state)
        return block ? select(BlockSelection.create(editor.state.doc, block.pos)) : false
      },
      'Shift-ArrowUp': extend(-1),
      'Shift-ArrowDown': extend(1),
      // Back to typing, at the end of the last block reached.
      Enter: withBlocks((selection) => {
        const { doc } = editor.state
        const end = doc.resolve(selection.headBlock + doc.nodeAt(selection.headBlock).nodeSize)
        return select(Selection.findFrom(end, -1, true) ?? Selection.near(end, -1))
      }),
      Backspace: withBlocks((selection) => deleteBlocks(editor, selection)),
      Delete: withBlocks((selection) => deleteBlocks(editor, selection)),
      // Handled even at either end, so the browser never selects text instead.
      'Mod-Shift-ArrowUp': withRange((range) => moveBlocks(editor, range, -1) || true),
      'Mod-Shift-ArrowDown': withRange((range) => moveBlocks(editor, range, 1) || true),
      'Mod-d': withRange((range) => duplicateBlocks(editor, range)),
      'Mod-/': () => {
        const block = currentBlock(editor.state)
        if (!block) return false
        editor.emit(OPEN_BLOCK_MENU, block)
        return true
      },
    }
  },

  addProseMirrorPlugins() {
    return [
      new Plugin({
        props: {
          // Selected blocks show as selected, since the text caret is hidden.
          decorations: ({ doc, selection }) => {
            if (!(selection instanceof BlockSelection)) return null
            return DecorationSet.create(
              doc,
              selection
                .blocks()
                .map(({ node, pos }) =>
                  Decoration.node(pos, pos + node.nodeSize, { class: 'is-block-selected' }),
                ),
            )
          },
        },
      }),
    ]
  },
})

// Whether a `/`, `[[` or `@` menu is open: their plugin state is active.
function menuOpen(state) {
  return state.plugins.some((plugin) => {
    const value = plugin.getState(state)
    return value?.active === true && 'query' in value
  })
}
