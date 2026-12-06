import { Extension } from '@tiptap/core'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { REPLACED_DOCUMENT } from '../replaceDocument.js'

// A read-only note changes only when its file does (`replaceDocument`): any other change is
// dropped, so the screen always matches the file and nothing waits to be saved.
export const ReadOnlyDocument = Extension.create({
  name: 'readOnlyDocument',

  addProseMirrorPlugins() {
    return [
      new Plugin({
        key: new PluginKey('readOnlyDocument'),
        filterTransaction: (tr) => !tr.docChanged || Boolean(tr.getMeta(REPLACED_DOCUMENT)),
      }),
    ]
  },
})
