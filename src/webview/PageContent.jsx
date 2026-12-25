import { EditorContent } from '@tiptap/react'
import { useEffect, useId, useRef, useState } from 'react'
import { FormattingToolbar } from '../editor/components/FormattingToolbar.jsx'
import { MathEditor } from '../editor/components/MathEditor.jsx'
import { setReviewKinds, showReview } from '../editor/extensions/reviewMarks.js'
import { mergeDocument, mergedDocument } from '../editor/mergeDocument.js'
import { replaceDocument } from '../editor/replaceDocument.js'
import { useStableCallback } from '../ui/useStableCallback.js'
import { codec } from './codec.js'
import { CommentsPanel } from './CommentsPanel.jsx'
import { CopyLinkButton } from './CopyLinkButton.jsx'
import { LinkDialog } from './LinkDialog.jsx'
import { LinkedFromList } from './LinkedFromList.jsx'
import { MoreMenu } from './MoreMenu.jsx'
import { PageLink } from './PageLink.jsx'
import { headingsOf, sameHeadings } from './pageOutline.js'
import { splitNote, threadsOf } from './noteText.js'
import { PageSaver } from './pageSaver.js'
import { problemText, saveRefusal } from './problems.js'
import { INPUT, MUTED, QUIET_BUTTON } from './styles.js'
import { useLinkEditor } from './useLinkEditor.js'
import { useOwnComments } from './useOwnComments.js'
import { placeOf, useSelectedPassage } from './useSelectedPassage.js'
import { WebImagesBar } from './WebImagesBar.jsx'

// What More holds on a narrow bar; each id names the dialog it opens.
const NEW_PAGE = { id: 'new', label: 'New page' }
const MOVE_TO_BIN = { id: 'bin', label: 'Move to Bin' }

const SAVE_TEXT = {
  saving: 'Saving…',
  saved: 'Saved',
  waiting: 'Not saved yet. Trying again soon.',
  conflict: 'Saved',
}

// An open page: its trail and actions, its text in the app's editor (editable on a write
// link), Linked from, and its comments. Live updates show at once unless edits are pending.
// - `focusTitle`: the page was opened from another, so its title takes the focus.
// - `onUnsaved({ path, title, mine, reason })`: text of this browser's that no save stored, as
//   `PageSaver` tells it; `onStored(path, body)`: the server has the page with `body`.
// - `onOutline(outline)`: the page's headings changed, `{ headings, go(index) }`; null as it
//   closes.
export function PageContent({
  api,
  identity,
  path,
  tree,
  level,
  change,
  loaded,
  focusTitle,
  onOpen,
  onOutline,
  onUnsaved,
  onStored,
  reloadTree,
  onLost,
}) {
  const writable = level === 'write'
  const canComment = level === 'comment' || writable
  const [first] = useState(() => splitNote(loaded.text))
  const [threads, setThreads] = useState(() => threadsOf(first.review))
  const [shownThread, setShownThread] = useState(null)
  const [panelOpen, setPanelOpen] = useState(false)
  const [draft, setDraft] = useState(null)
  const draftRange = useRef(null)
  // Half-typed comments by thread id, or `new`, kept while the panel is closed.
  const [drafts] = useState(() => new Map())
  const [saveState, setSaveState] = useState({ kind: 'saved' })
  // Why the server won't take the page as typed; stays while the next save runs.
  const [refusal, setRefusal] = useState(null)
  const [problem, setProblem] = useState(null)
  const [dialog, setDialog] = useState(null)
  const [askName, setAskName] = useState(() => identity.displayName === null)
  const [nameBanner, setNameBanner] = useState(false)
  const saver = useRef(null)
  const heading = useRef(null)
  const commentsButton = useRef(null)
  const isRoot = path === tree.rootPath
  const ownComments = useOwnComments({
    api,
    identity,
    path,
    threads,
    enabled: panelOpen && canComment,
  })

  const openThread = useStableCallback((id) => {
    setShownThread(id)
    setPanelOpen(true)
  })
  const showProblem = useStableCallback((error) => setProblem(problemText(error)))
  const editor = useLinkEditor({
    api,
    path,
    body: first.body,
    tree,
    writable,
    onOpen,
    onThread: openThread,
    onCreated: reloadTree,
    onError: showProblem,
  })

  const title = tree.titles.get(path) ?? 'Untitled'
  const keepUnsaved = useStableCallback((kept) => onUnsaved({ path, title, ...kept }))

  // A file from the server in place of the text shown.
  const show = useStableCallback((note) => {
    if (editor && !editor.isDestroyed) replaceDocument(editor, codec.parse(note.body))
    setThreads(threadsOf(note.review))
  })

  useEffect(() => {
    if (!editor || !writable) return undefined
    // The page's document, kept for a save still under way once its editor is gone.
    let last = editor.state.doc
    const currentDoc = () => (editor.isDestroyed ? last : (last = editor.state.doc))
    const merge = (base, note) => {
      const [from, to] = [base, note.body].map(codec.parse)
      if (editor.isDestroyed) {
        const merged = mergedDocument(last, from, to)
        last = merged ?? last
        return merged !== null
      }
      if (!mergeDocument(editor, from, to)) return false
      setThreads(threadsOf(note.review))
      return true
    }
    const pageSaver = new PageSaver({
      api,
      path,
      loaded,
      currentBody: () => codec.serialize(currentDoc().toJSON()),
      onChange: (state) => {
        setSaveState(state)
        if (state.kind !== 'saving') setRefusal(saveRefusal(state.error))
      },
      onMerge: merge,
      onReplace: show,
      onUnsaved: keepUnsaved,
      onStored: (body) => onStored(path, body),
      onLost,
      displayName: () => identity.displayName || undefined,
    })
    saver.current = pageSaver
    const edited = () => {
      pageSaver.schedule()
      // First edit from this browser: offer to name it, once.
      if (identity.displayName === null) setNameBanner(true)
    }
    editor.on('update', edited)
    return () => {
      editor.off('update', edited)
      currentDoc()
      pageSaver.close()
      if (saver.current === pageSaver) saver.current = null
    }
  }, [editor, writable, api, path, loaded, show, keepUnsaved, onStored, onLost, identity])

  // Goes to a heading of the outline: the caret to its start on a write link, else focus on
  // the heading itself, then the heading to the top, below the sticky bars.
  const goToHeading = useStableCallback((index) => {
    const target = headingsOf(editor.state.doc)[index]
    const dom = target && editor.view.nodeDOM(target.pos)
    if (!(dom instanceof HTMLElement)) return
    if (writable) {
      editor
        .chain()
        .setTextSelection(target.pos + 1)
        .focus(null, { scrollIntoView: false })
        .run()
    } else {
      dom.tabIndex = -1
      dom.focus({ preventScroll: true })
    }
    dom.scrollIntoView({ block: 'start' })
  })

  // The outline follows the headings as the page changes, and only when they change.
  useEffect(() => {
    if (!editor) return undefined
    let shown = null
    const report = () => {
      const headings = headingsOf(editor.state.doc)
      if (shown && sameHeadings(shown, headings)) return
      shown = headings
      onOutline({ headings, go: goToHeading })
    }
    report()
    editor.on('update', report)
    return () => {
      editor.off('update', report)
      onOutline(null)
    }
  }, [editor, onOutline, goToHeading])

  // Only while focus still waits on the page, so a tab elsewhere during the load stays.
  useEffect(() => {
    const waiting = [document.body, heading.current?.closest('main')]
    if (focusTitle && waiting.includes(document.activeElement)) {
      heading.current.focus({ preventScroll: true })
    }
  }, [focusTitle])

  // Someone else changed this page: shown at once, unless this browser has edits pending,
  // which the next save merges with theirs.
  const reloadPage = useStableCallback(async () => {
    const fresh = await api.page(path)
    if (writable) {
      if (!saver.current?.takeIfIdle(fresh)) setThreads(threadsOf(splitNote(fresh.text).review))
    } else {
      show(splitNote(fresh.text))
    }
  })
  useEffect(() => {
    if (!change || (change.paths && !change.paths.includes(path))) return
    reloadPage().catch(() => {})
  }, [change, path, reloadPage])

  // Each passage's tint follows its thread; the shown one is outlined.
  useEffect(() => {
    if (editor)
      setReviewKinds(
        editor,
        threads.map((thread) => ({ id: thread.id })),
      )
  }, [editor, threads])
  useEffect(() => {
    if (editor) showReview(editor, panelOpen ? shownThread : null)
  }, [editor, shownThread, panelOpen])

  // The chosen passage moves as the page changes around it.
  useEffect(() => {
    if (!editor) return undefined
    const follow = ({ transaction: { mapping } }) => {
      const range = draftRange.current
      if (range) {
        draftRange.current = { from: mapping.map(range.from, 1), to: mapping.map(range.to, -1) }
      }
    }
    editor.on('transaction', follow)
    return () => editor.off('transaction', follow)
  }, [editor])

  const sendComment = async ({ displayName: typed, ...operation }) => {
    if (typed !== undefined) {
      identity.rememberName(typed)
      setAskName(false)
    }
    await saver.current?.flush()
    // Counted now, as the page may have changed since the passage was chosen.
    if (operation.op === 'start') {
      operation.place = placeOf(editor.state.doc, draftRange.current, operation.anchor)
    }
    let left
    try {
      left = await api.comment(path, {
        ...operation,
        authorKey: identity.authorKey(),
        displayName: identity.displayName || undefined,
      })
    } catch (error) {
      if (error?.locked) onLost(error)
      throw error
    }
    if (operation.op === 'start') setDraft(null)
    if (operation.op === 'delete') {
      // Shown from the answer, so it goes even if the page can't be read again.
      setThreads((current) =>
        current.flatMap((thread) => (thread.id === operation.thread ? (left ?? []) : thread)),
      )
    }
    await reloadPage().catch(() => {})
  }

  const passage = useSelectedPassage(editor, canComment)
  const startThread = () => {
    if (!passage?.text) return
    const { text: anchor, from, to } = passage
    draftRange.current = { from, to }
    setDraft({ anchor, from })
    setPanelOpen(true)
  }

  // Focus goes back to the Comments button, or the title if a live update hid it.
  const closePanel = () => {
    setPanelOpen(false)
    const back = commentsButton.current ?? heading.current
    back?.focus()
  }

  const icon = tree.icons.get(path)
  const trail = tree.ancestors(path)
  const pageActions = isRoot ? [NEW_PAGE] : [NEW_PAGE, MOVE_TO_BIN]

  // The tab names the open page; the shell's title comes back when it closes.
  useEffect(() => {
    const shell = document.title
    document.title = `${title} · CortexMD`
    return () => {
      document.title = shell
    }
  }, [title])

  return (
    <div className={panelOpen ? 'md:pr-96' : ''}>
      {/* Below the bar's wide layout the trail gets its own row, and below that New page and
          Move to Bin fold into More, so the actions never squeeze the trail out. */}
      <div className="@container sticky top-14 z-10 bg-white/95 dark:bg-stone-950/95">
        <div className="flex flex-wrap items-center gap-x-1 px-3 @2xl:min-h-12 @2xl:flex-nowrap">
          <nav
            aria-label="Where this page is"
            className="flex min-w-0 flex-1 basis-[calc(100%-4.5rem)] items-center @2xl:basis-auto"
          >
            {trail.map((crumb, index) => (
              <span
                key={crumb}
                // Far crumbs shrink first, to an ellipsis; the nearest parent keeps a readable width.
                className={`flex items-center ${index === trail.length - 1 ? 'min-w-24 shrink' : 'min-w-8 shrink-4'}`}
              >
                <PageLink
                  path={crumb}
                  onOpen={onOpen}
                  title={tree.titles.get(crumb)}
                  className="truncate rounded-md px-1.5 text-sm leading-9 text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-500 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100"
                >
                  {tree.titles.get(crumb)}
                </PageLink>
                <span aria-hidden="true" className="px-0.5 text-stone-300 dark:text-stone-600">
                  /
                </span>
              </span>
            ))}
          </nav>
          {writable && (
            <SaveStatus
              state={saveState}
              refused={refusal !== null}
              onRetry={() => saver.current?.flush()}
            />
          )}
          <div className="flex basis-full items-center gap-1 overflow-x-auto @2xl:basis-auto @2xl:shrink-0">
            <CopyLinkButton
              onFailed={() =>
                setProblem('Couldn’t copy the link. Copy it from the address bar instead.')
              }
            />
            {/* A reader can't add one, so with none there is nothing to open. */}
            {(canComment || threads.length > 0) && (
              <button
                ref={commentsButton}
                type="button"
                onClick={() => setPanelOpen((open) => !open)}
                aria-expanded={panelOpen}
                className={`${QUIET_BUTTON} shrink-0 tabular-nums`}
              >
                Comments{threads.length > 0 ? ` ${threads.length}` : ''}
              </button>
            )}
            {writable && (
              <>
                <span className="hidden @md:contents">
                  <button
                    type="button"
                    onClick={() => setDialog('new')}
                    className={`${QUIET_BUTTON} shrink-0`}
                  >
                    New page
                  </button>
                  {!isRoot && (
                    <button
                      type="button"
                      onClick={() => setDialog('bin')}
                      className={`${QUIET_BUTTON} shrink-0`}
                    >
                      Move to Bin
                    </button>
                  )}
                </span>
                <MoreMenu
                  label="More page actions"
                  items={pageActions}
                  onRun={setDialog}
                  className="@md:hidden"
                />
              </>
            )}
          </div>
        </div>
        {/* In the sticky bar, so it is seen wherever on the page the typing is. */}
        {refusal && (
          <p
            role="alert"
            className="flex items-start gap-2 bg-red-50 px-4 py-3 text-sm text-red-800 dark:bg-red-950 dark:text-red-200"
          >
            <span aria-hidden="true">⚠</span>
            <span>
              Your latest changes aren’t saved. {refusal} The page saves by itself once that’s
              fixed.
            </span>
          </p>
        )}
      </div>
      <article className="mx-auto max-w-(--note-width) px-6 pt-8 pb-24">
        {problem && (
          <p
            role="alert"
            className="mb-6 flex items-start gap-2 rounded-lg bg-red-50 px-4 py-3 text-sm text-red-800 dark:bg-red-950 dark:text-red-200"
          >
            <span aria-hidden="true">⚠</span>
            <span className="flex-1">{problem}</span>
            <button
              type="button"
              onClick={() => setProblem(null)}
              className="font-medium underline"
            >
              Dismiss
            </button>
          </p>
        )}
        {nameBanner && (
          <NameBanner
            onDone={(name) => {
              identity.rememberName(name)
              setAskName(false)
              setNameBanner(false)
            }}
          />
        )}
        <h1
          ref={heading}
          tabIndex={-1}
          className="note-title mb-6 outline-none text-[2rem] leading-tight font-bold tracking-tight text-stone-900 dark:text-stone-50"
        >
          {icon && (
            <span aria-hidden="true" className="mr-2">
              {icon}
            </span>
          )}
          {title}
        </h1>
        <WebImagesBar editor={editor} />
        <EditorContent editor={editor} />
        {writable && <FormattingToolbar editor={editor} />}
        {writable && <MathEditor editor={editor} />}
        <LinkedFromList api={api} path={path} change={change} onOpen={onOpen} />
      </article>
      {passage && !(passage.text === draft?.anchor && passage.from === draft.from) && (
        <CommentButton passage={passage} onStart={startThread} />
      )}
      {panelOpen && (
        <CommentsPanel
          threads={threads}
          drafts={drafts}
          shown={shownThread}
          draft={draft}
          canComment={canComment}
          canResolve={writable}
          ownComments={ownComments}
          askName={askName}
          onSend={sendComment}
          onCancelDraft={() => setDraft(null)}
          onClose={closePanel}
        />
      )}
      {dialog === 'new' && (
        <NewPageDialog
          parentTitle={title}
          onCreate={async (pageTitle) => {
            const made = await api.createPage(path, pageTitle)
            await reloadTree({ path: made.path, title: pageTitle, parent: path })
            onOpen(made.path)
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'bin' && (
        <LinkDialog
          title={`Move “${title}” to the Bin?`}
          effect="It goes with the pages inside it. The owner can bring it back."
          confirmLabel="Move to Bin"
          tone="danger"
          onConfirm={async () => {
            await saver.current?.flush()
            await api.binPage(path)
            await reloadTree()
            onOpen(trail.at(-1) ?? tree.rootPath)
          }}
          onClose={() => setDialog(null)}
        />
      )}
    </div>
  )
}

// - `refused`: the server won't take the text as it is, and the bar says why.
function SaveStatus({ state, refused, onRetry }) {
  if (refused) {
    return <span className="shrink-0 text-sm text-red-700 dark:text-red-300">Not saved</span>
  }
  if (state.kind === 'error') {
    return (
      <span
        role="alert"
        className="flex shrink-0 items-center gap-1 text-sm text-red-700 dark:text-red-300"
      >
        <span aria-hidden="true">⚠</span>
        Couldn’t save.
        <button type="button" onClick={onRetry} className={`${QUIET_BUTTON} min-h-9 px-2`}>
          Retry
        </button>
      </span>
    )
  }
  // A fixed slot, so nothing beside it moves as saves come and go.
  return (
    <span aria-live="polite" className={`min-w-16 shrink-0 text-right text-sm ${MUTED}`}>
      {SAVE_TEXT[state.kind]}
    </span>
  )
}

// Beside a passage selected on the page: starts a thread on it, or says why it can't.
function CommentButton({ passage, onStart }) {
  const top = Math.min(passage.rect.bottom + 8, window.innerHeight - 72)
  const left = Math.max(8, Math.min(passage.rect.left, window.innerWidth - 220))
  return (
    <div className="fade-enter fixed z-30" style={{ top, left }}>
      {passage.text ? (
        <button
          type="button"
          // Keeps the selection while pressed.
          onMouseDown={(event) => event.preventDefault()}
          onClick={onStart}
          className="min-h-11 rounded-xl border border-stone-200 bg-white px-4 text-sm font-medium text-stone-800 shadow-lg shadow-stone-900/10 transition-colors duration-[120ms] hover:bg-stone-50 focus-visible:outline-2 focus-visible:outline-indigo-500 dark:border-stone-700 dark:bg-stone-900 dark:text-stone-100 dark:hover:bg-stone-800"
        >
          Comment
        </button>
      ) : (
        <p className="max-w-[13rem] rounded-xl border border-stone-200 bg-white px-3 py-2 text-sm text-stone-600 shadow-lg dark:border-stone-700 dark:bg-stone-900 dark:text-stone-300">
          {passage.problem}
        </p>
      )}
    </div>
  )
}

function NewPageDialog({ parentTitle, onCreate, onClose }) {
  const [name, setName] = useState('')
  const field = useId()
  return (
    <LinkDialog
      title="New page"
      effect={`It goes inside “${parentTitle}”.`}
      confirmLabel="Create page"
      onConfirm={() => onCreate(name.trim() || 'Untitled')}
      onClose={onClose}
    >
      <label htmlFor={field} className="text-sm font-medium text-stone-700 dark:text-stone-200">
        Title
      </label>
      <input
        id={field}
        autoFocus
        placeholder="Untitled"
        value={name}
        onChange={(event) => setName(event.target.value)}
        className={`${INPUT} mt-1`}
      />
    </LinkDialog>
  )
}

// After the first edit from this browser: an optional name for the page's history, asked once.
function NameBanner({ onDone }) {
  const [name, setName] = useState('')
  const field = useId()
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault()
        onDone(name.trim())
      }}
      className="mb-8 rounded-xl border border-stone-200 bg-stone-50 p-4 dark:border-stone-800 dark:bg-stone-900"
    >
      <label htmlFor={field} className="text-sm text-stone-700 dark:text-stone-200">
        Add your name to your edits? Without one they show as “Guest via link”.
      </label>
      <div className="mt-2 flex flex-wrap gap-2">
        <input
          id={field}
          autoComplete="name"
          placeholder="Your name"
          value={name}
          onChange={(event) => setName(event.target.value)}
          className={`${INPUT} max-w-64 flex-1`}
        />
        <button type="submit" className={QUIET_BUTTON}>
          Save name
        </button>
        <button type="button" onClick={() => onDone('')} className={QUIET_BUTTON}>
          Not now
        </button>
      </div>
    </form>
  )
}
