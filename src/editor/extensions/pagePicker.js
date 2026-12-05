import { Extension } from '@tiptap/core'
import { PluginKey } from '@tiptap/pm/state'
import Suggestion from '@tiptap/suggestion'
import { insertPageLink, linkAllowedAt, pagePickerItems } from '../pageLinks.js'
import { renderSuggestionMenu } from './suggestionMenu.js'

const MENU_GAP_PX = 6
// `[[` takes titles with spaces; `@` ends at a space, or Enter after a sentence that
// started with `@` would create a page instead of a new line.
const TRIGGERS = [
  { char: '[[', name: 'brackets', allowSpaces: true, key: new PluginKey('pagePickerBrackets') },
  { char: '@', name: 'at', allowSpaces: false, key: new PluginKey('pagePickerAt') },
]

// `[[` or `@` opens note autocomplete; picking inserts a wikilink, and "Create" makes a
// sub-page of this note (docs/03 §3).
// - `currentPath`: the open note's path.
// - `findNotes(query)`: resolves to `{ path, title }` notes; recent ones for an empty query.
// - `createPage(title)`: resolves to the new note's `{ path }`.
// - `onError(error)`: a search or create that failed.
export const PagePicker = Extension.create({
  name: 'pagePicker',

  addOptions() {
    return {
      currentPath: null,
      findNotes: async () => [],
      createPage: async () => null,
      onError: () => {},
    }
  },

  addProseMirrorPlugins() {
    const { currentPath, findNotes, createPage, onError } = this.options
    return TRIGGERS.map(({ char, name, allowSpaces, key }) =>
      Suggestion({
        editor: this.editor,
        pluginKey: key,
        char,
        allowSpaces,
        offset: { mainAxis: MENU_GAP_PX },
        allow: ({ state, range }) => linkAllowedAt(state.doc.resolve(range.from)),
        items: async ({ query }) => {
          try {
            return pagePickerItems(query, await findNotes(query), currentPath)
          } catch (error) {
            onError(error)
            return []
          }
        },
        command: async ({ editor, range, props }) => {
          if (props.kind === 'note') {
            insertPageLink(editor, range, props.path)
            return
          }
          // Creating takes a moment: link at the typed text only if nothing changed meanwhile.
          const doc = editor.state.doc
          try {
            const page = await createPage(props.name)
            const at = editor.state.doc === doc ? range : editor.state.selection
            insertPageLink(editor, { from: at.from, to: at.to }, page.path)
          } catch (error) {
            onError(error)
          }
        },
        render: renderSuggestionMenu({
          pluginKey: key,
          listboxId: `page-picker-options-${name}`,
          label: 'Link to note',
          emptyText: 'No matching notes',
        }),
      }),
    )
  },
})
