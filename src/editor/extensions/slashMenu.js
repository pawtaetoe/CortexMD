import { Extension } from '@tiptap/core'
import { PluginKey } from '@tiptap/pm/state'
import Suggestion from '@tiptap/suggestion'
import { createElement } from 'react'
import { BlockIcon } from '../BlockIcon.jsx'
import {
  availableSlashItems,
  filterSlashItems,
  runSlashItem,
  slashAllowedAt,
} from '../slashCommands.js'
import { renderSuggestionMenu } from './suggestionMenu.js'

const MENU_GAP_PX = 6
const SLASH_MENU_KEY = new PluginKey('slashMenu')

// `/` opens the block picker (docs/03 §3); Esc closes it and leaves the typed text.
export const SlashMenu = Extension.create({
  name: 'slashMenu',

  addProseMirrorPlugins() {
    return [
      Suggestion({
        editor: this.editor,
        pluginKey: SLASH_MENU_KEY,
        char: '/',
        // At a block start or after a space only: in `km/h` or `and/or`, Enter must stay a
        // line break (docs/03 §3).
        offset: { mainAxis: MENU_GAP_PX },
        allow: ({ state, range }) => slashAllowedAt(state.doc.resolve(range.from)),
        items: ({ query, editor }) => filterSlashItems(query, availableSlashItems(editor)),
        command: ({ editor, range, props }) => runSlashItem(editor, range, props),
        render: renderSuggestionMenu({
          pluginKey: SLASH_MENU_KEY,
          listboxId: 'slash-menu-options',
          label: 'Insert block',
          emptyText: 'No matching blocks',
          icon: (item) => createElement(BlockIcon, { id: item.id }),
        }),
      }),
    ]
  },
})
