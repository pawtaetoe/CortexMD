import { useEditor } from '@tiptap/react'
import { useEffect } from 'react'
import { useStableCallback } from '../ui/useStableCallback.js'
import { BlockKeys } from '../editor/extensions/blockKeys.js'
import { EmbedView } from '../editor/extensions/embedView.js'
import { FileImport, setFileImporter } from '../editor/extensions/fileImport.js'
import { HeadingFolds } from '../editor/extensions/headingFolds.js'
import { createExtensions } from '../editor/extensions/index.js'
import { MathEditing } from '../editor/extensions/math.js'
import { PageLinks, setPageTitles } from '../editor/extensions/pageLinkView.js'
import { PagePicker } from '../editor/extensions/pagePicker.js'
import { ReadOnlyDocument } from '../editor/extensions/readOnlyDocument.js'
import { ReviewMarks } from '../editor/extensions/reviewMarks.js'
import { SlashMenu } from '../editor/extensions/slashMenu.js'
import { WebImageView } from '../editor/extensions/webImageView.js'
import { codec } from './codec.js'
import { embedOf, linkEmbeds } from './linkFiles.js'
import { hashFor } from './pageAddress.js'

// Pages whose title holds `query`, for the `[[` and `@` picker; every page for none.
export function findPages(tree, query) {
  const wanted = query.trim().toLowerCase()
  return [...tree.titles]
    .filter(([, title]) => !wanted || title.toLowerCase().includes(wanted))
    .map(([path, title]) => ({ path, title }))
}

// The app's editor for one page of the link: links to pages the link shows open them,
// everything else reads No access; a write link edits, with the slash menu, page links and
// uploads, and the others read.
// - `body`: the page's body Markdown as loaded.
// - `onOpen(path)`, `onThread(id)`: a page link or a comment's passage was clicked.
// - `onCreated({ path, title, parent })`: the page picker made a sub-page.
// - `onError(error)`: an upload or page create failed.
export function useLinkEditor({
  api,
  path,
  body,
  tree,
  writable,
  onOpen,
  onThread,
  onCreated,
  onError,
}) {
  // The picker reads the pages as they are now, not as the editor was made.
  const findNotes = useStableCallback(async (query) => findPages(tree, query))

  const editor = useEditor(
    {
      extensions: [
        ...createExtensions(),
        PageLinks.configure({
          titles: tree.titles,
          icons: tree.icons,
          from: path,
          hrefFor: hashFor,
          // Only an editable page asks for a new tab: elsewhere the browser opens the address.
          onOpen: (linked, _title, tab) =>
            tab ? window.open(hashFor(linked), '_blank', 'noopener') : onOpen(linked),
        }),
        EmbedView.configure(linkEmbeds(api)),
        WebImageView,
        ReviewMarks.configure({ onOpen: onThread }),
        ...(writable
          ? [
              SlashMenu,
              BlockKeys,
              HeadingFolds.configure({ folded: [] }),
              MathEditing,
              PagePicker.configure({
                currentPath: path,
                findNotes,
                createPage: async (title) => {
                  const pageTitle = title.trim() || 'Untitled'
                  const page = await api.createPage(path, pageTitle)
                  onCreated({ path: page.path, title: pageTitle, parent: path })
                  return page
                },
                openPage: (made) => onOpen(made),
                onError,
              }),
              FileImport.configure({ serialize: (doc) => codec.serialize(doc), onError }),
            ]
          : [ReadOnlyDocument]),
      ],
      content: codec.parse(body),
      editable: writable,
      editorProps: {
        attributes: { class: 'note-content', 'aria-label': 'Page text' },
        scrollThreshold: { top: 72, right: 0, bottom: 0, left: 0 },
        scrollMargin: { top: 72, right: 5, bottom: 5, left: 5 },
      },
    },
    [path, writable],
  )

  // Uploads land as new files the link can see; the save that follows carries the embed.
  useEffect(() => {
    if (!editor || !writable) return undefined
    setFileImporter(editor, async (bytes, name, spot) => {
      spot.line()
      const { embed } = await api.upload(path, bytes, name)
      spot.insert(embedOf(embed, name))
    })
    return () => setFileImporter(editor, null)
  }, [editor, writable, api, path])

  // A page made, binned or renamed elsewhere updates the links that show it.
  useEffect(() => {
    if (editor) setPageTitles(editor, tree.titles, tree.icons)
  }, [editor, tree])

  return editor
}
