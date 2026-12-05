import { EditorContent, useEditor } from '@tiptap/react'
import { useEffect, useRef, useState } from 'react'
import { createExtensions } from '../editor/extensions/index.js'
import { SlashMenu } from '../editor/extensions/slashMenu.js'
import { MarkdownCodec } from '../editor/markdownCodec.js'
import { NoteSaver } from '../editor/noteSaver.js'
import { errorMessage, saveNote, setProperties } from '../vault.js'
import { PropertyBar } from './PropertyBar.jsx'

// Pause after the last keystroke before saving.
const SAVE_DELAY_MS = 800
const codec = new MarkdownCodec()

const STATUS_TEXT = {
  saving: 'Saving…',
  saved: 'Saved',
}

// Edits one note's properties and body; the review block is kept as loaded.
// `onTitleSaved` runs after a save that included a title change.
// `focus` ('title' | 'body', optional) puts the cursor there when the note opens.
export function NoteEditor({ path, title, initialNote, focus, onOpen, onTitleSaved }) {
  const [status, setStatus] = useState({ kind: 'saved' })
  const [saver, setSaver] = useState(null)
  const [properties, setLocalProperties] = useState(initialNote.properties)
  const titleInput = useRef(null)

  // Once per opened note, so a title input that remounts later never steals focus.
  useEffect(() => {
    if (focus === 'title') titleInput.current?.focus()
  }, [focus])

  const editor = useEditor({
    extensions: [...createExtensions(), SlashMenu],
    content: codec.parse(initialNote.body),
    autofocus: focus === 'body' ? 'start' : false,
    editorProps: {
      attributes: { class: 'note-content', 'aria-label': `${title}, note body` },
    },
  })

  useEffect(() => {
    if (!editor) return undefined
    const noteSaver = new NoteSaver({
      base: initialNote,
      save: (base, frontmatter, body) => saveNote(path, base, frontmatter, body),
      editFrontmatter: setProperties,
      currentBody: () => codec.serialize(editor.getJSON()),
      applyNote: (note) => {
        if (note.body !== undefined) {
          // Keep the cursor at the same position, clamped to the new text.
          const { from } = editor.state.selection
          editor.commands.setContent(codec.parse(note.body), { emitUpdate: false })
          editor.commands.setTextSelection(Math.min(from, editor.state.doc.content.size))
        }
        setLocalProperties(note.properties)
      },
      report: (next) => {
        if (next.kind === 'saved' && next.keys.includes('title')) onTitleSaved()
        setStatus(next)
      },
      delayMs: SAVE_DELAY_MS,
    })
    const onUpdate = () => noteSaver.schedule()
    editor.on('update', onUpdate)
    // The saver lives as long as this editor; state only feeds the property bar and retry.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setSaver(noteSaver)
    return () => {
      editor.off('update', onUpdate)
      // Leaving the note saves what was typed in the last pause.
      noteSaver.flush()
    }
  }, [editor, path, initialNote, onTitleSaved])

  const changeProperty = (key, value) => {
    setLocalProperties((current) => ({ ...current, [key]: value }))
    // An emptied title is removed, so the note falls back to its heading or file name.
    saver?.setProperty(key, key === 'title' && !value.trim() ? null : value)
  }

  return (
    <article className="mx-auto max-w-[45rem] px-6 pt-10 pb-24">
      <div className="flex h-6 justify-end">
        <SaveStatus status={status} onRetry={() => saver?.flush()} />
      </div>
      <PropertyBar
        properties={properties}
        fallbackTitle={title}
        titleRef={titleInput}
        onChange={changeProperty}
        onSubmitTitle={() => editor?.commands.focus('start')}
      />
      {(status.kind === 'conflict' || status.kind === 'deleted') && (
        <CopyNotice status={status} onOpen={onOpen} />
      )}
      <EditorContent editor={editor} />
    </article>
  )
}

function SaveStatus({ status, onRetry }) {
  if (status.kind === 'propertyRefused') {
    return (
      <span role="alert" className="shrink-0 text-sm text-amber-800 dark:text-amber-200">
        <span aria-hidden="true">⚠ </span>
        {errorMessage(status.error)}
      </span>
    )
  }
  if (status.kind === 'error') {
    return (
      <span
        role="alert"
        className="flex shrink-0 items-center gap-2 text-sm text-red-700 dark:text-red-300"
      >
        <span aria-hidden="true">⚠</span>
        Couldn’t save. {errorMessage(status.error)}
        <button
          type="button"
          onClick={onRetry}
          className="rounded-md px-2 py-0.5 font-medium transition-colors duration-[120ms] hover:bg-red-50 dark:hover:bg-red-950"
        >
          Retry
        </button>
      </span>
    )
  }
  const text = STATUS_TEXT[status.kind]
  return (
    <span aria-live="polite" className="shrink-0 text-sm text-stone-500 dark:text-stone-400">
      {text}
    </span>
  )
}

// A conflict or deletion kept the edits in a copy; this offers to open it.
function CopyNotice({ status, onOpen }) {
  const message =
    status.kind === 'conflict'
      ? 'This note changed elsewhere while you were typing, and the changes overlapped. Your version was kept as a copy, and this shows the note as it is now.'
      : 'This note was deleted elsewhere. What you typed was kept as a copy.'
  return (
    <div
      role="status"
      className="mb-6 flex items-start gap-3 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
    >
      <span aria-hidden="true">⚠</span>
      <p className="min-w-0 flex-1">{message}</p>
      <button
        type="button"
        onClick={() => onOpen({ path: status.copy, title: status.copy.split('/').pop() })}
        className="shrink-0 rounded-md px-2 py-0.5 font-medium transition-colors duration-[120ms] hover:bg-amber-100 dark:hover:bg-amber-900"
      >
        Open copy
      </button>
    </div>
  )
}
