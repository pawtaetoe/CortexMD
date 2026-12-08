import { EditorContent, useEditor } from '@tiptap/react'
import { memo, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import { createGitHubIssue } from '../../github/github.js'
import { ISSUE_CHIPS } from '../../github/issueChip.js'
import { transferBlocks } from '../blockTransfer.js'
import { clickBelow } from '../clickBelow.js'
import { BlockKeys } from '../extensions/blockKeys.js'
import { BlockMotion } from '../extensions/blockMotion.js'
import { createExtensions } from '../extensions/index.js'
import { EmbedView } from '../extensions/embedView.js'
import { FileImport, setFileImporter } from '../extensions/fileImport.js'
import { FOLDS_CHANGED, HeadingFolds } from '../extensions/headingFolds.js'
import { LinkFlash, isLinkJump, showLink } from '../extensions/linkJump.js'
import { MathEditing } from '../extensions/math.js'
import { PageLinks, setPageTitles } from '../extensions/pageLinkView.js'
import { PagePicker } from '../extensions/pagePicker.js'
import { ReviewMarks, reviewOrder, setReviewKinds, showReview } from '../extensions/reviewMarks.js'
import { ReadOnlyDocument } from '../extensions/readOnlyDocument.js'
import { SlashMenu } from '../extensions/slashMenu.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { NoteSaver, UNSAVED_EDITS } from '../noteSaver.js'
import { replaceDocument } from '../replaceDocument.js'
import { orderCards } from '../../review/cards.js'
import { ReviewDrawer } from '../../review/ReviewDrawer.jsx'
import { FlipGroup } from '../../ui/FlipGroup.jsx'
import { refocus } from '../../ui/refocus.js'
import { attachmentOf } from '../../vault/sides.js'
import {
  acceptReview,
  compareNotes,
  compareVersion,
  createSubPage,
  describeAttachment,
  dismissReview,
  errorMessage,
  importAttachment,
  keepCopy,
  keepTheirs,
  listNotes,
  moveBlocks,
  noteHistory,
  openAttachment,
  readNote,
  replyReview,
  restoreVersion,
  saveNote,
  searchNotes,
  setCover,
  setProperties,
  subPagePath,
} from '../../vault/vault.js'
import { coverFileProblem } from './coverImage.js'
import { BlockHandle } from './BlockHandle.jsx'
import { Breadcrumbs } from '../../sidebar/Breadcrumbs.jsx'
import { PageBarMenu } from '../../sidebar/pageBarMenu.js'
import { editingText } from '../../spaces/useSpaces.js'
import { ConflictCompare } from '../../panels/ConflictCompare.jsx'
import { TableControls } from './TableControls.jsx'
import { FormattingToolbar } from './FormattingToolbar.jsx'
import { HistoryPanel } from '../../panels/HistoryPanel.jsx'
import { LinkedFrom } from './LinkedFrom.jsx'
import { MathEditor } from './MathEditor.jsx'
import { PageCover } from './PageCover.jsx'
import {
  PROPERTY_FIELDS,
  PropertyBar,
  menuProperties,
  missingProperties,
  noteTypeOf,
  presentProperties,
} from './PropertyBar.jsx'
import { PropertyPicker } from './PropertyMenu.jsx'

// Pause after the last keystroke before saving.
const SAVE_DELAY_MS = 800
const FOLDS_DELAY_MS = 500
const codec = new MarkdownCodec()
const NO_MOVES = []

const STATUS_TEXT = {
  saving: 'Saving…',
  saved: 'Saved',
  restored: 'Restored',
}

// The quiet buttons at the top right of the page.
const headerButton =
  'shrink-0 rounded-md px-2 py-0.5 text-sm text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100'

// The copy notices, and their buttons.
const noticeBox =
  'mb-6 flex items-start gap-3 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100'
const noticeButton =
  'shrink-0 rounded-md px-2 py-0.5 font-medium transition-colors duration-[120ms] hover:bg-amber-100 focus-visible:outline-2 focus-visible:outline-amber-600 dark:hover:bg-amber-900'

const NO_REPOS = []

const UNSAVED_BEFORE_RESTORE = {
  message:
    'Your latest changes couldn’t be saved, so nothing was restored. Try again once they save.',
}

// Edits one note's properties and body; the review block is kept as loaded, its comments
// shown as cards in the review drawer.
// - `onTitleSaved()`: after a save that changed the title or icon, or a restore.
// - `focus` ('title' | 'rename' | 'body' | `{ link, snippet }`, optional): puts the cursor
//   there when the note opens; 'rename' selects the title. `{ link, snippet }` lands on the
//   first link to note `link`, briefly glowing, and does so again for each new one.
// - `historyOpen`, `onHistoryOpenChange(open)`: whether the history panel shows.
// - `onNoteCreated()`: after the page picker made a new sub-page, or blocks moved out to a
//   page.
// - `onCopyBinned(copy)`: after Compare kept one version and moved the conflict copy to the Bin;
//   the note's title or icon may have changed too.
// - `titles`, `icons`: every note's path to its title and to its icon, for page links; a new
//   `titles` also reloads the Linked from list.
// - `saverRef`: receives `{ saver, retarget(path) }`, so a page move can hold the note's
//   saves and send later ones to the page's new path.
// - `onPageMenu(button)`: opens the page's ⋯ menu, which shows it pressed while `PageBarMenu`
//   is `path`.
// - `outsideChanges`: counts changes other apps made to the note, so its history reloads.
// - `pageRef`: receives, for the ⋯ menu, `{ missing(), add(key), menu(), pick(key, trigger) }`:
//   the optional properties the page doesn't show (`{ key, label }`), and showing one,
//   focused; the page's type and menu properties (`{ type, properties }`, null if its
//   frontmatter can't be read), and picking one's value in a list by `trigger`.
// - `folds`: keys of the headings folded when the note opens; `onFoldsChange(keys)` after
//   they change. `foldsRef` receives `flush()`, passing on a pending change at once, so a
//   page move or Bin takes it along.
// - `root`: the open vault's folder, for the Linked from list.
// - `readOnly`: the vault is in a newer format, so the note can be read but not edited.
// - `labelSides`: Linked from entries say whether their page is on Server or Local.
// - `compareRequest` (`{ copy }`, optional): opens Compare with the conflict copy at `copy`;
//   each new request opens it again.
// - `copyOf` (`{ original }`, optional): the note is a conflict copy of the note at `original`
//   (null once gone), so a notice says so; `onCompareCopy()` compares the two from it.
// - `viewSwitch` (optional): the Document / Table / Kanban strip, in the page bar.
// - `onOpenIssue(issue)` (optional, stable): opens a GitHub issue, `owner/repo#12`, from its
//   chip.
// - `issueRepos`: the mirrored GitHub repositories a to-do may become an issue in.
// - `editors` (optional): the other members of the page's space editing it now
//   (`[{ user, name }]`), named in the page bar (docs/06 §8).
// Memoized: it renders again only when a prop changes, not with every window update.
export const NoteEditor = memo(function NoteEditor({
  path,
  title,
  initialNote,
  focus,
  historyOpen,
  onHistoryOpenChange,
  onOpen,
  onTitleSaved,
  onNoteCreated,
  onCopyBinned,
  titles,
  icons,
  saverRef,
  onPageMenu,
  outsideChanges,
  pageRef,
  folds = [],
  onFoldsChange,
  foldsRef,
  root,
  readOnly = false,
  labelSides = false,
  compareRequest,
  copyOf,
  onCompareCopy,
  viewSwitch = null,
  onOpenIssue,
  issueRepos = NO_REPOS,
  editors = null,
}) {
  // Turn into issue on a to-do, while some repository is mirrored.
  const issues = useMemo(
    () =>
      issueRepos.length
        ? {
            repos: issueRepos,
            create: async (repo, issueTitle) => (await createGitHubIssue(repo, issueTitle)).target,
          }
        : null,
    [issueRepos],
  )
  const [status, setStatus] = useState({ kind: 'saved' })
  const [saver, setSaver] = useState(null)
  const [properties, setLocalProperties] = useState(initialNote.properties)
  // The review block's open comments, and the one whose card shows (null: drawer closed).
  const [reviews, setReviews] = useState(initialNote.reviews ?? [])
  const [reviewShown, setReviewShown] = useState(null)
  const titleInput = useRef(null)
  // Where saves go; a page move points it at the new path before the editor reopens there.
  const savePath = useRef(path)

  // Once per opened note, so a title input that remounts later never steals focus. For
  // 'rename' the title is selected, so typing replaces it.
  useEffect(() => {
    if (focus !== 'title' && focus !== 'rename') return
    titleInput.current?.focus()
    if (focus === 'rename') titleInput.current?.select()
  }, [focus])

  const editor = useEditor({
    extensions: [
      ...createExtensions(),
      SlashMenu,
      BlockKeys,
      HeadingFolds.configure({ folded: folds }),
      BlockMotion,
      MathEditing,
      LinkFlash,
      PagePicker.configure({
        currentPath: path,
        findNotes: (query) => (query.trim() ? searchNotes(query) : listNotes()),
        createPage: async (pageTitle) => {
          const page = await createSubPage(path, pageTitle)
          onNoteCreated()
          return page
        },
        // A page made from the slash menu opens to be named.
        openPage: (pagePath) => onOpen({ path: pagePath, title: 'Untitled' }, 'title'),
        onError: (error) => setStatus({ kind: 'actionFailed', error }),
      }),
      FileImport.configure({
        serialize: (doc) => codec.serialize(doc),
        onError: (error) => setStatus({ kind: 'actionFailed', error }),
      }),
      EmbedView.configure({
        describe: (src) => describeAttachment(attachmentOf(path, src)),
        open: (src) =>
          openAttachment(attachmentOf(path, src)).catch((error) =>
            setStatus({ kind: 'actionFailed', error }),
          ),
      }),
      PageLinks.configure({
        titles,
        icons,
        from: path,
        onOpen: (linked, linkedTitle, tab) =>
          onOpen({ path: linked, title: linkedTitle, tab }, 'body'),
        onIssue: (issue) => onOpenIssue?.(issue),
        issues: ISSUE_CHIPS,
      }),
      // A state setter, so the options read once stay current.
      ReviewMarks.configure({ onOpen: setReviewShown }),
      ...(readOnly ? [ReadOnlyDocument] : []),
    ],
    content: codec.parse(initialNote.body),
    editable: !readOnly,
    autofocus: focus === 'body' ? 'start' : false,
    editorProps: {
      attributes: { class: 'note-content', 'aria-label': `${title}, note body` },
      // The caret stays clear of the pinned page bar (h-11, 44 px).
      scrollThreshold: { top: 52, right: 0, bottom: 0, left: 0 },
      scrollMargin: { top: 52, right: 5, bottom: 5, left: 5 },
    },
  })

  // A jump from Linked from lands on the link, the note open or not.
  useEffect(() => {
    if (editor && isLinkJump(focus)) showLink(editor, focus)
  }, [editor, focus])

  // Passed on after a pause, as typing in a folded heading changes its key at each keystroke;
  // leaving the note passes on what is pending.
  useEffect(() => {
    if (!editor || !onFoldsChange) return undefined
    let pending = null
    let timer
    const flush = () => {
      clearTimeout(timer)
      if (pending) onFoldsChange(pending)
      pending = null
    }
    const changed = (keys) => {
      pending = keys
      clearTimeout(timer)
      timer = setTimeout(flush, FOLDS_DELAY_MS)
    }
    editor.on(FOLDS_CHANGED, changed)
    if (foldsRef) foldsRef.current = flush
    return () => {
      editor.off(FOLDS_CHANGED, changed)
      if (foldsRef?.current === flush) foldsRef.current = null
      flush()
    }
  }, [editor, onFoldsChange, foldsRef])

  // Renamed, created or deleted pages, and new icons, update the links that show them.
  useEffect(() => {
    if (editor) setPageTitles(editor, titles, icons)
  }, [editor, titles, icons])

  useEffect(() => {
    if (!editor) return undefined
    const noteSaver = new NoteSaver({
      base: initialNote,
      save: (base, frontmatter, body) => saveNote(savePath.current, base, frontmatter, body),
      editFrontmatter: (frontmatter, edits) => setProperties(savePath.current, frontmatter, edits),
      currentBody: () => codec.serialize(editor.getJSON()),
      applyNote: (note) => {
        if (note.body !== undefined) replaceDocument(editor, codec.parse(note.body))
        setLocalProperties(note.properties)
        setReviews(note.reviews ?? [])
      },
      report: (next) => {
        // A save takes in the review block as written, an agent's comments included.
        setReviews(noteSaver.base.reviews ?? [])
        const listed = next.keys?.some((key) => key === 'title' || key === 'icon')
        if (next.kind === 'saved' && listed) onTitleSaved()
        setStatus(next)
      },
      delayMs: SAVE_DELAY_MS,
    })
    const onUpdate = () => noteSaver.schedule()
    editor.on('update', onUpdate)
    // The saver lives as long as this editor; state only feeds the property bar and retry.
    setSaver(noteSaver)
    const handle = {
      saver: noteSaver,
      path: () => savePath.current,
      retarget: (moved) => {
        savePath.current = moved
      },
    }
    if (saverRef) saverRef.current = handle
    // A file lands in one vault commit with its embed, with saves held meanwhile.
    setFileImporter(editor, (bytes, name, spot) =>
      noteSaver.exclusive(async (base) => {
        const imported = await importAttachment(
          savePath.current,
          base.rev,
          bytes,
          name,
          spot.line(),
        )
        spot.insert(imported)
        return imported.note
      }),
    )
    return () => {
      editor.off('update', onUpdate)
      setFileImporter(editor, null)
      if (saverRef?.current === handle) saverRef.current = null
      // Leaving the note saves what was typed in the last pause, once: a retry later could
      // land in another vault or race the note's next editor.
      noteSaver.leave()
    }
  }, [editor, path, initialNote, onTitleSaved, saverRef])

  // History compares with the file, so pending edits are saved first.
  const loadHistory = useCallback(async () => {
    await saver?.flush()
    return noteHistory(path)
  }, [saver, path])

  const compare = useCallback((hash) => compareVersion(path, hash), [path])

  // Turn into page and Move to…: one vault commit with saves held meanwhile.
  const transfer = useCallback(
    async (range, to) => {
      const target = await transferBlocks(editor, codec, range, to, {
        exclusive: (write) => saver.exclusive(write),
        subPagePath: (pageTitle) => subPagePath(path, pageTitle),
        moveBlocks: (base, body, blocks, where) => moveBlocks(path, base, body, blocks, where),
      })
      // A new page joins the sidebar; links moved to another page show in Linked from.
      onNoteCreated()
      return target
    },
    [editor, saver, path, onNoteCreated],
  )
  // Where the keyboard goes when the Linked from list leaves from under it.
  const focusTextEnd = useCallback(() => editor?.commands.focus('end'), [editor])
  // The text, made again only when what it takes changes, so a save's status or a sheet
  // opening leaves it be. Read-only, the block handle and table controls, which edit, stay
  // away.
  const body = useMemo(
    () =>
      readOnly ? (
        <EditorContent editor={editor} />
      ) : (
        <BlockHandle
          editor={editor}
          codec={codec}
          transfer={saver ? transfer : null}
          notePath={path}
          onError={(error) => setStatus({ kind: 'actionFailed', error })}
          issues={issues}
        >
          <TableControls editor={editor}>
            <EditorContent editor={editor} />
          </TableControls>
        </BlockHandle>
      ),
    [readOnly, editor, saver, transfer, path, issues],
  )

  // Someone else wrote the file since it loaded: show their text, so a retry can work.
  const showLatestIfStale = async (error) => {
    if (error?.code !== 'STALE_REV' || saver.hasUnsaved) return
    const fresh = await readNote(path).catch(() => null)
    if (fresh && fresh.rev !== saver.base.rev) saver.replaceWith(fresh)
  }

  const restore = async (version) => {
    await saver.flush()
    if (saver.hasUnsaved) throw UNSAVED_BEFORE_RESTORE
    let note
    try {
      note = await restoreVersion(path, saver.base, version.hash)
    } catch (error) {
      await showLatestIfStale(error)
      throw error
    }
    saver.replaceWith(note)
    // A notice about edits kept in a copy stays until read.
    setStatus((current) => (current.copy ? current : { kind: 'restored' }))
    onHistoryOpenChange(false)
    onTitleSaved()
    editor.commands.focus('start')
  }

  // The conflict copy Compare shows beside the note, and both as compared, so keeping one
  // changes nothing if either moved on since.
  const [comparing, setComparing] = useState(compareRequest?.copy ?? null)
  // Set during render, so the sheet shows in the same frame as the request.
  const [askedCompare, setAskedCompare] = useState(compareRequest)
  if (compareRequest !== askedCompare) {
    setAskedCompare(compareRequest)
    if (compareRequest) setComparing(compareRequest.copy)
  }
  const compared = useRef(null)
  const compareCopy = useCallback(async () => {
    // Compares with the file, so pending edits are saved first.
    await saver.flush()
    compared.current = { note: saver.base, copy: await readNote(comparing) }
    return compareNotes(path, comparing)
  }, [saver, path, comparing])

  const keepVersion = async (side) => {
    const copy = comparing
    await saver.flush()
    if (saver.hasUnsaved) throw UNSAVED_EDITS
    const { note, copy: copyBase } = compared.current
    try {
      if (side === 'theirs') await keepTheirs(path, note, copy, copyBase)
      else saver.replaceWith(await keepCopy(path, note, copy, copyBase))
    } catch (error) {
      await showLatestIfStale(error)
      throw error
    }
    setStatus((current) => (current.copy === copy ? { kind: 'saved' } : current))
    setComparing(null)
    onCopyBinned(copy)
    editor.commands.focus('start')
  }

  // Each passage's tint and icon follow its card; the shown one is outlined and selected.
  useEffect(() => {
    if (editor) setReviewKinds(editor, reviews)
  }, [editor, reviews])
  useEffect(() => {
    if (editor) showReview(editor, reviewShown)
  }, [editor, reviewShown])

  // In page order, read when the drawer renders.
  const reviewCards = editor ? orderCards(reviews, reviewOrder(editor.state.doc)) : reviews
  const shownReview = reviewCards.find((card) => card.id === reviewShown)

  // The count on the page bar's comments button, kept while it fades out after the last
  // comment goes; 0 once it has.
  const [badge, setBadge] = useState(reviews.length)
  if (reviews.length > 0 && badge !== reviews.length) setBadge(reviews.length)
  const badgeLeaving = reviews.length === 0 && badge > 0

  // Back to the text with a caret at the passage's start, not the passage still selected.
  const closeReview = () => {
    setReviewShown(null)
    editor.chain().focus().setTextSelection(editor.state.selection.from).run()
  }

  // Accept, dismiss or reply on comment `id` as one write from the saved note; a resolved
  // comment's card gives way to the next, or the drawer closes after the last.
  const answerReview = async (id, write, resolves) => {
    await saver.flush()
    if (saver.hasUnsaved) throw UNSAVED_EDITS
    let note
    try {
      note = await write(path, saver.base.rev, id)
    } catch (error) {
      await showLatestIfStale(error)
      throw error
    }
    const at = reviewCards.findIndex((card) => card.id === id)
    const rest = reviewCards.filter((card) => card.id !== id)
    saver.replaceWith(note)
    if (!resolves) return
    const next = rest[Math.min(at, rest.length - 1)]
    if (next) setReviewShown(next.id)
    else closeReview()
  }

  // Optional properties showing: those the note has had while open, and those added; one
  // emptied stays, so its field doesn't vanish under the cursor.
  const [shownProperties, setShownProperties] = useState(() => presentProperties(properties))
  const newlyPresent = presentProperties(properties).filter((key) => !shownProperties.includes(key))
  if (newlyPresent.length) setShownProperties([...shownProperties, ...newlyPresent])
  // The menu property being picked from the ⋯ menu: `{ key, trigger }`, or null.
  const [picking, setPicking] = useState(null)
  const picked = picking && menuProperties(properties).find(({ key }) => key === picking.key)
  // The page's ⋯ menu adds the rest, and sets the menu properties.
  useEffect(() => {
    if (!pageRef) return undefined
    const handle = {
      missing: () => missingProperties(properties, shownProperties),
      add: (key) => {
        setShownProperties((current) => (current.includes(key) ? current : [...current, key]))
        requestAnimationFrame(() => document.querySelector(PROPERTY_FIELDS[key])?.focus())
      },
      menu: () =>
        properties && { type: noteTypeOf(properties), properties: menuProperties(properties) },
      pick: (key, trigger) => setPicking({ key, trigger }),
    }
    pageRef.current = handle
    return () => {
      if (pageRef.current === handle) pageRef.current = null
    }
  }, [pageRef, properties, shownProperties])

  const changeProperty = (key, value) => {
    setLocalProperties((current) => ({ ...current, [key]: value }))
    // An emptied title is removed, so the note falls back to its heading or file name.
    saver?.setProperty(key, key === 'title' && !value.trim() ? null : value)
  }

  // A picked image becomes the cover in one vault commit, with saves held meanwhile.
  const [coverBusy, setCoverBusy] = useState(false)
  // A cover added while the note is open grows in; one it opened with is just there.
  const [coverAdded, setCoverAdded] = useState(false)
  // Read out after a cover change, as the controls that started it go away.
  const [coverNews, setCoverNews] = useState('')
  const addCoverButton = useRef(null)
  const changeCoverButton = useRef(null)
  const chooseCover = async (file) => {
    const problem = coverFileProblem(file)
    if (problem) {
      setStatus({ kind: 'actionFailed', error: { message: problem } })
      return
    }
    const hadCover = properties?.cover != null
    setCoverBusy(true)
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      const note = await saver.exclusive(
        async (base) => (await setCover(path, base.rev, bytes, file.name)).note,
      )
      // Only the cover: other properties typed meanwhile are still waiting to save.
      setLocalProperties((current) => current && { ...current, cover: note.properties?.cover })
      setCoverNews(hadCover ? 'Cover changed' : 'Cover added')
      if (!hadCover) {
        setCoverAdded(true)
        // Add cover is gone; the keyboard moves to the new banner's Change cover.
        refocus(() => changeCoverButton.current?.focus())
      }
    } catch (error) {
      setStatus({ kind: 'actionFailed', error })
    } finally {
      setCoverBusy(false)
    }
  }
  // The removal is saved at once, so leaving the note while the banner folds still keeps it.
  const removeCover = () => saver?.setProperty('cover', null)
  const coverGone = () => {
    setLocalProperties((current) => current && { ...current, cover: null })
    setCoverNews('Cover removed')
    refocus(() => addCoverButton.current?.focus())
  }
  const cover = properties?.cover
  const coverChooser = saver && !readOnly ? chooseCover : null
  // As typed, before the save reaches the notes list.
  const shownTitle =
    typeof properties?.title === 'string' && properties.title.trim() ? properties.title : title

  return (
    <>
      {/* Pinned to the window's top, whatever the note's width: the page's trail on the
          left, its actions on the right. What sits left of the comments button slides
          aside as it comes and goes. */}
      <FlipGroup
        watch={[badge > 0]}
        moves={NO_MOVES}
        settled
        className="sticky top-0 z-10 flex h-11 items-center gap-3 bg-white px-3 dark:bg-stone-950"
      >
        <Breadcrumbs path={path} title={shownTitle} titles={titles} onOpen={onOpen} />
        {viewSwitch && (
          <span data-flip="views" className="flex shrink-0">
            {viewSwitch}
          </span>
        )}
        {/* Others editing it now, fading in and out as they come and go. */}
        {editors?.length > 0 && (
          <span
            role="status"
            data-flip="editors"
            className="fade-enter ml-auto flex min-w-0 items-center gap-1.5 text-sm text-stone-600 dark:text-stone-300"
          >
            <span
              aria-hidden="true"
              className="size-2 shrink-0 rounded-full bg-emerald-500 dark:bg-emerald-400"
            />
            <span className="truncate">{editingText(editors)}</span>
          </span>
        )}
        {/* The view switch stays by the breadcrumbs, the actions keep to the right. */}
        <span
          data-flip="status"
          className={`${editors?.length > 0 ? '' : 'ml-auto'} flex shrink-0`}
        >
          <SaveStatus status={status} onRetry={() => saver?.flush()} />
        </span>
        {/* Only while the page has open comments; it opens the drawer on the first. */}
        {badge > 0 && (
          <button
            type="button"
            data-flip="review"
            inert={badgeLeaving}
            aria-hidden={badgeLeaving || undefined}
            aria-label={`${badge} open ${badge === 1 ? 'comment' : 'comments'}`}
            // No tooltip once the drawer it opens covers it.
            title={shownReview ? undefined : 'Show review comments'}
            onClick={() => setReviewShown(reviewCards[0].id)}
            onAnimationEnd={() => badgeLeaving && setBadge(0)}
            className={`${headerButton} tabular-nums ${badgeLeaving ? 'fade-leave' : ''}`}
          >
            <span aria-hidden="true">💬 {badge}</span>
          </button>
        )}
        {/* A read-only vault keeps no history to show. */}
        {!readOnly && (
          <button type="button" onClick={() => onHistoryOpenChange(true)} className={headerButton}>
            History
          </button>
        )}
        <PageOptionsButton path={path} onPageMenu={onPageMenu} />
      </FlipGroup>
      {cover != null && (
        <PageCover
          cover={cover}
          page={path}
          busy={coverBusy}
          appear={coverAdded}
          changeRef={changeCoverButton}
          onChoose={coverChooser}
          onRemove={removeCover}
          onGone={coverGone}
          readOnly={readOnly}
        />
      )}
      {/* Fills the pane below the note: a press on it or the article's own space, under
          the text, starts a new line there. */}
      <div
        className="flex-1"
        onMouseDown={(event) => {
          const { target, currentTarget } = event
          const blank = target === currentTarget || target.parentNode === currentTarget
          if (blank && editor) clickBelow(editor.view, event)
        }}
      >
        <article
          // At least 1.5rem left of it, so a heading's handle and fold caret stay in the pane.
          className={`mr-auto ml-[max(1.5rem,(100%_-_var(--note-width))/2)] max-w-(--note-width) px-6 pb-24 ${cover != null ? 'pt-8' : 'pt-5'}`}
        >
          <p role="status" className="sr-only">
            {coverNews}
          </p>
          <PropertyBar
            properties={properties}
            shown={shownProperties}
            fallbackTitle={title}
            titleRef={titleInput}
            onChange={changeProperty}
            onSubmitTitle={() => editor?.commands.focus('start')}
            onAddCover={coverChooser}
            coverBusy={coverBusy}
            addCoverRef={addCoverButton}
            readOnly={readOnly}
          />
          {(status.kind === 'conflict' || status.kind === 'deleted') && (
            <CopyNotice
              status={status}
              onOpen={onOpen}
              onCompare={saver && !readOnly ? () => setComparing(status.copy) : null}
            />
          )}
          {copyOf && (
            <CopyOfNotice
              title={copyOf.original && (titles.get(copyOf.original) ?? 'Untitled')}
              onCompare={copyOf.original && saver && !readOnly ? onCompareCopy : null}
            />
          )}
          {body}
          <LinkedFrom
            root={root}
            path={path}
            titles={titles}
            labelSides={labelSides}
            onOpen={onOpen}
            onLeave={focusTextEnd}
          />
          <FormattingToolbar editor={editor} />
          <MathEditor editor={editor} />
          {historyOpen && saver && (
            <HistoryPanel
              title={shownTitle}
              loadHistory={loadHistory}
              compare={compare}
              restore={restore}
              changes={outsideChanges}
              onClose={() => onHistoryOpenChange(false)}
            />
          )}
          {shownReview && saver && (
            <ReviewDrawer
              cards={reviewCards}
              active={shownReview.id}
              onShow={setReviewShown}
              onAccept={(id) => answerReview(id, acceptReview, true)}
              onDismiss={(id) => answerReview(id, dismissReview, true)}
              onReply={(id, text) =>
                answerReview(id, (at, rev) => replyReview(at, rev, id, text), false)
              }
              onClose={closeReview}
              readOnly={readOnly}
            />
          )}
          {picked && !readOnly && (
            <PropertyPicker
              trigger={picking.trigger}
              value={picked.value}
              options={picked.options}
              renderValue={picked.renderValue}
              label={picked.label}
              onChange={(value) => changeProperty(picked.key, value || null)}
              onDone={() => setPicking(null)}
            />
          )}
          {comparing && saver && (
            <ConflictCompare
              title={shownTitle}
              compare={compareCopy}
              keep={keepVersion}
              onClose={() => setComparing(null)}
              focusFallback={() => editor.commands.focus('start')}
            />
          )}
        </article>
      </div>
    </>
  )
})

// The page bar's ⋯, pressed while the menu it opened shows (`PageBarMenu`).
function PageOptionsButton({ path, onPageMenu }) {
  const open = useContext(PageBarMenu) === path
  return (
    <button
      type="button"
      aria-label="Page options"
      title="Copy, pin and more"
      aria-haspopup="menu"
      aria-expanded={open}
      onClick={(event) => onPageMenu(event.currentTarget)}
      className={`${headerButton} -ml-2 px-1.5 ${open ? 'bg-stone-100 text-stone-800 dark:bg-stone-800 dark:text-stone-100' : ''}`}
    >
      <span aria-hidden="true">⋯</span>
    </button>
  )
}

function SaveStatus({ status, onRetry }) {
  if (status.kind === 'propertyRefused' || status.kind === 'actionFailed') {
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
  // A fixed slot, wide enough for each, so the page's trail never shifts as saves come and go.
  return (
    <span
      aria-live="polite"
      className="min-w-18 shrink-0 text-right text-sm text-stone-500 dark:text-stone-400"
    >
      {text}
    </span>
  )
}

// A conflict or deletion kept the edits in a copy; this offers to open it, and for a conflict
// to compare it with the note (`onCompare`, null when the note can't be written).
function CopyNotice({ status, onOpen, onCompare }) {
  const conflict = status.kind === 'conflict'
  const message = conflict
    ? 'This note changed elsewhere while you were typing, and the changes overlapped. Your version was kept as a copy, and this shows the note as it is now.'
    : 'This note was deleted elsewhere. What you typed was kept as a copy.'
  return (
    <div role="status" className={noticeBox}>
      <span aria-hidden="true">⚠</span>
      <p className="min-w-0 flex-1">{message}</p>
      {conflict && onCompare && (
        <button type="button" onClick={onCompare} className={noticeButton}>
          Compare
        </button>
      )}
      <button
        type="button"
        onClick={() => onOpen({ path: status.copy, title: status.copy.split('/').pop() })}
        className={noticeButton}
      >
        Open copy
      </button>
    </div>
  )
}

// On a conflict copy: says which page it was kept from (`title`, null once none is beside it),
// and offers to compare the two (`onCompare`, null when there is nothing to compare or the
// note can't be written).
function CopyOfNotice({ title, onCompare }) {
  return (
    <div role="status" className={noticeBox}>
      <span aria-hidden="true">⚠</span>
      <p className="min-w-0 flex-1">
        {title === null
          ? 'A copy kept when edits to a page overlapped. The page it was kept from isn’t beside it anymore.'
          : `A copy of “${title}”, kept when edits to it overlapped.`}
      </p>
      {onCompare && (
        <button type="button" onClick={onCompare} className={noticeButton}>
          Compare
        </button>
      )}
    </div>
  )
}
