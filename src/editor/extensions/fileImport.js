import { Extension } from '@tiptap/core'
import { Plugin } from '@tiptap/pm/state'
import { Mapping } from '@tiptap/pm/transform'

// Largest file the vault takes (MAX_ATTACHMENT_BYTES in vault-core).
export const MAX_FILE_BYTES = 100 * 1024 * 1024

// Files pasted, dropped or picked with `/file` become embeds after the block they land
// in (docs/03 §3). The vault writes the file and the embed line in one commit; the editor
// then shows the same block, so its text and the file agree.
// - `serialize(docJson)`: the body Markdown, as the saver writes it.
// - `onError(error)`: shows `{ message }`.
// The writer is set once the note's saver exists, with `setFileImporter`.
export const FileImport = Extension.create({
  name: 'fileImport',

  addOptions() {
    return { serialize: null, onError: () => {} }
  },

  addStorage() {
    return { importFile: null }
  },

  addCommands() {
    return {
      // Opens the system file picker; chosen files go after the caret's block.
      chooseFiles:
        () =>
        ({ editor, dispatch }) => {
          if (dispatch) {
            pickFiles((files) =>
              importFiles(editor, this.options, files, editor.state.selection.from, true),
            )
          }
          return true
        },
    }
  },

  addProseMirrorPlugins() {
    const { editor, options } = this
    return [
      new Plugin({
        props: {
          handlePaste: (view, event) => {
            const files = [...(event.clipboardData?.files ?? [])]
            if (files.length === 0) return false
            importFiles(editor, options, files, view.state.selection.from, false)
            return true
          },
          handleDrop: (view, event, _slice, moved) => {
            const files = [...(event.dataTransfer?.files ?? [])]
            if (moved || files.length === 0) return false
            event.preventDefault()
            const at = view.posAtCoords({ left: event.clientX, top: event.clientY })
            importFiles(editor, options, files, at?.pos ?? view.state.selection.from, true)
            return true
          },
        },
      }),
    ]
  },
})

// Where an embed for the block at `pos` goes: `boundary`, the position after that top-level
// block, and `line`, the body line the vault inserts before (null appends).
export function importSpot(doc, pos, serialize) {
  const index = doc.resolve(Math.min(Math.max(pos, 0), doc.content.size)).index(0)
  const count = Math.min(index + 1, doc.childCount)
  let boundary = 0
  for (let i = 0; i < count; i += 1) boundary += doc.child(i).nodeSize
  if (count >= doc.childCount) return { boundary, line: null }
  const blocks = doc.toJSON().content
  const before = serialize({ type: 'doc', content: blocks.slice(0, count) })
  // Blocks that serialize differently together than apart: append, which always matches.
  if (!serialize({ type: 'doc', content: blocks }).startsWith(before)) {
    return { boundary: doc.content.size, line: null }
  }
  // The line after the blank one that separates the blocks.
  return { boundary, line: before.split('\n').length }
}

// Sets how files are stored, `null` while the note cannot take them:
// `importFile(bytes, name, spot)` calls `spot.line()` once as its write starts and
// `spot.insert({ src, name })` once it lands. `name` is null for a pasted image.
export function setFileImporter(editor, importFile) {
  editor.storage.fileImport.importFile = importFile
}

// Imports `files` one after another, each after the one before.
async function importFiles(editor, { serialize, onError }, files, pos, named) {
  let next = pos
  for (const file of files) {
    const { importFile } = editor.storage.fileImport
    if (!importFile) {
      onError({ message: 'This note can’t take files right now. Try again in a moment.' })
      return
    }
    if (file.size > MAX_FILE_BYTES) {
      onError({ message: `${file.name} is over 100 MB, the largest file a note can hold.` })
      continue
    }
    const mapping = new Mapping()
    const track = ({ transaction }) => mapping.appendMapping(transaction.mapping)
    let boundary = null
    const spot = {
      line: () => {
        const place = importSpot(editor.state.doc, next, serialize)
        boundary = place.boundary
        editor.on('transaction', track)
        return place.line
      },
      insert: ({ src, name }) => {
        const at = mapping.map(boundary)
        const node = editor.schema.nodes.fileEmbed.create({ src, name })
        editor.view.dispatch(editor.state.tr.insert(at, node))
        // The next file goes after this embed.
        next = at
      },
    }
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      await importFile(bytes, named ? file.name : null, spot)
    } catch (error) {
      onError(error)
    } finally {
      editor.off('transaction', track)
    }
  }
}

// A one-off hidden file input; `onPick` gets the chosen files.
function pickFiles(onPick) {
  const input = document.createElement('input')
  input.type = 'file'
  input.multiple = true
  input.addEventListener('change', () => onPick([...input.files]), { once: true })
  input.click()
}
