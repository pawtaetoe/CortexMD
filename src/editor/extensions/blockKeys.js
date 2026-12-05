import { Extension } from '@tiptap/core'
import { currentBlock, duplicateBlock, moveBlock } from '../blockCommands.js'

// Editor event asking for the block menu, with the block as its argument.
export const OPEN_BLOCK_MENU = 'openBlockMenu'

// Block shortcuts (docs/03 §3).
export const BlockKeys = Extension.create({
  name: 'blockKeys',

  addKeyboardShortcuts() {
    const withBlock = (action) => () => {
      const block = currentBlock(this.editor.state)
      return block ? action(block) : false
    }
    return {
      // Handled even at either end, so the browser never selects text instead.
      'Mod-Shift-ArrowUp': withBlock((block) => moveBlock(this.editor, block, -1) || true),
      'Mod-Shift-ArrowDown': withBlock((block) => moveBlock(this.editor, block, 1) || true),
      'Mod-d': withBlock((block) => duplicateBlock(this.editor, block)),
      'Mod-/': withBlock((block) => {
        this.editor.emit(OPEN_BLOCK_MENU, block)
        return true
      }),
    }
  },
})
