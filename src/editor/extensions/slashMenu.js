import { Extension } from '@tiptap/core'
import { PluginKey } from '@tiptap/pm/state'
import { ReactRenderer } from '@tiptap/react'
import Suggestion, { exitSuggestion } from '@tiptap/suggestion'
import { SlashMenu as SlashMenuList } from '../../components/SlashMenu.jsx'
import {
  availableSlashItems,
  filterSlashItems,
  runSlashItem,
  slashAllowedAt,
} from '../slashCommands.js'

const MENU_GAP_PX = 6
const LISTBOX_ID = 'slash-menu-options'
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
        render: renderMenu,
      }),
    ]
  },
})

// The editor is a combobox while the menu is open, so screen readers follow the
// highlighted option while focus stays in the text.
const COMBOBOX_ATTRIBUTES = ['aria-expanded', 'aria-controls', 'aria-autocomplete', 'aria-haspopup']

function renderMenu() {
  let renderer = null
  let unmount = null
  let editorDom = null
  let closeOnBlur = null

  const props = ({ items, command }) => ({
    items,
    onPick: command,
    listboxId: LISTBOX_ID,
    onActiveChange: (optionId) => {
      if (!editorDom) return
      if (optionId) editorDom.setAttribute('aria-activedescendant', optionId)
      else editorDom.removeAttribute('aria-activedescendant')
    },
  })

  // Expanded only while there is a list to point at; no matches renders none.
  const describe = (items) => {
    if (!editorDom) return
    editorDom.setAttribute('aria-expanded', String(items.length > 0))
    if (items.length > 0) editorDom.setAttribute('aria-controls', LISTBOX_ID)
    else editorDom.removeAttribute('aria-controls')
  }

  return {
    onStart(start) {
      const { editor } = start
      editorDom = editor.view.dom
      editorDom.setAttribute('role', 'combobox')
      editorDom.setAttribute('aria-autocomplete', 'list')
      editorDom.setAttribute('aria-haspopup', 'listbox')
      describe(start.items)
      // Tabbing away leaves no way to reach the menu, so close it.
      closeOnBlur = () => exitSuggestion(editor.view, SLASH_MENU_KEY)
      editor.on('blur', closeOnBlur)
      renderer = new ReactRenderer(SlashMenuList, { props: props(start), editor })
      const layer = renderer.element
      layer.style.zIndex = '50'
      layer.style.visibility = 'hidden'
      unmount = start.mount(layer, {
        onPosition: ({ x, y, placement, strategy }) => {
          Object.assign(layer.style, {
            position: strategy,
            left: `${x}px`,
            top: `${y}px`,
            visibility: 'visible',
          })
          // The menu grows from the caret's corner: above or below, start- or end-aligned.
          const vertical = placement.startsWith('bottom') ? 'top' : 'bottom'
          const horizontal = placement.endsWith('-end') ? 'right' : 'left'
          layer.style.setProperty('--menu-origin', `${vertical} ${horizontal}`)
        },
      })
    },
    onUpdate(update) {
      renderer?.updateProps(props(update))
      describe(update.items)
    },
    onKeyDown({ event }) {
      if (event.key === 'Escape') return false
      return renderer?.ref?.onKeyDown(event) ?? false
    },
    onExit({ editor }) {
      if (closeOnBlur) editor.off('blur', closeOnBlur)
      closeOnBlur = null
      unmount?.()
      renderer?.destroy()
      if (editorDom) {
        for (const name of [...COMBOBOX_ATTRIBUTES, 'aria-activedescendant']) {
          editorDom.removeAttribute(name)
        }
        // Tiptap's own role for the editor.
        editorDom.setAttribute('role', 'textbox')
      }
      renderer = null
      unmount = null
      editorDom = null
    },
  }
}
